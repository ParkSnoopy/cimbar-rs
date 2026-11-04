//! PRIVATE pixel ops mirroring the OpenCV calls the translator uses, so this module does not
//! depend on `crate::imgproc`. Each fn names the OpenCV call it replaces.
//! Dedupe against `crate::imgproc` later (cvtColor RGB2GRAY, resize LINEAR, filter2D,
//! adaptiveThreshold, mean).

use crate::mat::Mat;

/// cv::cvtColor(img, gray, COLOR_RGB2GRAY) for 8-bit images (fixed point, 14 bits).
pub fn rgb2gray(img: &Mat) -> Mat {
    assert!(img.channels >= 3);
    let mut out = Mat::new(img.cols, img.rows, 1);
    let ch = img.channels;
    for (o, px) in out.data.iter_mut().zip(img.data.chunks_exact(ch)) {
        let v = px[0] as u32 * 4899 + px[1] as u32 * 9617 + px[2] as u32 * 1868 + (1 << 13);
        *o = (v >> 14) as u8;
    }
    out
}

/// cv::resize(src, dst, Size(w, h)) with the default INTER_LINEAR (scalar fixed-point path,
/// INTER_RESIZE_COEF_BITS = 11).
pub fn resize_linear(src: &Mat, dst_w: usize, dst_h: usize) -> Mat {
    let cn = src.channels;
    let scale_x = src.cols as f64 / dst_w as f64;
    let scale_y = src.rows as f64 / dst_h as f64;

    // (source index, coef0, coef1)
    let coefs = |dst: usize, scale: f64, ssize: usize| -> (usize, i32, i32) {
        let fx = ((dst as f64 + 0.5) * scale - 0.5) as f32;
        let mut sx = fx.floor() as i64;
        let mut fx = fx - sx as f32;
        if sx < 0 {
            fx = 0.0;
            sx = 0;
        }
        if sx >= ssize as i64 - 1 {
            fx = 0.0;
            sx = ssize as i64 - 1;
        }
        let c0 = ((1.0f32 - fx) * 2048.0).round_ties_even() as i32;
        let c1 = (fx * 2048.0).round_ties_even() as i32;
        (sx as usize, c0, c1)
    };

    let xs: Vec<_> = (0..dst_w).map(|x| coefs(x, scale_x, src.cols)).collect();
    let mut out = Mat::new(dst_w, dst_h, cn);
    // horizontal pass is computed per needed source row, cached for the two rows of each output row
    let hrow = |sy: usize| -> Vec<i32> {
        let row = src.row(sy);
        let mut r = vec![0i32; dst_w * cn];
        for (dx, &(sx, a0, a1)) in xs.iter().enumerate() {
            let sx1 = (sx + 1).min(src.cols - 1);
            for k in 0..cn {
                r[dx * cn + k] = row[sx * cn + k] as i32 * a0 + row[sx1 * cn + k] as i32 * a1;
            }
        }
        r
    };
    for dy in 0..dst_h {
        let (sy, b0, b1) = coefs(dy, scale_y, src.rows);
        let sy1 = (sy + 1).min(src.rows - 1);
        let r0 = hrow(sy);
        let r1 = if sy1 == sy { r0.clone() } else { hrow(sy1) };
        let orow = out.row_mut(dy);
        for x in 0..dst_w * cn {
            let v = (b0 as i64 * r0[x] as i64 + b1 as i64 * r1[x] as i64 + (1 << 21)) >> 22;
            orow[x] = v.clamp(0, 255) as u8;
        }
    }
    out
}

fn reflect101(i: i64, n: i64) -> usize {
    if n == 1 {
        return 0;
    }
    let mut i = i;
    while i < 0 || i >= n {
        if i < 0 {
            i = -i;
        }
        if i >= n {
            i = 2 * (n - 1) - i;
        }
    }
    i as usize
}

/// cv::filter2D(gray, out, -1, k) with k = [[0,-1,0],[-1,4.5,-1],[0,-1,0]] (CimbReader's sharpen
/// kernel), BORDER_REFLECT_101, 8-bit saturating round-to-nearest-even.
pub fn sharpen_filter2d(gray: &Mat) -> Mat {
    assert_eq!(gray.channels, 1);
    let (w, h) = (gray.cols as i64, gray.rows as i64);
    let mut out = Mat::new(gray.cols, gray.rows, 1);
    for y in 0..h {
        let ym = reflect101(y - 1, h);
        let yp = reflect101(y + 1, h);
        for x in 0..w {
            let xm = reflect101(x - 1, w);
            let xp = reflect101(x + 1, w);
            let c = gray.data[y as usize * gray.cols + x as usize] as i32;
            let n = gray.data[ym * gray.cols + x as usize] as i32;
            let s = gray.data[yp * gray.cols + x as usize] as i32;
            let e = gray.data[y as usize * gray.cols + xp] as i32;
            let wv = gray.data[y as usize * gray.cols + xm] as i32;
            // 4.5*c - (n+s+e+w), kept doubled to stay integral
            let v2 = 9 * c - 2 * (n + s + e + wv);
            let q = v2.div_euclid(2);
            let r = if v2.rem_euclid(2) == 1 { if q % 2 == 0 { q } else { q + 1 } } else { q };
            out.data[y as usize * gray.cols + x as usize] = r.clamp(0, 255) as u8;
        }
    }
    out
}

/// cv::adaptiveThreshold(src, dst, 255, ADAPTIVE_THRESH_MEAN_C, THRESH_BINARY, block_size, 0).
/// Mean is a block_size x block_size box filter with BORDER_REPLICATE, rounded to an integer;
/// dst = src > mean ? 255 : 0. `block_size` must be odd.
pub fn adaptive_threshold_mean(src: &Mat, block_size: usize) -> Mat {
    assert_eq!(src.channels, 1);
    assert!(block_size % 2 == 1);
    let (w, h) = (src.cols as i64, src.rows as i64);
    let r = (block_size / 2) as i64;
    let area = (block_size * block_size) as u32;

    // horizontal window sums with replicated borders
    let mut hsum = vec![0u32; src.cols * src.rows];
    for y in 0..src.rows {
        let row = src.row(y);
        for x in 0..w {
            let mut s = 0u32;
            for k in -r..=r {
                s += row[(x + k).clamp(0, w - 1) as usize] as u32;
            }
            hsum[y * src.cols + x as usize] = s;
        }
    }

    let mut out = Mat::new(src.cols, src.rows, 1);
    for y in 0..h {
        for x in 0..src.cols {
            let mut s = 0u32;
            for k in -r..=r {
                let yy = (y + k).clamp(0, h - 1) as usize;
                s += hsum[yy * src.cols + x];
            }
            let mean = (2 * s + area) / (2 * area);
            let v = src.data[y as usize * src.cols + x] as u32;
            out.data[y as usize * src.cols + x] = if v > mean { 255 } else { 0 };
        }
    }
    out
}

/// cv::mean(img(Rect(x, y, w, h))) per channel (clipped to the image).
pub fn mean_rect(img: &Mat, x: usize, y: usize, w: usize, h: usize) -> [f64; 4] {
    let mut sum = [0f64; 4];
    let mut n = 0f64;
    for yy in y..(y + h).min(img.rows) {
        for xx in x..(x + w).min(img.cols) {
            let px = img.at(xx, yy);
            for (s, v) in sum.iter_mut().zip(px.iter()) {
                *s += *v as f64;
            }
            n += 1.0;
        }
    }
    if n == 0.0 {
        return [0.0; 4];
    }
    for s in sum.iter_mut() {
        *s /= n;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gray_weights() {
        let m = Mat::from_raw(2, 1, 3, vec![255, 255, 255, 255, 0, 0]);
        let g = rgb2gray(&m);
        assert_eq!(g.data, vec![255, 76]);
    }

    #[test]
    fn reflect() {
        assert_eq!(reflect101(-1, 5), 1);
        assert_eq!(reflect101(5, 5), 3);
        assert_eq!(reflect101(0, 1), 0);
    }

    #[test]
    fn threshold_flat_is_zero() {
        let m = Mat::from_raw(4, 4, 1, vec![9; 16]);
        assert!(adaptive_threshold_mean(&m, 3).data.iter().all(|&v| v == 0));
    }

    #[test]
    fn resize_identity_and_down() {
        let m = Mat::from_raw(2, 2, 1, vec![0, 255, 255, 0]);
        assert_eq!(resize_linear(&m, 2, 2), m);
        let m = Mat::from_raw(4, 4, 1, (0..16).map(|v| v * 16).collect());
        let r = resize_linear(&m, 2, 2);
        assert_eq!(r.cols, 2);
    }
}

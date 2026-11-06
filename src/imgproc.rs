//! Dependency-free replacements for the OpenCV calls cimbar makes on 8-bit images.
//! Each fn names the OpenCV call it replaces. Checked against OpenCV 4.10 in
//! `tests/data/imgproc/opencv_ops.txt` (see the golden test below).

use crate::mat::Mat;

/// cv::cvtColor(img, gray, COLOR_RGB2GRAY) for 8-bit images. OpenCV 4.10 uses float
/// coefficients (0.299, 0.587, 0.114) with round-to-nearest-even; the 14-bit fixed-point table
/// disagrees on some pixels (checked against the OpenCV oracle).
pub fn rgb2gray(img: &Mat) -> Mat {
    assert!(img.channels >= 3);
    let mut out = Mat::new(img.cols, img.rows, 1);
    let ch = img.channels;
    for (o, px) in out.data.iter_mut().zip(img.data.chunks_exact(ch)) {
        let v = 0.299f32 * px[0] as f32 + 0.587f32 * px[1] as f32 + 0.114f32 * px[2] as f32;
        *o = v.round_ties_even().clamp(0.0, 255.0) as u8;
    }
    out
}

/// cv::resize(src, dst, Size(w, h)) with the default INTER_LINEAR (scalar fixed-point path,
/// INTER_RESIZE_COEF_BITS = 11). Up to ±1 gray level versus OpenCV on some pixels (see test).
pub fn resize_linear(src: &Mat, dst_w: usize, dst_h: usize) -> Mat {
    let cn = src.channels;
    // OpenCV computes the inverse ratio first, then takes its reciprocal (same rounding).
    let scale_x = 1.0 / (dst_w as f64 / src.cols as f64);
    let scale_y = 1.0 / (dst_h as f64 / src.rows as f64);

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
        // OpenCV: ialpha[0] = saturate_cast((1-fx)*2048); ialpha[1] = 2048 - ialpha[0].
        let c0 = ((1.0f32 - fx) * 2048.0).round_ties_even() as i32;
        (sx as usize, c0, 2048 - c0)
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
pub fn adaptive_threshold_mean(src: &Mat, block_size: usize) -> Mat {
    adaptive_threshold_mean_c(src, block_size, 0)
}

/// cv::adaptiveThreshold(src, dst, 255, ADAPTIVE_THRESH_MEAN_C, THRESH_BINARY, block_size, c).
/// Mean is a block_size x block_size box filter with BORDER_REPLICATE, rounded to an integer;
/// dst = src > mean - c ? 255 : 0. `block_size` must be odd.
pub fn adaptive_threshold_mean_c(src: &Mat, block_size: usize, c: i32) -> Mat {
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
            let mean = ((2 * s + area) / (2 * area)) as i64;
            let v = src.data[y as usize * src.cols + x] as i64;
            out.data[y as usize * src.cols + x] = if v > mean - c as i64 { 255 } else { 0 };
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

/// cv::getPerspectiveTransform(src, dst): the 3x3 homography (row-major, m[8] = 1) mapping
/// four `src` points onto four `dst` points. Solved by Gaussian elimination with partial pivoting.
pub fn get_perspective_transform(src: &[(f64, f64); 4], dst: &[(f64, f64); 4]) -> [f64; 9] {
    let mut a = [[0f64; 9]; 8];
    for i in 0..4 {
        let (x, y) = src[i];
        let (u, v) = dst[i];
        a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -x * u, -y * u, u];
        a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -x * v, -y * v, v];
    }
    for col in 0..8 {
        let pivot = (col..8).max_by(|&p, &q| a[p][col].abs().total_cmp(&a[q][col].abs())).unwrap();
        a.swap(col, pivot);
        for row in 0..8 {
            if row != col && a[row][col] != 0.0 {
                let f = a[row][col] / a[col][col];
                for k in col..9 {
                    a[row][k] -= f * a[col][k];
                }
            }
        }
    }
    let mut h = [0f64; 9];
    for i in 0..8 {
        h[i] = a[i][8] / a[i][i];
    }
    h[8] = 1.0;
    h
}

fn invert3(m: &[f64; 9]) -> [f64; 9] {
    let c00 = m[4] * m[8] - m[5] * m[7];
    let c01 = m[5] * m[6] - m[3] * m[8];
    let c02 = m[3] * m[7] - m[4] * m[6];
    let det = m[0] * c00 + m[1] * c01 + m[2] * c02;
    let inv_det = 1.0 / det;
    [
        c00 * inv_det,
        (m[2] * m[7] - m[1] * m[8]) * inv_det,
        (m[1] * m[5] - m[2] * m[4]) * inv_det,
        c01 * inv_det,
        (m[0] * m[8] - m[2] * m[6]) * inv_det,
        (m[2] * m[3] - m[0] * m[5]) * inv_det,
        c02 * inv_det,
        (m[1] * m[6] - m[0] * m[7]) * inv_det,
        (m[0] * m[4] - m[1] * m[3]) * inv_det,
    ]
}

/// cv::warpPerspective(src, dst, m, Size(w, h), INTER_LINEAR) with BORDER_CONSTANT 0.
/// Maps each destination pixel back through the inverse of `m`, then bilinear-samples `src`.
/// Within ±1 gray level of OpenCV on the golden inputs (see test).
pub fn warp_perspective_linear(src: &Mat, m: &[f64; 9], dst_w: usize, dst_h: usize) -> Mat {
    let cn = src.channels;
    let inv = invert3(m);
    let mut out = Mat::new(dst_w, dst_h, cn);
    for y in 0..dst_h {
        let orow = out.row_mut(y);
        for x in 0..dst_w {
            let (xf, yf) = (x as f64, y as f64);
            let w = inv[6] * xf + inv[7] * yf + inv[8];
            let sx = (inv[0] * xf + inv[1] * yf + inv[2]) / w;
            let sy = (inv[3] * xf + inv[4] * yf + inv[5]) / w;
            sample_bilinear(src, sx, sy, &mut orow[x * cn..(x + 1) * cn]);
        }
    }
    out
}

/// OpenCV INTER_LINEAR sample at (sx, sy) with BORDER_CONSTANT 0. Source coordinates are
/// quantized to 1/32 pixel (INTER_TAB_SIZE); the blend uses integer weights summing to 1024.
fn sample_bilinear(src: &Mat, sx: f64, sy: f64, px_out: &mut [u8]) {
    let cn = src.channels;
    let (sw, sh) = (src.cols as i64, src.rows as i64);
    let ix = (sx * 32.0).round_ties_even() as i64;
    let iy = (sy * 32.0).round_ties_even() as i64;
    let (x0, fx) = (ix >> 5, ix & 31);
    let (y0, fy) = (iy >> 5, iy & 31);
    for c in 0..cn {
        let mut acc = 0i64;
        for (dy, wy) in [(0i64, 32 - fy), (1, fy)] {
            for (dx, wx) in [(0i64, 32 - fx), (1, fx)] {
                let (px, py) = (x0 + dx, y0 + dy);
                if px >= 0 && px < sw && py >= 0 && py < sh {
                    let v = src.data[(py as usize * src.cols + px as usize) * cn + c];
                    acc += v as i64 * wx * wy;
                }
            }
        }
        px_out[c] = ((acc + 512) >> 10).clamp(0, 255) as u8;
    }
}

/// cv::remap(src, dst, map_x, map_y, INTER_LINEAR, BORDER_CONSTANT) with float maps (CV_32FC1),
/// one entry per destination pixel.
pub fn remap_linear(src: &Mat, map_x: &[f32], map_y: &[f32], dst_w: usize, dst_h: usize) -> Mat {
    assert_eq!(map_x.len(), dst_w * dst_h);
    assert_eq!(map_y.len(), dst_w * dst_h);
    let cn = src.channels;
    let mut out = Mat::new(dst_w, dst_h, cn);
    for y in 0..dst_h {
        let orow = out.row_mut(y);
        for x in 0..dst_w {
            let i = y * dst_w + x;
            sample_bilinear(src, map_x[i] as f64, map_y[i] as f64, &mut orow[x * cn..(x + 1) * cn]);
        }
    }
    out
}

/// cv::initUndistortRectifyMap(camera, dist, R = I, newCamera = camera, size, CV_32FC1, map1, map2).
/// `camera` is row-major [fx, 0, cx, 0, fy, cy, 0, 0, 1]; `dist` is [k1, k2, p1, p2, k3] (missing
/// trailing coefficients are 0). Returns (map_x, map_y), each width*height floats.
pub fn init_undistort_rectify_map(width: usize, height: usize, camera: &[f64; 9], dist: &[f64]) -> (Vec<f32>, Vec<f32>) {
    let (fx, cx, fy, cy) = (camera[0], camera[2], camera[4], camera[5]);
    let (ifx, ify) = (1.0 / fx, 1.0 / fy);
    let mut k = [0f64; 5];
    for (dst, src) in k.iter_mut().zip(dist) {
        *dst = *src;
    }
    let (k1, k2, p1, p2, k3) = (k[0], k[1], k[2], k[3], k[4]);
    let mut mx = vec![0f32; width * height];
    let mut my = vec![0f32; width * height];
    for v in 0..height {
        for u in 0..width {
            let x = (u as f64 - cx) * ifx;
            let y = (v as f64 - cy) * ify;
            let (x2, y2, xy) = (x * x, y * y, x * y);
            let r2 = x2 + y2;
            let r4 = r2 * r2;
            let r6 = r4 * r2;
            let radial = 1.0 + k1 * r2 + k2 * r4 + k3 * r6;
            let dx = 2.0 * p1 * xy + p2 * (r2 + 2.0 * x2);
            let dy = p1 * (r2 + 2.0 * y2) + 2.0 * p2 * xy;
            let xd = x * radial + dx;
            let yd = y * radial + dy;
            mx[v * width + u] = (xd * fx + cx) as f32;
            my[v * width + u] = (yd * fy + cy) as f32;
        }
    }
    (mx, my)
}

/// cv::threshold(gray, dst, 0, 255, THRESH_BINARY | THRESH_OTSU). Returns (threshold, binary).
/// Otsu's between-class variance over the 256-bin histogram; the first maximum wins, as in OpenCV.
pub fn otsu_threshold(gray: &Mat) -> (u8, Mat) {
    assert_eq!(gray.channels, 1);
    let mut hist = [0u64; 256];
    for &v in &gray.data {
        hist[v as usize] += 1;
    }
    let total = gray.data.len() as f64;
    let sum: f64 = hist.iter().enumerate().map(|(i, &h)| i as f64 * h as f64).sum();
    let (mut n1, mut sum1, mut best, mut thresh) = (0f64, 0f64, -1f64, 0u8);
    for t in 0..256usize {
        n1 += hist[t] as f64;
        if n1 == 0.0 {
            continue;
        }
        let n2 = total - n1;
        if n2 == 0.0 {
            break;
        }
        sum1 += t as f64 * hist[t] as f64;
        let m1 = sum1 / n1;
        let m2 = (sum - sum1) / n2;
        let sigma = (m1 - m2) * (m1 - m2) * n1 * n2;
        if sigma > best {
            best = sigma;
            thresh = t as u8;
        }
    }
    let mut out = Mat::new(gray.cols, gray.rows, 1);
    for (o, &v) in out.data.iter_mut().zip(&gray.data) {
        *o = if v > thresh { 255 } else { 0 };
    }
    (thresh, out)
}

/// OpenCV's bit-exact 8U path for ksize <= 7 with auto sigma: integer kernels summing to 256, a row pass in
/// integers, then a column pass rounded half-up with `>> 16`.
fn gaussian_blur_fixed(src: &Mat, k: usize) -> Mat {
    const KI: [&[i64]; 4] = [&[256], &[64, 128, 64], &[16, 64, 96, 64, 16], &[8, 28, 56, 72, 56, 28, 8]];
    let kern = KI[k / 2];
    let cn = src.channels;
    let r = (k / 2) as i64;
    let (w, h) = (src.cols as i64, src.rows as i64);
    let mut tmp = vec![0i64; src.data.len()];
    for y in 0..src.rows {
        for x in 0..w {
            for c in 0..cn {
                let mut acc = 0i64;
                for (j, &kv) in kern.iter().enumerate() {
                    let xx = reflect101(x + j as i64 - r, w);
                    acc += kv * src.data[(y * src.cols + xx) * cn + c] as i64;
                }
                tmp[(y * src.cols + x as usize) * cn + c] = acc;
            }
        }
    }
    let mut out = Mat::new(src.cols, src.rows, cn);
    for y in 0..h {
        for x in 0..src.cols {
            for c in 0..cn {
                let mut acc = 0i64;
                for (j, &kv) in kern.iter().enumerate() {
                    let yy = reflect101(y + j as i64 - r, h);
                    acc += kv * tmp[(yy * src.cols + x) * cn + c];
                }
                out.data[(y as usize * src.cols + x) * cn + c] = ((acc + (1 << 15)) >> 16).clamp(0, 255) as u8;
            }
        }
    }
    out
}

/// cv::GaussianBlur(src, dst, Size(k, k), 0): auto sigma, BORDER_REFLECT_101. `k` must be odd.
/// k <= 7 is bit-exact with OpenCV (integer path); larger k uses a float kernel and is within ±1 gray level.
pub fn gaussian_blur(src: &Mat, k: usize) -> Mat {
    assert!(k % 2 == 1 && k >= 1);
    if k <= 7 {
        return gaussian_blur_fixed(src, k);
    }
    let cn = src.channels;
    let r = (k / 2) as i64;
    // auto sigma above 7 uses a float kernel here; OpenCV's exact integer path only covers k <= 7.
    let kern: Vec<f64> = {
        let sigma = 0.3 * ((k as f64 - 1.0) * 0.5 - 1.0) + 0.8;
        let mut kern: Vec<f64> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp()).collect();
        let s: f64 = kern.iter().sum();
        for v in kern.iter_mut() {
            *v /= s;
        }
        kern
    };
    let (w, h) = (src.cols as i64, src.rows as i64);
    // horizontal pass
    let mut tmp = vec![0f64; src.data.len()];
    for y in 0..src.rows {
        for x in 0..w {
            for c in 0..cn {
                let mut acc = 0f64;
                for (j, &kv) in kern.iter().enumerate() {
                    let xx = reflect101(x + j as i64 - r, w);
                    acc += kv * src.data[(y * src.cols + xx) * cn + c] as f64;
                }
                tmp[(y * src.cols + x as usize) * cn + c] = acc;
            }
        }
    }
    // vertical pass
    let mut out = Mat::new(src.cols, src.rows, cn);
    for y in 0..h {
        for x in 0..src.cols {
            for c in 0..cn {
                let mut acc = 0f64;
                for (j, &kv) in kern.iter().enumerate() {
                    let yy = reflect101(y + j as i64 - r, h);
                    acc += kv * tmp[(yy * src.cols + x) * cn + c];
                }
                out.data[(y as usize * src.cols + x) * cn + c] = acc.round_ties_even().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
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

    /// Same 37x23 RGB input as `oracle_img.cpp` (LCG seed 1, byte = state >> 24).
    fn oracle_input() -> Mat {
        let mut s: u32 = 1;
        let data: Vec<u8> = (0..37 * 23 * 3)
            .map(|_| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                (s >> 24) as u8
            })
            .collect();
        Mat::from_raw(37, 23, 3, data)
    }

    fn hex_decode(h: &str) -> Vec<u8> {
        (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    /// Compares every op with the OpenCV 4.10 golden output. Exact for gray, filter2D,
    /// adaptiveThreshold; resize may differ by 1 gray level; mean is exact to 1e-9.
    #[test]
    fn matches_opencv_golden() {
        let golden = include_str!("../tests/data/imgproc/opencv_ops.txt");
        let rgb = oracle_input();
        let gray = rgb2gray(&rgb);
        for line in golden.lines() {
            let f: Vec<&str> = line.split(' ').collect();
            let tag = f[0];
            if tag == "M" {
                let got = mean_rect(&rgb, 3, 2, 10, 7);
                for c in 0..3 {
                    let want: f64 = f[1 + c].parse().unwrap();
                    assert!((got[c] - want).abs() < 1e-9, "mean ch{c}: {} vs {want}", got[c]);
                }
                continue;
            }
            let want = hex_decode(f[2]);
            let (got, exact) = if tag == "G" {
                (gray.data.clone(), true)
            } else if tag == "S" {
                (sharpen_filter2d(&gray).data, true)
            } else if let Some(b) = tag.strip_prefix('A') {
                (adaptive_threshold_mean(&gray, b.parse().unwrap()).data, true)
            } else if let Some(dims) = tag.strip_prefix('R') {
                let (w, h) = dims.split_once('x').unwrap();
                (resize_linear(&rgb, w.parse().unwrap(), h.parse().unwrap()).data, false)
            } else {
                panic!("unknown golden tag {tag}");
            };
            assert_eq!(got.len(), want.len(), "{tag} length");
            let max = got.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            if exact {
                assert_eq!(max, 0, "{tag} must match OpenCV exactly");
            } else {
                assert!(max <= 1, "{tag} max abs diff {max} > 1");
            }
        }
    }

    /// Otsu (exact) and GaussianBlur (within ±1) against `oracle_otsu_blur.cpp` on a 64x48 image.
    #[test]
    fn otsu_and_blur_match_opencv_golden() {
        let golden = include_str!("../tests/data/imgproc/opencv_otsu_blur.txt");
        let hex = |h: &str| -> Vec<u8> {
            (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap()).collect()
        };
        let mut gray = None;
        let mut otsu = None;
        let mut blurs = Vec::new();
        for line in golden.lines() {
            let f: Vec<&str> = line.split(' ').collect();
            match f[0] {
                "GRAY" => gray = Some(Mat::from_raw(64, 48, 1, hex(f[1]))),
                "OTSU" => otsu = Some((f[1].parse::<f64>().unwrap() as u8, hex(f[2]))),
                "BLUR" => blurs.push((f[1].parse::<usize>().unwrap(), hex(f[2]))),
                other => panic!("unknown golden tag {other}"),
            }
        }
        let gray = gray.unwrap();
        let (t, bin) = otsu_threshold(&gray);
        let (want_t, want_bin) = otsu.unwrap();
        assert_eq!(t, want_t, "Otsu threshold");
        assert_eq!(bin.data, want_bin, "Otsu binary image must match exactly");
        assert_eq!(blurs.len(), 4);
        for (k, want) in blurs {
            let got = gaussian_blur(&gray, k);
            let max = got.data.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(max <= 1, "GaussianBlur k={k} max abs diff {max} > 1");
        }
    }

    /// Undistort maps (sampled coordinates, 1e-3 px) and remapped pixels (±1) against
    /// `oracle_undistort.cpp`, for three k1 values on the 37x23 input.
    #[test]
    fn undistort_matches_opencv_golden() {
        let golden = include_str!("../tests/data/imgproc/opencv_undistort.txt");
        let rgb = oracle_input();
        let lines: Vec<&str> = golden.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let u: Vec<&str> = lines[i].split(' ').collect();
            let m: Vec<&str> = lines[i + 1].split(' ').collect();
            assert_eq!(u[0], "UNDIST");
            assert_eq!(m[0], "MAP");
            let k1: f64 = u[1].parse().unwrap();
            let (w, h) = (37usize, 23usize);
            let cam = [(w / 4) as f64, 0.0, (w / 2) as f64, 0.0, (h / 4) as f64, (h / 2) as f64, 0.0, 0.0, 1.0];
            let (mx, my) = init_undistort_rectify_map(w, h, &cam, &[k1, 0.0, 0.0, 0.0]);
            // MAP rows: for y in {0,7,22}, x in {0,18,36}: map_x then map_y.
            let vals: Vec<f64> = m[2..].iter().filter(|v| !v.is_empty()).map(|v| v.parse().unwrap()).collect();
            for (n, (y, x)) in [0usize, 7, 22].iter().flat_map(|&y| [0usize, 18, 36].map(|x| (y, x))).enumerate() {
                let idx = y * w + x;
                assert!((mx[idx] as f64 - vals[2 * n]).abs() < 1e-3, "k1={k1} map_x({x},{y})");
                assert!((my[idx] as f64 - vals[2 * n + 1]).abs() < 1e-3, "k1={k1} map_y({x},{y})");
            }
            let want: Vec<u8> = (0..u[2].len() / 2)
                .map(|j| u8::from_str_radix(&u[2][2 * j..2 * j + 2], 16).unwrap())
                .collect();
            let out = remap_linear(&rgb, &mx, &my, w, h);
            let max = out.data.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(max <= 1, "remap k1={k1} max abs diff {max} > 1");
            i += 2;
        }
    }

    /// Homography and warp against OpenCV 4.10 (`oracle_persp.cpp`). The homography must agree
    /// to 1e-6; the warp may differ by 1 gray level.
    #[test]
    fn perspective_matches_opencv_golden() {
        let golden = include_str!("../tests/data/imgproc/opencv_perspective.txt");
        let rgb = oracle_input();
        let quads = [
            (
                [(3.2, 2.7), (33.5, 4.1), (2.0, 20.3), (34.8, 21.9)],
                [(0.0, 0.0), (29.0, 0.0), (0.0, 19.0), (29.0, 19.0)],
            ),
            (
                [(0.0, 0.0), (36.0, 1.5), (1.2, 22.0), (35.0, 22.5)],
                [(5.0, 5.0), (35.0, 5.0), (5.0, 17.0), (35.0, 17.0)],
            ),
        ];
        let mut lines = golden.lines();
        for (src, dst) in quads {
            // OpenCV takes cv::Point2f (float32) corners, so round the inputs the same way.
            let f32p = |p: [(f64, f64); 4]| p.map(|(x, y)| (x as f32 as f64, y as f32 as f64));
            let (src, dst) = (f32p(src), f32p(dst));
            let h_line: Vec<f64> = lines.next().unwrap().split(' ').skip(1).map(|v| v.parse().unwrap()).collect();
            let got = get_perspective_transform(&src, &dst);
            for i in 0..9 {
                // OpenCV's 8x8 solve carries about float32 accuracy here (diff ~4e-9).
                assert!((got[i] - h_line[i]).abs() < 1e-6, "H[{i}] {} vs {}", got[i], h_line[i]);
            }
            let w_line: Vec<&str> = lines.next().unwrap().split(' ').collect();
            let (w, h) = w_line[1].split_once('x').unwrap();
            let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
            let want: Vec<u8> = (0..w_line[2].len() / 2)
                .map(|i| u8::from_str_radix(&w_line[2][2 * i..2 * i + 2], 16).unwrap())
                .collect();
            let out = warp_perspective_linear(&rgb, &h_line.clone().try_into().unwrap(), w, h);
            let max = out.data.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(max <= 1, "warp {w}x{h} max abs diff {max} > 1");
        }
    }
}

#[cfg(test)]
mod adaptive_c_tests {
    use super::*;

    /// cv::adaptiveThreshold over LCG gray images (oracle_adapt.cpp), blocks {3,17,33}, C {0,-10,5}.
    #[test]
    fn adaptive_threshold_matches_opencv_golden() {
        let golden = include_str!("../tests/data/imgproc/adaptive_threshold.txt");
        let mut lines = 0;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            let case: u32 = t[1].parse().unwrap();
            let (w, h): (usize, usize) = (t[2].parse().unwrap(), t[3].parse().unwrap());
            let block: usize = t[4].parse().unwrap();
            let c: i32 = t[5].parse().unwrap();
            let want: u64 = t[6].parse().unwrap();
            // regenerate: state = 1 + case, byte = state >> 24 (same LCG as the oracle)
            let mut state: u32 = 1 + case;
            let data: Vec<u8> = (0..w * h)
                .map(|_| {
                    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    (state >> 24) as u8
                })
                .collect();
            let out = adaptive_threshold_mean_c(&Mat::from_raw(w, h, 1, data), block, c);
            let mut hash: u64 = 1469598103934665603;
            for &b in &out.data {
                hash ^= b as u64;
                hash = hash.wrapping_mul(1099511628211);
            }
            assert_eq!(hash, want, "{line}");
            lines += 1;
        }
        assert_eq!(lines, 27);
    }
}

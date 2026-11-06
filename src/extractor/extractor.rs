//! Port of extractor/Extractor.h: finds the finder anchors in a photo and deskews the code onto a grid.

use super::corners::Corners;
use super::deskewer::Deskewer;
use super::scanner::Scanner;
use crate::cimb_translator::cell_positions::VecXy;
use crate::config::Config;
use crate::mat::Mat;

#[cfg(test)]
mod tests {
    use super::*;

    struct Lcg(u32);

    impl Lcg {
        fn next(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
            self.0 >> 8
        }
    }

    /// oracle_extract.cpp: RGB image with four finders (bottom-right secondary), plus the deskew target size.
    fn make_image(idx: u32) -> (Mat, u32) {
        let mut lcg = Lcg(900u32.wrapping_add(idx.wrapping_mul(97)));
        let w = 220 + lcg.next() as usize % 260;
        let h = 220 + lcg.next() as usize % 260;
        let dens = lcg.next() % 2;
        let mut img = Mat::new(w, h, 3);
        for y in 0..h {
            for x in 0..w {
                let base: i32 = if lcg.next() % 100 < dens { 255 } else { 0 };
                let j = (lcg.next() % 7) as i32 - 3;
                let v = (base + j).clamp(0, 255);
                let g = (v + (lcg.next() % 7) as i32 - 3).clamp(0, 255);
                let o = (y * w + x) * 3;
                img.data[o] = v as u8;
                img.data[o + 1] = g as u8;
                img.data[o + 2] = v as u8;
            }
        }
        for c in 0..4usize {
            let m = 4 + lcg.next() as usize % 3;
            let secondary = c == 3;
            let sz = if secondary { 5 } else { 7 } * m;
            let jx = (lcg.next() % 12) as usize;
            let jy = (lcg.next() % 12) as usize;
            let (x0, y0) = match c {
                0 => (6 + jx, 6 + jy),
                1 => (w - sz - 6 - jx, 6 + jy),
                2 => (6 + jx, h - sz - 6 - jy),
                _ => (w - sz - 6 - jx, h - sz - 6 - jy),
            };
            for yy in 0..sz {
                for xx in 0..sz {
                    let (cx, cy) = (xx / m, yy / m);
                    let active = if secondary {
                        (cx == 0 || cx == 4 || cy == 0 || cy == 4) || (cx == 2 && cy == 2)
                    } else {
                        (cx == 0 || cx == 6 || cy == 0 || cy == 6) || (cx >= 2 && cx <= 4 && cy >= 2 && cy <= 4)
                    };
                    let v = if active { 255 } else { 0 };
                    let o = ((y0 + yy) * w + x0 + xx) * 3;
                    img.data[o..o + 3].fill(v);
                }
            }
        }
        let target = if idx % 2 == 0 { 64 } else { 320 };
        (img, target)
    }

    /// Scan and extract against oracle_extract.cpp (`tests/data/extractor/extract.txt`): anchors and corners
    /// must match exactly, the return code and output size must match, samples within ±1 gray level.
    #[test]
    fn extract_matches_cpp_golden() {
        let golden = include_str!("../../tests/data/extractor/extract.txt");
        let (mut n_corners, mut n_extract, mut n_fail) = (0, 0, 0);
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            let idx: u32 = t[1].parse().unwrap();
            match t[0] {
                "CORNERS" => {
                    let (img, _) = make_image(idx);
                    let pts = Scanner::new(&img, true, true, 0).scan();
                    let c = crate::extractor::corners::Corners::from_anchors(&pts).all();
                    for (k, (x, y)) in c.iter().enumerate() {
                        let wx: f32 = t[2 + 2 * k].parse().unwrap();
                        let wy: f32 = t[3 + 2 * k].parse().unwrap();
                        assert!((x - wx).abs() < 1e-4 && (y - wy).abs() < 1e-4, "{line}");
                    }
                    n_corners += 1;
                }
                "EXTRACT" => {
                    let (img, target) = make_image(idx);
                    let mut out = Mat::new(1, 1, 3);
                    let rc = Extractor::new(0, VecXy { x: target, y: target }, 30).extract(&img, &mut out);
                    let want_rc: i32 = t[2].parse().unwrap();
                    let (ow, oh): (usize, usize) = (t[3].parse().unwrap(), t[4].parse().unwrap());
                    assert_eq!((rc, out.cols, out.rows), (want_rc, ow, oh), "{line}");
                    // fields: EXTRACT idx rc w h sharp, then 8x8 RGB samples
                    let mut k = 6;
                    for gy in 0..8usize {
                        for gx in 0..8usize {
                            let x = (gx * out.cols / 8 + out.cols / 16).min(out.cols - 1);
                            let y = (gy * out.rows / 8 + out.rows / 16).min(out.rows - 1);
                            for c in 0..3 {
                                let want: i32 = t[k].parse().unwrap();
                                let got = out.data[(y * out.cols + x) * 3 + c] as i32;
                                assert!((got - want).abs() <= 1, "{line}: sample ({x},{y}) c{c} got {got} want {want}");
                                k += 1;
                            }
                        }
                    }
                    n_extract += 1;
                }
                "FAIL" => {
                    let (img, _) = make_image(idx);
                    let n = Scanner::new(&img, true, true, 0).scan().len();
                    assert_eq!(n as i64, t[2].parse::<i64>().unwrap(), "{line}");
                    n_fail += 1;
                }
                "RC" => {
                    let (img, target) = make_image(idx);
                    let mut out = Mat::new(1, 1, 3);
                    let rc = Extractor::new(0, VecXy { x: target, y: target }, 30).extract(&img, &mut out);
                    assert_eq!(rc, t[2].parse::<i32>().unwrap(), "{line}");
                }
                other => panic!("unknown line kind {other}"),
            }
        }
        assert_eq!((n_corners, n_extract, n_fail), (23, 23, 17));
    }
}

pub const FAILURE: i32 = 0;
pub const SUCCESS: i32 = 1;
pub const NEEDS_SHARPEN: i32 = 2;

pub struct Extractor {
    image_size: VecXy,
    anchor_size: u32,
    padding: u32,
}

impl Extractor {
    /// `image_size` / `anchor_size` of 0 fall back to the active `Config`, as in C++.
    pub fn new(padding: u32, image_size: VecXy, anchor_size: u32) -> Self {
        let image_size = VecXy {
            x: if image_size.x != 0 { image_size.x } else { Config::image_size_x() },
            y: if image_size.y != 0 { image_size.y } else { Config::image_size_y() },
        };
        let anchor_size = if anchor_size != 0 { anchor_size } else { Config::anchor_size() };
        Self { image_size, anchor_size, padding }
    }

    /// Returns `FAILURE` (fewer than four anchors, `out` untouched), `SUCCESS`, or `NEEDS_SHARPEN`
    /// (the photo is smaller than the target, so the deskew upscales).
    pub fn extract(&self, img: &Mat, out: &mut Mat) -> i32 {
        let points = Scanner::new(img, true, true, 0).scan();
        if points.len() < 4 {
            return FAILURE;
        }
        let corners = Corners::from_anchors(&points);
        let de = Deskewer::new(self.padding, self.image_size, self.anchor_size);
        *out = de.deskew(img, &corners);

        if !corners.is_granular_scale(self.image_size) {
            return NEEDS_SHARPEN;
        }
        SUCCESS
    }
}

//! Port of cimb_translator/Cell.h.
//!
//! A `Cell` is a window into a `Mat`. Mats here are always continuous, so only the C++
//! `*_continuous` paths exist. Pixels outside the image read as 0 (C++ reads out of bounds).
//! Accumulators are u16 with wrapping arithmetic, like the C++ `uint16_t` sums.

use crate::mat::Mat;

#[derive(Clone, Copy)]
pub struct Cell<'a> {
    img: &'a Mat,
    xstart: i32,
    ystart: i32,
    cols: i32,
    rows: i32,
}

impl<'a> Cell<'a> {
    pub const SKIP: bool = true;

    /// Cell(const cv::Mat& img)
    pub fn new(img: &'a Mat) -> Self {
        Cell { img, xstart: 0, ystart: 0, cols: img.cols as i32, rows: img.rows as i32 }
    }

    /// Cell(img, xstart, ystart, cols, rows)
    pub fn with_rect(img: &'a Mat, xstart: i32, ystart: i32, cols: i32, rows: i32) -> Self {
        Cell { img, xstart, ystart, cols, rows }
    }

    fn px(&self, x: i64, y: i64) -> Option<&'a [u8]> {
        if x < 0 || y < 0 || x >= self.img.cols as i64 || y >= self.img.rows as i64 {
            None
        } else {
            Some(self.img.at(x as usize, y as usize))
        }
    }

    // Cell::mean_rgb_continuous / mean_rgb (R, G, B order of the underlying channels 0, 1, 2)
    pub fn mean_rgb(&self, skip: bool) -> (u8, u8, u8) {
        if self.img.channels < 3 {
            return (0, 0, 0);
        }
        let (mut blue, mut green, mut red, mut count) = (0u16, 0u16, 0u16, 0u16);
        let increment = 1 + skip as i32;
        let mut i = 0;
        while i < self.rows {
            for j in 0..self.cols {
                if let Some(p) = self.px((self.xstart + j) as i64, (self.ystart + i) as i64) {
                    red = red.wrapping_add(p[0] as u16);
                    green = green.wrapping_add(p[1] as u16);
                    blue = blue.wrapping_add(p[2] as u16);
                }
                count = count.wrapping_add(1);
            }
            i += increment;
        }
        if count == 0 {
            return (0, 0, 0);
        }
        ((red / count) as u8, (green / count) as u8, (blue / count) as u8)
    }

    // Cell::mean_grayscale / mean_grayscale_continuous. Like C++, this walks the whole image
    // (img.cols x img.rows pixels) starting at the cell offset, not just the cell window.
    pub fn mean_grayscale(&self) -> u8 {
        if self.img.channels > 1 {
            return 0;
        }
        let mut total = 0u16;
        let mut count = 0u16;
        let index = self.ystart as i64 * self.img.cols as i64 + self.xstart as i64;
        let to_next_col = self.img.rows as i64 - self.rows as i64;
        for _ in 0..self.img.cols {
            for _ in 0..self.img.rows {
                let at = index + count as i64;
                if at >= 0 && (at as usize) < self.img.data.len() {
                    total = total.wrapping_add(self.img.data[at as usize] as u16);
                }
                count = count.wrapping_add(1);
            }
            count = count.wrapping_add(to_next_col as u16);
        }
        if count == 0 {
            return 0;
        }
        (total / count) as u8
    }

    // Cell::crop
    pub fn crop(&mut self, x: i32, y: i32, cols: i32, rows: i32) {
        self.xstart += x;
        self.ystart += y;
        self.cols = cols;
        self.rows = rows;
    }

    pub fn cols(&self) -> i32 {
        self.cols
    }

    pub fn rows(&self) -> i32 {
        self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(cols: usize, rows: usize) -> Mat {
        let mut m = Mat::new(cols, rows, 3);
        for y in 0..rows {
            for x in 0..cols {
                let p = m.at_mut(x, y);
                p[0] = (x * 3 + y) as u8;
                p[1] = (x + y * 2) as u8;
                p[2] = (x ^ y) as u8;
            }
        }
        m
    }

    // CellTest/testRgbMatchesOpenCV + testRgbCellOffsets* (synthetic image; C++ samples are absent)
    #[test]
    fn rgb_matches_plain_mean() {
        let img = ramp(40, 30);
        let (r, g, b) = Cell::with_rect(&img, 12, 5, 8, 8).mean_rgb(false);
        let mut s = [0u32; 3];
        for y in 5..13 {
            for x in 12..20 {
                for c in 0..3 {
                    s[c] += img.at(x, y)[c] as u32;
                }
            }
        }
        assert_eq!((r as u32, g as u32, b as u32), (s[0] / 64, s[1] / 64, s[2] / 64));
        // whole-image constructor
        let crop = img.crop(12, 5, 8, 8);
        assert_eq!(Cell::new(&crop).mean_rgb(false), (r, g, b));
    }

    #[test]
    fn crop_shrinks_window() {
        let img = ramp(40, 30);
        let mut c = Cell::with_rect(&img, 12, 5, 8, 8);
        c.crop(1, 1, c.cols() - 2, c.rows() - 2);
        assert_eq!((c.cols(), c.rows()), (6, 6));
        assert_eq!(c.mean_rgb(false), Cell::with_rect(&img, 13, 6, 6, 6).mean_rgb(false));
    }

    #[test]
    fn skip_uses_every_other_row() {
        let img = ramp(8, 8);
        let (r, _, _) = Cell::new(&img).mean_rgb(Cell::SKIP);
        let mut s = 0u32;
        for y in (0..8).step_by(2) {
            for x in 0..8 {
                s += img.at(x, y)[0] as u32;
            }
        }
        assert_eq!(r as u32, s / 32);
    }

    #[test]
    fn grayscale_mean() {
        let m = Mat::from_raw(2, 2, 1, vec![10, 20, 30, 41]);
        assert_eq!(Cell::new(&m).mean_grayscale(), 25);
        assert_eq!(Cell::new(&ramp(2, 2)).mean_grayscale(), 0);
    }

    /// Windowed means against C++ `Cell.h` (oracle_cell.cpp) on the 37x23 LCG image
    /// (state = state*1664525 + 1013904223, byte = state >> 24; RGB filled first, then gray).
    #[test]
    fn windows_match_cpp_golden() {
        let (w, h) = (37usize, 23usize);
        let mut state: u32 = 1;
        let mut next = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 24) as u8
        };
        let rgb = Mat::from_raw(w, h, 3, (0..w * h * 3).map(|_| next()).collect());
        let gray = Mat::from_raw(w, h, 1, (0..w * h).map(|_| next()).collect());

        let golden = include_str!("../../tests/data/cimb_translator/cell.txt");
        let mut n = 0;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            let v: Vec<i32> = t[1..].iter().map(|x| x.parse().unwrap()).collect();
            if t[0] == "RGB" {
                let (r, g, b) = Cell::with_rect(&rgb, v[0], v[1], v[2], v[3]).mean_rgb(v[4] != 0);
                assert_eq!((r as i32, g as i32, b as i32), (v[5], v[6], v[7]), "{line}");
            } else {
                assert_eq!(t[0], "GRAY");
                let g = Cell::with_rect(&gray, v[0], v[1], v[2], v[3]).mean_grayscale();
                assert_eq!(g as i32, v[4], "{line}");
            }
            n += 1;
        }
        assert_eq!(n, 14);
    }
}

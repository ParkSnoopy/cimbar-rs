//! Port of cimb_translator/CimbWriter.{h,cpp}: lays out the finder bitmaps, guides and encoded cells on a canvas.

use super::cell_positions::{CellPositions, VecXy};
use super::cimb_encoder::CimbEncoder;
use super::common::load_img;
use crate::config::Config;
use crate::mat::Mat;

pub struct CimbWriter {
    image: Mat,
    positions: CellPositions,
    encoder: CimbEncoder,
    offset_x: usize,
    offset_y: usize,
}

impl CimbWriter {
    /// `size` of 0 uses the internal grid size. A larger `size` centres the grid on the canvas.
    pub fn new(symbol_bits: u32, color_bits: u32, dark: bool, color_mode: u32, size: VecXy) -> Self {
        let positions = CellPositions::new(
            VecXy { x: Config::cell_spacing_x(), y: Config::cell_spacing_y() },
            VecXy { x: Config::cells_per_col_x(), y: Config::cells_per_col_y() },
            Config::cell_offset() as i32,
            VecXy { x: Config::corner_padding_x(), y: Config::corner_padding_y() },
            Config::interleave_blocks() as usize,
            Config::interleave_partitions() as usize,
        );
        let encoder = CimbEncoder::new(symbol_bits, color_bits, dark, color_mode);

        let (inner_w, inner_h) = (Config::image_size_x() as usize, Config::image_size_y() as usize);
        let width = (size.x as usize).max(inner_w);
        let height = (size.y as usize).max(inner_h);
        let offset_x = (width - inner_w) / 2;
        let offset_y = (height - inner_h) / 2;

        let bg = if dark { 0 } else { 0xFF };
        let mut w = Self {
            image: Mat { cols: width, rows: height, channels: 3, data: vec![bg; width * height * 3] },
            positions,
            encoder,
            offset_x,
            offset_y,
        };
        w.draw_frame(dark, inner_w as i64, inner_h as i64);
        w
    }

    /// Anchors, secondary anchor and guides, placed on the inner grid (the same offsets as CimbWriter.cpp).
    fn draw_frame(&mut self, dark: bool, width: i64, height: i64) {
        let bitmap = |name: &str| load_img(&format!("bitmap/{name}.png")).expect("embedded bitmap");
        let suffix = if dark { "dark" } else { "light" };

        let anchor = bitmap(&format!("anchor-{suffix}"));
        let (aw, ah) = (anchor.cols as i64, anchor.rows as i64);
        self.paste(&anchor, 0, 0);
        self.paste(&anchor, 0, height - ah);
        self.paste(&anchor, width - aw, 0);

        // C++ uses the primary anchor's size for the secondary anchor's position
        let secondary = bitmap(&format!("anchor-secondary-{suffix}"));
        self.paste(&secondary, width - aw, height - ah);

        let hg = bitmap(&format!("guide-horizontal-{suffix}"));
        let hw = hg.cols as i64;
        self.paste(&hg, width / 2 - hw / 2, 2);
        self.paste(&hg, width / 2 - hw / 2, height - 4);
        self.paste(&hg, width / 2 - hw / 2 - hw, height - 4);
        self.paste(&hg, width / 2 - hw / 2 + hw, height - 4);

        let vg = bitmap(&format!("guide-vertical-{suffix}"));
        let vh = vg.rows as i64;
        self.paste(&vg, 2, height / 2 - vh / 2);
        self.paste(&vg, width - 4, height / 2 - vh / 2);
    }

    fn paste(&mut self, img: &Mat, x: i64, y: i64) {
        paste_into(&mut self.image, img, x + self.offset_x as i64, y + self.offset_y as i64);
    }

    /// Places the next cell. `false` when the grid is full.
    pub fn write(&mut self, bits: u32) -> bool {
        if self.done() {
            return false;
        }
        let (x, y) = self.positions.next();
        let cell = self.encoder.encode(bits);
        paste_into(&mut self.image, cell, x as i64 + self.offset_x as i64, y as i64 + self.offset_y as i64);
        true
    }

    pub fn done(&self) -> bool {
        self.positions.done()
    }

    pub fn image(&self) -> &Mat {
        &self.image
    }

    pub fn num_cells(&self) -> usize {
        self.positions.count()
    }
}

/// `img.copyTo(canvas(Rect(x, y, img.cols, img.rows)))`. Panics when the rectangle leaves the canvas.
fn paste_into(canvas: &mut Mat, img: &Mat, x: i64, y: i64) {
    assert_eq!(img.channels, 3);
    assert_eq!(canvas.channels, 3);
    let row_len = img.cols * 3;
    for r in 0..img.rows {
        let src = &img.data[r * row_len..(r + 1) * row_len];
        let dst = ((y + r as i64) as usize * canvas.cols + x as usize) * 3;
        canvas.data[dst..dst + row_len].copy_from_slice(src);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_hash::average_hash;

    fn fnv(data: &[u8]) -> u64 {
        let mut h: u64 = 1469598103934665603;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        h
    }

    /// CimbWriterTest.cpp: CimbWriter(4, 2) on the default conf, every cell written with bits 0.
    #[test]
    fn writer_matches_cpp_unit_test_hashes() {
        let cases = [((0, 0), 0xeecc8800efce8c08u64), ((1040, 1040), 0xab00ab02af0abfab), ((1040, 1080), 0xab2a2a2a2a2a2aab)];
        for ((sx, sy), want) in cases {
            let mut cw = CimbWriter::new(4, 2, true, 1, VecXy { x: sx, y: sy });
            while cw.write(0) {}
            let img = cw.image();
            assert_eq!((img.cols, img.rows), (sx.max(1024) as usize, sy.max(1024) as usize));
            assert_eq!(average_hash(img, 0), want, "size {sx}x{sy}");
        }
    }

    /// Full frames against oracle_writer.cpp (`tests/data/cimb_translator/writer_frames.txt`): byte-identical
    /// canvas for each mode, colour mode, polarity and canvas size, with a fixed bit stream.
    #[test]
    fn writer_frames_match_cpp_golden() {
        let golden = include_str!("../../tests/data/cimb_translator/writer_frames.txt");
        let mut n = 0;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            assert_eq!(t[0], "FRAME");
            let idx: u32 = t[1].parse().unwrap();
            let mode: i32 = t[2].parse().unwrap();
            let cm = u32::from_str_radix(t[3], 16).unwrap();
            let dark = t[4] == "1";
            let (sw, sh): (u32, u32) = (t[5].parse().unwrap(), t[6].parse().unwrap());
            let (w, h): (usize, usize) = (t[7].parse().unwrap(), t[8].parse().unwrap());
            let cells: usize = t[9].parse().unwrap();
            let want: u64 = t[10].parse().unwrap();

            crate::config::Config::update(mode);
            let (sb, cb) = (crate::config::Config::symbol_bits(), crate::config::Config::color_bits());
            let mut cw = CimbWriter::new(sb, cb, dark, cm, VecXy { x: sw, y: sh });
            let mut state: u32 = 7000u32.wrapping_add(idx.wrapping_mul(31));
            let mut written = 0;
            loop {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                if !cw.write(state) {
                    break;
                }
                written += 1;
            }
            let img = cw.image();
            assert_eq!((img.cols, img.rows), (w, h), "frame {idx}");
            assert_eq!(written, cells, "frame {idx}");
            assert_eq!(fnv(&img.data), want, "frame {idx} mode {mode} cm {cm:x}");
            n += 1;
        }
        assert_eq!(n, 12);
    }
}

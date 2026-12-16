//! Port of cimb_translator/CimbReader.{h,cpp}: reads symbols and colours from a frame, cell by cell.
//!
//! Not ported: `init_ccm` and `update_metadata` (fountain-header colour correction, `color_correction == 2`).
//! With `color_correction == 2` the reader currently behaves like 0.

use super::cell::Cell;
use super::cell_drift::CellDrift;
use super::cell_positions::VecXy;
use super::cimb_decoder::CimbDecoder;
use super::flood_decode_positions::FloodDecodePositions;
use super::interleave::interleave;
use crate::bit_file::{mat_to_bitbuffer, BitBuffer, BitMatrix};
use crate::chromatic_adaptation::{get_adaptation_matrix, get_moore_penrose_lsm, von_kries};
use crate::config::Config;
use crate::fountain::metadata::{ColorHeader, MD_SIZE};
use crate::imgproc::{adaptive_threshold_mean, rgb2gray, sharpen_filter2d};
use crate::mat::Mat;
use std::collections::BTreeMap;

/// C++ `PositionData`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PositionData {
    pub i: u32,
    pub x: i32,
    pub y: i32,
}

pub struct CimbReader<'a, 'd> {
    image: &'a Mat,
    grayscale: BitBuffer,
    grid_padding: u32,
    positions: FloodDecodePositions,
    decoder: &'d mut CimbDecoder,
    good: bool,
    color_correction: i32,
    color_mode: u32,
}

impl<'a, 'd> CimbReader<'a, 'd> {
    /// `color_correction == 1` derives a von Kries matrix from the anchor whites (C++ `simpleColorCorrection`).
    pub fn new(
        img: &'a Mat,
        decoder: &'d mut CimbDecoder,
        color_mode: u32,
        needs_sharpen: bool,
        color_correction: i32,
    ) -> Self {
        let (iw, ih) = (Config::image_size_x() as i64, Config::image_size_y() as i64);
        let (cols, rows) = (img.cols as i64, img.rows as i64);
        let good = cols >= iw && rows >= ih;
        // C++ computes this with unsigned arithmetic; it only matters when `good` is false
        let grid_padding = ((cols - iw).min(rows - ih).max(0) / 2) as u32;

        let grayscale = preprocess_symbol_grid(img, needs_sharpen);
        if good && color_correction == 1 {
            let white = calculate_white(img, grid_padding, Config::dark());
            decoder.update_color_correction(get_adaptation_matrix(&von_kries(), white, (255.0, 255.0, 255.0)));
        }

        let positions = FloodDecodePositions::new(
            VecXy { x: Config::cell_spacing_x(), y: Config::cell_spacing_y() },
            VecXy { x: Config::cells_per_col_x(), y: Config::cells_per_col_y() },
            (Config::cell_offset() + grid_padding) as i32,
            VecXy { x: Config::corner_padding_x(), y: Config::corner_padding_y() },
        );

        CimbReader {
            image: img,
            grayscale,
            grid_padding,
            positions,
            decoder,
            good,
            color_correction,
            color_mode,
        }
    }

    pub fn grid_padding(&self) -> u32 {
        self.grid_padding
    }

    /// C++ `num_reads()`: the number of cells in the grid.
    pub fn num_reads(&self) -> usize {
        self.positions.size()
    }

    pub fn color_correction(&self) -> i32 {
        self.color_correction
    }

    pub fn done(&self) -> bool {
        !self.good || self.positions.done()
    }

    /// Reads the next cell. Returns the symbol and fills `pos` with the cell's index and corrected position.
    /// Returns 0 once `done()`.
    pub fn read(&mut self, pos: &mut PositionData) -> u32 {
        if self.done() {
            return 0;
        }

        // need coordinate, index, and drift from next position
        let (i, (px, py), mut drift, cooldown) = self.positions.next();
        let x = px + drift.x();
        let y = py + drift.y();
        // C++ `bitmatrix(..., x-1, y-1)` with unsigned wrap-around; BitMatrix::get wraps the same way
        let cell = BitMatrix::new(
            &self.grayscale,
            self.image.cols as u32,
            self.image.rows as u32,
            (x - 1) as u32,
            (y - 1) as u32,
        );

        let (bits, drift_offset, error_distance) = self.decoder.decode_symbol(&cell, cooldown as u32);

        let (dx, dy) = CellDrift::DRIFT_PAIRS[drift_offset as usize];
        drift.update_drift(dx, dy);
        self.positions.update(i, drift, error_distance, CellDrift::calculate_cooldown(cooldown, drift_offset as u8));

        *pos = PositionData { i, x: x + dx, y: y + dy };
        bits
    }

    /// C++ `init_ccm`: colour correction 2. Learns a colour matrix from the fountain header, whose bits are
    /// known per cell. Does nothing unless `color_correction == 2` and a header has been seen.
    pub fn init_ccm(
        &mut self,
        header: &mut ColorHeader,
        color_bits: u32,
        interleave_blocks: u32,
        interleave_partitions: u32,
        fountain_blocks: u32,
    ) {
        if self.color_correction != 2 || header.md.id() == 0 {
            return;
        }

        let positions = interleave(self.positions.positions(), interleave_blocks as usize, interleave_partitions as usize);
        let end = Config::capacity(color_bits) * 8 / color_bits;
        let header_start_interval = Config::capacity(self.decoder.symbol_bits() + color_bits) * 8 / fountain_blocks / color_bits;
        let header_len = MD_SIZE as u32 * 8 / color_bits;
        let cell_size = Config::cell_size() as i32;

        // expected colour index -> (count, r, g, b). Sums are unsigned, as in C++.
        let mut colors: BTreeMap<u32, (u32, u32, u32, u32)> = BTreeMap::new();
        let mut buff = BitBuffer::new(MD_SIZE);
        let mut block = 0;
        while block < end {
            buff.copy_to_buffer(header.md.as_bytes());

            let mut i = 0;
            for idx in block..block + header_len {
                let expected = buff.read(i as usize, color_bits as usize) as u32;
                i += color_bits;
                let Some(&(px, py)) = positions.get(idx as usize) else {
                    break;
                };
                let cell = Cell::with_rect(self.image, px + 1, py + 1, cell_size - 2, cell_size - 2);
                let (r, g, b) = cell.mean_rgb(false);
                let e = colors.entry(expected).or_insert((0, 0, 0, 0));
                e.0 += 1;
                e.1 += r as u32;
                e.2 += g as u32;
                e.3 += b as u32;
            }

            header.md.increment_block_id(header.radioactive);
            block += header_start_interval;
        }

        // compute averages, then pair each with the palette colour it should be
        let mut actual: Vec<[f32; 3]> = Vec::new();
        let mut desired: Vec<[f32; 3]> = Vec::new();
        for (&expected, &(total, r, g, b)) in colors.iter() {
            if total == 0 {
                continue;
            }
            actual.push([(r / total) as f32, (g / total) as f32, (b / total) as f32]);
            let (cr, cg, cb) = self.decoder.get_color(expected, self.color_mode);
            desired.push([cr as f32, cg as f32, cb as f32]);
        }

        // bail if we don't have enough data...
        if actual.len() < 4 {
            return;
        }

        // sample corners
        let white = calculate_white(self.image, self.grid_padding, Config::dark());
        actual.push([white.0, white.1, white.2]);
        desired.push([255.0, 255.0, 255.0]);

        self.decoder.update_color_correction(get_moore_penrose_lsm(&actual, &desired));
    }

    /// Colour index for a position returned by `read`.
    pub fn read_color(&self, pos: &PositionData) -> u32 {
        let cell = Cell::with_rect(self.image, pos.x, pos.y, Config::cell_size() as i32, Config::cell_size() as i32);
        self.decoder.decode_color(&cell, self.color_mode)
    }
}

/// C++ `preprocessSymbolGrid`: grey, optional sharpen, mean adaptive threshold, then bit-pack.
fn preprocess_symbol_grid(img: &Mat, needs_sharpen: bool) -> BitBuffer {
    let mut block = 5; // default: no preprocessing
    let mut symbols = rgb2gray(img);
    if needs_sharpen {
        block = 7;
        symbols = sharpen_filter2d(&symbols);
    }
    let symbols = adaptive_threshold_mean(&symbols, block);

    let mut bb = BitBuffer::new((symbols.rows * symbols.cols / 8) as usize);
    mat_to_bitbuffer(&symbols, &mut bb);
    bb
}

/// C++ `calculateWhite`: brightest mean of the 4x4 patches in the anchor corners.
fn calculate_white(img: &Mat, padding: u32, dark: bool) -> (f32, f32, f32) {
    let mut best = (1.0f32, 1.0f32, 1.0f32);
    let (ax, iw, ih) = (Config::anchor_size(), Config::image_size_x(), Config::image_size_y());
    let patches: Vec<(u32, u32)> = if dark {
        let tl = ax + padding - 2;
        let right = iw + padding - ax - 2;
        let bottom = ih + padding - ax - 2;
        vec![(tl, tl), (tl, bottom), (right, tl)]
    } else {
        // TODO ONO in C++: this is wrong, fix it
        let tl = (ax << 1) + padding + 6;
        let right = iw + padding - tl - 4;
        let bottom = ih + padding - tl - 4;
        vec![(0, tl), (tl, 0), (0, bottom), (right, 0)]
    };
    for (x, y) in patches {
        let mean = mean_4x4(img, x, y);
        best = (best.0.max(mean.0), best.1.max(mean.1), best.2.max(mean.2));
    }
    best
}

/// `cv::mean(img(Rect(x, y, 4, 4)))` per channel, as f32.
fn mean_4x4(img: &Mat, x: u32, y: u32) -> (f32, f32, f32) {
    let mut sum = [0u32; 3];
    for dy in 0..4 {
        for dx in 0..4 {
            let p = img.at((x + dx) as usize, (y + dy) as usize);
            for c in 0..3 {
                sum[c] += p[c] as u32;
            }
        }
    }
    (sum[0] as f32 / 16.0, sum[1] as f32 / 16.0, sum[2] as f32 / 16.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cimb_translator::cimb_writer::CimbWriter;

    /// Canvas size per oracle_reader.cpp case index (0 = the conf's own size).
    const CANVAS: [(u32, u32); 12] = [
        (0, 0),
        (0, 0),
        (0, 0),
        (0, 0),
        (0, 0),
        (0, 0),
        (0, 0),
        (0, 0),
        (0, 0),
        (1040, 1080),
        (1040, 1040),
        (1040, 1040),
    ];

    /// Writes a frame exactly as oracle_reader.cpp does (same seed and LCG as oracle_writer.cpp).
    fn write_frame(idx: usize, mode: i32, cm: u32, dark: bool) -> Mat {
        Config::update(mode);
        let (sw, sh) = CANVAS[idx];
        let mut cw = CimbWriter::new(Config::symbol_bits(), Config::color_bits(), dark, cm, VecXy { x: sw, y: sh });
        let mut state: u32 = 7000u32.wrapping_add((idx as u32).wrapping_mul(31));
        loop {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            if !cw.write(state) {
                break;
            }
        }
        cw.image().clone()
    }

    fn fnv_u32(h: &mut u64, v: u32) {
        for b in v.to_le_bytes() {
            *h ^= b as u64;
            *h = h.wrapping_mul(1099511628211);
        }
    }

    /// Reads every cell of `img` and hashes (i, x, y, symbol, colour) in read order.
    fn read_all(img: &Mat, dark: bool, cm: u32, sharpen: bool, cc: i32) -> (usize, u64) {
        let mut dec = CimbDecoder::new(Config::symbol_bits(), Config::color_bits(), dark);
        let mut rd = CimbReader::new(img, &mut dec, cm, sharpen, cc);
        let mut h: u64 = 1469598103934665603;
        let mut n = 0;
        while !rd.done() {
            let mut pos = PositionData::default();
            let sym = rd.read(&mut pos);
            let col = rd.read_color(&pos);
            fnv_u32(&mut h, pos.i);
            fnv_u32(&mut h, pos.x as u32);
            fnv_u32(&mut h, pos.y as u32);
            fnv_u32(&mut h, sym);
            fnv_u32(&mut h, col);
            n += 1;
        }
        (n, h)
    }

    /// `CimbReader::read` + `read_color` against oracle_reader.cpp (`tests/data/cimb_translator/reader_frames.txt`).
    /// Every cell position, symbol and colour, in read order, must match C++ for all 12 writer frames, with and
    /// without sharpening, and with simple (von Kries) colour correction.
    #[test]
    fn reader_matches_cpp_golden() {
        let golden = include_str!("../../tests/data/cimb_translator/reader_frames.txt");
        let mut n_lines = 0;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            assert_eq!(t[0], "CASE", "{line}");
            let idx: usize = t[1].parse().unwrap();
            let mode: i32 = t[2].parse().unwrap();
            let cm = u32::from_str_radix(t[3], 10).unwrap();
            let dark = t[4] == "1";
            let cc: i32 = t[5].parse().unwrap();
            let sharpen = t[6] == "1";
            let cells: usize = t[7].parse().unwrap();
            let want: u64 = t[8].parse().unwrap();

            let img = write_frame(idx, mode, cm, dark);
            let (n, h) = read_all(&img, dark, cm, sharpen, cc);
            assert_eq!(n, cells, "{line}");
            assert_eq!(h, want, "{line}");
            n_lines += 1;
        }
        assert_eq!(n_lines, 48);
    }
}

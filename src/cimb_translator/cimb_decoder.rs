//! Port of cimb_translator/CimbDecoder.{h,cpp}: symbol decode by ahash, colour decode by nearest palette entry.
//!
//! Not ported: the `cv::Mat` overload of `decode_symbol` (only the bitmatrix path is used by the reader).
//! Colour correction state lives in the decoder instance. C++ keeps it in a `static thread_local` shared by
//! every decoder, so the two differ when several decoders with different corrections are alive at once.

use super::cell::Cell;
use super::common::{get_color, get_tile, Rgb};
use crate::bit_file::BitMatrix;
use crate::chromatic_adaptation::{ColorCorrection, Mat3};
use crate::image_hash::{average_hash, fuzzy_ahash_bits, hamming_distance, AhashResult};

/// `Config::cell_size()` (always 8, see config.rs). Const generics need a compile-time value.
const CELL_SIZE: usize = 8;
const FIX_THRESH_HIGH: f32 = 245.0;
const FIX_THRESH_LOW: f32 = 0.0;
const BEST_COLOR_FLOOR: f32 = 48.0;

pub struct CimbDecoder {
    tile_hashes: Vec<u64>,
    symbol_bits: u32,
    num_colors: u32,
    dark: bool,
    ccm: ColorCorrection,
}

/// `(best symbol, drift offset, best distance)`
pub type SymbolMatch = (u32, u32, u32);

impl CimbDecoder {
    pub fn new(symbol_bits: u32, color_bits: u32, dark: bool) -> Self {
        let num_symbols = 1u32 << symbol_bits;
        let num_colors = 1u32 << color_bits;
        // C++ `get_tile_hash`: tile with colour 0 and colour mode 1
        let tile_hashes = (0..num_symbols)
            .map(|s| average_hash(&get_tile(symbol_bits, s, dark, num_colors, 0, 1), 0))
            .collect();
        CimbDecoder { tile_hashes, symbol_bits, num_colors, dark, ccm: ColorCorrection::default() }
    }

    pub fn ccm(&self) -> &ColorCorrection {
        &self.ccm
    }

    pub fn update_color_correction(&mut self, m: Mat3) {
        self.ccm.update(m);
    }

    pub fn symbol_bits(&self) -> u32 {
        self.symbol_bits
    }

    pub fn dark(&self) -> bool {
        self.dark
    }

    /// C++ `get_best_symbol`: candidates in centre-first order, first exact match wins.
    fn get_best_symbol(&self, results: &AhashResult<CELL_SIZE>, cooldown: u32) -> SymbolMatch {
        let mut best_fit = 0u32;
        let mut drift_offset = 0u32;
        let mut best_distance = 1000u32;
        // don't skip the centre
        let cooldown = if cooldown == 4 { 0xFF } else { cooldown };

        for (drift_idx, h) in results.iter() {
            if drift_idx == cooldown {
                continue;
            }
            for (i, &tile) in self.tile_hashes.iter().enumerate() {
                let distance = hamming_distance(h, tile);
                if distance < best_distance {
                    best_distance = distance;
                    best_fit = i as u32;
                    drift_offset = drift_idx;
                    if best_distance == 0 {
                        return (best_fit, drift_offset, best_distance);
                    }
                }
            }
        }
        (best_fit, drift_offset, best_distance)
    }

    /// C++ `decode_symbol(const bitmatrix&, ...)`: the full 9-candidate scan only when `cooldown == 0xFE`.
    pub fn decode_symbol(&self, cell: &BitMatrix, cooldown: u32) -> SymbolMatch {
        let mode = if cooldown == 0xFE { AhashResult::<CELL_SIZE>::ALL } else { AhashResult::<CELL_SIZE>::FAST };
        let results = fuzzy_ahash_bits::<CELL_SIZE>(cell, mode);
        self.get_best_symbol(&results, cooldown)
    }

    fn get_best_color(&self, r: f32, g: f32, b: f32, color_mode: u32) -> u32 {
        let (r, g, b) = if self.ccm.active() { self.ccm.transform(r, g, b) } else { (r, g, b) };

        let max = r.max(g).max(b).max(1.0);
        let mut min = r.min(g).min(b).min(BEST_COLOR_FLOOR);
        if min >= max {
            min = 0.0;
        }
        let adjust = 255.0 / (max - min);

        let c = (fix_single_color(r, adjust, min), fix_single_color(g, adjust, min), fix_single_color(b, adjust, min));

        let mut best_fit = 0u32;
        let mut best_distance = 1_000_000u32;
        for i in 0..self.num_colors {
            let candidate = get_color(i, self.num_colors, color_mode);
            let distance = color_diff(c, candidate);
            if distance < best_distance {
                best_fit = i;
                best_distance = distance;
            }
        }
        best_fit
    }

    /// C++ `get_color(int, color_mode)`: the palette entry for colour index `i`.
    pub fn get_color(&self, i: u32, color_mode: u32) -> Rgb {
        get_color(i, self.num_colors, color_mode)
    }

    /// C++ `decode_color(const Cell&, color_mode)`: mean of the inner (cols-2) x (rows-2) window.
    pub fn decode_color(&self, cell: &Cell, color_mode: u32) -> u32 {
        if self.num_colors <= 1 {
            return 0;
        }
        let mut center = *cell;
        center.crop(1, 1, cell.cols() - 2, cell.rows() - 2);
        let (r, g, b) = center.mean_rgb(false);
        self.get_best_color(r as f32, g as f32, b as f32, color_mode)
    }
}

/// C++ `fix_single_color`: stretch, then clamp to the 0..255 range.
fn fix_single_color(c: f32, adjust_up: f32, down: f32) -> u8 {
    let mut c = c - down;
    c *= adjust_up;
    if c > FIX_THRESH_HIGH - down {
        c = 255.0;
    }
    if c < FIX_THRESH_LOW {
        c = 0.0;
    }
    c as u8
}

/// C++ `color_diff`: squared difference of the relative colour triples (r-g, g-b, b-r).
fn color_diff(a: Rgb, b: Rgb) -> u32 {
    let rel = |c: Rgb| (c.0 as i32 - c.1 as i32, c.1 as i32 - c.2 as i32, c.2 as i32 - c.0 as i32);
    let (a0, a1, a2) = rel(a);
    let (b0, b1, b2) = rel(b);
    ((a0 - b0).pow(2) + (a1 - b1).pow(2) + (a2 - b2).pow(2)) as u32
}

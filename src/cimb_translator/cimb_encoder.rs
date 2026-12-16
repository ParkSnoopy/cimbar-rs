//! Port of cimb_translator/CimbEncoder.{h,cpp}: one tile per (symbol, color) pair, looked up by bit value.

use super::common::get_tile;
use crate::mat::Mat;

pub struct CimbEncoder {
    tiles: Vec<Mat>,
}

impl CimbEncoder {
    /// Loads all `2^color_bits * 2^symbol_bits` tiles. Tile `i` is symbol `i % num_symbols`, color `i / num_symbols`.
    pub fn new(symbol_bits: u32, color_bits: u32, dark: bool, color_mode: u32) -> Self {
        let num_symbols = 1u32 << symbol_bits;
        let num_colors = 1u32 << color_bits;
        let tiles = (0..num_symbols * num_colors)
            .map(|index| {
                let symbol = index % num_symbols;
                let color = index / num_symbols;
                get_tile(symbol_bits, symbol, dark, num_colors, color, color_mode)
            })
            .collect();
        Self { tiles }
    }

    /// `bits` is taken modulo the tile count, as in C++.
    pub fn encode(&self, bits: u32) -> &Mat {
        &self.tiles[bits as usize % self.tiles.len()]
    }
}

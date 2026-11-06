//! Port of cimb_translator/GridConf.h + Config.h.
//!
//! `Conf` is the plain value type (cimbar::conf and its subclasses).
//! `Config` is the facade over the thread-local active `Conf` (cimbar::Config).

use std::cell::RefCell;

/// cimbar::conf
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conf {
    pub color_bits: u32,
    pub symbol_bits: u32,
    pub ecc_bytes: u32,
    pub ecc_block_size: u32,
    pub image_size_x: u32,
    pub image_size_y: u32,

    pub cell_size: u32,
    pub cell_spacing_x: u32,
    pub cell_spacing_y: u32,
    pub cell_offset: u32,
    pub cells_per_col_x: u32,
    pub cells_per_col_y: u32,

    pub fountain_chunks_scalar: i32,
    pub legacy_mode: bool,
}

impl Default for Conf {
    // cimbar::conf default member initializers
    fn default() -> Self {
        Conf {
            color_bits: 0,
            symbol_bits: 0,
            ecc_bytes: 0,
            ecc_block_size: 0,
            image_size_x: 1,
            image_size_y: 1,
            cell_size: 8,
            cell_spacing_x: 9,
            cell_spacing_y: 9,
            cell_offset: 9,
            cells_per_col_x: 0,
            cells_per_col_y: 0,
            fountain_chunks_scalar: 2,
            legacy_mode: false,
        }
    }
}

impl Conf {
    // cimbar::Conf5x5
    pub fn conf5x5() -> Conf {
        Conf {
            color_bits: 2,
            symbol_bits: 2,
            ecc_bytes: 40,
            ecc_block_size: 216,
            image_size_x: 988,
            image_size_y: 988,
            cell_size: 5,
            cell_spacing_x: 6,
            cell_spacing_y: 6,
            cell_offset: 9,
            cells_per_col_x: 162,
            cells_per_col_y: 162,
            fountain_chunks_scalar: 3,
            legacy_mode: false,
        }
    }

    // cimbar::Conf5x5d
    pub fn conf5x5d() -> Conf {
        Conf {
            color_bits: 2,
            symbol_bits: 2,
            ecc_bytes: 35,
            ecc_block_size: 182,
            image_size_x: 958,
            image_size_y: 958,
            cell_size: 5,
            cell_spacing_x: 5,
            cell_spacing_y: 6,
            cell_offset: 9,
            cells_per_col_x: 188,
            cells_per_col_y: 157,
            fountain_chunks_scalar: 4,
            legacy_mode: false,
        }
    }

    // cimbar::Conf8x8
    pub fn conf8x8() -> Conf {
        Conf {
            color_bits: 2,
            symbol_bits: 4,
            ecc_bytes: 30,
            ecc_block_size: 155,
            image_size_x: 1024,
            image_size_y: 1024,
            cell_size: 8,
            cell_spacing_x: 9,
            cell_spacing_y: 9,
            cell_offset: 8,
            cells_per_col_x: 112,
            cells_per_col_y: 112,
            fountain_chunks_scalar: 2,
            legacy_mode: false,
        }
    }

    // cimbar::Conf8x8_micro (mode 66, 'Bu')
    pub fn conf8x8_micro() -> Conf {
        Conf {
            color_bits: 2,
            symbol_bits: 4,
            ecc_bytes: 33,
            ecc_block_size: 168,
            image_size_x: 736,
            image_size_y: 637,
            cell_size: 8,
            cell_spacing_x: 9,
            cell_spacing_y: 9,
            cell_offset: 9,
            cells_per_col_x: 80,
            cells_per_col_y: 69,
            fountain_chunks_scalar: 1,
            legacy_mode: false,
        }
    }

    // cimbar::Conf8x8_mini (mode 67, 'Bm')
    pub fn conf8x8_mini() -> Conf {
        Conf {
            color_bits: 2,
            symbol_bits: 4,
            ecc_bytes: 36,
            ecc_block_size: 179,
            image_size_x: 1024,
            image_size_y: 720,
            cell_size: 8,
            cell_spacing_x: 9,
            cell_spacing_y: 9,
            cell_offset: 9,
            cells_per_col_x: 112,
            cells_per_col_y: 78,
            fountain_chunks_scalar: 2,
            legacy_mode: false,
        }
    }

    /// Legacy 4-color mode (mode 4): Conf8x8 with legacy flag.
    pub fn conf_legacy4() -> Conf {
        Conf { color_bits: 2, legacy_mode: true, fountain_chunks_scalar: -10, ..Conf::conf8x8() }
    }

    /// Legacy 8-color mode (mode 8).
    pub fn conf_legacy8() -> Conf {
        Conf { color_bits: 3, legacy_mode: true, fountain_chunks_scalar: -10, ..Conf::conf8x8() }
    }

    /// Config::temp_conf(mode_val): 4, 8, 66 (micro), 67 (mini), 68/other (Conf8x8).
    pub fn from_mode(mode_val: i32) -> Conf {
        match mode_val {
            4 => Conf::conf_legacy4(),
            8 => Conf::conf_legacy8(),
            66 => Conf::conf8x8_micro(),
            67 => Conf::conf8x8_mini(),
            _ => Conf::conf8x8(),
        }
    }

    pub fn bits_per_cell(&self) -> u32 {
        self.color_bits + self.symbol_bits
    }

    pub fn corner_padding_x(&self) -> u32 {
        (54.0 / self.cell_spacing_x as f64).round_ties_even() as u32
    }

    pub fn corner_padding_y(&self) -> u32 {
        (54.0 / self.cell_spacing_y as f64).round_ties_even() as u32
    }

    pub fn total_cells(&self) -> u32 {
        self.cells_per_col_x * self.cells_per_col_y - (self.corner_padding_x() * self.corner_padding_y() * 4)
    }

    /// `bitspercell == 0` means "use bits_per_cell()", as in C++.
    pub fn capacity(&self, bitspercell: u32) -> u32 {
        let b = if bitspercell == 0 { self.bits_per_cell() } else { bitspercell };
        self.total_cells() * b / 8
    }

    pub fn fountain_chunks_per_frame(&self, bitspercell: u32) -> u32 {
        let b = if bitspercell == 0 { self.bits_per_cell() } else { bitspercell };
        if self.fountain_chunks_scalar < 0 {
            return (-self.fountain_chunks_scalar) as u32;
        }
        b * self.fountain_chunks_scalar as u32
    }

    pub fn fountain_chunk_size(&self, bitspercell: u32) -> u32 {
        let b = if bitspercell == 0 { self.bits_per_cell() } else { bitspercell };
        self.capacity(b) * (self.ecc_block_size - self.ecc_bytes)
            / self.ecc_block_size
            / self.fountain_chunks_per_frame(b)
    }

    // Config::color_mode()
    pub fn color_mode(&self) -> u32 {
        if self.legacy_mode { 0 } else { 1 }
    }
}

thread_local! {
    // Config::active_conf()
    static ACTIVE_CONF: RefCell<Conf> = RefCell::new(Conf::conf8x8());
}

/// cimbar::Config: static accessors over the thread-local active `Conf`.
pub struct Config;

impl Config {
    pub fn temp_conf(mode_val: i32) -> Conf {
        Conf::from_mode(mode_val)
    }

    pub fn update(mode_val: i32) {
        ACTIVE_CONF.with(|c| *c.borrow_mut() = Conf::from_mode(mode_val));
    }

    /// Replace the active conf with an arbitrary value.
    pub fn set(conf: Conf) {
        ACTIVE_CONF.with(|c| *c.borrow_mut() = conf);
    }

    /// Copy of the active conf.
    pub fn get() -> Conf {
        ACTIVE_CONF.with(|c| c.borrow().clone())
    }

    fn with<R>(f: impl FnOnce(&Conf) -> R) -> R {
        ACTIVE_CONF.with(|c| f(&c.borrow()))
    }

    pub fn dark() -> bool {
        true
    }

    pub fn legacy_mode() -> bool {
        Self::with(|c| c.legacy_mode)
    }

    pub fn color_mode() -> u32 {
        Self::with(|c| c.color_mode())
    }

    pub fn color_bits() -> u32 {
        Self::with(|c| c.color_bits)
    }

    pub fn symbol_bits() -> u32 {
        Self::with(|c| c.symbol_bits)
    }

    pub fn bits_per_cell() -> u32 {
        Self::with(|c| c.bits_per_cell())
    }

    pub fn ecc_bytes() -> u32 {
        Self::with(|c| c.ecc_bytes)
    }

    pub fn ecc_block_size() -> u32 {
        Self::with(|c| c.ecc_block_size)
    }

    pub fn image_size_x() -> u32 {
        Self::with(|c| c.image_size_x)
    }

    pub fn image_size_y() -> u32 {
        Self::with(|c| c.image_size_y)
    }

    pub fn anchor_size() -> u32 {
        30
    }

    /// Always 8 (C++: "TODO: runtime"), regardless of the active conf's `cell_size` field.
    pub const fn cell_size() -> u32 {
        8
    }

    pub fn cell_spacing_x() -> u32 {
        Self::with(|c| c.cell_spacing_x)
    }

    pub fn cell_spacing_y() -> u32 {
        Self::with(|c| c.cell_spacing_y)
    }

    pub fn corner_padding_x() -> u32 {
        Self::with(|c| c.corner_padding_x())
    }

    pub fn corner_padding_y() -> u32 {
        Self::with(|c| c.corner_padding_y())
    }

    pub fn cell_offset() -> u32 {
        Self::with(|c| c.cell_offset)
    }

    pub fn cells_per_col_x() -> u32 {
        Self::with(|c| c.cells_per_col_x)
    }

    pub fn cells_per_col_y() -> u32 {
        Self::with(|c| c.cells_per_col_y)
    }

    pub fn total_cells() -> u32 {
        Self::with(|c| c.total_cells())
    }

    /// `bitspercell == 0` selects the default, as in C++.
    pub fn capacity(bitspercell: u32) -> u32 {
        Self::with(|c| c.capacity(bitspercell))
    }

    pub fn interleave_blocks() -> u32 {
        Self::ecc_block_size()
    }

    pub fn interleave_partitions() -> u32 {
        2
    }

    pub fn fountain_chunks_per_frame(bitspercell: u32) -> u32 {
        Self::with(|c| c.fountain_chunks_per_frame(bitspercell))
    }

    pub fn fountain_chunk_size(bitspercell: u32) -> u32 {
        Self::with(|c| c.fountain_chunk_size(bitspercell))
    }

    pub fn compression_level() -> u32 {
        16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_conf8x8() {
        assert_eq!(Config::get(), Conf::conf8x8());
        assert_eq!(Config::total_cells(), 12400);
        assert_eq!(Config::capacity(0), 9300);
        assert_eq!(Config::corner_padding_x(), 6);
    }

    #[test]
    fn modes() {
        let c = Conf::from_mode(4);
        assert!(c.legacy_mode);
        assert_eq!((c.color_bits, c.symbol_bits, c.fountain_chunks_scalar), (2, 4, -10));
        assert_eq!(c.fountain_chunks_per_frame(0), 10);
        assert_eq!(c.color_mode(), 0);
        let c = Conf::from_mode(8);
        assert_eq!(c.color_bits, 3);
        assert_eq!(Conf::from_mode(66), Conf::conf8x8_micro());
        assert_eq!(Conf::from_mode(67), Conf::conf8x8_mini());
        assert_eq!(Conf::from_mode(68), Conf::conf8x8());
        assert_eq!(Conf::from_mode(0), Conf::conf8x8());
    }

    #[test]
    fn config_update_is_thread_local() {
        Config::update(66);
        assert_eq!(Config::cells_per_col_x(), 80);
        assert_eq!(Config::image_size_y(), 637);
        std::thread::spawn(|| assert_eq!(Config::cells_per_col_x(), 112)).join().unwrap();
        Config::update(68);
        assert_eq!(Config::cells_per_col_x(), 112);
    }

    /// Derived values per mode, printed by the C++ `GridConf.h`/`Config.h` (oracle_conf.cpp).
    #[test]
    fn matches_cpp_derived_values() {
        // (mode, bits, padx, pady, total, cap, chunks, chunk_size, legacy, color_mode)
        let want = [
            (4, 6, 6, 6, 12400, 9300, 10, 750, true, 0),
            (8, 7, 6, 6, 12400, 10850, 10, 875, true, 0),
            (66, 6, 6, 6, 5376, 4032, 6, 540, false, 1),
            (67, 6, 6, 6, 8592, 6444, 12, 429, false, 1),
            (68, 6, 6, 6, 12400, 9300, 12, 625, false, 1),
        ];
        for (mode, bits, px, py, total, cap, chunks, chunk, legacy, color) in want {
            let c = Conf::from_mode(mode);
            assert_eq!(c.bits_per_cell(), bits, "bits mode {mode}");
            assert_eq!(c.corner_padding_x(), px, "padx mode {mode}");
            assert_eq!(c.corner_padding_y(), py, "pady mode {mode}");
            assert_eq!(c.total_cells(), total, "total mode {mode}");
            assert_eq!(c.capacity(0), cap, "capacity mode {mode}");
            assert_eq!(c.fountain_chunks_per_frame(0), chunks, "chunks mode {mode}");
            assert_eq!(c.fountain_chunk_size(0), chunk, "chunk size mode {mode}");
            assert_eq!(c.legacy_mode, legacy, "legacy mode {mode}");
            assert_eq!(c.color_mode(), color, "color mode {mode}");
        }
    }

    #[test]
    fn derived_values() {
        let c = Conf::conf8x8();
        assert_eq!(c.fountain_chunks_per_frame(0), 12);
        assert_eq!(c.fountain_chunk_size(0), 9300 * 125 / 155 / 12);
        let m = Conf::conf8x8_micro();
        assert_eq!(m.total_cells(), 80 * 69 - 6 * 6 * 4);
        let c5 = Conf::conf5x5();
        assert_eq!(c5.corner_padding_x(), 9); // 54/6
        let c5d = Conf::conf5x5d();
        assert_eq!(c5d.corner_padding_x(), 11); // lrint(10.8)
        assert_eq!(c5d.corner_padding_y(), 9);
    }
}

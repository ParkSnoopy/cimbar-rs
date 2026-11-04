//! Port of image_hash/{average_hash.h,ahash_result.h,bit_extractor.h,hamming_distance.h}.
//!
//! `intx::uint128` is Rust's native `u128`.

use crate::cimb_translator::cell::Cell;
use crate::cimb_translator::pixel;
use crate::cimb_translator::standins::BitMatrix;
use crate::mat::Mat;

/// image_hash::hamming_distance
#[inline]
pub fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// bit_extractor<uint128, N, READLEN>. `n` (total bits) and `readlen` are runtime values here
/// since stable Rust cannot derive them from a const generic.
pub struct BitExtractor {
    bits: u128,
    n: u32,
    readlen: u32,
}

impl BitExtractor {
    pub fn new(bits: u128, n: u32, readlen: u32) -> Self {
        BitExtractor { bits, n, readlen }
    }

    // bit_extractor::get_offsets
    pub fn get_offsets(&self, offset: u32) -> Vec<u32> {
        (0..self.readlen).map(|i| offset + i * (self.readlen + 2)).collect()
    }

    // bit_extractor::pattern
    pub fn pattern(&self, id: u32) -> Vec<u32> {
        self.get_offsets(id % 3 + (id / 3) * (self.readlen + 2))
    }

    // bit_extractor::extract(bit_offset...) : first offset ends up in the highest READLEN bits
    pub fn extract(&self, offsets: &[u32]) -> u64 {
        let mask = (1u64 << self.readlen) - 1;
        let mut total = 0u64;
        let count = offsets.len() as u32;
        for (i, &off) in offsets.iter().enumerate() {
            let shift = self.n.wrapping_sub(off).wrapping_sub(self.readlen);
            let v = self.bits.checked_shr(shift).unwrap_or(0) as u64 & mask;
            total |= v << ((count - 1 - i as u32) * self.readlen);
        }
        total
    }

    // bit_extractor::extract_tuple(pattern(id))
    pub fn extract_pattern(&self, id: u32) -> u64 {
        self.extract(&self.pattern(id))
    }
}

/// image_hash::ahash_result<CELLSIZE>
#[derive(Clone, Debug)]
pub struct AhashResult<const CELLSIZE: usize> {
    mode: u32,
    results: [u64; 9],
}

impl<const CELLSIZE: usize> AhashResult<CELLSIZE> {
    pub const FAST: u32 = 5;
    pub const ALL: u32 = 9;
    pub const CELLAREA: u32 = ((CELLSIZE + 2) * (CELLSIZE + 2)) as u32;

    /// Order the candidates are visited in: center, sides, then corners.
    pub const ORDER: [u32; 9] = [4, 5, 7, 3, 1, 8, 0, 2, 6];

    pub fn new(bits: u128, mode: u32) -> Self {
        let be = BitExtractor::new(bits, Self::CELLAREA, CELLSIZE as u32);
        let results = if mode == Self::ALL {
            // extract_all
            std::array::from_fn(|i| be.extract_pattern(i as u32))
        } else {
            // extract_fast: skip the corners
            let mut r = [0u64; 9];
            for i in [1u32, 3, 4, 5, 7] {
                r[i as usize] = be.extract_pattern(i);
            }
            r
        };
        AhashResult { mode, results }
    }

    /// (drift index, hash) in `ORDER`, `mode` entries (5 for FAST, 9 for ALL).
    pub fn iter(&self) -> impl Iterator<Item = (u32, u64)> + '_ {
        Self::ORDER[..self.mode as usize].iter().map(move |&idx| (idx, self.results[idx as usize]))
    }

    pub fn size(&self) -> usize {
        self.results.len()
    }
}

impl<const CELLSIZE: usize> std::ops::Index<usize> for AhashResult<CELLSIZE> {
    type Output = u64;

    fn index(&self, idx: usize) -> &u64 {
        &self.results[idx]
    }
}

/// image_hash::average_hash(img, threshold)
pub fn average_hash(img: &Mat, threshold: u8) -> u64 {
    let mut gray = if img.channels != 1 { pixel::rgb2gray(img) } else { img.clone() };
    if gray.cols > 8 || gray.rows > 8 {
        gray = pixel::resize_linear(&gray, 8, 8);
    }

    let threshold = if threshold == 0 { Cell::new(&gray).mean_grayscale() } else { threshold };

    let mut res = 0u64;
    let mut bitpos = (gray.rows * gray.cols) as i32 - 1; // ex: 8*8 - 1
    for i in 0..gray.rows {
        for &p in gray.row(i) {
            res |= ((p > threshold) as u64) << bitpos;
            bitpos -= 1;
        }
    }
    res
}

/// image_hash::fuzzy_ahash<CELLSIZE>(const cv::Mat&, threshold, mode)
pub fn fuzzy_ahash<const CELLSIZE: usize>(img: &Mat, threshold: u8, mode: u32) -> AhashResult<CELLSIZE> {
    let gray = if img.channels != 1 { pixel::rgb2gray(img) } else { img.clone() };

    let threshold = if threshold == 0 { Cell::new(&gray).mean_grayscale() } else { threshold };

    let mut res = 0u128;
    let mut bitpos = (gray.cols * gray.rows) as i32 - 1; // 8*8 - 1
    for i in 0..gray.rows {
        for &p in gray.row(i) {
            res |= ((p > threshold) as u128) << bitpos;
            bitpos -= 1;
        }
    }
    AhashResult::new(res, mode)
}

/// image_hash::fuzzy_ahash<CELLSIZE>(const bitmatrix&, mode)
pub fn fuzzy_ahash_bits<const CELLSIZE: usize>(img: &BitMatrix, mode: u32) -> AhashResult<CELLSIZE> {
    let readlen = (CELLSIZE + 2) as u32;
    let mut res = 0u128;
    let mut bitpos = (readlen * readlen - readlen) as i32; // 7*7 - 7 ..
    for i in 0..readlen {
        let r = img.get(0, i, readlen) as u128;
        if bitpos >= 0 {
            res |= r << bitpos;
        }
        bitpos -= readlen as i32;
    }
    AhashResult::new(res, mode)
}

// Disabled until cimb_translator::common (get_tile) is ported.
#[cfg(any())]
mod tests {
    use super::*;
    use crate::cimb_translator::cell_drift::CellDrift;
    use crate::cimb_translator::common::get_tile;
    use crate::cimb_translator::standins::{mat_to_bitbuffer, BitBuffer};

    // ---- averageHashTest ----

    #[test]
    fn average_hash_5x5_light() {
        assert_eq!(average_hash(&get_tile(2, 0, false, 4, 0, 1), 0), 0x8cef);
        assert_eq!(average_hash(&get_tile(2, 1, false, 4, 0, 1), 0), 0xf38c20);
    }

    #[test]
    fn average_hash_5x5_dark() {
        assert_eq!(average_hash(&get_tile(2, 0, true, 4, 0, 1), 0), 0x1ff7310);
        assert_eq!(average_hash(&get_tile(2, 1, true, 4, 0, 1), 0), 0x10c73df);
    }

    #[test]
    fn average_hash_8x8_light() {
        assert_eq!(average_hash(&get_tile(4, 0, false, 4, 0, 1), 0), 0x103070f1f3f7f);
        assert_eq!(average_hash(&get_tile(4, 1, false, 4, 0, 1), 0), 0x7f3f1f0f07030100);
    }

    #[test]
    fn average_hash_8x8_dark() {
        assert_eq!(average_hash(&get_tile(4, 0, true, 4, 0, 1), 0), 0xfffefcf8f0e0c080);
        assert_eq!(average_hash(&get_tile(4, 1, true, 4, 0, 1), 0), 0x80c0e0f0f8fcfeff);
    }

    #[test]
    fn average_hash_8x8_resize() {
        let tile = get_tile(4, 0, true, 4, 0, 1);
        let big = pixel::resize_linear(&tile, 32, 32);
        assert_eq!(average_hash(&big, 0), 0xfffefcf8f0e0c080);
    }

    // ---- bitExtractorTest ----

    #[test]
    fn bit_extractor_default_4() {
        let be = BitExtractor::new(0x11d07e1f, 32, 4);
        assert_eq!(be.extract(&[0, 8]), 0x1d);
        assert_eq!(be.extract(&[16, 24]), 0x71);
        assert_eq!(be.extract(&[0, 20]), 0x1e);
        assert_eq!(be.extract(&[12, 28]), 0x0f);
        assert_eq!(be.extract(&[24, 8]), 0x1d);
    }

    #[test]
    fn bit_extractor_default_5() {
        let be = BitExtractor::new(0x11d07e1f, 32, 5);
        assert_eq!(be.extract(&[0, 10]), 0x48);
        assert_eq!(be.extract(&[15, 20]), 0xfc);
        assert_eq!(be.extract(&[1, 20]), 0x9c);
        assert_eq!(be.extract(&[16, 25]), 0x1e7);
    }

    #[test]
    fn bit_extractor_default_8() {
        let be = BitExtractor::new(0x11d07e1f, 32, 8);
        assert_eq!(be.extract(&[0, 8]), 0x11d0);
        assert_eq!(be.extract(&[16, 24]), 0x7e1f);
        assert_eq!(be.extract(&[0, 24]), 0x111f);
        assert_eq!(be.extract(&[24, 8]), 0x1fd0);
    }

    #[test]
    fn bit_extractor_larger_value_1() {
        let mut bits = 0u128;
        for i in 0..81 {
            bits = (bits << 1) | (i % 3 == 0) as u128;
        }
        let be = BitExtractor::new(bits, 81, 8);
        assert_eq!(be.extract(&[0, 9, 18, 27, 36, 45, 54, 63]), 0x9292929292929292);
    }

    #[test]
    fn bit_extractor_larger_value_2() {
        let bits: u128 = (0xFFBFCFE3Fu128 << 64) | 0xF83C0E030080000u128;
        assert_eq!(format!("{:x}", bits), "ffbfcfe3f0f83c0e030080000");
        let be = BitExtractor::new(bits, 100, 8);
        assert_eq!(be.extract(&[1, 11, 21, 31]), 0xfffefcf8);
        assert_eq!(be.extract(&[41, 51, 61, 71]), 0xf0e0c080);
        assert_eq!(be.extract(&[1, 11, 21, 31, 41, 51, 61, 71]), 0xfffefcf8f0e0c080);
        assert_eq!(be.extract(&[22, 32, 42, 52]), 0xf8f0e0c0);
        assert_eq!(be.extract(&[22, 32, 42, 52, 62, 72, 82, 92]), 0xf8f0e0c080000000);
    }

    #[test]
    fn bit_extractor_tuple_5() {
        let be = BitExtractor::new(0x11d07e1f0, 36, 5);
        let tup = be.pattern(0);
        assert_eq!(tup, vec![0, 7, 14, 21, 28]);
        assert_eq!(be.extract(&[0]), 0x2);
        assert_eq!(be.extract(&[28]), 0x1E);
        assert_eq!(be.extract(&[0, 7, 14, 21]), 0x17478);
        assert_eq!(be.extract(&[0, 7, 14, 21, 28]), 0x2e8f1e);
        assert_eq!(be.extract(&tup), 0x2e8f1e);
    }

    #[test]
    fn bit_extractor_tuple_8() {
        let bits: u128 = (0xFFBFCFE3Fu128 << 64) | 0xF83C0E030080000u128;
        let be = BitExtractor::new(bits, 100, 8);
        let tup = be.pattern(3);
        assert_eq!(tup, vec![10, 20, 30, 40, 50, 60, 70, 80]);
        assert_eq!(be.extract(&[10, 20, 30, 40, 50, 60, 70, 80]), 0xfffefcf8f0e0c080);
        assert_eq!(be.extract(&tup), 0xfffefcf8f0e0c080);
    }

    #[test]
    fn bit_extractor_tuple_patterns_5() {
        let be = BitExtractor::new(0x11d07e1f0, 36, 5);
        let expect: [(u32, [u32; 5]); 9] = [
            (0, [0, 7, 14, 21, 28]),
            (1, [1, 8, 15, 22, 29]),
            (2, [2, 9, 16, 23, 30]),
            (3, [7, 14, 21, 28, 35]),
            (4, [8, 15, 22, 29, 36]),
            (5, [9, 16, 23, 30, 37]),
            (6, [14, 21, 28, 35, 42]),
            (7, [15, 22, 29, 36, 43]),
            (8, [16, 23, 30, 37, 44]),
        ];
        for (id, want) in expect {
            assert_eq!(be.pattern(id), want.to_vec());
        }
        assert_eq!(be.get_offsets(7), vec![7, 14, 21, 28, 35]);
        assert_eq!(be.get_offsets(16), vec![16, 23, 30, 37, 44]);
    }

    #[test]
    fn bit_extractor_tuple_patterns_8() {
        let be = BitExtractor::new(0, 100, 8);
        let starts = [0u32, 1, 2, 10, 11, 12, 20, 21, 22];
        for (id, s) in starts.iter().enumerate() {
            let want: Vec<u32> = (0..8).map(|k| s + 10 * k).collect();
            assert_eq!(be.pattern(id as u32), want);
            assert_eq!(be.get_offsets(*s), want);
        }
    }

    // ---- fuzzyAhashTest ----

    fn embed_tile(tile: &Mat, size: usize, binary_thresh: bool) -> Mat {
        let mut m = Mat::new(size, size, 3);
        m.paste(tile, 1, 1);
        if binary_thresh {
            pixel::adaptive_threshold_mean(&pixel::rgb2gray(&m), 3)
        } else {
            m
        }
    }

    fn expected_hashes(tenxten: &Mat, cell: usize) -> Vec<u64> {
        CellDrift::DRIFT_PAIRS
            .iter()
            .map(|&(dx, dy)| {
                let img = tenxten.crop((dx + 1) as usize, (dy + 1) as usize, cell, cell);
                average_hash(&img, 64)
            })
            .collect()
    }

    #[test]
    fn fuzzy_ahash_correctness_5() {
        let tenxten = embed_tile(&get_tile(2, 0, true, 4, 0, 1), 7, false);
        let expected = expected_hashes(&tenxten, 5);
        let actual = fuzzy_ahash::<5>(&tenxten, 0, AhashResult::<5>::ALL);
        for i in 0..actual.size() {
            assert_eq!(expected[i], actual[i], "idx {i}");
        }
    }

    #[test]
    fn fuzzy_ahash_correctness_8() {
        let tenxten = embed_tile(&get_tile(4, 0, true, 4, 0, 1), 10, false);
        let expected = expected_hashes(&tenxten, 8);
        let actual = fuzzy_ahash::<8>(&tenxten, 0, AhashResult::<8>::ALL);
        for i in 0..actual.size() {
            assert_eq!(expected[i], actual[i], "idx {i}");
        }
    }

    #[test]
    fn fuzzy_ahash_iterator() {
        let tenxten = embed_tile(&get_tile(4, 0, true, 4, 0, 1), 10, false);
        let expected = expected_hashes(&tenxten, 8);
        let actual = fuzzy_ahash::<8>(&tenxten, 0, AhashResult::<8>::ALL);
        let mut count = 0;
        for (idx, h) in actual.iter() {
            count += 1;
            assert_eq!(h, expected[idx as usize]);
        }
        assert_eq!(count, 9);
        assert_eq!(fuzzy_ahash::<8>(&tenxten, 0, AhashResult::<8>::FAST).iter().count(), 5);
    }

    #[test]
    fn fuzzy_ahash_pre_threshold() {
        let tenxten = embed_tile(&get_tile(4, 0, true, 4, 0, 1), 10, true);
        let expected = expected_hashes(&tenxten, 8);
        let actual = fuzzy_ahash::<8>(&tenxten, 0xFE, AhashResult::<8>::ALL);
        for i in 0..actual.size() {
            assert_eq!(expected[i], actual[i], "idx {i}");
        }
    }

    fn bitmatrix_case<const C: usize>(symbol_bits: u32, size: usize, mode: u32) {
        let tenxten = embed_tile(&get_tile(symbol_bits, 0, true, 4, 0, 1), size, true);
        let mut expected = expected_hashes(&tenxten, C);
        if mode == AhashResult::<C>::FAST {
            for i in [0, 2, 6, 8] {
                expected[i] = 0;
            }
        }
        let mut bb = BitBuffer::new(9300);
        mat_to_bitbuffer(&tenxten, &mut bb);
        let bm = BitMatrix::new(&bb, size as u32, size as u32, 0, 0);
        let actual = fuzzy_ahash_bits::<C>(&bm, mode);
        for i in 0..actual.size() {
            assert_eq!(expected[i], actual[i], "idx {i}");
        }
    }

    #[test]
    fn fuzzy_ahash_pre_threshold_bitmatrix() {
        bitmatrix_case::<8>(4, 10, AhashResult::<8>::ALL);
    }

    #[test]
    fn fuzzy_ahash_pre_threshold_bitmatrix8_fast() {
        bitmatrix_case::<8>(4, 10, AhashResult::<8>::FAST);
    }

    #[test]
    fn fuzzy_ahash_pre_threshold_bitmatrix5_fast() {
        bitmatrix_case::<5>(2, 7, AhashResult::<5>::FAST);
    }
}

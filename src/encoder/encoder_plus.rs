//! Port of encoder/EncoderPlus.h `encode_fountain` (on-frame form). Reading the input file and writing PNGs is
//! left to the caller (the CLI), so this takes the file content and a frame callback.

use super::encoder::Encoder;
use super::reed_solomon_stream::ByteStream;
use crate::cimb_translator::cell_positions::VecXy;
use crate::config::Config;
use crate::extractor::scanner::will_it_scan;
use crate::fountain::decoder_sink::basename;
use crate::mat::Mat;

impl Encoder {
    /// C++ `encode_fountain(filename, on_frame, compression_level, redundancy)`.
    ///
    /// `data` is the file content, and only the basename of `filename` is stored in the header. Frames that
    /// would not scan are skipped, up to four in a row. `on_frame` returns `false` to stop. Returns the number
    /// of frames passed to `on_frame`.
    pub fn encode_fountain<F: FnMut(&Mat, u32) -> bool>(
        &self,
        data: &[u8],
        filename: &str,
        compression_level: i32,
        redundancy: f64,
        mut on_frame: F,
    ) -> u32 {
        let mut fes = self.create_fountain_encoder(data, basename(filename), compression_level);

        // ex: with ecc = 30 and 155 byte blocks, we have 60 rs blocks * 125 bytes per block == 7500 bytes to work with.
        // if fountain_chunks_per_frame() is 10, the fountain_chunk_size will be 750.
        // required frames come from the symbol bits only, as in C++
        let per_frame = Config::fountain_chunks_per_frame(self.bits_per_symbol()) as f64;
        let mut required = (fes.blocks_required() as f64 * redundancy / per_frame) as u32;
        if required == 0 {
            required = 1;
        }

        let mut i = 0u32;
        let mut consecutive_scans_failed = 0u32;
        while i < required {
            let Some(frame) = self.encode_next(&mut fes, VecXy { x: 0, y: 0 }) else {
                break;
            };

            // some % of generated frames (for the current 8x8 impl) will produce random patterns that falsely
            // match as corner anchors and fail to extract. So skip them.
            if !will_it_scan(&frame) {
                consecutive_scans_failed += 1;
                if consecutive_scans_failed < 5 {
                    continue;
                }
                // else, we gotta make forward progress. And it's probably a bug?
                eprintln!(
                    "generated {consecutive_scans_failed} bad frames in a row. This really shouldn't happen, maybe report a bug. :("
                );
            }

            consecutive_scans_failed = 0;
            if !on_frame(&frame, i) {
                break;
            }
            i += 1;
        }
        i
    }

    /// C++ `EncoderPlus::encode(filename, prefix)`: no fountain, no compression. Frames come from `encode_next`
    /// until the input is exhausted. `on_frame` returns `false` to stop. Returns the number of frames passed on.
    pub fn encode_plain<F: FnMut(&Mat, u32) -> bool>(&self, data: &[u8], mut on_frame: F) -> u32 {
        let mut stream = ByteStream::new(data);
        let mut i = 0u32;
        while let Some(frame) = self.encode_next(&mut stream, VecXy { x: 0, y: 0 }) {
            if !on_frame(&frame, i) {
                break;
            }
            i += 1;
        }
        i
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LICENSE: &[u8] = include_bytes!("../../LICENSE");

    fn fnv(data: &[u8]) -> u64 {
        let mut h: u64 = 1469598103934665603;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        h
    }

    /// `EncoderPlus::encode_fountain` on the repo's LICENSE (mode 68, encode id 109, redundancy 1.2), against
    /// oracle_encplus.cpp at compression level 0 (`tests/data/encoder/encplus.txt`). Frame count and every RGB
    /// frame must match C++. Level 16 is not compared: libzstd and raw-block frames differ, so the packets differ.
    #[test]
    fn encode_fountain_matches_cpp_golden() {
        let golden = include_str!("../../tests/data/encoder/encplus.txt");
        let mut want: Vec<(u32, usize, usize, u64)> = Vec::new();
        let mut want_count = None;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            match t[0] {
                "FRAME" => want.push((
                    t[1].parse().unwrap(),
                    t[2].parse().unwrap(),
                    t[3].parse().unwrap(),
                    t[4].parse().unwrap(),
                )),
                "END" => want_count = Some(t[1].parse::<u32>().unwrap()),
                other => panic!("unexpected line kind {other}"),
            }
        }

        Config::update(68);
        let mut enc = Encoder::new();
        enc.set_encode_id(109);
        let mut got = Vec::new();
        let n = enc.encode_fountain(LICENSE, "LICENSE", 0, 1.2, |f, i| {
            got.push((i, f.cols, f.rows, fnv(&f.data)));
            true
        });
        assert_eq!(Some(n), want_count);
        assert_eq!(got, want);
    }

    /// `EncoderPlus::encode` (no fountain) on LICENSE, mode 68, against oracle_plain.cpp
    /// (`tests/data/encoder/plain.txt`). Three frames, identical to C++ pixel for pixel.
    /// The last frame's final RS block is not recoverable by the decoder, in C++ too (stale bytes follow
    /// the short codeword), so only the frame pixels are compared, not a decode of the tail.
    #[test]
    fn encode_plain_matches_cpp_golden() {
        let golden = include_str!("../../tests/data/encoder/plain.txt");
        let mut want: Vec<(u32, usize, usize, u64)> = Vec::new();
        let mut want_count = None;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            match t[0] {
                "FRAME" => want.push((
                    t[1].parse().unwrap(),
                    t[2].parse().unwrap(),
                    t[3].parse().unwrap(),
                    t[4].parse().unwrap(),
                )),
                "END" => want_count = Some(t[1].parse::<u32>().unwrap()),
                other => panic!("unexpected line kind {other}"),
            }
        }

        Config::update(68);
        let mut enc = Encoder::new();
        enc.set_encode_id(109);
        let mut got = Vec::new();
        let n = enc.encode_plain(LICENSE, |f, i| {
            got.push((i, f.cols, f.rows, fnv(&f.data)));
            true
        });
        assert_eq!(Some(n), want_count);
        assert_eq!(got, want);
    }
}

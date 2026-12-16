//! Port of libcimbar's encoder module: byte stream to CIMB frames.

pub mod decoder;
pub mod encoder;
pub mod encoder_plus;
pub mod reed_solomon_stream;

#[cfg(test)]
mod golden_tests {
    use super::encoder::Encoder;
    use super::reed_solomon_stream::ByteStream;
    use crate::cimb_translator::cell_positions::VecXy;
    use crate::config::Config;

    fn fnv(data: &[u8]) -> u64 {
        let mut h: u64 = 1469598103934665603;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        h
    }

    /// Same LCG as oracle_encoder.cpp: state = 4242 + n, byte = state >> 24, state = state * 1664525 + 1013904223.
    fn input_bytes(n: usize) -> Vec<u8> {
        let mut state: u32 = 4242u32.wrapping_add(n as u32);
        (0..n)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            })
            .collect()
    }

    /// `Encoder::encode_next` against oracle_encoder.cpp (`tests/data/encoder/frames.txt`). Each stream's
    /// frames must match C++ byte for byte, and the stream must end after the same number of frames.
    /// Covers the coupled (legacy modes 4, 8) and striped (66, 67, 68) paths.
    #[test]
    fn encode_next_matches_cpp_golden() {
        let golden = include_str!("../../tests/data/encoder/frames.txt");
        let lines: Vec<&str> = golden.lines().collect();
        let (mut i, mut n_streams, mut n_frames) = (0, 0, 0);
        while i < lines.len() {
            let first: Vec<&str> = lines[i].split(' ').collect();
            assert_eq!(first[0], "FRAME", "{}", lines[i]);
            let mode: i32 = first[1].parse().unwrap();
            let n_input: usize = first[2].parse().unwrap();
            let canvas = VecXy { x: first[3].parse().unwrap(), y: first[4].parse().unwrap() };

            Config::update(mode);
            let data = input_bytes(n_input);
            let mut stream = ByteStream::new(&data);
            let enc = Encoder::new();

            let mut frames = 0;
            while lines[i].starts_with("FRAME") {
                let t: Vec<&str> = lines[i].split(' ').collect();
                assert_eq!(t[5].parse::<usize>().unwrap(), frames, "{}", lines[i]);
                let (w, h): (usize, usize) = (t[6].parse().unwrap(), t[7].parse().unwrap());
                let want: u64 = t[8].parse().unwrap();

                let img = enc.encode_next(&mut stream, canvas).unwrap_or_else(|| panic!("ended early: {}", lines[i]));
                assert_eq!((img.cols, img.rows), (w, h), "{}", lines[i]);
                assert_eq!(fnv(&img.data), want, "{}", lines[i]);
                frames += 1;
                n_frames += 1;
                i += 1;
            }

            let end: Vec<&str> = lines[i].split(' ').collect();
            assert_eq!(end[0], "END", "{}", lines[i]);
            assert_eq!(end[5].parse::<usize>().unwrap(), frames, "{}", lines[i]);
            assert!(enc.encode_next(&mut stream, canvas).is_none(), "stream should end: {}", lines[i]);
            i += 1;
            n_streams += 1;
        }
        assert_eq!((n_streams, n_frames), (18, 51));
    }

    /// `create_fountain_encoder` (compression level 0) + `encode_next` against oracle_fountain_enc.cpp
    /// (`tests/data/encoder/fountain_frames.txt`). Fountain streams never end, so the oracle stops at 12 frames.
    /// The case table mirrors the oracle; names are checked through their lengths.
    #[test]
    fn fountain_encode_matches_cpp_golden() {
        const CASES: [(i32, usize, &str); 7] = [
            (4, 1000, ""),
            (4, 5000, "LICENSE.txt"),
            (8, 20000, "x"),
            (66, 300, ""),
            (67, 9000, ""),
            (68, 5000, ""),
            (68, 40000, "f.bin"),
        ];
        let golden = include_str!("../../tests/data/encoder/fountain_frames.txt");
        let mut pending: Vec<(usize, usize, usize, u64)> = Vec::new();
        let mut case = 0;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            if t[0] == "F" {
                pending.push((
                    t[1].parse().unwrap(),
                    t[2].parse().unwrap(),
                    t[3].parse().unwrap(),
                    t[4].parse().unwrap(),
                ));
                continue;
            }
            assert_eq!(t[0], "CASE", "{line}");
            let (mode, n, name) = CASES[case];
            assert_eq!(t[1].parse::<i32>().unwrap(), mode, "{line}");
            assert_eq!(t[2].parse::<usize>().unwrap(), n, "{line}");
            assert_eq!(t[3].parse::<usize>().unwrap(), name.len(), "{line}");
            assert_eq!(t[4].parse::<usize>().unwrap(), pending.len(), "{line}");

            Config::update(mode);
            let data = fountain_input(n);
            let enc = Encoder::new();
            let mut stream = enc.create_fountain_encoder(&data, name, 0);
            let mut got = Vec::new();
            while got.len() < 12 {
                match enc.encode_next(&mut stream, VecXy { x: 0, y: 0 }) {
                    Some(img) => got.push((img.cols, img.rows, fnv(&img.data))),
                    None => break,
                }
            }
            assert_eq!(got.len(), pending.len(), "{line}");
            for (k, (g, p)) in got.iter().zip(pending.iter()).enumerate() {
                assert_eq!((g.0, g.1, g.2), (p.1, p.2, p.3), "case {case} frame {k}");
            }
            pending.clear();
            case += 1;
        }
        assert_eq!(case, CASES.len());
    }

    /// Same generator as oracle_fountain_enc.cpp: state = 99 + n, byte = state >> 24.
    fn fountain_input(n: usize) -> Vec<u8> {
        let mut state: u32 = 99u32.wrapping_add(n as u32);
        (0..n)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            })
            .collect()
    }
}

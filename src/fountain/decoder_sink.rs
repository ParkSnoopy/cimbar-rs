//! Port of fountain/fountain_decoder_sink.h (single-threaded; `concurrent_fountain_decoder_sink.h` is not ported).
//!
//! Packets go in, and each completed file is handed once to a store callback. Streams are keyed by the low
//! three bits of the encode id. Finished files are keyed by the metadata id (encode id and file size).

use std::collections::HashMap;
use std::path::PathBuf;

use super::{DecoderStream, MD_SIZE, Metadata};
use crate::compression;

/// `on_store(filename, data)`: returns the name the file was stored under, or `None` if it could not be stored.
pub type OnStore = Box<dyn FnMut(&str, &[u8]) -> Option<String>>;

/// Outcome of `decode_frame`. `code()` gives the C++ return value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameResult {
    /// C++ -10: size is not a multiple of the chunk size, or shorter than a header.
    BadSize,
    /// C++ -11: the header has no file size.
    NoFileSize,
    /// C++ -1: this file is already done.
    AlreadyDone,
    /// C++ -12: the file size disagrees with the stream in the same slot.
    SizeMismatch,
    /// C++ 0: packet accepted, file not complete yet.
    Pending,
    /// The file is complete. Carries the metadata id (C++ returns it as a positive value).
    Stored(u32),
}

impl FrameResult {
    pub fn code(self) -> i64 {
        match self {
            FrameResult::BadSize => -10,
            FrameResult::NoFileSize => -11,
            FrameResult::AlreadyDone => -1,
            FrameResult::SizeMismatch => -12,
            FrameResult::Pending => 0,
            FrameResult::Stored(id) => id as i64,
        }
    }
}

pub struct DecoderSink {
    chunk_size: usize,
    on_store: Option<OnStore>,
    streams: HashMap<u8, DecoderStream>,
    done: HashMap<u32, String>,
}

impl DecoderSink {
    /// `chunk_size` is raised to at least 50, as in C++.
    pub fn new(chunk_size: usize, on_store: Option<OnStore>) -> Self {
        DecoderSink { chunk_size: chunk_size.max(50), on_store, streams: HashMap::new(), done: HashMap::new() }
    }

    pub fn chunk_size(&self) -> usize {
        self.chunk_size
    }

    /// `"{encode_id}.{file_size}"`, the fallback name for a finished file.
    pub fn filename_for(md: &Metadata) -> String {
        format!("{}.{}", md.encode_id(), md.file_size())
    }

    fn stream_slot(md: &Metadata) -> u8 {
        md.encode_id() & 0x7
    }

    /// Feeds one packet of `chunk_size` bytes.
    pub fn decode_frame(&mut self, data: &[u8]) -> FrameResult {
        if data.len() % self.chunk_size != 0 || data.len() < MD_SIZE {
            return FrameResult::BadSize;
        }
        let md = Metadata::from_bytes(data);
        if md.file_size() == 0 {
            return FrameResult::NoFileSize;
        }
        if self.done.contains_key(&md.id()) {
            return FrameResult::AlreadyDone;
        }

        let chunk = self.chunk_size;
        let s = self
            .streams
            .entry(Self::stream_slot(&md))
            .or_insert_with(|| DecoderStream::new(md.file_size() as usize, chunk));
        if s.data_size() != md.file_size() as usize {
            return FrameResult::SizeMismatch;
        }
        if !s.write(data) {
            return FrameResult::Pending;
        }

        self.store(&md);
        FrameResult::Stored(md.id())
    }

    /// Hands the finished file to the callback. Without a callback the stream is kept for `recover`.
    fn store(&mut self, md: &Metadata) {
        let Some(data) = self.streams.get(&Self::stream_slot(md)).and_then(|s| s.recover_vec()) else {
            return;
        };
        let name = Self::filename_for(md);
        let stored = match self.on_store.as_mut() {
            Some(on_store) => on_store(&name, &data),
            None => return,
        };
        if let Some(filename) = stored {
            self.mark_done(md, filename);
        }
    }

    fn mark_done(&mut self, md: &Metadata, filename: String) {
        self.done.insert(md.id(), filename);
        self.streams.remove(&Self::stream_slot(md));
    }

    /// Takes the finished file for `id` when there is no callback. Drops the stream either way, as C++ does.
    pub fn recover(&mut self, id: u32) -> Option<Vec<u8>> {
        let md = Metadata::from_id(id);
        let data = self.streams.get(&Self::stream_slot(&md))?.recover_vec();
        self.mark_done(&md, Self::filename_for(&md));
        data
    }

    pub fn is_done(&self, id: u32) -> bool {
        self.done.contains_key(&id)
    }

    pub fn num_streams(&self) -> usize {
        self.streams.len()
    }

    pub fn num_done(&self) -> usize {
        self.done.len()
    }

    /// Names of the finished files, in no particular order (as in C++).
    pub fn get_done(&self) -> Vec<String> {
        self.done.values().cloned().collect()
    }
}

/// Last path component, as `std::filesystem::path::filename()`.
pub(crate) fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or("")
}

/// C++ `write_on_store`: writes the bytes as they are, under the fallback name.
pub fn write_on_store(data_dir: PathBuf, log_writes: bool) -> OnStore {
    Box::new(move |filename, data| {
        let path = format!("{}/{}", data_dir.display(), filename);
        std::fs::write(&path, data).ok()?;
        if log_writes {
            println!("{path}");
        }
        Some(filename.to_string())
    })
}

/// C++ `decompress_on_store`: the zstd header's filename (basename) wins over the fallback name.
/// Returns `None` if the data is not valid zstd, so the file is not marked done.
pub fn decompress_on_store(data_dir: PathBuf, log_writes: bool) -> OnStore {
    Box::new(move |fallback, data| {
        let header = compression::get_filename(data);
        let mut filename = basename(&header).to_string();
        if filename.is_empty() {
            filename = fallback.to_string();
        }
        let raw = compression::decompress(data).ok()?;
        let path = format!("{}/{}", data_dir.display(), filename);
        std::fs::write(&path, &raw).ok()?;
        if log_writes {
            println!("{path}");
        }
        Some(filename)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::encoder::encoder::Encoder;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn fnv(data: &[u8]) -> u64 {
        let mut h: u64 = 1469598103934665603;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        h
    }

    /// Same generator as oracle_sink.cpp: state = 99 + n, byte = state >> 24.
    fn input(n: usize) -> Vec<u8> {
        let mut state: u32 = 99u32.wrapping_add(n as u32);
        (0..n)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            })
            .collect()
    }

    #[derive(Default)]
    struct CaseExpect {
        packets: Vec<(usize, i64)>,
        stores: Vec<(String, usize, u64)>,
        done: usize,
        fed: usize,
    }

    /// `DecoderSink` fed with the packets of `create_fountain_encoder` (level 0), against oracle_sink.cpp
    /// (`tests/data/fountain/sink.txt`). Every packet's return code, each store event and the final counts
    /// must match C++.
    #[test]
    fn sink_matches_cpp_golden() {
        const CASES: [(i32, usize, &str); 6] = [
            (4, 1000, ""),
            (4, 5000, "LICENSE.txt"),
            (8, 20000, "x"),
            (67, 9000, ""),
            (68, 5000, ""),
            (68, 40000, "f.bin"),
        ];
        let golden = include_str!("../../tests/data/fountain/sink.txt");

        let mut expects: Vec<(usize, CaseExpect)> = Vec::new();
        let mut cur = CaseExpect::default();
        let mut chunks = Vec::new();
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            match t[0] {
                "CASE" => {
                    chunks.push(t[4].parse::<usize>().unwrap());
                }
                "D" => cur.packets.push((t[1].parse().unwrap(), t[2].parse().unwrap())),
                "STORE" => cur.stores.push((t[1].to_string(), t[2].parse().unwrap(), t[3].parse().unwrap())),
                "DONE" => cur.done = t[1].parse().unwrap(),
                "FED" => {
                    cur.fed = t[1].parse().unwrap();
                    expects.push((chunks.len() - 1, std::mem::take(&mut cur)));
                }
                other => panic!("unexpected line kind {other}"),
            }
        }
        assert_eq!(expects.len(), CASES.len());

        for (k, (chunk_idx, want)) in expects.iter().enumerate() {
            let (mode, n, name) = CASES[k];
            Config::update(mode);
            let data = input(n);
            let enc = Encoder::new();
            let mut stream = enc.create_fountain_encoder(&data, name, 0);
            let chunk = Config::fountain_chunk_size(0) as usize;
            assert_eq!(chunk, chunks[*chunk_idx], "case {k} chunk size");

            let events: Rc<RefCell<Vec<(String, usize, u64)>>> = Rc::new(RefCell::new(Vec::new()));
            let log = Rc::clone(&events);
            let on_store: OnStore = Box::new(move |fn_, d| {
                log.borrow_mut().push((fn_.to_string(), d.len(), fnv(d)));
                Some(fn_.to_string())
            });
            let mut sink = DecoderSink::new(chunk, Some(on_store));

            let mut packets = Vec::new();
            let mut fed = 0;
            let mut buf = vec![0u8; chunk];
            while fed < 400 {
                let got = stream.read(&mut buf);
                assert_eq!(got, chunk, "case {k} packet {fed}");
                let r = sink.decode_frame(&buf);
                packets.push((fed, r.code()));
                if matches!(r, FrameResult::Stored(_)) {
                    break;
                }
                fed += 1;
            }

            assert_eq!(packets, want.packets, "case {k} packets");
            assert_eq!(*events.borrow(), want.stores, "case {k} stores");
            assert_eq!(sink.num_done(), want.done, "case {k} done");
            assert_eq!(fed + 1, want.fed, "case {k} fed");
        }
    }

    /// Level 16 (zstd header frame, zstd frames, padding when the payload is short): packets from
    /// `create_fountain_encoder` go through `decompress_on_store`. The header name and bytes must come back.
    #[test]
    fn level16_round_trip_restores_name_and_bytes() {
        for n in [100usize, 5000] {
            Config::update(4);
            let data = input(n);
            let enc = Encoder::new();
            let mut stream = enc.create_fountain_encoder(&data, "LICENSE.txt", 16);
            let chunk = Config::fountain_chunk_size(0) as usize;
            let dir = std::env::temp_dir().join(format!("cimbar-sink-test-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();

            let mut sink = DecoderSink::new(chunk, Some(decompress_on_store(dir.clone(), false)));
            let mut buf = vec![0u8; chunk];
            let mut stored = false;
            for _ in 0..400 {
                assert_eq!(stream.read(&mut buf), chunk);
                if matches!(sink.decode_frame(&buf), FrameResult::Stored(_)) {
                    stored = true;
                    break;
                }
            }
            let got = std::fs::read(dir.join("LICENSE.txt"));
            std::fs::remove_dir_all(&dir).unwrap();
            assert!(stored, "n={n}: no file stored");
            assert_eq!(got.unwrap(), data, "n={n}");
        }
    }

    /// Writes level-16 packets for the C++ interop check (run with `--ignored`, path in `CIMBAR_DUMP_PACKETS`).
    #[test]
    #[ignore]
    fn dump_level16_packets() {
        let path = std::env::var("CIMBAR_DUMP_PACKETS").expect("CIMBAR_DUMP_PACKETS");
        Config::update(4);
        let data = input(5000);
        let enc = Encoder::new();
        let mut stream = enc.create_fountain_encoder(&data, "LICENSE.txt", 16);
        let chunk = Config::fountain_chunk_size(0) as usize;
        let mut out = Vec::new();
        let mut buf = vec![0u8; chunk];
        for _ in 0..40 {
            stream.read(&mut buf);
            out.extend_from_slice(&buf);
        }
        std::fs::write(path, out).unwrap();
    }

    /// Decodes level-16 packets written by the C++ encoder (libzstd blocks). Run with `--ignored`; set
    /// `CIMBAR_READ_PACKETS` to the dump and `CIMBAR_OUT_DIR` to an existing directory. Checks the restored file.
    #[test]
    #[ignore]
    fn decode_cpp_level16_packets() {
        let path = std::env::var("CIMBAR_READ_PACKETS").expect("CIMBAR_READ_PACKETS");
        let dir = PathBuf::from(std::env::var("CIMBAR_OUT_DIR").expect("CIMBAR_OUT_DIR"));
        Config::update(4);
        let chunk = Config::fountain_chunk_size(0) as usize;
        let packets = std::fs::read(path).unwrap();
        let mut sink = DecoderSink::new(chunk, Some(decompress_on_store(dir.clone(), true)));
        let mut stored = false;
        for packet in packets.chunks(chunk) {
            if matches!(sink.decode_frame(packet), FrameResult::Stored(_)) {
                stored = true;
                break;
            }
        }
        assert!(stored);
        assert_eq!(std::fs::read(dir.join("LICENSE.txt")).unwrap(), input(5000));
    }

    #[test]
    fn duplicate_and_malformed_packets_return_cpp_codes() {
        let chunk = 750;
        let mut sink = DecoderSink::new(chunk, None);
        assert_eq!(sink.decode_frame(&vec![0u8; 700]).code(), -10);
        assert_eq!(sink.decode_frame(&vec![0u8; 750]).code(), -11);
        // chunk below 50 is raised to 50
        assert_eq!(DecoderSink::new(10, None).chunk_size(), 50);
    }
}

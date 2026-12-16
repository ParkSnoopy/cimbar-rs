//! Port of encoder/Decoder.h: frames back to bytes (`decode`) and to fountain packets (`decode_fountain`).
//!
//! The image-file wrapper (DecoderPlus) lives in the CLI. Not ported: the colour-correction save/load
//! debug options, and `DecoderPlus::load_ccm` / `save_ccm`.

use crate::bit_file::BitBuffer;
use crate::cimb_translator::cimb_decoder::CimbDecoder;
use crate::cimb_translator::cimb_reader::{CimbReader, PositionData};
use crate::cimb_translator::interleave::interleave_reverse;
use crate::chromatic_adaptation::Mat3;
use crate::config::Config;
use crate::fountain::decoder_sink::{DecoderSink, FrameResult};
use crate::fountain::metadata::ColorHeader;
use crate::mat::Mat;
use crate::reed_solomon::ReedSolomon;

/// One unit of reed-solomon output: the corrected message, or a block that could not be corrected.
#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Data(Vec<u8>),
    /// Holds the message length the block would have had (C++ `ReedSolomon::BadChunk`).
    Bad(usize),
}

/// C++ `reed_solomon_stream::write` on the decode side. Only whole blocks are corrected; a trailing
/// partial block is dropped, as in C++.
fn rs_decode(stream: &[u8], parity: usize, block: usize) -> Vec<Piece> {
    if parity == 0 {
        return vec![Piece::Data(stream.to_vec())];
    }
    let rs = ReedSolomon::new(parity);
    let mut pieces = Vec::new();
    let mut rest = stream;
    while rest.len() >= block {
        match rs.decode(&rest[..block]) {
            Some(msg) if !msg.is_empty() => pieces.push(Piece::Data(msg)),
            _ => pieces.push(Piece::Bad(block - parity)),
        }
        rest = &rest[block..];
    }
    pieces
}

/// C++ `aligned_stream` with align offset 0: regroups reed-solomon output into fountain chunks.
/// Keeps its state across the symbol and colour passes of one frame, as the C++ aligner does.
struct Aligner {
    buf: Vec<u8>,
    offset: usize,
    bad: bool,
    total: usize,
    /// Metadata ids of files completed by the sink, in the order they completed.
    stored: Vec<u32>,
}

impl Aligner {
    fn new(chunk_size: usize) -> Self {
        Aligner { buf: vec![0; chunk_size], offset: 0, bad: false, total: 0, stored: Vec::new() }
    }

    fn feed(&mut self, piece: &Piece, sink: Option<&mut DecoderSink>, header: &mut ColorHeader, chunk_size: u32) {
        match piece {
            Piece::Data(d) => self.write(d, sink, header, chunk_size),
            Piece::Bad(len) => self.mark_bad_chunk(*len),
        }
    }

    fn write(&mut self, mut data: &[u8], mut sink: Option<&mut DecoderSink>, header: &mut ColorHeader, chunk_size: u32) {
        let inc = self.buf.len();
        while !data.is_empty() {
            let work = data.len() + self.offset;
            if work >= inc {
                let wl = inc - self.offset;
                if self.bad {
                    self.bad = false;
                    self.offset = 0;
                    // C++ notifies the callback with (nullptr, 0)
                    header.update_metadata(&[], chunk_size);
                } else {
                    self.buf[self.offset..inc].copy_from_slice(&data[..wl]);
                    self.offset += wl;
                    self.flush(sink.as_deref_mut(), header, chunk_size);
                }
                data = &data[wl..];
            } else {
                self.buf[self.offset..self.offset + data.len()].copy_from_slice(data);
                self.offset += data.len();
                break;
            }
        }
    }

    fn mark_bad_chunk(&mut self, len: usize) {
        self.bad = true;
        self.offset = (self.offset + len) % self.buf.len();
    }

    fn flush(&mut self, sink: Option<&mut DecoderSink>, header: &mut ColorHeader, chunk_size: u32) {
        if self.offset > 0 {
            if let Some(s) = sink {
                // bad sizes come back as a return code, which C++ ignores as well
                if let FrameResult::Stored(id) = s.decode_frame(&self.buf[..self.offset]) {
                    self.stored.push(id);
                }
            }
            header.update_metadata(&self.buf[..self.offset], chunk_size);
        }
        self.total += self.offset;
        self.offset = 0;
    }
}

/// Where the corrected bytes of one frame go.
trait DecodeOut {
    fn piece(&mut self, piece: Piece);
    /// Colour correction 2 hook. Only the fountain path has a header to learn from.
    fn init_ccm(&mut self, reader: &mut CimbReader<'_, '_>, color_bits: u32, ib: u32, ip: u32, fountain_blocks: u32);
    fn total(&self) -> usize;
}

/// Plain decode: bad blocks become zero bytes, as C++ `operator<<(ofstream, BadChunk)` writes them.
struct PlainOut<'v> {
    out: &'v mut Vec<u8>,
}

impl DecodeOut for PlainOut<'_> {
    fn piece(&mut self, piece: Piece) {
        match piece {
            Piece::Data(d) => self.out.extend_from_slice(&d),
            Piece::Bad(n) => self.out.resize(self.out.len() + n, 0),
        }
    }

    fn init_ccm(&mut self, _: &mut CimbReader<'_, '_>, _: u32, _: u32, _: u32, _: u32) {}

    fn total(&self) -> usize {
        self.out.len()
    }
}

/// Fountain decode: pieces go through the aligner into the sink, and the header learned from them drives
/// colour correction 2.
struct FountainOut<'k> {
    aligner: Aligner,
    sink: Option<&'k mut DecoderSink>,
    header: ColorHeader,
    chunk_size: u32,
}

impl DecodeOut for FountainOut<'_> {
    fn piece(&mut self, piece: Piece) {
        self.aligner.feed(&piece, self.sink.as_deref_mut(), &mut self.header, self.chunk_size);
    }

    fn init_ccm(&mut self, reader: &mut CimbReader<'_, '_>, color_bits: u32, ib: u32, ip: u32, fountain_blocks: u32) {
        reader.init_ccm(&mut self.header, color_bits, ib, ip, fountain_blocks);
    }

    fn total(&self) -> usize {
        self.aligner.total
    }
}

pub struct Decoder {
    use_ecc: bool,
    interleave: bool,
    decoder: CimbDecoder,
}

impl Decoder {
    /// C++ `Decoder(use_ecc, interleave)`. Build it after `Config::update`, since the tile table depends on it.
    pub fn new(use_ecc: bool, interleave: bool) -> Self {
        let decoder = CimbDecoder::new(Config::symbol_bits(), Config::color_bits(), Config::dark());
        Decoder { use_ecc, interleave, decoder }
    }

    /// C++ `DecoderPlus::load_ccm`: reads a 3x3 float matrix (36 bytes, row-major, little-endian as on x86 and
    /// wasm). Returns false, and changes nothing, if `data` is shorter than 36 bytes.
    pub fn load_ccm(&mut self, data: &[u8]) -> bool {
        if data.len() < 36 {
            return false;
        }
        let mut m: Mat3 = [[0.0; 3]; 3];
        for (i, v) in data[..36].chunks_exact(4).enumerate() {
            m[i / 3][i % 3] = f32::from_le_bytes([v[0], v[1], v[2], v[3]]);
        }
        self.decoder.update_color_correction(m);
        true
    }

    /// C++ `DecoderPlus::save_ccm`: the active matrix as 36 bytes (see `load_ccm`). `None` if no matrix is active.
    pub fn save_ccm(&self) -> Option<Vec<u8>> {
        if !self.decoder.ccm().active() {
            return None;
        }
        let m = self.decoder.ccm().mat();
        Some(m.iter().flatten().flat_map(|v| v.to_le_bytes()).collect())
    }

    /// C++ `Decoder::decode`: appends the decoded bytes to `out` and returns the byte count.
    pub fn decode(&mut self, img: &Mat, out: &mut Vec<u8>, should_preprocess: bool, color_correction: i32) -> usize {
        let (use_ecc, interleave) = (self.use_ecc, self.interleave);
        let mut reader = CimbReader::new(img, &mut self.decoder, Config::color_mode(), should_preprocess, color_correction);
        do_decode(use_ecc, interleave, &mut reader, &mut PlainOut { out })
    }

    /// C++ `Decoder::decode_fountain`: feeds the frame's fountain packets to `sink`, and returns the byte
    /// count the aligner passed on (0 when nothing decoded).
    pub fn decode_fountain(
        &mut self,
        img: &Mat,
        sink: &mut DecoderSink,
        should_preprocess: bool,
        color_correction: i32,
    ) -> usize {
        self.decode_fountain_stored(img, sink, should_preprocess, color_correction).0
    }

    /// `decode_fountain` that also returns the metadata ids of the files this frame completed.
    pub fn decode_fountain_stored(
        &mut self,
        img: &Mat,
        sink: &mut DecoderSink,
        should_preprocess: bool,
        color_correction: i32,
    ) -> (usize, Vec<u32>) {
        let (use_ecc, interleave) = (self.use_ecc, self.interleave);
        let mut reader = CimbReader::new(img, &mut self.decoder, Config::color_mode(), should_preprocess, color_correction);
        let chunk_size = Config::fountain_chunk_size(0);

        // we don't want to feed the fountain stream bad data, so we eat the decode if we have a mismatch.
        // we still might succeed, in which case the positive bytes tell the caller to fix the sink for next time.
        let matched = sink.chunk_size() == chunk_size as usize;
        let mut out = FountainOut {
            aligner: Aligner::new(if matched { sink.chunk_size() } else { chunk_size as usize }),
            sink: if matched { Some(sink) } else { None },
            header: ColorHeader::default(),
            chunk_size,
        };
        let total = do_decode(use_ecc, interleave, &mut reader, &mut out);
        (total, out.aligner.stored)
    }
}

/// C++ `Decoder::do_decode`. Symbols and colours are read as two separate bit streams, each corrected
/// and passed to `out` in turn, with colour correction 2 learned in between.
fn do_decode(use_ecc: bool, interleave: bool, reader: &mut CimbReader<'_, '_>, out: &mut dyn DecodeOut) -> usize {
    if Config::legacy_mode() {
        return do_decode_coupled(use_ecc, interleave, reader, out);
    }

    let ecc_bytes = if use_ecc { Config::ecc_bytes() } else { 0 } as usize;
    let block = Config::ecc_block_size() as usize;
    let color_bits = Config::color_bits();
    let ib = if interleave { Config::interleave_blocks() } else { 0 };
    let ip = Config::interleave_partitions();
    let bits_per_symbol = Config::symbol_bits();
    let sym_capacity = Config::capacity(bits_per_symbol) as usize;
    let color_capacity = Config::capacity(color_bits) as usize;
    let fountain_chunks_per_frame = Config::fountain_chunks_per_frame(Config::bits_per_cell());

    let n = reader.num_reads();
    let lookup = interleave_reverse(n, ib as usize, ip as usize);
    let mut color_positions = vec![PositionData::default(); n];

    // read symbols first
    let mut symbols = BitBuffer::new(sym_capacity);
    while !reader.done() {
        // reader is in charge of the cell index (i)
        let mut pos = PositionData::default();
        let bits = reader.read(&mut pos);
        let i = pos.i as usize;

        let bit_pos = lookup[i] * bits_per_symbol as usize;
        symbols.write(bits, bit_pos, bits_per_symbol as usize);
        color_positions[i] = PositionData { i: (lookup[i] * color_bits as usize) as u32, x: pos.x, y: pos.y };
    }
    for piece in rs_decode(symbols.buffer(), ecc_bytes, block) {
        out.piece(piece);
    }

    // now that we (hopefully) have some fountain headers from the symbol decode
    out.init_ccm(reader, color_bits, ib, ip, fountain_chunks_per_frame);

    // then decode colours
    let mut colors = BitBuffer::new(color_capacity);
    for p in &color_positions {
        let bits = reader.read_color(p);
        colors.write(bits, p.i as usize, color_bits as usize);
    }
    for piece in rs_decode(colors.buffer(), ecc_bytes, block) {
        out.piece(piece);
    }
    out.total()
}

/// C++ `Decoder::do_decode_coupled`: the legacy (4, 8) layout, symbol and colour bits in one buffer.
fn do_decode_coupled(use_ecc: bool, interleave: bool, reader: &mut CimbReader<'_, '_>, out: &mut dyn DecodeOut) -> usize {
    let ecc_bytes = if use_ecc { Config::ecc_bytes() } else { 0 } as usize;
    let block = Config::ecc_block_size() as usize;
    let color_bits = Config::color_bits();
    let bits_per_op = Config::bits_per_cell();
    let ib = if interleave { Config::interleave_blocks() } else { 0 };
    let ip = Config::interleave_partitions();

    let n = reader.num_reads();
    let lookup = interleave_reverse(n, ib as usize, ip as usize);
    let mut color_positions = vec![PositionData::default(); n];
    let mut bb = BitBuffer::new(Config::capacity(bits_per_op) as usize);

    while !reader.done() {
        let mut pos = PositionData::default();
        let bits = reader.read(&mut pos);
        let i = pos.i as usize;

        let bit_pos = lookup[i] * bits_per_op as usize;
        bb.write(bits, bit_pos, bits_per_op as usize);
        color_positions[i] = PositionData { i: bit_pos as u32, x: pos.x, y: pos.y };
    }

    // then decode colours
    for p in &color_positions {
        let bits = reader.read_color(p);
        bb.write(bits, p.i as usize, color_bits as usize);
    }
    for piece in rs_decode(bb.buffer(), ecc_bytes, block) {
        out.piece(piece);
    }
    out.total()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoder::encoder::Encoder;
    use std::cell::RefCell;
    use std::rc::Rc;

    const LICENSE: &[u8] = include_bytes!("../../LICENSE");

    /// Round trip through the Rust encoder and decoder: LICENSE (mode 68, compression 0) goes out as
    /// fountain frames and must come back byte for byte, for each colour correction setting.
    /// `Decoder::decode_fountain` is the same entry point the CLI uses.
    #[test]
    fn fountain_round_trip_restores_file() {
        for cc in [0, 1, 2] {
            Config::update(68);
            let mut enc = Encoder::new();
            enc.set_encode_id(109);
            let mut frames = Vec::new();
            enc.encode_fountain(LICENSE, "LICENSE", 0, 1.2, |f, _| {
                frames.push(f.clone());
                true
            });
            assert!(!frames.is_empty());

            let stored: Rc<RefCell<Option<Vec<u8>>>> = Rc::new(RefCell::new(None));
            let slot = Rc::clone(&stored);
            let on_store: crate::fountain::decoder_sink::OnStore = Box::new(move |name, data| {
                *slot.borrow_mut() = Some(data.to_vec());
                Some(name.to_string())
            });
            let chunk = Config::fountain_chunk_size(0) as usize;
            let mut sink = DecoderSink::new(chunk, Some(on_store));
            let mut dec = Decoder::new(true, true);

            for frame in &frames {
                let got = dec.decode_fountain(frame, &mut sink, false, cc);
                if got == 0 {
                    continue;
                }
                if stored.borrow().is_some() {
                    break;
                }
            }
            let data = stored.borrow().clone();
            assert_eq!(data.as_deref(), Some(LICENSE), "cc={cc}");
        }
    }

    /// C++ `save_ccm` writes what `load_ccm` read, byte for byte. Short files are refused and change nothing.
    #[test]
    fn ccm_file_round_trip_and_short_file_refused() {
        let mut dec = Decoder::new(true, true);
        assert_eq!(dec.save_ccm(), None);

        let mut file = Vec::new();
        for v in [1.25f32, -0.5, 0.0, 0.0, 2.0, 0.125, 3.0, -1.0, 0.75] {
            file.extend_from_slice(&v.to_le_bytes());
        }
        assert!(!dec.load_ccm(&file[..35]));
        assert_eq!(dec.save_ccm(), None);

        assert!(dec.load_ccm(&file));
        assert_eq!(dec.save_ccm(), Some(file));
    }

    #[test]
    fn rs_decode_flags_uncorrectable_blocks() {
        let rs = ReedSolomon::new(8);
        let msg = vec![7u8; 20];
        let mut stream = rs.encode(&msg);
        stream.extend(std::iter::repeat(0xAAu8).take(28)); // garbage block, not a valid codeword
        let pieces = rs_decode(&stream, 8, 28);
        assert_eq!(pieces, vec![Piece::Data(msg), Piece::Bad(20)]);
    }

    /// The aligner passes complete chunks to the sink, and `total` counts only what was flushed.
    #[test]
    fn aligner_counts_flushed_bytes_and_marks_bad_chunks() {
        let mut header = ColorHeader::default();
        let mut a = Aligner::new(10);
        a.feed(&Piece::Data(vec![1; 4]), None, &mut header, 10);
        assert_eq!(a.total, 0);
        a.feed(&Piece::Data(vec![2; 8]), None, &mut header, 10);
        assert_eq!(a.total, 10);
        a.feed(&Piece::Bad(6), None, &mut header, 10);
        a.feed(&Piece::Data(vec![3; 10]), None, &mut header, 10);
        assert_eq!(a.total, 10);
    }
}

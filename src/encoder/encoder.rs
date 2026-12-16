//! Port of encoder/Encoder.h: `encode_next` turns a byte stream into one CIMB frame per call.
//! Legacy modes (`Config::legacy_mode`) use the coupled path, where symbol and colour bits share one op.

use super::reed_solomon_stream::{ByteSource, ReedSolomonStream};
use crate::bit_file::{BitBuffer, BitReader};
use crate::cimb_translator::cell_positions::VecXy;
use crate::cimb_translator::cimb_writer::CimbWriter;
use crate::compression;
use crate::config::Config;
use crate::fountain::EncoderStream;
use crate::mat::Mat;

pub struct Encoder {
    ecc_bytes: usize,
    ecc_block_size: usize,
    bits_per_symbol: u32,
    bits_per_color: u32,
    dark: bool,
    coupled: bool,
    color_mode: u32,
    encode_id: u8,
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Encoder {
    /// Takes every parameter from the active `Config`, as the C++ constructor does with its defaults.
    pub fn new() -> Self {
        Self {
            ecc_bytes: Config::ecc_bytes() as usize,
            ecc_block_size: Config::ecc_block_size() as usize,
            bits_per_symbol: Config::symbol_bits(),
            bits_per_color: Config::color_bits(),
            dark: Config::dark(),
            coupled: Config::legacy_mode(),
            color_mode: Config::color_mode(),
            encode_id: 0,
        }
    }

    pub fn set_color_mode(&mut self, color_mode: u32) {
        self.color_mode = color_mode;
    }

    pub fn bits_per_symbol(&self) -> u32 {
        self.bits_per_symbol
    }

    /// Identifies the file in each fountain header (`[0-127]`; the high bit is ignored).
    pub fn set_encode_id(&mut self, encode_id: u8) {
        self.encode_id = encode_id;
    }

    /// C++ `create_fountain_encoder`. `compression_level <= 0` sends the raw bytes. Otherwise the bytes go
    /// into zstd frames behind an optional filename header, padded to one fountain chunk if shorter.
    pub fn create_fountain_encoder(&self, data: &[u8], filename: &str, compression_level: i32) -> EncoderStream {
        let chunk_size = Config::fountain_chunk_size(0) as usize;
        let buf = if compression_level <= 0 {
            data.to_vec()
        } else {
            let mut f = Vec::new();
            if !filename.is_empty() {
                f.extend(compression::header_frame(filename.as_bytes()));
            }
            f.extend(compression::compress(data, compression_level));
            if f.len() < chunk_size {
                f.extend(compression::pad_frame(chunk_size - f.len() + 1));
            }
            f
        };
        EncoderStream::new(buf, chunk_size, self.encode_id)
    }

    /// Encodes the next frame from `stream`. `None` once the stream is exhausted. The last frame may be
    /// partly blank (the canvas keeps its background where no data was written).
    pub fn encode_next<S: ByteSource>(&self, stream: &mut S, canvas: VecXy) -> Option<Mat> {
        if self.coupled {
            return self.encode_next_coupled(stream, canvas);
        }
        if !stream.good() {
            return None;
        }

        let bits_per_op = self.bits_per_color + self.bits_per_symbol;
        let mut writer = self.new_writer(canvas);
        let num_cells = writer.num_cells() as u32;
        let mut bb = BitBuffer::new(Config::capacity(bits_per_op).max(1) as usize);

        let mut bit_pos: usize = 0;
        let end_bit_pos = (num_cells * bits_per_op) as usize;
        let mut progress = 0;
        let mut bits_per_read = self.bits_per_symbol;
        let mut bits_per_write = bits_per_op;

        // C++ `bitreader` keeps its partial read across buffers
        let mut carry = (0u32, 0u32);
        let mut rss = ReedSolomonStream::new(stream, self.ecc_bytes, self.ecc_block_size);
        // reorder: symbol bits are striped over the whole image, then colour bits fill the gaps
        while rss.good() && progress < 2 {
            let bytes = rss.readsome();
            if bytes == 0 {
                break;
            }
            let block = rss.buffer()[..bytes].to_vec();
            let mut br = BitReader::new(&block);
            br.set_partial(carry.0, carry.1);
            while !br.empty() {
                let bits = br.read(bits_per_read);
                if br.partial() == 0 {
                    bb.write(bits, bit_pos, bits_per_write as usize);
                }
                bit_pos += bits_per_op as usize;

                if bit_pos >= end_bit_pos {
                    // switch to the colour section
                    bits_per_read = self.bits_per_color;
                    bits_per_write = self.bits_per_color;
                    bit_pos = 0;
                    progress += 1;
                    break;
                }
            }
            carry = (br.partial_bits(), br.partial());
        }

        let mut pos = 0;
        while pos < end_bit_pos {
            let bits = bb.read(pos, bits_per_op as usize) as u32;
            writer.write(bits);
            pos += bits_per_op as usize;
        }
        Some(writer.image().clone())
    }

    fn encode_next_coupled<S: ByteSource>(&self, stream: &mut S, canvas: VecXy) -> Option<Mat> {
        if !stream.good() {
            return None;
        }
        let bits_per_op = self.bits_per_color + self.bits_per_symbol;
        let mut writer = self.new_writer(canvas);

        let mut carry = (0u32, 0u32);
        let mut rss = ReedSolomonStream::new(stream, self.ecc_bytes, self.ecc_block_size);
        while rss.good() {
            let bytes = rss.readsome();
            if bytes == 0 {
                break;
            }
            let block = rss.buffer()[..bytes].to_vec();
            let mut br = BitReader::new(&block);
            br.set_partial(carry.0, carry.1);
            while !br.empty() {
                let bits = br.read(bits_per_op);
                if br.partial() == 0 {
                    writer.write(bits);
                }
            }
            carry = (br.partial_bits(), br.partial());
            if writer.done() {
                return Some(writer.image().clone());
            }
        }
        Some(writer.image().clone())
    }

    fn new_writer(&self, canvas: VecXy) -> CimbWriter {
        CimbWriter::new(self.bits_per_symbol, self.bits_per_color, self.dark, self.color_mode, canvas)
    }
}

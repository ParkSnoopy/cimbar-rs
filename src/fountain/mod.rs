//! Fountain layer over wirehair: packet framing, encoder/decoder wrappers, and the byte-stream
//! adapters. Port of `src/lib/fountain/{FountainEncoder,FountainDecoder,fountain_encoder_stream,
//! fountain_decoder_stream}.h`.

pub mod decoder_sink;
pub mod metadata;

use std::collections::HashSet;

use crate::wirehair::{Decoder, Encoder};

pub use metadata::{MD_SIZE, Metadata};

/// Fixed-size packet encoder over one message.
pub struct FountainEncoder {
    inner: Encoder,
    packet_size: usize,
}

impl FountainEncoder {
    pub fn new(data: &[u8], packet_size: usize) -> Option<Self> {
        Encoder::new(data, packet_size)
            .ok()
            .map(|inner| Self { inner, packet_size })
    }

    pub fn packet_size(&self) -> usize {
        self.packet_size
    }

    /// Writes packet `block_num` into `out`. Returns bytes written, or 0 on failure.
    pub fn encode(&self, block_num: u32, out: &mut [u8]) -> usize {
        debug_assert_eq!(out.len(), self.packet_size);
        self.inner.encode(block_num, out).unwrap_or(0)
    }
}

/// Fountain decoder for one message. Repeated block ids are ignored, as in C++.
pub struct FountainDecoder {
    inner: Option<Decoder>,
    length: usize,
    seen: HashSet<u32>,
}

impl FountainDecoder {
    pub fn new(length: usize, packet_size: usize) -> Self {
        Self {
            inner: Decoder::new(length as u64, packet_size).ok(),
            length,
            seen: HashSet::new(),
        }
    }

    pub fn length(&self) -> usize {
        self.length
    }

    pub fn good(&self) -> bool {
        self.inner.is_some()
    }

    pub fn progress(&self) -> usize {
        self.seen.len()
    }

    /// True once the message is decodable.
    pub fn decode(&mut self, block_num: u32, data: &[u8]) -> bool {
        if !self.seen.insert(block_num) {
            return false;
        }
        match self.inner.as_mut() {
            Some(d) => d.feed(block_num, data).is_ok(),
            None => false,
        }
    }

    pub fn recover(&self, out: &mut [u8]) -> bool {
        self.inner.as_ref().is_some_and(|d| d.recover(out).is_ok())
    }

    pub fn recover_vec(&self) -> Option<Vec<u8>> {
        let mut v = vec![0u8; self.length];
        self.recover(&mut v).then_some(v)
    }
}

/// Byte stream that emits framed fountain packets (`fountain_encoder_stream`).
pub struct EncoderStream {
    data: Vec<u8>,
    buffer: Vec<u8>,
    encode_id: u8,
    encoder: Option<FountainEncoder>,
    buff_index: usize,
    block: u32,
    last_read: usize,
}

impl EncoderStream {
    pub fn new(data: Vec<u8>, buffer_size: usize, encode_id: u8) -> Self {
        assert!(buffer_size > MD_SIZE, "buffer must hold a header");
        let mut s = Self {
            data,
            buffer: vec![0; buffer_size],
            encode_id: encode_id & 0x7f,
            encoder: None,
            buff_index: usize::MAX,
            block: 0,
            last_read: 0,
        };
        s.rebuild_encoder();
        s
    }

    fn block_size(&self) -> usize {
        self.buffer.len() - MD_SIZE
    }

    fn rebuild_encoder(&mut self) {
        let bs = self.block_size();
        self.encoder = FountainEncoder::new(&self.data, bs);
    }

    /// Resets the stream. Use after changing the buffer size (for example, different ECC).
    pub fn restart_and_resize_buffer(&mut self, buffer_size: usize) -> bool {
        if buffer_size > self.data.len() || buffer_size <= MD_SIZE {
            return false;
        }
        self.buffer.resize(buffer_size, 0);
        self.rebuild_encoder();
        self.restart();
        true
    }

    pub fn good(&self) -> bool {
        self.encoder.is_some() && self.data.len() > self.block_size()
    }

    pub fn restart(&mut self) {
        self.block = 0;
        self.buff_index = usize::MAX;
        self.last_read = 0;
    }

    pub fn block_count(&self) -> u32 {
        self.block
    }

    pub fn blocks_required(&self) -> u32 {
        (self.data.len() / self.block_size() + 1) as u32
    }

    fn encode_new_block(&mut self) {
        let Some(enc) = self.encoder.as_ref() else {
            return;
        };
        let bs = self.block_size();
        // Two attempts: the last original block can be shorter than a full packet.
        if enc.encode(self.block, &mut self.buffer[MD_SIZE..]) != bs {
            self.block += 1;
            enc.encode(self.block, &mut self.buffer[MD_SIZE..]);
        }
        self.block += 1;
        let block = (self.block - 1) as u16;
        let md = Metadata::new(self.encode_id, self.data.len() as u32, block);
        self.buffer[..MD_SIZE].copy_from_slice(md.as_bytes());
        self.buff_index = 0;
    }

    /// Fills `out` from the framed stream. Returns the bytes read.
    pub fn read(&mut self, out: &mut [u8]) -> usize {
        let mut total = 0;
        let mut pos = 0;
        while pos < out.len() && self.good() {
            if self.buff_index >= self.buffer.len() {
                self.encode_new_block();
            }
            let n = (out.len() - pos).min(self.buffer.len() - self.buff_index);
            if n == 0 {
                break;
            }
            out[pos..pos + n].copy_from_slice(&self.buffer[self.buff_index..self.buff_index + n]);
            self.buff_index += n;
            pos += n;
            total += n;
        }
        self.last_read = total;
        total
    }

    pub fn gcount(&self) -> usize {
        self.last_read
    }
}

/// Byte sink that decodes framed fountain packets (`fountain_decoder_stream`).
pub struct DecoderStream {
    buffer: Vec<u8>,
    decoder: FountainDecoder,
    buff_index: usize,
}

impl DecoderStream {
    pub fn new(data_size: usize, buffer_size: usize) -> Self {
        assert!(buffer_size > MD_SIZE, "buffer must hold a header");
        Self {
            buffer: vec![0; buffer_size],
            decoder: FountainDecoder::new(data_size, buffer_size - MD_SIZE),
            buff_index: 0,
        }
    }

    fn block_size(&self) -> usize {
        self.buffer.len() - MD_SIZE
    }

    pub fn progress(&self) -> usize {
        self.decoder.progress()
    }

    pub fn blocks_required(&self) -> u32 {
        (self.data_size() / self.block_size() + 1) as u32
    }

    pub fn data_size(&self) -> usize {
        self.decoder.length()
    }

    pub fn good(&self) -> bool {
        self.decoder.good()
    }

    fn decode(&mut self) -> bool {
        self.buff_index = 0;
        let md = Metadata::from_bytes(&self.buffer[..MD_SIZE]);
        if self.data_size() != md.file_size() as usize {
            return false; // sanity check
        }
        self.decoder
            .decode(md.block_id() as u32, &self.buffer[MD_SIZE..])
    }

    /// Feeds framed bytes. Returns true as soon as the message is decodable.
    pub fn write(&mut self, mut data: &[u8]) -> bool {
        while !data.is_empty() && self.good() {
            let n = data.len().min(self.buffer.len() - self.buff_index);
            self.buffer[self.buff_index..self.buff_index + n].copy_from_slice(&data[..n]);
            self.buff_index += n;
            data = &data[n..];
            if self.buff_index == self.buffer.len() && self.decode() {
                return true;
            }
        }
        false
    }

    pub fn recover(&self, out: &mut [u8]) -> bool {
        self.decoder.recover(out)
    }

    pub fn recover_vec(&self) -> Option<Vec<u8>> {
        self.decoder.recover_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data_for(n: usize) -> Vec<u8> {
        (0..n).map(|i| ((i * 37 + 11) % 256) as u8).collect()
    }

    /// Parses `tests/data/fountain/stream_golden.txt`: (data_len, buf, eid, drop, good, enc).
    fn golden() -> Vec<(usize, usize, u8, usize, bool, Vec<u8>)> {
        let text = include_str!("../../tests/data/fountain/stream_golden.txt");
        let mut cases = Vec::new();
        let mut lines = text.lines();
        while let Some(head) = lines.next() {
            let f: Vec<&str> = head.split(' ').collect();
            assert_eq!(f[0], "case");
            let good_line = lines.next().unwrap();
            let good = good_line.split(' ').nth(1) == Some("1");
            let enc_line = lines.next().unwrap();
            let hex = enc_line.strip_prefix("enc ").unwrap();
            let enc: Vec<u8> = (0..hex.len() / 2)
                .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
                .collect();
            assert_eq!(lines.next(), Some("end"));
            cases.push((
                f[1].parse().unwrap(),
                f[2].parse().unwrap(),
                f[3].parse().unwrap(),
                f[4].parse().unwrap(),
                good,
                enc,
            ));
        }
        cases
    }

    #[test]
    fn encoder_stream_matches_cpp_bytes() {
        for (dl, buf, eid, _drop, good, enc) in golden() {
            let mut s = EncoderStream::new(data_for(dl), buf, eid);
            assert_eq!(s.good(), good, "good flag, len {dl} buf {buf}");
            let mut out = vec![0u8; enc.len()];
            let mut got = 0;
            while got < out.len() {
                let n = s.read(&mut out[got..(got + 7).min(enc.len())]);
                assert!(n > 0);
                got += n;
            }
            assert_eq!(out, enc, "len {dl} buf {buf} eid {eid:#x}");
        }
    }

    #[test]
    fn decoder_stream_recovers_cpp_stream_with_drops() {
        for (dl, buf, _eid, drop, _good, enc) in golden() {
            let mut d = DecoderStream::new(dl, buf);
            assert!(!d.write(&enc[drop * buf..]) || d.good());
            assert_eq!(d.recover_vec().as_deref(), Some(&data_for(dl)[..]), "len {dl} buf {buf}");
        }
    }
}

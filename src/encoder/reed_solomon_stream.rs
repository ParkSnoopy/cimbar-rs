//! Port of encoder/reed_solomon_stream.h (encode side) and the input streams it reads from.

use crate::fountain::EncoderStream;
use crate::reed_solomon::ReedSolomon;

/// The part of `std::istream` the encoder uses: `good()` and `read()` (with `gcount` as the return value).
pub trait ByteSource {
    fn good(&self) -> bool;
    /// Fills `out` from the source. Returns the bytes read; fewer than `out.len()` means end of input.
    fn read_bytes(&mut self, out: &mut [u8]) -> usize;
}

/// In-memory input with C++ `std::istream` state: a short read sets `eof`, after which `good()` is false.
pub struct ByteStream<'a> {
    data: &'a [u8],
    pos: usize,
    eof: bool,
}

impl<'a> ByteStream<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, eof: false }
    }
}

impl ByteSource for ByteStream<'_> {
    fn good(&self) -> bool {
        !self.eof
    }

    /// `istream::read(out, out.len())`. Returns the bytes read (`gcount`).
    fn read_bytes(&mut self, out: &mut [u8]) -> usize {
        let n = out.len().min(self.data.len() - self.pos);
        out[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        if n < out.len() {
            self.eof = true;
        }
        n
    }
}

impl ByteSource for EncoderStream {
    fn good(&self) -> bool {
        EncoderStream::good(self)
    }

    fn read_bytes(&mut self, out: &mut [u8]) -> usize {
        self.read(out)
    }
}

/// `reed_solomon_stream` for writing: each `readsome` reads `block - parity` bytes and returns a full block
/// of `msg ++ parity`. A short read leaves the tail of the block unchanged, as the C++ buffer does.
pub struct ReedSolomonStream<'s, S: ByteSource> {
    stream: &'s mut S,
    rs: ReedSolomon,
    buffer: Vec<u8>,
    good: bool,
}

impl<'s, S: ByteSource> ReedSolomonStream<'s, S> {
    pub fn new(stream: &'s mut S, ecc: usize, buffer_size: usize) -> Self {
        let good = stream.good();
        Self { stream, rs: ReedSolomon::new(ecc), buffer: vec![0; buffer_size], good }
    }

    pub fn good(&self) -> bool {
        self.good && self.stream.good()
    }

    /// Returns the number of valid bytes in `buffer()` (the full block size, or 0 at end of input).
    pub fn readsome(&mut self) -> usize {
        let parity = self.rs.parity();
        let want = self.buffer.len() - parity;
        let mut data = vec![0u8; want];
        let bytes = self.stream.read_bytes(&mut data);
        if bytes == 0 {
            self.good = false;
            return 0;
        }
        if parity == 0 {
            self.buffer[..bytes].copy_from_slice(&data[..bytes]);
            return bytes;
        }
        let encoded = self.rs.encode(&data[..bytes]);
        self.buffer[..encoded.len()].copy_from_slice(&encoded);
        self.buffer.len()
    }

    pub fn buffer(&self) -> &[u8] {
        &self.buffer
    }
}

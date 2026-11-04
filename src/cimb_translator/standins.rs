//! PRIVATE STAND-INS for types owned by other porting tasks.
//!
//! - `BitBuffer` / `BitMatrix` / `mat_to_bitbuffer`: C++ bit_file/{bitbuffer,bitmatrix}.h.
//!   Dedupe against `crate::bit_file` once that module is final.
//! - `FountainMetadata`: C++ fountain/FountainMetadata.h (only the parts CimbReader uses).
//!
//! Only the subset used by the translator is implemented.

use crate::mat::Mat;

/// bitbuffer (read side + aligned byte writes only)
#[derive(Clone, Debug, Default)]
pub struct BitBuffer {
    buf: Vec<u8>,
    size_hint: usize,
}

impl BitBuffer {
    /// `bitbuffer(size_hint)`: buffer starts out as `size_hint` zero bytes.
    pub fn new(size_hint: usize) -> Self {
        BitBuffer { buf: vec![0; size_hint], size_hint }
    }

    // bitbuffer::resize(length_in_bits)
    fn resize(&mut self, bits: usize) {
        let requested = bits / 8;
        let mut size = self.buf.len();
        if size >= requested {
            return;
        }
        while size < requested {
            size += self.size_hint.max(1);
        }
        self.buf.resize(size, 0);
    }

    // bitbuffer::write_aligned_byte
    pub fn write_aligned_byte(&mut self, byte: u8, bit_index: usize) {
        self.resize(bit_index + 8);
        self.buf[bit_index / 8] = byte;
    }

    // bitbuffer::copy_to_buffer
    pub fn copy_to_buffer(&mut self, data: &[u8]) {
        self.buf.resize(data.len(), 0);
        self.buf.copy_from_slice(data);
    }

    pub fn buffer(&self) -> &[u8] {
        &self.buf
    }

    /// bitbuffer::read<uint64_t>(index, length). Bytes past the end read as 0.
    pub fn read(&self, index: u32, length: i32) -> u64 {
        if length <= 0 {
            return 0;
        }
        let mut length = length;
        let mut current_byte = (index / 8) as usize;
        let mut current_bit = (index % 8) as i32;

        let mut res: u64 = 0;
        while length > 0 {
            let rdsz = length.min(8 - current_bit);
            let byte = self.buf.get(current_byte).copied().unwrap_or(0);
            let bits = (byte << current_bit) >> (8 - rdsz);

            length -= rdsz;
            current_bit = 0;
            current_byte += 1;

            res |= (bits as u64) << length;
        }
        res
    }
}

/// bitmatrix::mat_to_bitbuffer: pack the low bit of every byte, 8 per output byte, MSB first.
pub fn mat_to_bitbuffer(img: &Mat, bb: &mut BitBuffer) {
    let mut p = &img.data[..];
    let mut size = img.cols * img.rows;
    let mut pos = 0usize;
    while size >= 8 {
        let mut val = 0u8;
        for (k, b) in p[..8].iter().enumerate() {
            val |= (b & 1) << (7 - k);
        }
        bb.write_aligned_byte(val, pos);
        pos += 8;
        p = &p[8..];
        size -= 8;
    }
    if size > 0 {
        // remainder (note: C++ shifts by the remaining count, not count-1)
        let mut val = 0u8;
        while size > 0 {
            val |= ((p[0] > 0) as u8) << size;
            p = &p[1..];
            size -= 1;
        }
        bb.write_aligned_byte(val, pos);
    }
}

/// bitmatrix
pub struct BitMatrix<'a> {
    buff: &'a BitBuffer,
    xstart: u32,
    ystart: u32,
    width: u32,
    height: u32,
}

impl<'a> BitMatrix<'a> {
    /// `xstart`/`ystart` are unsigned in C++ (a negative `int` wraps); callers pass `(x - 1) as u32`.
    pub fn new(buff: &'a BitBuffer, width: u32, height: u32, xstart: u32, ystart: u32) -> Self {
        BitMatrix { buff, xstart, ystart, width, height }
    }

    pub fn get(&self, x: u32, y: u32, bits: u32) -> u32 {
        let y = y.wrapping_add(self.ystart);
        let x = x.wrapping_add(self.xstart);
        let i = x.wrapping_add(y.wrapping_mul(self.width));
        self.buff.read(i, bits as i32) as u32
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

/// FountainMetadata (6 bytes: 4 byte id/size header, 2 byte block id)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FountainMetadata {
    data: [u8; 6],
}

impl FountainMetadata {
    pub const MD_SIZE: usize = 6;

    fn update_block_id_internal(block_id: u16, arr: &mut [u8]) {
        arr[0] = (block_id >> 8) as u8;
        arr[1] = (block_id & 0xFF) as u8;
    }

    /// FountainMetadata(uint32_t id): id bytes in native (little) endian order, block id 0.
    pub fn from_id(id: u32) -> Self {
        let mut data = [0u8; 6];
        data[..4].copy_from_slice(&id.to_ne_bytes());
        FountainMetadata { data }
    }

    /// FountainMetadata(const char* buff, unsigned len)
    pub fn from_bytes(buff: &[u8]) -> Self {
        let mut data = [0u8; 6];
        let n = buff.len().min(Self::MD_SIZE);
        data[..n].copy_from_slice(&buff[..n]);
        FountainMetadata { data }
    }

    /// FountainMetadata(uint8_t encode_id, unsigned size, uint16_t block_id)
    pub fn new(encode_id: u8, size: u32, block_id: u16) -> Self {
        let mut data = [0u8; 6];
        data[0] = (encode_id & 0x7F) | (((size >> 17) & 0x80) as u8);
        data[1] = ((size >> 16) & 0xFF) as u8;
        data[2] = ((size >> 8) & 0xFF) as u8;
        data[3] = (size & 0xFF) as u8;
        Self::update_block_id_internal(block_id, &mut data[4..]);
        FountainMetadata { data }
    }

    pub fn id(&self) -> u32 {
        u32::from_ne_bytes([self.data[0], self.data[1], self.data[2], self.data[3]])
    }

    pub fn block_id(&self) -> u16 {
        self.data[5] as u16 | ((self.data[4] as u16) << 8)
    }

    pub fn increment_block_id(&mut self, radioactive_block_id: u32) {
        let mut next = self.block_id() as u32 + 1;
        if next == radioactive_block_id {
            next += 1;
        }
        Self::update_block_id_internal(next as u16, &mut self.data[4..]);
    }

    pub fn file_size(&self) -> u32 {
        let d = &self.data;
        d[3] as u32 | ((d[2] as u32) << 8) | ((d[1] as u32) << 16) | (((d[0] as u32) & 0x80) << 17)
    }

    pub fn data(&self) -> &[u8; 6] {
        &self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitbuffer_roundtrip() {
        let mut bb = BitBuffer::new(4);
        bb.write_aligned_byte(0b1010_1100, 0);
        bb.write_aligned_byte(0xFF, 8);
        assert_eq!(bb.read(0, 4), 0b1010);
        assert_eq!(bb.read(4, 8), 0b1100_1111);
        assert_eq!(bb.read(6, 7), 0b0011_111);
        assert_eq!(bb.read(1000, 7), 0);
    }

    #[test]
    fn fountain_metadata() {
        let md = FountainMetadata::new(0, 23586, 7);
        assert_eq!(md.file_size(), 23586);
        assert_eq!(md.block_id(), 7);
        let mut md = md;
        md.increment_block_id(8);
        assert_eq!(md.block_id(), 9);
    }
}

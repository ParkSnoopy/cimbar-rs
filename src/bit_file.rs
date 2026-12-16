//! Port of `src/lib/bit_file`: MSB-first bit buffer, bit reader, and bit matrix.
//! Mirrors `bitbuffer.h`, `bitreader.h`, `bitmatrix.h` bit for bit.

use crate::mat::Mat;

/// Growable MSB-first bit buffer (`bitbuffer`).
#[derive(Clone, Debug)]
pub struct BitBuffer {
    buf: Vec<u8>,
    size_hint: usize,
}

impl BitBuffer {
    pub fn new(size_hint: usize) -> Self {
        let mut bb = BitBuffer { buf: Vec::new(), size_hint };
        bb.clear();
        bb
    }

    fn resize_bits(&mut self, bits: usize) {
        // Round up: C++ rounds down here and then writes one byte past the end when `bits` is
        // a multiple of 8 (undefined behaviour there, so that case is not reproduced).
        let requested = bits.div_ceil(8);
        if self.buf.len() >= requested {
            return;
        }
        let mut size = self.buf.len();
        while size < requested {
            size += self.size_hint;
        }
        self.buf.resize(size, 0);
    }

    /// Writes the low `length` bits of `data` at bit `index`, OR-ing into existing bits.
    pub fn write(&mut self, data: u32, index: usize, length: usize) {
        self.resize_bits(index + length);
        let mut byte = index / 8;
        let mut bit = index % 8;
        let mut len = length;
        let mut next = len.min(8 - bit);
        while len > 0 && next > 0 {
            // `bits` is `unsigned char` in C++: truncation to 8 bits is intended.
            let bits = ((data >> (len - next)) as u8) << (8 - next - bit);
            self.buf[byte] |= bits;
            len -= next;
            bit += next;
            if bit >= 8 {
                bit = 0;
            }
            byte += 1;
            next = len.min(8 - bit);
        }
    }

    /// Writes a whole byte at bit `index`, which must be byte-aligned. Overwrites.
    pub fn write_aligned_byte(&mut self, byte: u8, index: usize) {
        self.resize_bits(index + 8);
        self.buf[index / 8] = byte;
    }

    /// Reads `length` bits starting at bit `index` (MSB first). Bytes past the buffer read as 0.
    pub fn read(&self, index: usize, length: usize) -> u64 {
        if length == 0 {
            return 0;
        }
        let mut byte = index / 8;
        let mut bit = index % 8;
        let mut len = length;
        let mut res: u64 = 0;
        while len > 0 {
            let rdsz = len.min(8 - bit);
            let b = self.buf.get(byte).copied().unwrap_or(0);
            let bits = ((b << bit) >> (8 - rdsz)) as u64;
            len -= rdsz;
            bit = 0;
            byte += 1;
            res |= bits << len;
        }
        res
    }

    pub fn clear(&mut self) {
        self.buf.clear();
        self.buf.resize(self.size_hint, 0);
    }

    pub fn buffer(&self) -> &[u8] {
        &self.buf
    }

    pub fn copy_to_buffer(&mut self, data: &[u8]) {
        self.buf.clear();
        self.buf.extend_from_slice(data);
    }
}

/// Sequential MSB-first bit reader over a byte slice (`bitreader`).
#[derive(Clone, Debug)]
pub struct BitReader<'a> {
    buf: &'a [u8],
    position: usize,
    bitoffset: usize,
    partial: u32,
    partial_size: u32,
}

impl<'a> BitReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        BitReader { buf, position: 0, bitoffset: 0, partial: 0, partial_size: 0 }
    }

    pub fn empty(&self) -> bool {
        self.position >= self.buf.len()
    }

    pub fn partial(&self) -> u32 {
        self.partial_size
    }

    /// The bits of a pending partial read (valid when `partial()` > 0).
    pub fn partial_bits(&self) -> u32 {
        self.partial
    }

    pub fn set_partial(&mut self, bits: u32, num_bits: u32) {
        self.partial = bits;
        self.partial_size = num_bits;
    }

    pub fn clear_partial(&mut self) {
        self.partial = 0;
        self.partial_size = 0;
    }

    /// Next bit, or `None` at end of input.
    pub fn read_bit(&mut self) -> Option<u32> {
        if self.empty() {
            return None;
        }
        let bit = (self.buf[self.position] as u32) & (1 << (7 - self.bitoffset));
        self.bitoffset += 1;
        if self.bitoffset == 8 {
            self.position += 1;
            self.bitoffset -= 8;
        }
        Some(if bit != 0 { 1 } else { 0 })
    }

    /// Reads up to `how_many` bits into `bits`. Returns how many were read.
    /// Continues any pending partial read first.
    pub fn read_into(&mut self, how_many: u32, bits: &mut u32) -> u32 {
        *bits = self.partial;
        let mut i = self.partial_size;
        if self.partial_size != 0 {
            self.clear_partial();
        }
        while i < how_many {
            match self.read_bit() {
                None => return i,
                Some(bit) => *bits |= bit << (how_many - i - 1),
            }
            i += 1;
        }
        how_many
    }

    /// Reads `how_many` bits. A short read is stored as a partial, to be continued later.
    pub fn read(&mut self, how_many: u32) -> u32 {
        let mut bits = 0;
        let res = self.read_into(how_many, &mut bits);
        if res != how_many {
            self.set_partial(bits, res);
        }
        bits
    }

    /// Whole bytes and leftover bits for a bit count.
    pub fn bytes_and_bits(how_many: u32) -> (u32, u32) {
        (how_many / 8, how_many % 8)
    }
}

/// Read-only view of a bit buffer as a 2-D grid (`bitmatrix`).
pub struct BitMatrix<'a> {
    buff: &'a BitBuffer,
    xstart: u32,
    ystart: u32,
    width: u32,
    height: u32,
}

impl<'a> BitMatrix<'a> {
    pub fn new(buff: &'a BitBuffer, width: u32, height: u32, xstart: u32, ystart: u32) -> Self {
        BitMatrix { buff, xstart, ystart, width, height }
    }

    pub fn get(&self, x: u32, y: u32, bits: u32) -> u64 {
        // xstart/ystart may be u32::MAX (C++ x-1 with x == 0): wrap like the unsigned C++ arithmetic
        let y = y.wrapping_add(self.ystart);
        let x = x.wrapping_add(self.xstart);
        let i = x as usize + (y as usize) * (self.width as usize);
        self.buff.read(i, bits as usize)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

/// Packs a single-channel image into bits, row by row (`bitmatrix::mat_to_bitbuffer`).
/// The C++ code takes the least significant bit of each 8-pixel group, and `> 0` for the tail.
/// Both rules are kept, so inputs that are not 0/255 map the same way.
pub fn mat_to_bitbuffer(img: &Mat, out: &mut BitBuffer) {
    let mut size = img.cols * img.rows;
    let p = &img.data;
    let mut i = 0usize;
    let mut pos = 0usize;
    while size >= 8 {
        let mut val: u8 = 0;
        for k in 0..8 {
            val = (val << 1) | (p[i + k] & 1);
        }
        out.write_aligned_byte(val, pos);
        pos += 8;
        i += 8;
        size -= 8;
    }
    if size > 0 {
        let mut val: u8 = 0;
        while size > 0 {
            val |= ((p[i] > 0) as u8) << size;
            i += 1;
            size -= 1;
        }
        out.write_aligned_byte(val, pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_then_read_roundtrip_unaligned() {
        let mut bb = BitBuffer::new(4);
        bb.write(0b101, 3, 3);
        bb.write(0xABCD, 6, 16);
        assert_eq!(bb.read(6, 16), 0xABCD);
        assert_eq!(bb.read(3, 3), 0b101);
    }

    #[test]
    fn reader_partial_reads_continue() {
        let data = [0b1010_1100u8, 0b1111_0000];
        let mut r = BitReader::new(&data);
        assert_eq!(r.read(5), 0b10101);
        assert_eq!(r.partial(), 0);
        assert_eq!(r.read(7), 0b100_1111);
        assert!(!r.empty());
    }

    /// `bitmatrix::mat_to_bitbuffer` packing and `bitmatrix::get` reads against C++
    /// (oracle_bitmatrix.cpp). Image bytes: 0..255 from the LCG (state = state*1664525 + 1013904223,
    /// byte = state >> 24), so both the LSB rule (full 8-pixel groups) and `> 0` (tail) are exercised.
    #[test]
    fn bitmatrix_matches_cpp_golden() {
        let golden = include_str!("../tests/data/bit_file/bitmatrix.txt");
        let mut state: u32 = 1;
        let next_byte = |state: &mut u32| {
            *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (*state >> 24) as u8
        };
        let fill = |state: &mut u32, w: usize, h: usize| {
            Mat::from_raw(w, h, 1, (0..w * h).map(|_| next_byte(state)).collect())
        };

        let sizes = [(37usize, 23usize), (8, 8), (7, 5), (5, 1), (1, 3), (10, 10), (16, 16)];
        let mut mat_lines = 0;
        let mut get_lines = 0;
        let mut big = None;
        let lines: Vec<&str> = golden.lines().collect();
        for (k, line) in lines.iter().enumerate() {
            let t: Vec<&str> = line.split(' ').collect();
            if t[0] == "MAT" {
                let (w, h): (usize, usize) = (t[1].parse().unwrap(), t[2].parse().unwrap());
                let nbytes: usize = t[3].parse().unwrap();
                let img = fill(&mut state, w, h);
                assert_eq!((w, h), sizes[mat_lines], "sizes must follow the oracle order");
                let mut bb = BitBuffer::new(9300);
                mat_to_bitbuffer(&img, &mut bb);
                let want: Vec<u8> = (0..nbytes)
                    .map(|j| u8::from_str_radix(&t[4][2 * j..2 * j + 2], 16).unwrap())
                    .collect();
                assert_eq!(&bb.buffer()[..nbytes], &want[..], "MAT {w}x{h}");
                if (w, h) == (37, 23) {
                    big = Some(bb);
                }
                mat_lines += 1;
            } else {
                assert_eq!(t[0], "GET", "{}", lines[k]);
                let bb = big.as_ref().expect("MAT 37x23 must come first");
                let cfg: usize = t[1].parse().unwrap();
                let want_count: u32 = t[2].parse().unwrap();
                let want_hash: u64 = t[3].parse().unwrap();
                let geoms = [(16u32, 12u32, 0u32, 0u32), (8, 6, 2, 3), (37, 23, 0, 0), (5, 4, 30, 17)];
                let (w, h, xs, ys) = geoms[cfg];
                let bm = BitMatrix::new(bb, w, h, xs, ys);
                let total_bits = 37u64 * 23;
                let mut hash: u64 = 1469598103934665603;
                let mut count = 0u32;
                for bits in [1u32, 4, 8, 13] {
                    for y in 0..h {
                        for x in 0..w {
                            let idx = (x + xs) as u64 + ((y + ys) as u64) * w as u64;
                            if idx + bits as u64 > total_bits {
                                continue;
                            }
                            let v = bm.get(x, y, bits) as u32;
                            for b in v.to_le_bytes() {
                                hash ^= b as u64;
                                hash = hash.wrapping_mul(1099511628211);
                            }
                            count += 1;
                        }
                    }
                }
                assert_eq!(count, want_count, "{line}");
                assert_eq!(hash, want_hash, "{line}");
                get_lines += 1;
            }
        }
        assert_eq!(mat_lines, 7);
        assert_eq!(get_lines, 4);
    }
}

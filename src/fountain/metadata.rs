//! 6-byte stream header, mirroring `FountainMetadata.h`.
//! Layout: byte 0 = encode id (7 bits) | file-size bit 24; bytes 1..4 = file size low 24 bits;
//! bytes 4..6 = block id, big-endian. The 4-byte id used by `Metadata::from_id` is native
//! (little-endian on every target this crate builds for).

pub const MD_SIZE: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metadata([u8; MD_SIZE]);

impl Metadata {
    pub fn from_id(id: u32) -> Self {
        let mut d = [0u8; MD_SIZE];
        d[..4].copy_from_slice(&id.to_le_bytes());
        Metadata(d)
    }

    /// Copies up to `MD_SIZE` bytes. Missing bytes are zero.
    pub fn from_bytes(buf: &[u8]) -> Self {
        let mut d = [0u8; MD_SIZE];
        let n = buf.len().min(MD_SIZE);
        d[..n].copy_from_slice(&buf[..n]);
        Metadata(d)
    }

    pub fn new(encode_id: u8, size: u32, block_id: u16) -> Self {
        let mut d = [0u8; MD_SIZE];
        d[0] = (encode_id & 0x7f) | ((size >> 17) & 0x80) as u8;
        d[1] = (size >> 16) as u8;
        d[2] = (size >> 8) as u8;
        d[3] = size as u8;
        d[4..6].copy_from_slice(&block_id.to_be_bytes());
        Metadata(d)
    }

    pub fn id(&self) -> u32 {
        u32::from_le_bytes([self.0[0], self.0[1], self.0[2], self.0[3]])
    }

    pub fn encode_id(&self) -> u8 {
        self.0[0] & 0x7f
    }

    pub fn block_id(&self) -> u16 {
        u16::from_be_bytes([self.0[4], self.0[5]])
    }

    /// Advances the block id, skipping `radioactive_block_id`. Truncates to 16 bits like C++.
    pub fn increment_block_id(&mut self, radioactive_block_id: u32) {
        let mut next = self.block_id() as u32 + 1;
        if next == radioactive_block_id {
            next += 1;
        }
        self.0[4..6].copy_from_slice(&(next as u16).to_be_bytes());
    }

    pub fn file_size(&self) -> u32 {
        let d = &self.0;
        (d[3] as u32)
            | ((d[2] as u32) << 8)
            | ((d[1] as u32) << 16)
            | (((d[0] & 0x80) as u32) << 17)
    }

    pub fn as_bytes(&self) -> &[u8; MD_SIZE] {
        &self.0
    }
}

/// C++ `CimbReader::_fountainColorHeader` and `_radioactiveBlockId`: the header learned from the decoded
/// stream, used as the known colour sequence for colour correction 2.
#[derive(Clone, Copy, Debug)]
pub struct ColorHeader {
    pub md: Metadata,
    pub radioactive: u32,
}

impl Default for ColorHeader {
    fn default() -> Self {
        ColorHeader { md: Metadata::from_id(0), radioactive: 0 }
    }
}

impl ColorHeader {
    /// C++ `CimbReader::update_metadata`. An empty `buf` marks a bad chunk.
    pub fn update_metadata(&mut self, buf: &[u8], chunk_size: u32) {
        if buf.is_empty() && self.md.id() == 0 {
            return;
        }
        if self.md.id() == 0 {
            self.md = Metadata::from_bytes(buf);
        }
        if self.radioactive == 0 {
            self.radioactive = radioactive_block_id(self.md.file_size(), chunk_size);
        }
        self.md.increment_block_id(self.radioactive); // we always want to be +1
    }
}

/// C++ `computeRadioactiveBlockId`: the last block is skipped when it is shorter than a chunk.
fn radioactive_block_id(file_size: u32, chunk_size: u32) -> u32 {
    if file_size % chunk_size == 0 {
        return 0xFFFF_FFFF; // there isn't one
    }
    file_size / chunk_size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_fields_roundtrip() {
        let md = Metadata::new(0x55, 0x0123_4567, 0xBEEF);
        assert_eq!(md.encode_id(), 0x55);
        assert_eq!(md.file_size(), 0x0123_4567 & 0x00ff_ffff | ((0x0123_4567u32 >> 24) & 1) << 24);
        assert_eq!(md.block_id(), 0xBEEF);
        assert_eq!(md.as_bytes()[4..], [0xBE, 0xEF]);
    }

    #[test]
    fn increment_skips_radioactive_id() {
        let mut md = Metadata::new(0, 10, 4);
        md.increment_block_id(5);
        assert_eq!(md.block_id(), 6);
    }

    #[test]
    fn id_is_little_endian() {
        assert_eq!(Metadata::from_id(0x0102_0304).as_bytes()[..4], [4, 3, 2, 1]);
        assert_eq!(Metadata::from_id(0x0102_0304).id(), 0x0102_0304);
    }
}

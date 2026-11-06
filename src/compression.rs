//! zstd layer, port of `src/lib/compression/{zstd_compressor,zstd_decompressor,zstd_dstream,
//! zstd_header_check}.h`.
//!
//! Output is standard zstd, one independent frame per `CHUNK_SIZE` input bytes, as in C++.
//! `ruzstd` has no encoder, so frames use raw (stored) blocks: the bytes differ from libzstd's
//! compressed output, but every zstd decoder reads them. Skippable frames (filename header and
//! padding) are byte-identical to `ZSTD_writeSkippableFrame`.

use std::io::{self, Cursor, Read};

/// Input bytes per frame (`zstd_compressor::CHUNK_SIZE`).
pub const CHUNK_SIZE: usize = 0x4000;

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
const SKIPPABLE_MAGIC: u32 = 0x184D_2A50;
const RAW_BLOCK_MAX: usize = 128 * 1024;

/// One `ZSTD_writeSkippableFrame` frame.
pub fn skippable_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&SKIPPABLE_MAGIC.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// Header frame that carries a filename (`zstd_compressor::write_header`).
pub fn header_frame(name: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(name.len() + 1);
    payload.push(0x01);
    payload.extend_from_slice(name);
    skippable_frame(&payload)
}

/// Padding frame (`zstd_compressor::pad`). Minimum length is 9 bytes, as in C++.
pub fn pad_frame(len: usize) -> Vec<u8> {
    let len = len.max(9);
    skippable_frame(&vec![0x1b; len - 8])
}

/// One zstd frame holding `data` in raw blocks (single segment, content size, no checksum).
pub fn raw_frame(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    out.extend_from_slice(&ZSTD_MAGIC);
    // FHD: FCS_Field_Size flag = 2 (4 bytes), Single_Segment_Flag = 1.
    out.push(0xA0);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    if data.is_empty() {
        // One empty last block.
        out.extend_from_slice(&[0x01, 0x00, 0x00]);
        return out;
    }
    let mut chunks = data.chunks(RAW_BLOCK_MAX).peekable();
    while let Some(block) = chunks.next() {
        let last = chunks.peek().is_none() as u32;
        // Block_Header: bit 0 = Last_Block, bits 1-2 = type (0 = raw), bits 3.. = size.
        let hdr = last | ((block.len() as u32) << 3);
        out.extend_from_slice(&hdr.to_le_bytes()[..3]);
        out.extend_from_slice(block);
    }
    out
}

/// Compresses `data` as a concatenation of independent frames of `CHUNK_SIZE` bytes.
pub fn compress(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in data.chunks(CHUNK_SIZE) {
        out.extend_from_slice(&raw_frame(chunk));
    }
    out
}

/// Filename stored in the leading skippable frame, or empty (`zstd_header_check::get_filename`).
pub fn get_filename(data: &[u8]) -> String {
    if data.len() < 8 || u32::from_le_bytes(data[0..4].try_into().unwrap()) & 0xFFFF_FFF0 != SKIPPABLE_MAGIC {
        return String::new();
    }
    let size = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    if size == 0 || data.len() < 8 + size {
        return String::new();
    }
    let payload = &data[8..8 + size];
    if payload[0] == 0x01 {
        String::from_utf8_lossy(&payload[1..]).into_owned()
    } else {
        String::new()
    }
}

/// Decompresses a stream of zstd and skippable frames. Skippable frames are skipped.
pub fn decompress(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < data.len() {
        if data.len() - pos < 4 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "truncated frame"));
        }
        let magic = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
        if magic & 0xFFFF_FFF0 == SKIPPABLE_MAGIC {
            if data.len() - pos < 8 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "truncated skippable frame"));
            }
            let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
            pos += 8 + size;
            continue;
        }
        let mut cur = Cursor::new(&data[pos..]);
        let mut dec = ruzstd::decoding::StreamingDecoder::new(&mut cur)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        dec.read_to_end(&mut out)?;
        drop(dec);
        pos += cur.position() as usize;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(n: usize) -> Vec<u8> {
        (0..n).map(|i| ((i * 31 + 7) % 251) as u8).collect()
    }

    #[test]
    fn roundtrip_across_chunks_and_blocks() {
        for n in [0usize, 1, 100, CHUNK_SIZE, CHUNK_SIZE + 1, 3 * CHUNK_SIZE + 17, RAW_BLOCK_MAX + 5] {
            let data = sample(n);
            let packed = compress(&data);
            assert_eq!(decompress(&packed).unwrap(), data, "n={n}");
        }
    }

    #[test]
    fn header_and_pad_frames_match_zstd_layout() {
        let h = header_frame(b"a.txt");
        assert_eq!(&h[..4], &[0x50, 0x2A, 0x4D, 0x18]);
        assert_eq!(&h[4..8], &[6, 0, 0, 0]);
        assert_eq!(h[8], 0x01);
        assert_eq!(get_filename(&h), "a.txt");
        assert_eq!(pad_frame(3).len(), 9);
        assert_eq!(pad_frame(20).len(), 20);
    }

    #[test]
    fn header_frame_then_data_decodes_and_skips_header() {
        let mut stream = header_frame(b"name.bin");
        stream.extend_from_slice(&compress(&sample(5000)));
        assert_eq!(get_filename(&stream), "name.bin");
        assert_eq!(decompress(&stream).unwrap(), sample(5000));
    }
}

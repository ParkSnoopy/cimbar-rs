//! Plain-Rust core of the JS API (C++ `cimbar_js`): encode a file into RGBA frames, and decode RGBA frames
//! back into files. `js_bindings` wraps these types for wasm-bindgen. Nothing here depends on wasm, so the
//! logic is tested natively.
//!
//! Differences from C++ `cimbar_js`:
//! - No GLFW window and no rendering. Frames are returned as RGBA pixels, and the caller draws them.
//! - `CimbarEncoder` buffers the whole input before the first frame (C++ streams the compressor).
//! - Decoding takes RGBA pixels. Scan and extract run first, colour correction is 2 (the CLI default),
//!   and preprocessing is always on, as in C++ `cimbard_scan_extract_decode`.

use std::collections::HashMap;

use crate::cimb_translator::cell_positions::VecXy;
use crate::compression;
use crate::config::Config;
use crate::encoder::decoder::Decoder;
use crate::encoder::encoder::Encoder;
use crate::extractor::extractor::{Extractor, FAILURE};
use crate::fountain::decoder_sink::{DecoderSink, FrameResult};
use crate::fountain::metadata::Metadata;
use crate::fountain::EncoderStream;
use crate::mat::Mat;

/// C++ `cimbare_init_encode`'s starting encode id (`_encodeId = 109`).
const START_ENCODE_ID: u8 = 109;
/// Colour correction used for decoding (the CLI default).
const COLOR_CORRECTION: i32 = 2;

/// One encoded frame: `width * height` pixels, 4 bytes each (RGBA, alpha 255).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Frame {
    fn from_mat(m: &Mat) -> Frame {
        let mut rgba = Vec::with_capacity(m.cols * m.rows * 4);
        for px in m.data.chunks_exact(m.channels) {
            rgba.extend_from_slice(&px[..3]);
            rgba.push(255);
        }
        Frame { width: m.cols as u32, height: m.rows as u32, rgba }
    }
}

/// Converts RGBA pixels to the RGB `Mat` the decoder reads.
fn rgba_to_mat(rgba: &[u8], width: u32, height: u32) -> Result<Mat, String> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 {
        return Err("empty image".into());
    }
    if rgba.len() != w * h * 4 {
        return Err(format!("expected {} bytes of RGBA, got {}", w * h * 4, rgba.len()));
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in rgba.chunks_exact(4) {
        rgb.extend_from_slice(&px[..3]);
    }
    Ok(Mat::from_raw(w, h, 3, rgb))
}

/// C++ `cimbare_*` encode side.
pub struct CimbarEncoder {
    encode_id: u8,
    compression: i32,
    filename: String,
    input: Vec<u8>,
    encoder: Option<Encoder>,
    stream: Option<EncoderStream>,
    last_width: u32,
    last_height: u32,
}

impl Default for CimbarEncoder {
    fn default() -> Self {
        Self::new()
    }
}

impl CimbarEncoder {
    pub fn new() -> Self {
        CimbarEncoder {
            encode_id: START_ENCODE_ID,
            compression: Config::compression_level() as i32,
            filename: String::new(),
            input: Vec::new(),
            encoder: None,
            stream: None,
            last_width: 0,
            last_height: 0,
        }
    }

    /// C++ `cimbare_configure`. A `compression` outside 0..=22 keeps the mode's default level. Any stream in
    /// progress is dropped, so the caller must `begin` again.
    pub fn configure(&mut self, mode: i32, compression: i32) {
        self.compression = if (0..=22).contains(&compression) {
            compression
        } else {
            Config::compression_level() as i32
        };
        Config::update(mode);
        self.encoder = None;
        self.stream = None;
    }

    /// C++ `cimbare_init_encode`. A negative `encode_id` advances the id by one (wrapping at 255), as C++ does
    /// for each new file.
    pub fn begin(&mut self, filename: &str, encode_id: i32) {
        self.input.clear();
        self.encoder = None;
        self.stream = None;
        self.filename = filename.to_string();
        self.encode_id = if encode_id < 0 { self.encode_id.wrapping_add(1) } else { encode_id as u8 };
    }

    /// C++ `cimbare_encode`: adds input bytes to the file being encoded.
    pub fn append(&mut self, data: &[u8]) {
        self.input.extend_from_slice(data);
    }

    /// Ends the input and builds the fountain stream. Returns the number of input bytes.
    pub fn finish(&mut self) -> Result<usize, String> {
        if self.input.is_empty() {
            return Err("no input".into());
        }
        let mut enc = Encoder::new();
        enc.set_encode_id(self.encode_id);
        let stream = enc.create_fountain_encoder(&self.input, &self.filename, self.compression);
        self.encoder = Some(enc);
        self.stream = Some(stream);
        Ok(self.input.len())
    }

    /// C++ `cimbare_next_frame` + `cimbare_get_frame_buff`: the next fountain frame, as RGBA pixels.
    /// `color_balance` uses the colour-balance colour mode (C++ `color_mode + 0x100`).
    pub fn next_frame(&mut self, color_balance: bool) -> Result<Frame, String> {
        let (Some(enc), Some(stream)) = (self.encoder.as_mut(), self.stream.as_mut()) else {
            return Err("no stream: call finish() first".into());
        };
        let base = Config::color_mode();
        enc.set_color_mode(if color_balance { base + 0x100 } else { base });
        // an empty canvas asks for the mode's default image size (C++ `vec_xy{}`)
        let mat = enc.encode_next(stream, VecXy { x: 0, y: 0 }).ok_or("stream exhausted")?;
        let frame = Frame::from_mat(&mat);
        self.last_width = frame.width;
        self.last_height = frame.height;
        Ok(frame)
    }

    pub fn last_frame_size(&self) -> (u32, u32) {
        (self.last_width, self.last_height)
    }
}

/// C++ `cimbard_*` decode side.
pub struct CimbarDecoder {
    decoder: Decoder,
    sink: DecoderSink,
    /// Completed files, keyed by metadata id, holding the compressed bytes until read back.
    files: HashMap<u32, Vec<u8>>,
}

impl Default for CimbarDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl CimbarDecoder {
    pub fn new() -> Self {
        let chunk = Config::fountain_chunk_size(0) as usize;
        CimbarDecoder { decoder: Decoder::new(true, true), sink: DecoderSink::new(chunk, None), files: HashMap::new() }
    }

    /// C++ `cimbard_configure_decode`. Rebuilds the decoder, and the sink when the chunk size changes.
    pub fn configure(&mut self, mode: i32) {
        Config::update(mode);
        self.decoder = Decoder::new(true, true);
        let chunk = Config::fountain_chunk_size(0) as usize;
        if chunk != self.sink.chunk_size() {
            self.sink = DecoderSink::new(chunk, None);
            self.files.clear();
        }
    }

    /// C++ `cimbard_scan_extract_decode` + `cimbard_fountain_decode`: finds the code in one RGBA frame and
    /// feeds its packets to the sink. Returns the ids of files this frame completed (empty if none).
    pub fn decode_rgba(&mut self, rgba: &[u8], width: u32, height: u32) -> Result<Vec<u32>, String> {
        let img = rgba_to_mat(rgba, width, height)?;
        let mut out = Mat::new(0, 0, 3);
        let extractor = Extractor::new(0, VecXy { x: 0, y: 0 }, 0);
        if extractor.extract(&img, &mut out) == FAILURE {
            return Err("no code found in frame".into());
        }
        let (_, stored) = self.decoder.decode_fountain_stored(&out, &mut self.sink, true, COLOR_CORRECTION);
        Ok(self.collect(stored))
    }

    /// C++ `cimbard_fountain_decode`: feeds raw fountain packets (a multiple of the chunk size) to the sink.
    pub fn decode_packets(&mut self, packets: &[u8]) -> Result<Vec<u32>, String> {
        let chunk = self.sink.chunk_size();
        if packets.is_empty() || packets.len() % chunk != 0 {
            return Err(format!("packet bytes must be a non-zero multiple of {chunk}"));
        }
        let mut stored = Vec::new();
        for packet in packets.chunks_exact(chunk) {
            if let FrameResult::Stored(id) = self.sink.decode_frame(packet) {
                stored.push(id);
            }
        }
        Ok(self.collect(stored))
    }

    /// Takes the bytes of each newly completed file, so they can be read back after the stream is dropped.
    fn collect(&mut self, stored: Vec<u32>) -> Vec<u32> {
        let mut new = Vec::new();
        for id in stored {
            if self.files.contains_key(&id) {
                continue;
            }
            if let Some(bytes) = self.sink.recover(id) {
                self.files.insert(id, bytes);
                new.push(id);
            }
        }
        new
    }

    /// C++ `cimbard_get_filename`: the name from the zstd header, else `"{encode_id}.{size}"`.
    pub fn file_name(&self, id: u32) -> Option<String> {
        let bytes = self.files.get(&id)?;
        let header = compression::get_filename(bytes);
        if header.is_empty() {
            return Some(DecoderSink::filename_for(&Metadata::from_id(id)));
        }
        Some(header.rsplit('/').next().unwrap_or("").to_string())
    }

    /// C++ `cimbard_decompress_read`, all at once: the decompressed contents of a completed file.
    pub fn file_bytes(&self, id: u32) -> Result<Vec<u8>, String> {
        let bytes = self.files.get(&id).ok_or("unknown or unfinished file id")?;
        compression::decompress(bytes).map_err(|_| "file is not valid zstd".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LICENSE: &[u8] = include_bytes!("../LICENSE");

    /// Encode LICENSE to frames with the JS encoder, then decode the frames with the JS decoder until the file
    /// completes. The bytes must come back identical, with the zstd header's name.
    #[test]
    fn js_encode_then_decode_restores_file() {
        let mut enc = CimbarEncoder::new();
        enc.configure(68, 16);
        enc.begin("LICENSE", -1);
        enc.append(LICENSE);
        assert_eq!(enc.finish(), Ok(LICENSE.len()));

        let mut dec = CimbarDecoder::new();
        dec.configure(68);
        let mut done = None;
        for _ in 0..30 {
            let frame = enc.next_frame(false).unwrap();
            assert_eq!(frame.rgba.len(), (frame.width * frame.height * 4) as usize);
            let ids = dec.decode_rgba(&frame.rgba, frame.width, frame.height).unwrap();
            if let Some(&id) = ids.first() {
                done = Some(id);
                break;
            }
        }
        let id = done.expect("file did not complete in 30 frames");
        assert_eq!(dec.file_name(id).as_deref(), Some("LICENSE"));
        assert_eq!(dec.file_bytes(id).unwrap(), LICENSE);
    }

    #[test]
    fn begin_with_negative_id_advances_encode_id() {
        let mut enc = CimbarEncoder::new();
        enc.configure(68, 16);
        enc.begin("a", -1);
        assert_eq!(enc.encode_id, 110);
        enc.begin("b", 7);
        assert_eq!(enc.encode_id, 7);
    }

    #[test]
    fn finish_rejects_empty_input_and_next_frame_needs_finish() {
        let mut enc = CimbarEncoder::new();
        enc.configure(68, 16);
        enc.begin("x", -1);
        assert!(enc.finish().is_err());
        assert!(enc.next_frame(false).is_err());
    }

    #[test]
    fn decode_rejects_bad_dimensions_and_non_code_images() {
        let mut dec = CimbarDecoder::new();
        dec.configure(68);
        assert!(dec.decode_rgba(&[], 0, 0).is_err());
        assert!(dec.decode_rgba(&[0; 8], 2, 2).is_err());
        let blank = vec![255u8; 64 * 64 * 4];
        assert!(dec.decode_rgba(&blank, 64, 64).is_err());
        assert!(dec.decode_packets(&[0; 3]).is_err());
    }
}

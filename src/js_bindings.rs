//! wasm-bindgen wrappers over `js_api`. Built only for wasm32; the logic and its tests live in `js_api`.

use wasm_bindgen::prelude::*;

use crate::js_api::{CimbarDecoder as Dec, CimbarEncoder as Enc};

/// Encodes a file into RGBA frames. Call `configure`, `begin`, `append` (any number of times), `finish`,
/// then `next_frame` for each frame.
#[wasm_bindgen]
pub struct CimbarEncoder {
    inner: Enc,
}

#[wasm_bindgen]
impl CimbarEncoder {
    #[wasm_bindgen(constructor)]
    pub fn new() -> CimbarEncoder {
        CimbarEncoder { inner: Enc::new() }
    }

    pub fn configure(&mut self, mode: i32, compression: i32) {
        self.inner.configure(mode, compression);
    }

    pub fn begin(&mut self, filename: &str, encode_id: i32) {
        self.inner.begin(filename, encode_id);
    }

    pub fn append(&mut self, data: &[u8]) {
        self.inner.append(data);
    }

    /// Returns the input byte count.
    pub fn finish(&mut self) -> Result<usize, JsError> {
        self.inner.finish().map_err(|e| JsError::new(&e))
    }

    /// RGBA pixels of the next frame. Size is in `frame_width` and `frame_height`.
    pub fn next_frame(&mut self, color_balance: bool) -> Result<Vec<u8>, JsError> {
        self.inner
            .next_frame(color_balance)
            .map(|f| f.rgba)
            .map_err(|e| JsError::new(&e))
    }

    pub fn frame_width(&self) -> u32 {
        self.inner.last_frame_size().0
    }

    pub fn frame_height(&self) -> u32 {
        self.inner.last_frame_size().1
    }
}

impl Default for CimbarEncoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Decodes RGBA frames or raw fountain packets. Each completed file gets an id; read its name and bytes
/// with `file_name` and `file_bytes`.
#[wasm_bindgen]
pub struct CimbarDecoder {
    inner: Dec,
}

#[wasm_bindgen]
impl CimbarDecoder {
    #[wasm_bindgen(constructor)]
    pub fn new() -> CimbarDecoder {
        CimbarDecoder { inner: Dec::new() }
    }

    pub fn configure(&mut self, mode: i32) {
        self.inner.configure(mode);
    }

    /// Ids of the files this frame completed (usually empty).
    pub fn decode_rgba(&mut self, rgba: &[u8], width: u32, height: u32) -> Result<Vec<u32>, JsError> {
        self.inner.decode_rgba(rgba, width, height).map_err(|e| JsError::new(&e))
    }

    pub fn decode_packets(&mut self, packets: &[u8]) -> Result<Vec<u32>, JsError> {
        self.inner.decode_packets(packets).map_err(|e| JsError::new(&e))
    }

    pub fn file_name(&self, id: u32) -> Option<String> {
        self.inner.file_name(id)
    }

    pub fn file_bytes(&self, id: u32) -> Result<Vec<u8>, JsError> {
        self.inner.file_bytes(id).map_err(|e| JsError::new(&e))
    }
}

impl Default for CimbarDecoder {
    fn default() -> Self {
        Self::new()
    }
}

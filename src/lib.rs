//! Pure Rust port of libcimbar. Wire-compatible with the C++ and Python implementations.

pub mod mat;
pub mod imgio;
pub mod imgproc;
pub mod extractor;
pub mod wirehair;
pub mod fountain;
pub mod reed_solomon;
pub mod bit_file;
pub mod compression;
pub mod config;
pub mod image_hash;
pub mod chromatic_adaptation;
pub mod cimb_translator;
pub mod encoder;
pub mod js_api;
#[cfg(target_arch = "wasm32")]
pub mod js_bindings;

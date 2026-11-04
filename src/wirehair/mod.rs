//! Pure Rust port of Wirehair (catid/wirehair), byte-exact with the C++ library vendored in
//! `src/third_party_lib/wirehair`.
//!
//! Shortcut: decoding uses dense Gaussian elimination over all unknowns (O(n^3) in the block
//! count) instead of the C++ peel-first solver. Upgrade to peel-first before n reaches the
//! thousands, or before the WASM build handles large files.

mod codec;
mod tables;
mod tools;

pub use codec::{Decoder, Encoder, Error};

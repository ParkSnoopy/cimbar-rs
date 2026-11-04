# Pure Rust port: TODO

Goal: pure Rust libcimbar, wire-compatible with the C++ (`src/lib`, CLI tools) and the Python
implementation (https://github.com/sz3/cimbar). Core lib must also build for
`wasm32-unknown-unknown` and be usable as a JS dependency.

Interop bar: wire format. Fountain packets byte-exact with wirehair; encoded frames decode in
either decoder. Python `test/py` must pass against the Rust binaries with the same CLI flags.

Scope: core lib + CLI (`cimbar`, `cimbar_extract`, `build_image_assets`). GUI (GLFW) and the
`cimbar_js` WASM bindings come after the core is verified.

## Status legend

- [x] implemented and verified against the reference
- [~] implemented, not verified (or verified only partly)
- [ ] not started

## Milestones

### M0. Scaffolding
- [x] Cargo crate builds (`cargo check`), `lib.rs` declares every module
- [x] `src/mat.rs`: minimal 8-bit interleaved image type (stands in for `cv::Mat`)
- [x] C++ oracle: `cpp-dist/bin/cimbar`, `cimbar_extract` built under `~/.hermes/cache/scratch`
- [~] C++ oracle `cimbar_recv` install step failed (GUI target); not needed for M1-M4
- [x] Python reference venv (`reedsolo`, `zstandard`, etc.) under `~/.hermes/cache/scratch/ref/venv`
- [ ] Python reference `cimbar` run (`python -m cimbar.cimbar`) produces sample frames

### M1. Reed-Solomon (libcorrect equivalent)
- [x] `src/reed_solomon.rs`: encode, decode (BM + Chien + Forney), poly 0x187, fcr=1, gap=1
- [x] Encode byte-exact vs Python `reedsolo` on 15 cases (ec 30/33/35/36/40, block 155..216)
- [x] Unit tests: clean and `parity/2`-error decode
- [ ] Decode failure behaviour vs libcorrect on beyond-t errors (miscorrection parity) not checked
- [ ] Erasure decode (`correct_reed_solomon_decode_with_erasures`) not ported; check whether cimbar uses it

### M2. Fountain (wirehair)
- [x] Encoder/decoder ported (`src/wirehair/{codec,tools,tables}.rs`), byte-exact vs C++
- [x] `src/wirehair/mod.rs` API: `Encoder::new`, `encode`, `Decoder::new`, `feed`, `recover`
- [x] Golden vectors from C++ oracle: `tests/data/wirehair/golden.txt` (10 cases, repair ids incl.)
- [x] Rust encoder packets byte-identical to C++ `wirehair_encode` (golden test)
- [x] Decode C++ packets in Rust (random order, drops), golden test
- [x] Decode Rust packets in C++ (10 cases, ~70 packets each, shuffled, repairs) 
- [ ] Known gaps: dense Gaussian elimination O(n^3) (peel-first not ported);
      `wirehair_recover_block` and `InitializeEncoderFromDecoder` not ported;
      duplicate packets are ignored instead of C++ behaviour
- [ ] `src/lib/fountain/*` port: FountainMetadata header, encoder/decoder streams
- [ ] wasm32 build of the wirehair module

### M3. Bit I/O and compression
- [x] `src/bit_file.rs`: `BitBuffer` and `BitReader` byte-identical to C++ over 3,000 random ops
- [~] `BitMatrix` / `mat_to_bitbuffer`: ported, no C++ comparison yet (needs OpenCV oracle)
- [ ] `src/cimb_translator/standins.rs` has an old private BitBuffer/BitMatrix; replace with `bit_file` after M5
- [ ] `src/compression.rs`: zstd via `ruzstd`
- [ ] Skippable-frame filename header (`0x01` + filename, `ZSTD_writeSkippableFrame` format) matches C++
- [ ] Padding frame (`pad()`) matches C++
- [ ] Rust output decodable by C++ `zstd_decompressor` and Python `zstandard`
- [ ] Note: ruzstd output is weaker than libzstd level 16; record size tradeoff

### M4. Image layer
- [~] `src/imgproc.rs`: stub only. Need OpenCV replacements: cvtColor, adaptiveThreshold,
      threshold/Otsu, resize (INTER_LINEAR), GaussianBlur, filter2D, warpPerspective,
      getPerspectiveTransform, remap/initUndistortRectifyMap, mean, sum
- [~] `src/cimb_translator/pixel.rs`: rgb2gray, resize_linear, sharpen_filter2d, adaptive threshold, mean_rect (unverified)
- [ ] Per-function diff against OpenCV (max abs diff recorded)
- [ ] PNG load/save (`image` crate, png feature only)

### M5. Config, tiles, positions
- [~] `src/config.rs`: Conf and modes (B/68, Bu/66, Bm/67, legacy 4/8, 5x5, 5x5d) (unverified)
- [ ] Tile rendering (`bitmap/*.png` via `include_bytes!`, getTile/getColor) byte-identical to C++
- [~] `src/cimb_translator/cell.rs` (unverified)
- [ ] CellPositions, AdjacentCellFinder, CellDrift, FloodDecodePositions, LinearDecodePositions
- [ ] Interleave (`interleave`, `interleave_reverse`) matches Python `util/interleave.py` and C++

### M6. Extractor (deskew)
- [~] `src/extractor/mod.rs`: stub only
- [ ] Port Scanner, ScanState, EdgeScanState, Corners, Anchor, Geometry, Deskewer, Extractor
- [ ] Corners within 0.5 px of C++ on sample images
- [ ] Extracted image error < 1.0 gray level vs C++

### M7. Encoder and decoder
- [ ] CimbWriter / CimbEncoder: frame image byte-identical to C++ for fixed bits (per mode)
- [ ] CimbReader / CimbDecoder: decode C++-written frames, incl. blur, brightness, noise
- [ ] Color correction (`color_correction` 0/1/2) and sharpen path
- [~] `src/chromatic_adaptation.rs` (unverified)
- [~] `src/image_hash.rs`: average and fuzzy ahash ported; tests disabled (`#[cfg(any())]`)
      until `cimb_translator::common` (get_tile) exists
- [ ] Encoder/decoder stream glue (`reed_solomon_stream`, fountain stream, zstd stream)

### M8. CLI
- [~] `src/bin/cimbar.rs`: placeholder `fn main() {}`
- [ ] Options match C++ `cimbar.cpp`: `--encode`, `-i`, `-o`, `-m`, `-z`, `--color-correct`,
      `--no-deskew`, `--no-fountain`, `--undistort`, `--preprocess`, stdin input
- [ ] `cimbar_extract`, `build_image_assets` ports
- [ ] `cimbar_send` / `cimbar_recv` (GUI, GLFW): out of current scope

### M9. Verification and interop
- [ ] Rust encode -> C++ decode, and C++ encode -> Rust decode, for LICENSE-size and larger files
- [ ] Python `test/py/test_cimbar_cli.py` passes against Rust binaries (`dist/bin/cimbar`)
- [ ] Python reference decodes Rust-encoded frames and vice versa (where the Python impl supports the mode)
- [ ] Golden fixtures under `tests/data/` (< 1.5 MB total)

### M10. WASM
- [ ] Core lib builds for `wasm32-unknown-unknown` (no threads, no FFI, no SIMD intrinsics)
- [ ] JS-facing API (`wasm-bindgen` or plain exports) for encode and decode
- [ ] Smoke test: encode in wasm, decode in C++ or Rust native

## Known gaps and risks

- Wirehair is the critical path for default mode (`--encode` uses fountain). Nothing decodes
  default output until M2 is done.
- Several `src/` files come from an earlier parallel attempt and are unverified; treat them as
  drafts until their golden tests exist.
- Edition 2024 reserves `gen`. Use `gen_taps` or similar.
- Subagent budget: at most one bounded module at a time; the parent ports the rest.

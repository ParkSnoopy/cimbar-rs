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
- [ ] Known gaps: dense Gaussian elimination O(n^3) (peel-first not ported);
      `wirehair_recover_block` and `InitializeEncoderFromDecoder` not ported;
      duplicate packets are ignored instead of C++ behaviour
- [ ] wasm32 build of the wirehair module

### M2b. Fountain layer (`src/fountain/`)
- [~] Ported: `metadata.rs`, `FountainEncoder`/`FountainDecoder`, `EncoderStream`, `DecoderStream`
      (golden: 3 C++ stream cases, encoder bytes identical, decoder recovers with drops)
- [ ] `fountain_decoder_sink.h` (blocked on zstd decompress + file store, M3)
- [ ] `concurrent_fountain_decoder_sink.h` (uses threads; wasm has none, decide on port)
- [ ] C++ `src/lib/fountain/` kept until the sinks are ported (not 100% yet)

### M3. Bit I/O and compression
- [x] `BitMatrix` / `mat_to_bitbuffer` (`src/bit_file.rs`): byte-identical packing for 7 image sizes (incl. non-multiple-of-8
      tails) and `get` reads for 4 geometries, against C++ `bitmatrix.h` (`tests/data/bit_file/bitmatrix.txt`)
- [x] `src/cimb_translator/standins.rs` removed (draft BitBuffer/BitMatrix/FountainMetadata); users now import `bit_file`
- [x] `src/compression.rs`: zstd frames (raw blocks) + `ruzstd` decode; 3 unit tests pass
- [x] Skippable-frame filename header and padding match `ZSTD_writeSkippableFrame` layout (unit tests)
- [x] Rust output decoded by `zstd` CLI (libzstd 1.5.7) and Python `zstandard` 0.25, byte-equal
- [ ] C++ `zstd_compressor`/`zstd_decompressor` output not compared byte-for-byte (compressed bytes differ by design)
- [ ] Size tradeoff: raw blocks are uncompressed (no ratio); a real compressor is needed for size parity

### M4. Image layer
- [x] `src/imgproc.rs`: rgb2gray, resize_linear, sharpen_filter2d, adaptive_threshold_mean, mean_rect
- [x] `src/cimb_translator/pixel.rs` now re-exports imgproc (single implementation)
- [x] Diff vs OpenCV 4.10 (`tests/data/imgproc/opencv_ops.txt`, golden test):
      rgb2gray exact, filter2D exact, adaptiveThreshold (blocks 3/7/9/11) exact, mean exact (<1e-9),
      resize_linear max abs diff 1 gray level (about 2% of pixels on 80x60 upscale; cause not found)
- [x] `get_perspective_transform`: matches OpenCV homography to 4e-9 (float32 corner inputs)
- [x] `warp_perspective_linear`: INTER_LINEAR with 1/32-px quantization, BORDER_CONSTANT 0;
      golden (2 quads, 30x20 and 40x25) within ±1 gray level
- [x] `otsu_threshold` (THRESH_BINARY|OTSU): threshold and binary image exact vs OpenCV
- [x] `gaussian_blur` (sigma auto, fixed tables k<=7, REFLECT_101): k=3,5,7,9 within ±1 gray level
- [x] `init_undistort_rectify_map` (k1,k2,p1,p2,k3; R=I, newCamera=camera): map samples within 1e-3 px
- [x] `remap_linear` (float maps, shares `sample_bilinear` with warp): ±1 gray level vs OpenCV, 3 k1 values
- [x] transpose/invert(SVD) used only by color correction: covered by `chromatic_adaptation` pseudo-inverse
- [x] `cv::sum` appears only in C++ tests (not ported; not needed by the library)
- [x] PNG load/save: `src/imgio.rs` (`image` crate, png feature). Cross-checked with OpenCV 4.10 in
      both directions (Rust-written PNG read by `cv::imread`, OpenCV-written PNG read by Rust): identical pixels
- [ ] JPEG input: `image` jpeg feature is enabled but not verified against `cv::imread` JPEG

### M5. Config, tiles, positions
- [x] `src/config.rs`: all 5 Conf structs match C++ field-by-field (script over GridConf.h); modes
      4/8/66/67/68 derived values (bits, padding, total cells, capacity, chunks, chunk size, color mode)
      match the C++ build exactly (`matches_cpp_derived_values`)
- [x] Tile rendering: `src/cimb_translator/bitmaps.rs` embeds the 28 PNGs (byte-identical to the base91
      table in `bitmaps.h`, checked with the C++ decoder). `common.rs` ports getColor/getBgColor/load_img/getTile.
      Verified via C++ `averageHashTest` expectations (`image_hash` 5 tests pass)
- [x] `src/cimb_translator/cell_drift.rs` (CellDrift): updateDrift clamp, DRIFT_PAIRS order, and
      calculate_cooldown checked exhaustively against C++ (2,304 cases, `tests/data/cimb_translator/cooldown.txt`)
- [x] `image_hash` bitExtractor and fuzzy Mat-input tests enabled (18 pass)
- [x] `image_hash` BitMatrix tests (`bitmatrix_case`) enabled on `bit_file::BitMatrix` (21 image_hash tests pass)
- [x] `src/cimb_translator/cell.rs` (Cell): mean_rgb (skip and full) matches C++ `Cell.h` on 12 windows
      (`tests/data/cimb_translator/cell.txt`). mean_grayscale matches for origin, full-height windows only.
      Known C++ UB not reproduced: windows that are not at the origin or not full-height make
      `mean_grayscale` read past the image end; `mean_rgb` reads out of bounds for windows that exceed
      the image. Rust counts out-of-bounds pixels as 0. Verified: mean_grayscale callers use only
      `Cell(gray)` (average_hash.h). Not yet checked: whether mean_rgb callers (CimbReader.cpp:217,
      CimbDecoder.cpp:210) always pass in-bounds windows.
      The cols==0 non-continuous fallback is not ported (Mats are always continuous here).
- [x] Interleave (`src/cimb_translator/interleave.rs`): interleave_indices, interleave_reverse, interleave.
      Matches C++ over 150 (size, chunks, partitions) cases by FNV hash; the same indices also match
      Python `cimbar/util/interleave.py` (150 cases checked). Non-divisible partitions: C++ can index past
      the end; Rust panics instead (not reproduced).
- [x] CellPositions (`src/cimb_translator/cell_positions.rs`): compute_linear, compute, cursor API.
      Origins match C++ by hash for 4 configs (linear and interleaved), plus first and last cell.
- [x] AdjacentCellFinder (`src/cimb_translator/adjacent_cell_finder.rs`): all 20 C++ `AdjacentCellFinderTest`
      expectations pass; neighbour map for all cells matches C++ by hash for 4 layouts.
      Out-of-range index reads return -1 (C++ reads past the end; not reproduced).
- [x] FloodDecodePositions (`src/cimb_translator/flood_decode_positions.rs`): seeds, next/update, horizon and
      vertical look-ahead. The `std::priority_queue` is reproduced with libstdc++'s push/pop/adjust heap, so tie
      order matches. Verified: C++ `FloodDecodePositionsTest` seed set; full traversal hash for 3 layouts under a
      deterministic error/drift rule (`tests/data/cimb_translator/flood.txt`). `reset()` is only called from the
      constructor in C++, so the Rust reset clears state (no append).
- [x] LinearDecodePositions (`src/cimb_translator/linear_decode_positions.rs`): next/update/drift carry-over.
      C++ `LinearDecodePositionsTest` count and order pass; traversal hash with drift updates matches C++ for 3 layouts
      (`tests/data/cimb_translator/linear.txt`).
- [x] mean_rgb caller windows (CimbReader.cpp:213: origin+1, cell_size-2) lie inside the image for all five conf
      variants at zero grid padding (`reader_windows_stay_inside_image`), so the out-of-bounds case above is not reached.
- [x] M5 complete (config, tiles, cell, positions, interleave, cell drift, decode orders).

### M6. Extractor (deskew)
- [x] `extractor/point.rs` (Point<V>, NONE sentinel, truncating conversions): unit tests
- [x] `extractor/corners.rs` (Corners, all(), is_granular_scale): CornersTest/testSimple and granular-scale unit tests
- [x] `extractor/midpoints.rs` + `extractor/geometry.rs` (line_intersection, calculate_midpoints): C++ CornersTest
      midpoint expectations plus 300 random quads, compared bit-for-bit (`tests/data/extractor/midpoints.txt`)
- [x] `extractor/anchor.rs` (Anchor: merge, centre, ranges, size, is_mergeable, operator<) and
      `Corners::from_anchors`: all 40 anchor field sets, 780 pairwise merge/mergeable/order results match C++
      (`tests/data/extractor/anchor_scan.txt`)
- [x] `extractor/scan_state.rs` (ScanState_114, ScanState_122) and `extractor/edge_scan_state.rs`: match C++ on 24
      bit streams (72 scanner runs, 8143 + 1034 + 1037 hits, hashed per hit). The C++ ScanStateTest sequence passes.
- [x] `extractor/scanner.rs` binary-image part of Scanner: scan_horizontal/vertical/diagonal, t1–t4 scans,
      on_t1_scan, add_bottom_right_corner, filter_candidates, sort_top_to_bottom, deduplicate_candidates,
      chase_edge, find_edge, scan_edges, nextPowerOfTwoPlusOne. Verified against C++ on 64 synthetic binary images
      (`tests/data/extractor/scanner.txt`): scan, dedup, filter, sort on all; scan_edges on 5 images.
      Gap: scan_edges is only exercised with NONE results (no real edge found in the synthetic set). Its
      positive path is not verified yet; it needs real photographed samples (see M6 criteria).
      Deviations: out-of-image test_pixel reads inactive; scan step 0 clamped to 1 (C++ loops forever).
      Stable sort used for filter (C++ std::sort is stable for n <= 16, unstable above).
- [x] Scanner preprocessing and entry points: `preprocess_image` (gray, GaussianBlur, Otsu or adaptive C=-10),
      `Scanner::new(img, fast, dark, skip)`, `will_it_scan`. Verified on 32 colour images against C++
      (`tests/data/extractor/preprocess.txt`): gray, blur, Otsu output, adaptive output, scan, will_it_scan.
      Fix made along the way: `gaussian_blur` k <= 7 now uses OpenCV's integer path (bit-exact); previously
      float, which was ±1 off. `adaptive_threshold_mean_c` added (C argument); verified on 27 OpenCV cases
      (`tests/data/imgproc/adaptive_threshold.txt`).
      Gap: synthetic adaptive output is dense (blurred noise above block mean + 10), so the adaptive path finds
      0-1 anchors on most images. Its anchor-finding value is covered by the output match, not by detection.
- [x] `extractor/deskewer.rs` (Deskewer::deskew: perspective transform + warp, output padding) and
      `extractor/extractor.rs` (Extractor::extract: FAILURE/SUCCESS/NEEDS_SHARPEN). Verified on 40 synthetic
      colour images (`tests/data/extractor/extract.txt`): 23 reach four anchors (15 SUCCESS, 8 NEEDS_SHARPEN),
      17 FAILURE. Corners exact; output size and return code exact; samples within ±1 gray level.
- [x] `extractor/distortion.rs` (DistortionParameters as Option, SimpleCameraCalibration maths and
      naive_radial_undistort) verified bit for bit on 200 corner/midpoint/edge sets, 12 camera matrices, and the
      target ratio (`tests/data/extractor/distortion.txt`).
- [x] `extractor/undistort.rs` (Undistort, non-generic: fixed to SimpleCameraCalibration). Composes verified parts
      (init_undistort_rectify_map, remap_linear); no separate golden.
- [ ] DeskewerPlus, ExtractorPlus: file read/write wrappers (cv::imread / imwrite, BGR<->RGB). Port with the CLI
      (M8) on top of imgio::decode_rgb / encode_png; the core logic they call is done.
- [ ] Coverage gap (edge positive path): `Scanner::scan_edges` finds no edge on any synthetic image (all
      NONE, see scanner.txt). So `SimpleCameraCalibration::scan` and the `--undistort` path are not exercised
      end to end. The maths is verified with injected inputs. Needs real photographs to close.
- [ ] Corners within 0.5 px of C++ on sample images (no real photo in repo; synthetic corners are exact)
- [ ] Extracted image error < 1.0 gray level vs C++ (synthetic: ±1 for the warp, as for imgproc)

### M7. Encoder and decoder
- [ ] CimbWriter / CimbEncoder: frame image byte-identical to C++ for fixed bits (per mode)
- [ ] CimbReader / CimbDecoder: decode C++-written frames, incl. blur, brightness, noise
- [ ] Color correction (`color_correction` 0/1/2) and sharpen path
- [x] `src/chromatic_adaptation.rs`: bradford/von_kries match C++ values; Moore-Penrose and
      adaptation matrix pass the C++ `color_correctionTest` expectations (1e-4 tolerance, f64 SVD
      vs C++ float SVD)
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

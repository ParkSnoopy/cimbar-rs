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
- [x] `fountain_decoder_sink.h` → `src/fountain/decoder_sink.rs` (`DecoderSink`, `write_on_store`,
      `decompress_on_store`). Verified: 6 cases of level-0 packets, every return code, store event and count
      match C++ (`tests/data/fountain/sink.txt`). Level 16 verified both ways: Rust encoder → C++ sink
      (restores `LICENSE.txt` byte for byte), and C++ libzstd encoder → Rust sink (`ruzstd` reads it).
      Gap: the no-callback `recover(id)` path is covered by reading the code only, not by a golden.
- [ ] `concurrent_fountain_decoder_sink.h` (uses threads; wasm has none, decide on port)
- [ ] C++ `src/lib/fountain/` kept until the sinks are ported (not 100% yet)

### M3. Bit I/O and compression
- [x] `BitMatrix` / `mat_to_bitbuffer` (`src/bit_file.rs`): byte-identical packing for 7 image sizes (incl. non-multiple-of-8
      tails) and `get` reads for 4 geometries, against C++ `bitmatrix.h` (`tests/data/bit_file/bitmatrix.txt`)
- [x] `src/cimb_translator/standins.rs` removed (draft BitBuffer/BitMatrix/FountainMetadata); users now import `bit_file`
- [x] `src/compression.rs`: zstd frames (raw blocks) + `ruzstd` decode; 3 unit tests pass
- [x] Skippable-frame filename header and padding match `ZSTD_writeSkippableFrame` layout (unit tests)
- [x] Rust output decoded by `zstd` CLI (libzstd 1.5.7) and Python `zstandard` 0.25, byte-equal
- [x] zstd interop both directions: C++ libzstd frames decode in Rust (`ruzstd`), Rust raw-block frames decode in C++ libzstd (via the fountain sink, see M2b).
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
- [x] ExtractorPlus: `extractor/extractor_plus.rs` `extract_file` (read file, extract, write by extension; output
      is the input on FAILURE, as in C++). Verified against C++ `ExtractorPlus::extract(read, write)` on 6 inputs
      (clean, brightness, noise, blur, 700 px downscale, blank): same result code and identical decoded pixels.
- [~] DeskewerPlus (file `deskew` + `save`): not ported. The only C++ user is `extractor/test/DeskewerTest.cpp`;
      no CLI path calls it. The Rust `Deskewer` itself is covered by the extract golden.
- [ ] Coverage gap (edge positive path): `Scanner::scan_edges` finds no edge on any synthetic image (all
      NONE, see scanner.txt). So `SimpleCameraCalibration::scan` and the `--undistort` path are not exercised
      end to end. The maths is verified with injected inputs. Needs real photographs to close.
- [~] Real photos (sz3/cimbar-samples, cloned to `~/.hermes/cache/scratch/ref/samples-repo`): mode B `b/ex2434.jpg`,
      `b/scan2434.jpg` and mode 4C `6bit/4_30_802.jpg`, `6bit/4_30_f0_*.jpg` etc. Rust `--no-fountain` with deskew
      gives the same bytes as the clean frame: ex2434 0 bit diff (7500 B), 4_30_802 0 bit diff, all with
      preprocess 0, 1 and -1. Without deskew, 4_30_802 yields no data (all zeros). `b/ex380.jpg` is a hard
      sample: Rust and Python (default ECC) produce identical bytes, both with 2439 B differing from clean.
      Still open: the C++ corner and pixel comparison on these photos (C++ oracle rebuild is blocked, see below),
      and fountain decode of the 4C photo set (`6bit/4_30_f*.jpg`, 6 frames; not finished).
- [ ] Corners within 0.5 px of C++ on sample images (C++ oracle not rebuilt: scratch `obj/` cleanup needs approval)
- [ ] Extracted image error < 1.0 gray level vs C++ (C++ oracle not rebuilt; the Rust-side bit results above are exact)

### M7. Encoder and decoder
- [x] CimbWriter / CimbEncoder (`cimb_translator/cimb_writer.rs`, `cimb_encoder.rs`): frame bytes identical to
      C++ for 12 cases (modes 4/8/66/67/68, colour modes 0/1/0x101, both polarities, canvas sizes 1040x1040 and
      1040x1080), plus the three C++ CimbWriterTest hashes.
- [x] `encoder/encoder.rs` `Encoder::encode_next` (coupled path for legacy modes 4/8, striped path for 66/67/68)
      and `encoder/reed_solomon_stream.rs` (encode side, `ByteStream` with istream EOF state). Verified frame
      by frame against C++ (`tests/data/encoder/frames.txt`): 18 streams, 51 frames, including multi-block
      inputs and partial-block carry-over for 3-bit colour reads. Source: `oracle_encoder.cpp` linked against
      libcorrect RS and the wirehair C++ from commit 11be10e^ (header-only fountain path, not exercised).
      The file-level drivers are in `encoder_plus.rs` (fountain: `encode_fountain`; plain: `encode_plain`).
- [x] CimbDecoder / CimbReader (`cimb_translator/cimb_decoder.rs`, `cimb_reader.rs`): symbol and colour
      read, cell order and drift identical to C++ `CimbReader::read` on 12 writer frames, with sharpen on/off
      and colour correction 0/1 (48 combos, `tests/data/cimb_translator/reader_frames.txt`). Gaps: the `cv::Mat`
      overload of `decode_symbol` is not ported. Degraded frames (brightness, noise, blur) are checked end to end
      in the next M7 item.
- [x] Colour correction `color_correction == 2` (fountain-header CCM: `init_ccm`, `update_metadata`): LICENSE
      round trip for cc 0/1/2 (unit test), and the wasm frame degraded with brightness (x0.75 +40), Gaussian noise
      (sigma 10) and blur (3x3, sigma 0.8) decodes to identical bytes in both the Rust CLI and the C++ oracle.
      Limit: one frame per case; the degraded set is small and not a rate measurement.
- [x] Sharpen path (`sharpen_filter2d` + block 7) and colour correction 1 (von Kries from anchor whites)
      verified in the reader golden above.
- [x] `src/chromatic_adaptation.rs`: bradford/von_kries match C++ values; Moore-Penrose and
      adaptation matrix pass the C++ `color_correctionTest` expectations (1e-4 tolerance, f64 SVD
      vs C++ float SVD)
- [x] `src/image_hash.rs`: average and fuzzy ahash ported; tests active
- [x] `Encoder::create_fountain_encoder` and `encode_next` over a fountain stream (`ByteSource` trait,
      implemented for `ByteStream` and `EncoderStream`). Verified at compression level 0: 7 cases, 12 frames
      each, byte-identical to C++ (`tests/data/encoder/fountain_frames.txt`, incl. 0-frame case for a 300-byte
      input). Gap: level 16 (zstd header + frames + padding) is built from `compression.rs` but its output is
      not yet checked with `zstd -d`, and its size differs from libzstd by design.

### M8. CLI
- [x] `src/bin/cimbar.rs` and `src/bin/cimbar_extract.rs`: argument parsing with `clap` (derive). Same flags and
      short names as the C++ cxxopts tools; bare arguments are inputs; `-h` is clap's help (stdout, exit 0; the text
      differs from cxxopts); a bad option exits 2. Also mode mapping, stdin filenames, the plain and fountain encode
      branches, and the decode branch (fountain and
      `--no-fountain`, `--preprocess`, `--color-correct`, `--no-deskew`, `--undistort`, `--color-correction-file`).
      Remaining: none of the decode options; `cimbar_extract` is done and `build_image_assets` is N/A (see below).
- [x] `encoder/decoder.rs` `Decoder::decode` / `decode_fountain` (C++ `Decoder.h`): symbol and colour
      passes, reed-solomon blocks with bad-chunk marks, `aligned_stream` port, colour correction 0/1/2
      (`CimbReader::init_ccm`, `ColorHeader::update_metadata`). Verified: LICENSE round trip through the
      Rust encoder for cc 0, 1 and 2 (unit test), and the CLI decodes 4 encoded frames to a byte-identical
      LICENSE (`--no-deskew`).
- [x] `test/py` `roundtrip_oneshot` / `roundtrip_stdin` pass against the Rust binary (run from a scratch copy
      of `test/py` with `dist/bin/cimbar` linked to `target/debug/cimbar`). The fix was compression: raw-block
      zstd gave 16,727 B (4 frames); `structured-zstd` level 16 gives 5,139 B (one frame, like libzstd's 5,143).
      Checked both ways: C++ libzstd decodes the new frames through the fountain sink (LICENSE byte-identical),
      and C++ libzstd output decodes in Rust (`ruzstd`).
- [x] Decode `--undistort` wired to `Undistort::new().undistort` (C++ `err |= 1`, decode continues). Unverified on
      real distorted photos: the synthetic frame gives no distortion parameters (exit 1, bit 1, LICENSE still decodes).
- [x] `--color-correction-file` (C++ `DecoderPlus::load_ccm` / `save_ccm`): the file is 36 bytes (3x3 f32,
      row-major, little-endian). The C++ order is kept: load only on `--no-fountain`, save only on the fountain path
      after decoding, and nothing is saved when no matrix is active. Verified: the CCM the Rust CLI saves from
      `wasm_0.png` (with deskew) matches a C++ `DecoderPlus::save_ccm` run on the same frame to 6e-7. Loading is
      covered by a unit test only (no C++ file fed back into a plain decode).
- [ ] `zstd`: `ruzstd` still decodes, `structured-zstd` encodes. Consolidating on one crate is a later choice.
- [x] Colour correction 2 CCM vs C++: the same least-squares inputs (5 samples: 4 colour classes plus white)
      give identical colour averages and a matrix within 6e-7 (`--no-deskew` and deskew paths). Ordering differs
      (BTreeMap vs unordered_map) but the fit does not depend on row order. An earlier 0.13 gap came from my
      oracle skipping extraction, not from the port.
- [x] `encoder/encoder_plus.rs` `Encoder::encode_fountain` (on-frame form): frame count and every RGB frame
      match C++ at compression level 0 (LICENSE, mode 68, encode id 109, redundancy 1.2;
      `tests/data/encoder/encplus.txt`). Level 16 is not compared byte for byte (see the test doc).
- [x] CLI encode smoke: `cimbar --encode -i LICENSE -o <prefix>` writes `<prefix>_0..3.png`, each 1024x1024
      RGB PNG (330 KB, above the `test/py` 30 KB bar). Frame bytes not compared to a C++ CLI run: no C++
      `cimbar` binary is built right now (wirehair tree was removed).
- [x] Options wired: decode path (`-i` images, `-o` directory, `--no-deskew`, `--undistort`, `--preprocess`,
      `--color-correct`, `--color-correction-file`).
- [x] `--no-fountain` encode: `Encoder::encode_plain` (C++ `EncoderPlus::encode`). LICENSE gives 3 frames,
      pixel-identical to C++ (`tests/data/encoder/plain.txt`). Decoding frames 0 and 1 gives the exact bytes.
      Known tail loss, same in C++: frame 2's last RS block (102 bytes of real data) does not decode, because the
      short codeword is followed by stale buffer bytes. Not fixed: changing it would break wire compatibility.
- [x] `--no-fountain` decode: Rust and C++ both decode the plain frames the same way (frame 2 tail loss included).
- [x] `ExtractorPlus` (see M6) and `DeskewerPlus` (not ported, C++ test-only; see M6).
- [x] `cimbar_extract` (`src/bin/cimbar_extract.rs`): `-i/-o/-m`, positional `<in> <out>`, `-h`; mode mapping
      (4C, Bu, Bm, default B); exit 1 when no anchors are found (output still written, as the input). Checked
      against the C++ extractor on the same 6 inputs above. Differences: a write error exits 1 with a message
      (C++ ignores `imwrite` failure); JPEG output uses the `image` crate encoder at quality 95, so JPEG bytes differ
      from OpenCV's.
- [~] `build_image_assets` (C++ generator for `bitmaps.h`, base91 of the tile and anchor PNGs): not ported. The
      Rust build embeds the PNG bytes with `include_bytes!` (byte-identical to the C++ table, all 28 tiles), so the
      generator has no Rust consumer. Decision for the user: port it only if a C++ header must still be generated.
- [ ] `cimbar_send` / `cimbar_recv` (GUI, GLFW): out of current scope

### M9. Verification and interop
- [x] Rust encode -> C++ decode, and C++ encode -> Rust decode, byte-identical, mode 68, level 16:
      LICENSE (16.7 KB, 1 frame), text (155 KB, 10 frames), random binary (100 KB, 24 frames). C++ side is a
      scratch oracle linking the C++ `Decoder`/`EncoderPlus` (the `cimbar` CMake build is still broken).
      Rust CLI deskew path (no `--no-deskew`) also decodes the LICENSE frame. Scratch only, not committed.
- [x] Python `test/py/test_cimbar_cli.py` passes against Rust binaries (`dist/bin/cimbar`): 2/2 (scratch copy).
- [x] Python reference (sz3/cimbar, `ref/cimbar-py` at HEAD, pywirehair from GitHub) interop, both ways:
      - Rust fountain frames (LICENSE, 1 frame) -> Python fountain decode (`--deskew=0`, default colour
        correction 2): byte-identical LICENSE.
      - Python fountain frames (LICENSE, 2 frames) -> Rust decode: byte-identical content. Name differs
        (`108.5217`, id.size) because the Python encoder writes no filename header. Gap: name-header
        parity with Python is unverified.
      - Python plain frame (3,000 B, `-m B`) -> Rust decode: first 3,000 bytes identical.
      - Python self-decode of its own plain frame fails at cells 5890 and 6045 (Python-side issue with this
        config, not checked further).
- [x] Golden fixtures under `tests/data/` (< 1.5 MB total): 359 KB of data files (`du` reports 444K on disk).

### M10. WASM
- [x] Core lib builds for `wasm32-unknown-unknown` (no threads, no FFI, no SIMD intrinsics); 0 warnings.
- [x] JS-facing API: `src/js_api.rs` (plain Rust, native-tested) and `src/js_bindings.rs` (wasm-bindgen 0.2.130,
      wasm32 only). Encoder: `configure`, `begin`, `append`, `finish`, `next_frame` (RGBA), `frame_width/height`.
      Decoder: `configure`, `decode_rgba` (returns completed file ids), `decode_packets`, `file_name`, `file_bytes`.
      Differences from C++ `cimbar_js`: no GLFW window or rendering, and the encoder buffers the whole input.
- [x] Smoke test: `wasm-bindgen --target nodejs` build, Node 24 encodes LICENSE to a 1024x1024 frame and decodes it
      back to identical bytes and name. The same wasm frame decodes byte-identical in the Rust CLI and in the
      C++ decoder oracle (PNG via OpenCV). Scratch only, not committed.
- [ ] Browser check (canvas, `cimbar_recv` camera path): not run, no browser test in this session.

## Known gaps and risks

- Wirehair is the critical path for default mode (`--encode` uses fountain). Nothing decodes
  default output until M2 is done.
- Several `src/` files come from an earlier parallel attempt and are unverified; treat them as
  drafts until their golden tests exist.
- Edition 2024 reserves `gen`. Use `gen_taps` or similar.
- Subagent budget: at most one bounded module at a time; the parent ports the rest.

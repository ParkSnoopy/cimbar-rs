//! `cimbar` command line, port of src/exe/cimbar/cimbar.cpp.
//!
//! Encoding writes `<prefix>_<n>.png` frames, fountain by default or plain with `--no-fountain`.
//! Decoding reads frames and writes the recovered files under the output directory.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

use cimbar_rs::cimb_translator::cell_positions::VecXy;
use cimbar_rs::config::Config;
use cimbar_rs::encoder::decoder::Decoder;
use cimbar_rs::encoder::encoder::Encoder;
use cimbar_rs::extractor::extractor::{Extractor, FAILURE, NEEDS_SHARPEN};
use cimbar_rs::extractor::undistort::Undistort;
use cimbar_rs::fountain::decoder_sink::{decompress_on_store, write_on_store, DecoderSink};
use cimbar_rs::imgio::{decode_rgb, encode_png};
use cimbar_rs::mat::Mat;

/// Encode id the CLI stamps into every fountain header (`set_encode_id(109)` in cimbar.cpp).
const ENCODE_ID: u8 = 109;
/// Redundancy for the output-prefix form of `encode_fountain` (its default in EncoderPlus.h).
const REDUNDANCY: f64 = 1.2;

/// Command-line options, the same names and short flags as cimbar.cpp (cxxopts).
#[derive(Parser, Debug)]
#[command(name = "cimbar", about = "cimbar encoder/decoder: Demonstration program for cimbar codes")]
struct Args {
    /// Run the encoder!
    #[arg(short = 'n', long)]
    encode: bool,

    /// Encoded pngs/jpgs/etc (for decode), or file to encode (repeatable)
    #[arg(short = 'i', long = "in", value_name = "FILE")]
    input: Vec<String>,

    /// Input files, same as `-i`
    #[arg(value_name = "IN")]
    positional: Vec<String>,

    /// Output file prefix (encoding) or directory (decoding)
    #[arg(short, long, value_name = "PATH")]
    out: Option<String>,

    /// Select a cimbar mode: B (default), Bm, Bu, 4C, 8C
    #[arg(short, long, value_name = "MODE", default_value = "B")]
    mode: String,

    /// Compression level. 0 == no compression. [default: 16]
    #[arg(short = 'z', long, value_name = "LEVEL")]
    compression: Option<i32>,

    /// 2 == full (fountain mode only). 1 == simple. 0 == off.
    #[arg(long, value_name = "N", default_value_t = 2)]
    color_correct: i32,

    /// Debug: save or load the colour correction matrix
    #[arg(long, value_name = "FILE")]
    color_correction_file: Option<String>,

    /// Skip the deskew step
    #[arg(long)]
    no_deskew: bool,

    /// Disable fountain encode/decode (also disables compression)
    #[arg(long)]
    no_fountain: bool,

    /// Attempt undistort step
    #[arg(long)]
    undistort: bool,

    /// Sharpen filter: 1 == on, 0 == off, -1 == guess
    #[arg(long, value_name = "N", default_value_t = -1, allow_negative_numbers = true)]
    preprocess: i32,
}

/// Maps `-m` to a conf, as cimbar.cpp does. Unknown names fall back to mode 68 (B).
fn config_mode(mode: &str) -> i32 {
    match mode {
        "4" | "4c" | "4C" => 4,
        "8c" | "8C" => 8,
        "Bu" | "BU" => 66,
        "Bm" | "BM" => 67,
        _ => 68,
    }
}

/// Reads filenames from stdin, one per line (`StdinLineReader`).
fn stdin_filenames() -> Vec<String> {
    eprintln!("Enter input filenames:");
    io::stdin().lock().lines().map_while(Result::ok).collect()
}

/// Writes one frame as `<out>_<i>.png`. Returns `false` on failure, which stops the encode.
fn write_frame(out: &str, frame: &Mat, i: u32) -> bool {
    let path = format!("{out}_{i}.png");
    let written = encode_png(frame).and_then(|png| std::fs::write(&path, png).map_err(|e| e.to_string()));
    match written {
        Ok(()) => true,
        Err(e) => {
            eprintln!("cannot write {path}: {e}");
            false
        }
    }
}

fn run_encode(files: &[String], out: &str, compression_level: i32, no_fountain: bool) -> Result<(), String> {
    let mut enc = Encoder::new();
    enc.set_encode_id(ENCODE_ID);
    for f in files.iter().filter(|f| !f.is_empty()) {
        let data = std::fs::read(f).map_err(|e| format!("cannot read {f}: {e}"))?;
        if no_fountain {
            enc.encode_plain(&data, |frame, i| write_frame(out, frame, i));
        } else {
            enc.encode_fountain(&data, f, compression_level, REDUNDANCY, |frame, i| write_frame(out, frame, i));
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = Args::parse();

    let out = args.out.clone().unwrap_or_else(|| {
        std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default()
    });
    eprintln!("Output files will appear in {out}");

    // `-i` and bare arguments name the same list; with neither, filenames come from stdin
    let inputs: Vec<String> = args.input.iter().chain(&args.positional).cloned().collect();
    let files = if inputs.is_empty() { stdin_filenames() } else { inputs };

    Config::update(config_mode(&args.mode));
    let compression = args.compression.unwrap_or(Config::compression_level() as i32);

    if args.encode {
        return match run_encode(&files, &out, compression, args.no_fountain) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }

    let preprocess = args.preprocess;
    let color_correct = args.color_correct;
    let mut dec = Decoder::new(true, true);

    let result = if args.no_fountain {
        // C++ loads the matrix only on this path, and never saves it (the early return skips the save)
        if let Some(path) = &args.color_correction_file {
            if let Ok(data) = std::fs::read(path) {
                dec.load_ccm(&data);
            }
        }
        // a single output file, shared by every input, as in C++ (`std::ofstream f(outpath)`)
        let mut f = match std::fs::File::create(&out) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("cannot create {out}: {e}");
                return ExitCode::FAILURE;
            }
        };
        decode_files(&files, args.no_deskew, args.undistort, preprocess, color_correct, |img, pre, cc| {
            let mut buf = Vec::new();
            let n = dec.decode(img, &mut buf, pre, cc);
            if f.write_all(&buf).is_err() {
                eprintln!("cannot write {out}");
            }
            n
        })
    } else {
        // fountain frames: one sink for every input, storing files under the output directory
        let chunk = Config::fountain_chunk_size(0) as usize;
        let on_store = if compression <= 0 {
            write_on_store(PathBuf::from(&out), true)
        } else {
            decompress_on_store(PathBuf::from(&out), true)
        };
        let mut sink = DecoderSink::new(chunk, Some(on_store));
        decode_files(&files, args.no_deskew, args.undistort, preprocess, color_correct, |img, pre, cc| {
            dec.decode_fountain(img, &mut sink, pre, cc)
        })
    };

    // C++ saves after either fountain or plain decode, regardless of the result (the no-fountain path returns early)
    if !args.no_fountain {
        if let (Some(path), Some(m)) = (&args.color_correction_file, dec.save_ccm()) {
            let _ = std::fs::write(path, m);
        }
    }

    match result {
        Ok(0) => ExitCode::SUCCESS,
        Ok(err) => ExitCode::from(err as u8),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// C++ `decode()` in cimbar.cpp: loads each image, deskews unless `--no-deskew`, then hands the frame to
/// `decode_one(img, should_preprocess, color_correct)`. Returns the error bits C++ returns
/// (1 undistort, 2 extract failed, 4 nothing decoded).
fn decode_files(
    files: &[String],
    no_deskew: bool,
    undistort: bool,
    preprocess: i32,
    color_correct: i32,
    mut decode_one: impl FnMut(&Mat, bool, i32) -> usize,
) -> Result<u32, String> {
    let extractor = Extractor::new(0, VecXy { x: 0, y: 0 }, 0);
    let mut err = 0u32;
    for f in files.iter().filter(|f| !f.is_empty()) {
        let bytes = std::fs::read(f).map_err(|e| format!("cannot read {f}: {e}"))?;
        let mut img = match decode_rgb(&bytes) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("{f}: {e}");
                err |= 2;
                continue;
            }
        };

        let mut should_preprocess = preprocess == 1;
        if !no_deskew {
            // a low-effort attempt to reduce distortion; the decoder copes with the rest (as in C++)
            if undistort {
                match Undistort::new().undistort(&img) {
                    Some(und) => img = und,
                    None => err |= 1,
                }
            }
            let mut out = Mat::new(0, 0, 3);
            let res = extractor.extract(&img, &mut out);
            if res == FAILURE {
                err |= 2;
                continue;
            } else if preprocess != 0 && res == NEEDS_SHARPEN {
                should_preprocess = true;
            }
            img = out;
        }

        if decode_one(&img, should_preprocess, color_correct) == 0 {
            err |= 4;
        }
    }
    Ok(err)
}

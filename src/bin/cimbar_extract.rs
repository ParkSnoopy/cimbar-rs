//! Port of exe/cimbar_extract/cimbar_extract.cpp: scan and deskew a cimbar code from a source image.
//!
//! Exit status: 0 on success or when the code needs sharpening, 1 when no anchors were found (the output is
//! still written, as the input image) or on any I/O error. Missing input or output prints the help and exits 0,
//! as the C++ tool does.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};

use cimbar_rs::cimb_translator::cell_positions::VecXy;
use cimbar_rs::config::Config;
use cimbar_rs::extractor::extractor::{Extractor, FAILURE};
use cimbar_rs::extractor::extractor_plus::extract_file;

/// Scan/extract cimbar code from a source image.
#[derive(Parser)]
#[command(name = "cimbar_extract", about = "Scan/extract cimbar code from a source image.")]
struct Args {
    /// Encoded png/jpg/etc
    #[arg(short = 'i', long = "in", value_name = "FILE")]
    input: Option<String>,

    /// Output image (format from the extension: .png, .jpg, .jpeg)
    #[arg(short, long, value_name = "FILE")]
    out: Option<String>,

    /// Select a cimbar mode. B (the default) is new to 0.6.x. 4C is the 0.5.x config. [B,Bm,Bu,4C]
    #[arg(short, long, value_name = "MODE", default_value = "B")]
    mode: String,

    /// Input image, same as `-i`
    #[arg(value_name = "IN")]
    input_pos: Option<String>,

    /// Output image, same as `-o`
    #[arg(value_name = "OUT")]
    output_pos: Option<String>,
}

/// C++ mode mapping: `4C` -> 4, `Bu` -> 66, `Bm` -> 67, anything else -> 68 (B, the default).
fn mode_value(mode: &str) -> i32 {
    match mode {
        "4c" | "4C" => 4,
        "Bu" | "BU" => 66,
        "Bm" | "BM" => 67,
        _ => 68,
    }
}

fn main() -> ExitCode {
    let args = Args::parse();
    let (Some(input), Some(output)) = (args.input.or(args.input_pos), args.out.or(args.output_pos)) else {
        let _ = Args::command().print_help();
        println!();
        return ExitCode::SUCCESS;
    };

    // really, you only need to supply mode for non 1024x1024 configs
    Config::update(mode_value(&args.mode));

    let extractor = Extractor::new(0, VecXy { x: 0, y: 0 }, 0);
    match extract_file(&extractor, &input, &output) {
        Ok(res) if res == FAILURE => ExitCode::FAILURE,
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

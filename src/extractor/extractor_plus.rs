//! Port of extractor/ExtractorPlus.h: `extract` from an image file to an image file (used by `cimbar_extract`).

use crate::extractor::extractor::{Extractor, FAILURE};
use crate::imgio::{decode_rgb, write_image};

/// C++ `ExtractorPlus::extract(read_path, write_path)`. Returns the extractor's result (`FAILURE`,
/// `SUCCESS` or `NEEDS_SHARPEN`). The output is written in every case: on `FAILURE` it is the input image
/// unchanged, as in C++ (`extract(img, img)` leaves `img` alone when no anchors are found).
pub fn extract_file(ext: &Extractor, read_path: &str, write_path: &str) -> Result<i32, String> {
    let bytes = std::fs::read(read_path).map_err(|e| format!("cannot read {read_path}: {e}"))?;
    let img = decode_rgb(&bytes)?;
    let mut out = crate::mat::Mat::new(0, 0, 3);
    let res = ext.extract(&img, &mut out);
    let result = if res == FAILURE { &img } else { &out };
    write_image(result, write_path)?;
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cimb_translator::cell_positions::VecXy;
    use crate::mat::Mat;

    /// A blank image has no anchors, so the result is `FAILURE` and the written file equals the input.
    #[test]
    fn failure_writes_the_input_unchanged() {
        let dir = std::env::temp_dir().join(format!("extract_plus_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("in.png");
        let output = dir.join("out.png");
        let blank = Mat::from_raw(64, 48, 3, vec![200u8; 64 * 48 * 3]);
        std::fs::write(&input, crate::imgio::encode_png(&blank).unwrap()).unwrap();

        let ext = Extractor::new(0, VecXy { x: 0, y: 0 }, 0);
        let res = extract_file(&ext, input.to_str().unwrap(), output.to_str().unwrap()).unwrap();
        assert_eq!(res, FAILURE);
        let back = decode_rgb(&std::fs::read(&output).unwrap()).unwrap();
        assert_eq!(back, blank);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unknown_output_extension_is_an_error() {
        let dir = std::env::temp_dir().join(format!("extract_plus_ext_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("in.png");
        let blank = Mat::from_raw(8, 8, 3, vec![0u8; 8 * 8 * 3]);
        std::fs::write(&input, crate::imgio::encode_png(&blank).unwrap()).unwrap();
        let ext = Extractor::new(0, VecXy { x: 0, y: 0 }, 0);
        let out = dir.join("out.bmp");
        assert!(extract_file(&ext, input.to_str().unwrap(), out.to_str().unwrap()).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

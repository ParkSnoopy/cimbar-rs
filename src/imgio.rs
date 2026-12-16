//! PNG decode/encode, replacing `cv::imread` / `cv::imwrite` for 8-bit images.
//! Decoding always yields 3-channel RGB (as `cv::IMREAD_COLOR` yields BGR, converted to RGB by
//! the C++ code): gray is expanded, alpha is dropped. Encoding writes 1-channel as gray and
//! 3-channel as RGB.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::{ImageFormat, RgbImage, GrayImage};

use crate::mat::Mat;

/// Decodes PNG (or JPEG, if enabled) bytes into a 3-channel RGB `Mat`.
pub fn decode_rgb(bytes: &[u8]) -> Result<Mat, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    Ok(Mat::from_raw(w as usize, h as usize, 3, rgb.into_raw()))
}

/// Encodes a 1- or 3-channel 8-bit `Mat` as PNG bytes.
pub fn encode_png(m: &Mat) -> Result<Vec<u8>, String> {
    let (w, h) = (m.cols as u32, m.rows as u32);
    let mut out = Vec::new();
    match m.channels {
        1 => {
            let img = GrayImage::from_raw(w, h, m.data.clone()).ok_or("bad gray buffer")?;
            img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).map_err(|e| e.to_string())?;
        }
        3 => {
            let img = RgbImage::from_raw(w, h, m.data.clone()).ok_or("bad rgb buffer")?;
            img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).map_err(|e| e.to_string())?;
        }
        n => return Err(format!("unsupported channel count {n}")),
    }
    Ok(out)
}

/// OpenCV's default JPEG quality for `imwrite`.
const JPEG_QUALITY: u8 = 95;

/// Encodes a 3-channel 8-bit `Mat` as JPEG at OpenCV's default quality. The bytes are not OpenCV's: the
/// encoder differs, so only the decoded pixels are comparable, and only within JPEG error.
pub fn encode_jpeg(m: &Mat) -> Result<Vec<u8>, String> {
    if m.channels != 3 {
        return Err(format!("jpeg output needs 3 channels, got {}", m.channels));
    }
    let (w, h) = (m.cols as u32, m.rows as u32);
    let img = RgbImage::from_raw(w, h, m.data.clone()).ok_or("bad rgb buffer")?;
    let mut out = Vec::new();
    img.write_with_encoder(JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)).map_err(|e| e.to_string())?;
    Ok(out)
}

/// C++ `cv::imwrite`, choosing the format by extension (`.png`, `.jpg`, `.jpeg`, case-insensitive).
pub fn write_image(m: &Mat, path: &str) -> Result<(), String> {
    let lower = path.to_ascii_lowercase();
    let bytes = if lower.ends_with(".png") {
        encode_png(m)?
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        encode_jpeg(m)?
    } else {
        return Err(format!("unsupported output extension: {path}"));
    };
    std::fs::write(path, bytes).map_err(|e| format!("cannot write {path}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_roundtrip_is_lossless() {
        let data: Vec<u8> = (0..5 * 3 * 3).map(|i| (i * 7 % 256) as u8).collect();
        let m = Mat::from_raw(5, 3, 3, data);
        let png = encode_png(&m).unwrap();
        let back = decode_rgb(&png).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn gray_is_expanded_to_rgb() {
        let m = Mat::from_raw(2, 1, 1, vec![10, 200]);
        let back = decode_rgb(&encode_png(&m).unwrap()).unwrap();
        assert_eq!(back.channels, 3);
        assert_eq!(back.data, vec![10, 10, 10, 200, 200, 200]);
    }
}

//! Port of cimb_translator/Common.cpp: palettes, `load_img`, and `getTile`.
//! Colors are RGB (the C++ comments say OpenCV BGR, but the tile is handled as RGB throughout).

use crate::imgio::decode_rgb;
use crate::mat::Mat;

use super::bitmaps::png_bytes;

/// RGB triple, as `cimbar::RGB`.
pub type Rgb = (u8, u8, u8);

const COLOR4: [Rgb; 4] = [(0, 0xFF, 0), (0, 0xFF, 0xFF), (0xFF, 0xFF, 0), (0xFF, 0, 0xFF)];
const COLOR4_ENC: [Rgb; 4] = [(0, 0xFF, 0), (0, 0xFF, 0xFF), (0xFF, 0xFF, 0), (0xFF, 0x55, 0xFF)];
const COLOR4_OLD: [Rgb; 4] = [(0, 0xFF, 0xFF), (0xFF, 0xFF, 0), (0xFF, 0, 0xFF), (0, 0xFF, 0)];
const COLOR8: [Rgb; 8] = [
    (0, 0xFF, 0xFF),
    (0xFF, 0xFF, 0),
    (0x7F, 0x7F, 0xFF),
    (0xFF, 0xFF, 0xFF),
    (0, 0xFF, 0),
    (0xFF, 0x9F, 0),
    (0xFF, 0, 0xFF),
    (0xFF, 65, 65),
];
const COLOR8_OLD: [Rgb; 8] = [
    (0, 0xFF, 0xFF),
    (0x7F, 0x7F, 0xFF),
    (0xFF, 0, 0xFF),
    (0xFF, 65, 65),
    (0xFF, 0x9F, 0),
    (0xFF, 0xFF, 0),
    (0xFF, 0xFF, 0xFF),
    (0, 0xFF, 0),
];
const BG_COLOR4: [Rgb; 4] = [(0, 0x20, 0), (0, 0, 0xFF), (0x7F, 0, 0), (0, 0, 0)];

/// `cimbar::getColor(index, num_colors, color_mode)`.
pub fn get_color(index: u32, num_colors: u32, color_mode: u32) -> Rgb {
    let i = index as usize;
    if color_mode & 0xFF == 0 {
        return if num_colors <= 4 { COLOR4_OLD[i] } else { COLOR8_OLD[i] };
    }
    if num_colors > 4 {
        COLOR8[i]
    } else if color_mode > 0x100 {
        COLOR4_ENC[i]
    } else {
        COLOR4[i]
    }
}

/// `cimbar::getBgColor(index, num_colors, color_mode)`.
pub fn get_bg_color(index: u32, num_colors: u32, color_mode: u32) -> Rgb {
    // >0x100 because color_mode=0 will use default bg
    if color_mode > 0x100 && num_colors <= 4 {
        BG_COLOR4[index as usize]
    } else {
        (0, 0, 0)
    }
}

/// `cimbar::load_img(path)`: decodes an embedded bitmap to RGB (alpha dropped, as RGBA2RGB does).
/// Returns `None` for unknown keys or undecodable data (C++ returns an empty `cv::Mat`).
pub fn load_img(path: &str) -> Option<Mat> {
    decode_rgb(png_bytes(path)?).ok()
}

/// `cimbar::getTile(symbol_bits, symbol, dark, num_colors, color, color_mode)`.
/// Background-white pixels become the bg color when `dark`; all other pixels become the
/// foreground color. Returns an empty `Mat` if the tile is missing.
pub fn get_tile(symbol_bits: u32, symbol: u32, dark: bool, num_colors: u32, color: u32, color_mode: u32) -> Mat {
    let path = format!("bitmap/{}/{:02x}.png", symbol_bits, symbol);
    let Some(mut tile) = load_img(&path) else {
        return Mat::new(0, 0, 3);
    };
    let (r, g, b) = get_color(color, num_colors, color_mode);
    let (br, bg, bb) = get_bg_color(color, num_colors, color_mode);
    for px in tile.data.chunks_exact_mut(3) {
        if px != [0xFF, 0xFF, 0xFF] {
            px.copy_from_slice(&[r, g, b]);
        } else if dark {
            px.copy_from_slice(&[br, bg, bb]);
        }
    }
    tile
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_selection() {
        assert_eq!(get_color(0, 4, 1), (0, 0xFF, 0));
        assert_eq!(get_color(3, 4, 0x101), (0xFF, 0x55, 0xFF));
        assert_eq!(get_color(3, 4, 1), (0xFF, 0, 0xFF));
        assert_eq!(get_color(7, 8, 1), (0xFF, 65, 65));
        assert_eq!(get_color(0, 4, 0), (0, 0xFF, 0xFF));
    }

    #[test]
    fn bg_color_only_for_enc_mode() {
        assert_eq!(get_bg_color(0, 4, 0x101), (0, 0x20, 0));
        assert_eq!(get_bg_color(0, 4, 1), (0, 0, 0));
        assert_eq!(get_bg_color(0, 8, 0x101), (0, 0, 0));
    }

    #[test]
    fn tiles_load_with_expected_size() {
        let t = get_tile(2, 0, false, 4, 0, 1);
        assert_eq!((t.cols, t.rows, t.channels), (5, 5, 3));
        let t = get_tile(4, 0, true, 4, 0, 1);
        assert_eq!((t.cols, t.rows, t.channels), (8, 8, 3));
    }
}

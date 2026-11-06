//! Embedded bitmap assets, the same 28 PNGs as `bitmaps.h` (verified byte-identical to the
//! base91-decoded C++ table). Paths match the C++ keys, e.g. "bitmap/2/00.png".

/// Returns the PNG bytes for a C++ bitmap key, or `None` if the key is unknown.
pub fn png_bytes(path: &str) -> Option<&'static [u8]> {
    Some(match path {
        "bitmap/2/00.png" => include_bytes!("../../bitmap/2/00.png"),
        "bitmap/2/01.png" => include_bytes!("../../bitmap/2/01.png"),
        "bitmap/2/02.png" => include_bytes!("../../bitmap/2/02.png"),
        "bitmap/2/03.png" => include_bytes!("../../bitmap/2/03.png"),
        "bitmap/4/00.png" => include_bytes!("../../bitmap/4/00.png"),
        "bitmap/4/01.png" => include_bytes!("../../bitmap/4/01.png"),
        "bitmap/4/02.png" => include_bytes!("../../bitmap/4/02.png"),
        "bitmap/4/03.png" => include_bytes!("../../bitmap/4/03.png"),
        "bitmap/4/04.png" => include_bytes!("../../bitmap/4/04.png"),
        "bitmap/4/05.png" => include_bytes!("../../bitmap/4/05.png"),
        "bitmap/4/06.png" => include_bytes!("../../bitmap/4/06.png"),
        "bitmap/4/07.png" => include_bytes!("../../bitmap/4/07.png"),
        "bitmap/4/08.png" => include_bytes!("../../bitmap/4/08.png"),
        "bitmap/4/09.png" => include_bytes!("../../bitmap/4/09.png"),
        "bitmap/4/0a.png" => include_bytes!("../../bitmap/4/0a.png"),
        "bitmap/4/0b.png" => include_bytes!("../../bitmap/4/0b.png"),
        "bitmap/4/0c.png" => include_bytes!("../../bitmap/4/0c.png"),
        "bitmap/4/0d.png" => include_bytes!("../../bitmap/4/0d.png"),
        "bitmap/4/0e.png" => include_bytes!("../../bitmap/4/0e.png"),
        "bitmap/4/0f.png" => include_bytes!("../../bitmap/4/0f.png"),
        "bitmap/anchor-dark.png" => include_bytes!("../../bitmap/anchor-dark.png"),
        "bitmap/anchor-light.png" => include_bytes!("../../bitmap/anchor-light.png"),
        "bitmap/anchor-secondary-dark.png" => include_bytes!("../../bitmap/anchor-secondary-dark.png"),
        "bitmap/anchor-secondary-light.png" => include_bytes!("../../bitmap/anchor-secondary-light.png"),
        "bitmap/guide-horizontal-dark.png" => include_bytes!("../../bitmap/guide-horizontal-dark.png"),
        "bitmap/guide-horizontal-light.png" => include_bytes!("../../bitmap/guide-horizontal-light.png"),
        "bitmap/guide-vertical-dark.png" => include_bytes!("../../bitmap/guide-vertical-dark.png"),
        "bitmap/guide-vertical-light.png" => include_bytes!("../../bitmap/guide-vertical-light.png"),
        _ => return None,
    })
}

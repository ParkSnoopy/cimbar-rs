//! Port of extractor/Deskewer.{h,cpp}: warps the four finder corners onto an upright grid.

use super::corners::Corners;
use crate::cimb_translator::cell_positions::VecXy;
use crate::config::Config;
use crate::imgproc::{get_perspective_transform, warp_perspective_linear};
use crate::mat::Mat;

pub struct Deskewer {
    image_size: VecXy,
    anchor_size: u32,
    padding: u32,
}

impl Deskewer {
    /// `image_size` / `anchor_size` of 0 fall back to the active `Config`, as in C++.
    pub fn new(padding: u32, image_size: VecXy, anchor_size: u32) -> Self {
        let image_size = VecXy {
            x: if image_size.x != 0 { image_size.x } else { Config::image_size_x() },
            y: if image_size.y != 0 { image_size.y } else { Config::image_size_y() },
        };
        let anchor_size = if anchor_size != 0 { anchor_size } else { Config::anchor_size() };
        Self { image_size, anchor_size, padding }
    }

    /// `cv::getPerspectiveTransform` from the corners to the upright target, then `cv::warpPerspective`
    /// with INTER_LINEAR into a `(image + 2 * padding)` sized output.
    pub fn deskew(&self, img: &Mat, corners: &Corners) -> Mat {
        let (a, p) = (self.anchor_size as f64, self.padding as f64);
        let (w, h) = (self.image_size.x as f64, self.image_size.y as f64);
        // C++ computes `width - anchor + padding` in float; the operands are exact in f64 as well
        let dst = [
            (a + p, a + p),
            (w - a + p, a + p),
            (a + p, h - a + p),
            (w - a + p, h - a + p),
        ];
        let src = corners.all().map(|(x, y)| (x as f64, y as f64));
        let m = get_perspective_transform(&src, &dst);
        let out_w = self.image_size.x as usize + 2 * self.padding as usize;
        let out_h = self.image_size.y as usize + 2 * self.padding as usize;
        warp_perspective_linear(img, &m, out_w, out_h)
    }
}

//! Port of extractor/Undistort.h: estimates the distortion from the image (or takes given parameters) and
//! remaps the image with a bilinear undistort map.

use super::distortion::{DistortionParameters, SimpleCameraCalibration};
use crate::imgproc::{init_undistort_rectify_map, remap_linear};
use crate::mat::Mat;

/// C++ `Undistort<SimpleCameraCalibration>`. The calibrator is fixed to `SimpleCameraCalibration`
/// (the only one in the C++ tree that the CLI uses).
#[derive(Default)]
pub struct Undistort {
    params: Option<DistortionParameters>,
    /// (map_x, map_y, width, height) for the image size the parameters were set with.
    map: Option<(Vec<f32>, Vec<f32>, usize, usize)>,
}

impl Undistort {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Undistort(width, height, params)`. Returns `None` when `params` is invalid, as the C++ setter does.
    pub fn with_params(width: usize, height: usize, params: Option<DistortionParameters>) -> Option<Self> {
        let mut u = Self::new();
        if u.set_distortion_params(width, height, params) {
            Some(u)
        } else {
            None
        }
    }

    /// Returns `None` when no distortion could be estimated (C++ `undistort` returns false).
    pub fn undistort(&mut self, img: &Mat) -> Option<Mat> {
        if self.params.is_none() {
            let estimated = SimpleCameraCalibration::new().scan(img);
            if !self.set_distortion_params(img.cols, img.rows, estimated) {
                return None;
            }
        }
        let (map_x, map_y, w, h) = self.map.as_ref()?;
        Some(remap_linear(img, map_x, map_y, *w, *h))
    }

    /// Builds the undistort map for `width` x `height`. `false` when `params` is `None`.
    pub fn set_distortion_params(&mut self, width: usize, height: usize, params: Option<DistortionParameters>) -> bool {
        let Some(p) = params else {
            return false;
        };
        let (map_x, map_y) = init_undistort_rectify_map(width, height, &p.camera, &p.distortion);
        self.params = Some(p);
        self.map = Some((map_x, map_y, width, height));
        true
    }

    pub fn reset_distortion_params(&mut self) {
        self.params = None;
        self.map = None;
    }
}

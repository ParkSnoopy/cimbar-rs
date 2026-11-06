//! Pixel ops used by the translator. The implementations live in `crate::imgproc`, verified
//! against OpenCV; this module re-exports them under the names the translator uses.

pub use crate::imgproc::{adaptive_threshold_mean, mean_rect, resize_linear, rgb2gray, sharpen_filter2d};

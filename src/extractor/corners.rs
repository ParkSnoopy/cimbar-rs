//! Port of extractor/Corners.h: the four corner points of a detected code, as `int` points.

use super::anchor::Anchor;
use super::point::Point;
use crate::cimb_translator::cell_positions::VecXy;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corners {
    top_left: Point<i32>,
    top_right: Point<i32>,
    bottom_left: Point<i32>,
    bottom_right: Point<i32>,
}

impl Corners {
    /// C++ `Corners(const std::vector<Anchor>&)`: the centres of the first four anchors (TL, TR, BL, BR).
    pub fn from_anchors(anchors: &[Anchor]) -> Self {
        Self::new(anchors[0].center(), anchors[1].center(), anchors[2].center(), anchors[3].center())
    }

    pub fn new(top_left: Point<i32>, top_right: Point<i32>, bottom_left: Point<i32>, bottom_right: Point<i32>) -> Self {
        Self { top_left, top_right, bottom_left, bottom_right }
    }

    pub fn top_left(&self) -> Point<i32> {
        self.top_left
    }

    pub fn top_right(&self) -> Point<i32> {
        self.top_right
    }

    pub fn bottom_right(&self) -> Point<i32> {
        self.bottom_right
    }

    pub fn bottom_left(&self) -> Point<i32> {
        self.bottom_left
    }

    /// `cv::Point2f` list in the order TL, TR, BL, BR.
    pub fn all(&self) -> [(f32, f32); 4] {
        let f = |p: Point<i32>| (p.x() as f32, p.y() as f32);
        [f(self.top_left), f(self.top_right), f(self.bottom_left), f(self.bottom_right)]
    }

    /// True when every edge is longer than `min_size` on at least one axis, so a deskew does not upscale.
    pub fn is_granular_scale(&self, min_size: VecXy) -> bool {
        self.check_scaling(self.top_left, self.top_right, min_size)
            && self.check_scaling(self.top_right, self.bottom_right, min_size)
            && self.check_scaling(self.bottom_right, self.bottom_left, min_size)
            && self.check_scaling(self.bottom_left, self.top_left, min_size)
    }

    fn check_scaling(&self, a: Point<i32>, b: Point<i32>, min_size: VecXy) -> bool {
        (a.x() - b.x()).abs() > min_size.x as i32 || (a.y() - b.y()).abs() > min_size.y as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CornersTest/testSimple
    #[test]
    fn stores_corners() {
        let c = Corners::new(Point::new(1, 1), Point::new(20, 1), Point::new(1, 30), Point::new(40, 40));
        assert_eq!(c.top_left(), Point::new(1, 1));
        assert_eq!(c.top_right(), Point::new(20, 1));
        assert_eq!(c.bottom_left(), Point::new(1, 30));
        assert_eq!(c.bottom_right(), Point::new(40, 40));
        assert_eq!(c.all()[3], (40.0, 40.0));
    }

    #[test]
    fn granular_scale() {
        let c = Corners::new(Point::new(0, 0), Point::new(10, 0), Point::new(0, 10), Point::new(10, 10));
        assert!(c.is_granular_scale(VecXy { x: 5, y: 5 }));
        assert!(!c.is_granular_scale(VecXy { x: 10, y: 10 }));
    }
}

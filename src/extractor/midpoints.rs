//! Port of extractor/Midpoints.h: the top, right, bottom and left midpoints of a quad, as `f64` points.

use super::point::Point;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Midpoints {
    points: Vec<Point<f64>>,
}

impl Midpoints {
    pub fn new(points: Vec<Point<f64>>) -> Self {
        Self { points }
    }

    /// C++ `operator!`: true when fewer than four midpoints were found.
    pub fn is_incomplete(&self) -> bool {
        self.points.len() < 4
    }

    pub fn top(&self) -> Point<f64> {
        self.points[0]
    }

    pub fn right(&self) -> Point<f64> {
        self.points[1]
    }

    pub fn bottom(&self) -> Point<f64> {
        self.points[2]
    }

    pub fn left(&self) -> Point<f64> {
        self.points[3]
    }

    pub fn points(&self) -> &[Point<f64>] {
        &self.points
    }
}

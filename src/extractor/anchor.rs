//! Port of extractor/Anchor.h: an axis-aligned bounding box of a finder-pattern candidate.

use super::point::Point;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Anchor {
    x: i32,
    xmax: i32,
    y: i32,
    ymax: i32,
}

impl Anchor {
    pub const fn new(x: i32, xmax: i32, y: i32, ymax: i32) -> Self {
        Self { x, xmax, y, ymax }
    }

    /// Grows this box to also cover `other`.
    pub fn merge(&mut self, other: &Anchor) {
        self.x = self.x.min(other.x);
        self.xmax = self.xmax.max(other.xmax);
        self.y = self.y.min(other.y);
        self.ymax = self.ymax.max(other.ymax);
    }

    pub fn center(&self) -> Point<i32> {
        Point::new(self.xavg(), self.yavg())
    }

    pub fn x(&self) -> i32 {
        self.x
    }

    pub fn xmax(&self) -> i32 {
        self.xmax
    }

    pub fn y(&self) -> i32 {
        self.y
    }

    pub fn ymax(&self) -> i32 {
        self.ymax
    }

    // C++ integer division truncates toward zero; so does Rust's `/` on i32.
    pub fn xavg(&self) -> i32 {
        (self.x + self.xmax) / 2
    }

    pub fn yavg(&self) -> i32 {
        (self.y + self.ymax) / 2
    }

    pub fn xrange(&self) -> i32 {
        (self.x - self.xmax).abs() / 2
    }

    pub fn yrange(&self) -> i32 {
        (self.y - self.ymax).abs() / 2
    }

    /// Squared diagonal, computed in double and truncated, as the C++ `std::pow` sum is.
    pub fn size(&self) -> u64 {
        let dx = f64::from(self.x - self.xmax);
        let dy = f64::from(self.y - self.ymax);
        (dx * dx + dy * dy) as u64
    }

    pub fn max_range(&self) -> i32 {
        (self.x - self.xmax).abs().max((self.y - self.ymax).abs())
    }

    /// `rhs` is within `max_distance` of our centre and within 60% of our size (ratio in (0.6, 1.7)).
    /// C++ divides by `max_range()` with no guard (SIGFPE for a zero-size box); this returns false instead.
    pub fn is_mergeable(&self, rhs: &Anchor, max_distance: i32) -> bool {
        if (self.xavg() - rhs.xavg()).abs() > max_distance || (self.yavg() - rhs.yavg()).abs() > max_distance {
            return false;
        }
        let own = self.max_range();
        if own == 0 {
            return false;
        }
        let ratio = rhs.max_range() * 10 / own;
        ratio > 6 && ratio < 17
    }

    /// C++ `operator<`: ordering by centre sum, used for top-to-bottom sorts.
    pub fn less_than(&self, rhs: &Anchor) -> bool {
        self.xavg() + self.yavg() < rhs.xavg() + rhs.yavg()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centre_and_ranges_truncate_like_cpp() {
        // (x+xmax)/2 with negatives: C++ gives -3/2 == -1
        let a = Anchor::new(-7, -2, 0, 5);
        assert_eq!(a.xavg(), -4);
        assert_eq!(a.xrange(), 2);
        assert_eq!(a.center(), Point::new(-4, 2));
        assert_eq!(a.size(), 25 + 25);
        assert_eq!(a.max_range(), 5);
    }

    #[test]
    fn merge_covers_both() {
        let mut a = Anchor::new(10, 20, 10, 20);
        a.merge(&Anchor::new(5, 15, 12, 30));
        assert_eq!(a, Anchor::new(5, 20, 10, 30));
    }

    #[test]
    fn mergeable_ratio_window() {
        let big = Anchor::new(0, 100, 0, 100);
        // rhs of range 60 -> ratio 6 (not > 6); range 70 -> ratio 7 (ok)
        assert!(!big.is_mergeable(&Anchor::new(10, 70, 10, 70), 5));
        assert!(big.is_mergeable(&Anchor::new(10, 80, 10, 80), 5));
        assert!(!big.is_mergeable(&Anchor::new(10, 80, 10, 80), 0));
        assert!(!Anchor::new(3, 3, 3, 3).is_mergeable(&big, 1000));
    }
}

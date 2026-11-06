//! Port of cimb_translator/AdjacentCellFinder.cpp: finds the right, left, bottom and top
//! neighbours of a cell index in a `CellPositions` list. Missing neighbours are -1.
//!
//! C++ indexes the positions list without bounds checks in `left`, `top` and `in_row_with_margin`
//! callers; here out-of-range lookups return -1 instead of reading past the end.

use super::cell_positions::{Coordinate, VecXy};

pub struct AdjacentCellFinder<'a> {
    positions: &'a [Coordinate],
    dimensions_x: i32,
    marker_size_x: i32,
    first_mid: i32,
    first_bottom: i32,
}

impl<'a> AdjacentCellFinder<'a> {
    pub fn new(positions: &'a [Coordinate], dimensions: VecXy, marker_size: VecXy) -> Self {
        let (dx, dy) = (dimensions.x as i32, dimensions.y as i32);
        let (mx, my) = (marker_size.x as i32, marker_size.y as i32);
        let mid_height = dy - my - my;
        let mid_cells = dx * mid_height;
        let mut f = Self {
            positions,
            dimensions_x: dx,
            marker_size_x: mx,
            first_mid: 0,
            first_bottom: 0,
        };
        let edge_cells = f.calc_mid_width() * my;
        f.first_mid = edge_cells;
        f.first_bottom = edge_cells + mid_cells;
        f
    }

    /// `[right, left, bottom, top]`, as `AdjacentCellFinder::find`.
    pub fn find(&self, index: i32) -> [i32; 4] {
        [self.right(index), self.left(index), self.bottom(index), self.top(index)]
    }

    pub fn dimensions_x(&self) -> i32 {
        self.dimensions_x
    }

    pub fn marker_size_x(&self) -> i32 {
        self.marker_size_x
    }

    pub fn calc_mid_width(&self) -> i32 {
        self.dimensions_x - self.marker_size_x - self.marker_size_x
    }

    pub fn first_mid(&self) -> i32 {
        self.first_mid
    }

    /// x coordinate of the cell at `index`, or None when out of range.
    fn x(&self, index: i32) -> Option<i32> {
        usize::try_from(index).ok().and_then(|i| self.positions.get(i)).map(|p| p.0)
    }

    /// True for rows that carry the marker margin (top or bottom section).
    fn in_row_with_margin(&self, index: i32) -> bool {
        if index < self.first_mid {
            return true; // top
        }
        if index < self.first_bottom {
            return false; // middle
        }
        true // bottom
    }

    pub fn right(&self, index: i32) -> i32 {
        let len = self.positions.len() as i32;
        if index < 0 || index >= len - 1 {
            return -1;
        }
        let next = index + 1;
        match (self.x(next), self.x(index)) {
            (Some(n), Some(i)) if n >= i => next,
            _ => -1,
        }
    }

    pub fn left(&self, index: i32) -> i32 {
        let next = index - 1;
        if next < 0 {
            return -1;
        }
        match (self.x(next), self.x(index)) {
            (Some(n), Some(i)) if n <= i => next,
            _ => -1,
        }
    }

    pub fn bottom(&self, index: i32) -> i32 {
        let len = self.positions.len() as i32;
        if index < 0 || index >= len {
            return -1;
        }
        let mut increment = self.dimensions_x;
        if self.in_row_with_margin(index) {
            increment -= self.marker_size_x;
        }
        let mut next = index + increment;
        if self.in_row_with_margin(next) {
            next -= self.marker_size_x;
        }
        if next < 0 || next >= len {
            return -1;
        }
        match (self.x(next), self.x(index)) {
            (Some(n), Some(i)) if n == i => next,
            _ => -1,
        }
    }

    pub fn top(&self, index: i32) -> i32 {
        let mut increment = self.dimensions_x;
        if self.in_row_with_margin(index) {
            increment -= self.marker_size_x;
        }
        let mut next = index - increment;
        if self.in_row_with_margin(next) {
            next += self.marker_size_x;
        }
        if next < 0 {
            return -1;
        }
        match (self.x(next), self.x(index)) {
            (Some(n), Some(i)) if n == i => next,
            _ => -1, // near anchor
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cimb_translator::cell_positions::compute;

    const DIMS: VecXy = VecXy { x: 112, y: 112 };
    const MARKER: VecXy = VecXy { x: 6, y: 6 };
    const SPACING: VecXy = VecXy { x: 9, y: 9 };

    fn layout() -> Vec<Coordinate> {
        compute(SPACING, DIMS, 8, MARKER, 0, 1)
    }

    // AdjacentCellFinderTest/testFirstSection, testMiddle, testLastSection (expected values from C++)
    #[test]
    fn cpp_unit_expectations() {
        let pos = layout();
        let f = AdjacentCellFinder::new(&pos, DIMS, MARKER);
        let cases: [(i32, [i32; 4]); 20] = [
            (0, [1, -1, 100, -1]),
            (1, [2, 0, 101, -1]),
            (100, [101, -1, 200, 0]),
            (99, [-1, 98, 199, -1]),
            (500, [501, -1, 606, 400]),
            (599, [-1, 598, 705, 499]),
            (600, [601, -1, 712, -1]),
            (711, [-1, 710, 823, -1]),
            (605, [606, 604, 717, -1]),
            (606, [607, 605, 718, 500]),
            (706, [707, 705, 818, -1]),
            (705, [706, 704, 817, 599]),
            (11688, [11689, -1, -1, 11576]),
            (11693, [11694, 11692, -1, 11581]),
            (11694, [11695, 11693, 11800, 11582]),
            (11799, [-1, 11798, -1, 11687]),
            (12300, [12301, -1, -1, 12200]),
            (12399, [-1, 12398, -1, 12299]),
            (11800, [11801, -1, 11900, 11694]),
            (11899, [-1, 11898, 11999, 11793]),
        ];
        for (idx, want) in cases {
            assert_eq!(f.find(idx), want, "find({idx})");
        }
    }

    /// Neighbour map over every cell, against the C++ build (oracle_adjacent.cpp), by FNV-1a hash.
    #[test]
    fn matches_cpp_hashes() {
        let golden = include_str!("../../tests/data/cimb_translator/adjacent.txt");
        let cfgs = [
            ((9, 9), (112, 112), 8, (6, 6), 0usize, 1usize),
            ((9, 9), (112, 112), 8, (6, 6), 155, 2),
            ((8, 8), (80, 60), 3, (4, 4), 0, 1),
            ((9, 9), (96, 96), 8, (6, 6), 4, 2),
        ];
        let vx = |(x, y): (u32, u32)| VecXy { x, y };
        let mut seen = 0;
        for line in golden.lines() {
            let t: Vec<u64> = line.split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
            let (c, count, want) = (t[0] as usize, t[1] as usize, t[2]);
            let (s, d, off, m, blocks, parts) = cfgs[c];
            let pos = compute(vx((s.0, s.1)), vx((d.0, d.1)), off, vx((m.0, m.1)), blocks, parts);
            assert_eq!(pos.len(), count);
            let f = AdjacentCellFinder::new(&pos, vx((d.0, d.1)), vx((m.0, m.1)));
            let mut h: u64 = 1469598103934665603;
            for i in 0..pos.len() as i32 {
                for v in f.find(i) {
                    for b in (v as u32).to_le_bytes() {
                        h ^= b as u64;
                        h = h.wrapping_mul(1099511628211);
                    }
                }
            }
            assert_eq!(h, want, "cfg {c}");
            seen += 1;
        }
        assert_eq!(seen, 4);
    }
}

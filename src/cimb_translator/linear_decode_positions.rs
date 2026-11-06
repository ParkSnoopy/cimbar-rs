//! Port of cimb_translator/LinearDecodePositions.h: decode cells in layout order, carrying
//! the drift from the most recent `update`.

use super::cell_drift::CellDrift;
use super::cell_positions::{compute, Coordinate, VecXy};

/// `(index, coordinate, drift)` returned by `next()`.
pub type Iter = (u32, Coordinate, CellDrift);

pub struct LinearDecodePositions {
    index: u32,
    positions: Vec<Coordinate>,
    drift: CellDrift,
}

impl LinearDecodePositions {
    /// Linear layout only (C++ passes no interleave to `CellPositions::compute`).
    pub fn new(spacing: VecXy, dimensions: VecXy, offset: i32, marker_size: VecXy) -> Self {
        let mut f = Self {
            index: 0,
            positions: compute(spacing, dimensions, offset, marker_size, 0, 1),
            drift: CellDrift::default(),
        };
        f.reset();
        f
    }

    pub fn size(&self) -> usize {
        self.positions.len()
    }

    pub fn reset(&mut self) {
        self.index = 0;
        self.drift = CellDrift::default();
    }

    pub fn done(&self) -> bool {
        self.index as usize >= self.positions.len()
    }

    /// Next cell in layout order with the current drift. Panics when `done()`
    /// (C++ reads past the end).
    pub fn next(&mut self) -> Iter {
        let i = self.index;
        self.index += 1;
        (i, self.positions[i as usize], self.drift)
    }

    /// Stores the drift to report for subsequent cells; `error_distance` is unused, as in C++.
    pub fn update(&mut self, _index: u32, drift: &CellDrift, _error_distance: u32) {
        self.drift = *drift;
    }

    pub fn positions(&self) -> &[Coordinate] {
        &self.positions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACING: VecXy = VecXy { x: 9, y: 9 };
    const DIMS: VecXy = VecXy { x: 112, y: 112 };
    const MARKER: VecXy = VecXy { x: 6, y: 6 };

    // LinearDecodePositionsTest/testSimple
    #[test]
    fn first_cell_and_count() {
        let mut cells = LinearDecodePositions::new(SPACING, DIMS, 8, MARKER);
        assert!(!cells.done());
        let (i, xy, _) = cells.next();
        assert_eq!((i, xy), (0, (62, 8)));
        let mut count = 1;
        while !cells.done() {
            let (i, _, _) = cells.next();
            assert_eq!(i, count);
            count += 1;
        }
        assert_eq!(count, 12400);
    }

    /// Drift carry-over and traversal against C++ (oracle_linear.cpp), by FNV-1a hash.
    #[test]
    fn traversal_matches_cpp_hash() {
        let golden = include_str!("../../tests/data/cimb_translator/linear.txt");
        let cfgs = [
            (VecXy { x: 9, y: 9 }, VecXy { x: 112, y: 112 }, 8, VecXy { x: 6, y: 6 }),
            (VecXy { x: 8, y: 8 }, VecXy { x: 80, y: 60 }, 3, VecXy { x: 4, y: 4 }),
            (VecXy { x: 9, y: 9 }, VecXy { x: 96, y: 96 }, 8, VecXy { x: 6, y: 6 }),
        ];
        let mut lines = 0;
        for line in golden.lines() {
            let t: Vec<u64> = line.split(' ').skip(1).map(|x| x.parse().unwrap()).collect();
            let (c, want_steps, want_hash) = (t[0] as usize, t[1] as usize, t[2]);
            let (s, d, off, m) = cfgs[c];
            let mut f = LinearDecodePositions::new(s, d, off, m);
            let mut h: u64 = 1469598103934665603;
            let mut fnv = |v: u32| {
                for b in v.to_le_bytes() {
                    h ^= b as u64;
                    h = h.wrapping_mul(1099511628211);
                }
            };
            let mut steps = 0;
            while !f.done() {
                let (i, xy, drift) = f.next();
                fnv(i);
                fnv(xy.0 as u32);
                fnv(xy.1 as u32);
                fnv(drift.x() as u32);
                fnv(drift.y() as u32);
                let mut dd = drift;
                dd.update_drift((i % 3) as i32 - 1, ((i / 5) % 3) as i32 - 1);
                f.update(i, &dd, i % 4);
                steps += 1;
            }
            assert_eq!(steps, want_steps, "{line}");
            assert_eq!(h, want_hash, "{line}");
            lines += 1;
        }
        assert_eq!(lines, 3);
    }
}

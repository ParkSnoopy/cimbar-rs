//! Port of cimb_translator/CellDrift.cpp: per-cell pixel drift tracking.

/// Maximum number of pixels a cell may drift in either direction.
const LIMIT: i32 = 7;

/// Drift tracker; mirrors `CellDrift` in the C++ code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellDrift {
    x: i32,
    y: i32,
}

impl CellDrift {
    /// Neighbour offsets in C++ `driftPairs` order (3x3 grid, centre at index 4).
    pub const DRIFT_PAIRS: [(i32, i32); 9] = [
        (-1, -1), (0, -1), (1, -1),
        (-1, 0), (0, 0), (1, 0),
        (-1, 1), (0, 1), (1, 1),
    ];

    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn x(&self) -> i32 {
        self.x
    }

    pub fn y(&self) -> i32 {
        self.y
    }

    /// Adds (dx, dy) and clamps each axis to [-LIMIT, LIMIT].
    pub fn update_drift(&mut self, dx: i32, dy: i32) {
        self.x = (self.x + dx).clamp(-LIMIT, LIMIT);
        self.y = (self.y + dy).clamp(-LIMIT, LIMIT);
    }

    /// Cooldown value for a drift-pair index, given the previous cooldown.
    pub fn calculate_cooldown(previous: u8, idx: u8) -> u8 {
        if idx == 4 {
            return 4;
        }
        if idx % 2 == 0 {
            return 0xFF;
        }
        if (previous ^ idx) == 6 {
            // 1 and 7, 3 and 5
            return 0xFF;
        }
        idx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_drift_clamps_at_limit() {
        // Matches CellDriftTest/testSimple
        let mut d = CellDrift::default();
        assert_eq!((d.x(), d.y()), (0, 0));
        d.update_drift(0, 0);
        assert_eq!((d.x(), d.y()), (0, 0));
        d.update_drift(1, 0);
        assert_eq!((d.x(), d.y()), (1, 0));
        for _ in 0..10 {
            d.update_drift(1, 1);
        }
        assert_eq!((d.x(), d.y()), (7, 7));
        d.update_drift(-1, 1);
        assert_eq!((d.x(), d.y()), (6, 7));
        for _ in 0..20 {
            d.update_drift(-1, -1);
        }
        assert_eq!((d.x(), d.y()), (-7, -7));
    }

    /// Exhaustive check against C++ `calculate_cooldown` (oracle_drift.cpp): all previous in
    /// 0..=255 and idx in 0..=8, one "previous idx cooldown" line each.
    #[test]
    fn cooldown_matches_cpp_exhaustively() {
        let golden = include_str!("../../tests/data/cimb_translator/cooldown.txt");
        let mut n = 0;
        for line in golden.lines() {
            let v: Vec<u32> = line.split(' ').map(|t| t.parse().unwrap()).collect();
            let got = CellDrift::calculate_cooldown(v[0] as u8, v[1] as u8) as u32;
            assert_eq!(got, v[2], "previous={} idx={}", v[0], v[1]);
            n += 1;
        }
        assert_eq!(n, 256 * 9);
    }

    #[test]
    fn cooldown_rules() {
        assert_eq!(CellDrift::calculate_cooldown(0, 4), 4);
        assert_eq!(CellDrift::calculate_cooldown(0, 2), 0xFF);
        assert_eq!(CellDrift::calculate_cooldown(1, 7), 0xFF);
        assert_eq!(CellDrift::calculate_cooldown(7, 1), 0xFF);
        assert_eq!(CellDrift::calculate_cooldown(3, 5), 0xFF);
        assert_eq!(CellDrift::calculate_cooldown(0, 1), 1);
    }
}

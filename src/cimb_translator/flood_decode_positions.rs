//! Port of cimb_translator/FloodDecodePositions.cpp: the order in which cells are decoded,
//! flooding outward from seed corners, lowest error distance first.
//!
//! Decode order is observable (drift propagates from earlier cells), and the C++ uses
//! `std::priority_queue`, whose tie-breaking depends on libstdc++'s heap algorithm.
//! `PrioHeap` below reproduces push_heap / pop_heap / adjust_heap exactly, so ties come out
//! in the same order as C++.

use super::adjacent_cell_finder::AdjacentCellFinder;
use super::cell_drift::CellDrift;
use super::cell_positions::{compute, Coordinate, VecXy};

/// `(index, best_prio)` queue entry; `index` is uint16 in C++, so indices wrap at 65536.
type Prio = (u16, u8);

/// Min-heap on the priority byte, with libstdc++'s exact sift order for ties.
#[derive(Default)]
struct PrioHeap {
    v: Vec<Prio>,
}

/// `PrioCompare`: "a is less than b" when a has the larger priority value.
fn less(a: Prio, b: Prio) -> bool {
    a.1 > b.1
}

impl PrioHeap {
    fn push(&mut self, x: Prio) {
        self.v.push(x);
        let hole = self.v.len() as isize - 1;
        self.sift_up(hole, 0, x);
    }

    /// libstdc++ `__push_heap`.
    fn sift_up(&mut self, mut hole: isize, top: isize, value: Prio) {
        let mut parent = (hole - 1) / 2;
        while hole > top && less(self.v[parent as usize], value) {
            self.v[hole as usize] = self.v[parent as usize];
            hole = parent;
            parent = (hole - 1) / 2;
        }
        self.v[hole as usize] = value;
    }

    /// libstdc++ `__adjust_heap`.
    fn adjust_heap(&mut self, mut hole: isize, len: isize, value: Prio) {
        let top = hole;
        let mut second = hole;
        while second < (len - 1) / 2 {
            second = 2 * (second + 1);
            if less(self.v[second as usize], self.v[(second - 1) as usize]) {
                second -= 1;
            }
            self.v[hole as usize] = self.v[second as usize];
            hole = second;
        }
        if len % 2 == 0 && second == (len - 2) / 2 {
            second = 2 * (second + 1);
            self.v[hole as usize] = self.v[(second - 1) as usize];
            hole = second - 1;
        }
        self.sift_up(hole, top, value);
    }

    /// `std::priority_queue::pop`: libstdc++ `pop_heap` followed by `pop_back`.
    fn pop(&mut self) -> Option<Prio> {
        let n = self.v.len();
        if n == 0 {
            return None;
        }
        let top = self.v[0];
        let value = self.v[n - 1];
        self.v[n - 1] = self.v[0];
        self.adjust_heap(0, n as isize - 1, value);
        self.v.pop();
        Some(top)
    }
}

/// Per-cell decode state (`decode_instructions`).
#[derive(Clone, Copy)]
struct Instruction {
    drift: CellDrift,
    best_prio: u8,
    cooldown_pos: u8,
}

const UNSET: Instruction = Instruction {
    drift: CellDrift::new(0, 0),
    best_prio: 0xFE,
    cooldown_pos: 0xFE,
};

/// `(index, coordinate, drift, cooldown)` returned by `next()`.
pub type Iter = (u32, Coordinate, CellDrift, u8);

pub struct FloodDecodePositions {
    dimensions: VecXy,
    marker_size: VecXy,
    count: usize,
    heap: PrioHeap,
    remaining: Vec<bool>,
    instructions: Vec<Instruction>,
    positions: Vec<Coordinate>,
}

impl FloodDecodePositions {
    /// Linear layout only (C++ passes no interleave to `CellPositions::compute`).
    pub fn new(spacing: VecXy, dimensions: VecXy, offset: i32, marker_size: VecXy) -> Self {
        let positions = compute(spacing, dimensions, offset, marker_size, 0, 1);
        let mut f = Self {
            dimensions,
            marker_size,
            count: 0,
            heap: PrioHeap::default(),
            remaining: Vec::new(),
            instructions: Vec::new(),
            positions,
        };
        f.reset();
        f
    }

    fn finder(&self) -> AdjacentCellFinder<'_> {
        AdjacentCellFinder::new(&self.positions, self.dimensions, self.marker_size)
    }

    pub fn size(&self) -> usize {
        self.positions.len()
    }

    /// Clears state and seeds the queue (the C++ `reset` is only called from the constructor).
    pub fn reset(&mut self) {
        self.count = 0;
        let n = self.positions.len();
        self.remaining = vec![true; n];
        self.instructions = vec![UNSET; n];
        self.heap = PrioHeap::default();

        // seed corners; C++ computes these as uint16 arithmetic, so wrap with `as u16`
        let (small_row_len, dim_x, between) = {
            let f = self.finder();
            (f.calc_mid_width(), f.dimensions_x(), f.first_mid())
        };
        let last = n as i32 - 1;
        let seeds_0 = [0, small_row_len - 1, last, last - (small_row_len - 1)];
        for s in seeds_0 {
            self.heap.push((s as u16, 0));
        }
        let seeds_1 = [between, between + dim_x - 1, last - between, last - (between + dim_x - 1)];
        for s in seeds_1 {
            self.heap.push((s as u16, 1));
        }
    }

    pub fn done(&self) -> bool {
        self.count == self.size()
    }

    /// Next cell to decode, or `(0, (0, 0), CellDrift::default(), 0xFF)` when the queue is empty.
    pub fn next(&mut self) -> Iter {
        while let Some((i, _)) = self.heap.pop() {
            let i = i as usize;
            if !self.remaining[i] {
                continue;
            }
            self.remaining[i] = false;
            self.count += 1;
            let ins = self.instructions[i];
            return (i as u32, self.positions[i], ins.drift, ins.cooldown_pos);
        }
        (0, (0, 0), CellDrift::default(), 0xFF)
    }

    /// Queues the unremaining neighbours in `adj` whose stored priority is worse than `error_distance`.
    fn update_adjacents(&mut self, adj: [i32; 4], drift: CellDrift, error_distance: u32, cooldown: u8) {
        for next in adj {
            if next < 0 || !self.remaining[next as usize] {
                continue;
            }
            let di = self.instructions[next as usize];
            if di.best_prio as u32 <= error_distance {
                continue;
            }
            self.instructions[next as usize] = Instruction {
                drift,
                best_prio: error_distance as u8,
                cooldown_pos: cooldown,
            };
            self.heap.push((next as u16, error_distance as u8));
        }
    }

    /// Records the decode result for `index` and queues its neighbours.
    pub fn update(&mut self, index: u32, drift: CellDrift, error_distance: u32, cooldown: u8) {
        let adj = self.finder().find(index as i32);
        self.update_adjacents(adj, drift, error_distance, cooldown);

        let prev = self.instructions[index as usize];
        // Consecutive high-confidence cells with no drift change: queue a few more cells ahead.
        if prev.best_prio < 3 && error_distance < 3 && prev.cooldown_pos == 4 && cooldown == 4 {
            let (rr, ll, dd, uu) = (adj[0], adj[1], adj[2], adj[3]);
            if rr >= 0 && ll >= 0 {
                let horizon = {
                    let f = self.finder();
                    let h0 = f.right(rr);
                    let h1 = f.right(h0);
                    let h2 = f.left(ll);
                    let h3 = f.left(h2);
                    [h0, h1, h2, h3]
                };
                self.update_adjacents(horizon, drift, error_distance, cooldown);
            }
            if uu >= 0 && dd >= 0 {
                let vert = {
                    let f = self.finder();
                    let v0 = f.top(uu);
                    let v1 = f.top(v0);
                    let v2 = f.bottom(dd);
                    let v3 = f.bottom(v2);
                    [v0, v1, v2, v3]
                };
                self.update_adjacents(vert, drift, error_distance, cooldown);
            }
        }

        let slot = &mut self.instructions[index as usize];
        slot.best_prio = error_distance as u8;
        slot.cooldown_pos = cooldown;
    }

    pub fn positions(&self) -> &[Coordinate] {
        &self.positions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cimb_translator::cell_positions::compute as cp_compute;

    fn fnv(h: &mut u64, v: u32) {
        for b in v.to_le_bytes() {
            *h ^= b as u64;
            *h = h.wrapping_mul(1099511628211);
        }
    }

    const SPACING: VecXy = VecXy { x: 9, y: 9 };
    const DIMS: VecXy = VecXy { x: 112, y: 112 };
    const MARKER: VecXy = VecXy { x: 6, y: 6 };

    // FloodDecodePositionsTest/testSimple (seed order within a priority level is not fixed)
    #[test]
    fn seeds_then_flood_covers_every_cell() {
        let mut cells = FloodDecodePositions::new(SPACING, DIMS, 8, MARKER);
        assert!(!cells.done());
        let mut remaining: std::collections::BTreeSet<u32> = (0..12400).collect();
        let seeds = [(0u32, (62, 8)), (99, (953, 8)), (12300, (62, 1007)), (12399, (953, 1007)),
                     (600, (8, 62)), (711, (1007, 62)), (11688, (8, 953)), (11799, (1007, 953))];
        let mut seen = Vec::new();
        for _ in 0..8 {
            let (i, xy, drift, _) = cells.next();
            assert_eq!((drift.x(), drift.y()), (0, 0));
            let want = seeds.iter().find(|s| s.0 == i).unwrap_or_else(|| panic!("seed {i}"));
            assert_eq!(xy, want.1);
            cells.update(i, drift, 2, 0);
            remaining.remove(&i);
            seen.push(i);
        }
        assert_eq!(seen.len(), 8);
        // Decode the rest; the flood must reach all 12400 cells.
        let mut steps = 0;
        while !cells.done() {
            let (i, _, drift, cd) = cells.next();
            cells.update(i, drift, 1, cd);
            remaining.remove(&i);
            steps += 1;
            assert!(steps < 20000, "flood did not terminate");
        }
        assert!(remaining.is_empty());
    }

    /// Full decode traversal against C++ (oracle_flood.cpp): the same deterministic error and drift
    /// rule drives `next`/`update`, and every returned tuple is hashed. Matches only if tie order matches.
    #[test]
    fn traversal_matches_cpp_hash() {
        let golden = include_str!("../../tests/data/cimb_translator/flood.txt");
        let cfgs = [
            (VecXy { x: 9, y: 9 }, VecXy { x: 112, y: 112 }, 8, VecXy { x: 6, y: 6 }),
            (VecXy { x: 8, y: 8 }, VecXy { x: 80, y: 60 }, 3, VecXy { x: 4, y: 4 }),
            (VecXy { x: 9, y: 9 }, VecXy { x: 96, y: 96 }, 8, VecXy { x: 6, y: 6 }),
        ];
        let mut lines = 0;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            assert_eq!(t[0], "FLOOD");
            let c: usize = t[1].parse().unwrap();
            let want_size: usize = t[2].parse().unwrap();
            let want_steps: usize = t[3].parse().unwrap();
            let want_hash: u64 = t[4].parse().unwrap();
            let want_done = t[5] == "1";

            let (s, d, off, m) = cfgs[c];
            let mut f = FloodDecodePositions::new(s, d, off, m);
            assert_eq!(f.size(), want_size);
            let mut h: u64 = 1469598103934665603;
            let mut steps = 0usize;
            while !f.done() && steps < 4 * want_size {
                let (i, xy, drift, cooldown) = f.next();
                fnv(&mut h, i);
                fnv(&mut h, xy.0 as u32);
                fnv(&mut h, xy.1 as u32);
                fnv(&mut h, drift.x() as u32);
                fnv(&mut h, drift.y() as u32);
                fnv(&mut h, cooldown as u32);
                let err = (i * 31 + steps as u32 * 7) % 6;
                let cd: u8 = if i % 3 == 0 { 4 } else { (i % 5) as u8 };
                let mut dd = drift;
                dd.update_drift((i % 3) as i32 - 1, ((i / 3) % 3) as i32 - 1);
                f.update(i, dd, err, cd);
                steps += 1;
            }
            assert_eq!(steps, want_steps, "{line}");
            assert_eq!(f.done(), want_done, "{line}");
            assert_eq!(h, want_hash, "{line}");
            lines += 1;
        }
        assert_eq!(lines, 3);
        let _ = cp_compute; // layouts are built inside FloodDecodePositions::new
    }
}

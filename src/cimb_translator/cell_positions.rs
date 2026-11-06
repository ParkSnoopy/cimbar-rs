//! Port of cimb_translator/CellPositions.cpp: the grid of cell top-left coordinates,
//! optionally interleaved.

use super::interleave::interleave;

/// (x, y) cell origin, as `CellPositions::coordinate`.
pub type Coordinate = (i32, i32);

/// `cimbar::vec_xy` (unsigned x and y).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VecXy {
    pub x: u32,
    pub y: u32,
}

/// Cell origins for the layout without interleaving: top marker rows, middle rows, bottom marker rows.
pub fn compute_linear(spacing: VecXy, dimensions: VecXy, offset: i32, marker_size: VecXy) -> Vec<Coordinate> {
    let (sx, sy) = (spacing.x as i32, spacing.y as i32);
    let (dx, dy) = (dimensions.x as i32, dimensions.y as i32);
    let (mx, my) = (marker_size.x as i32, marker_size.y as i32);
    let mut res = Vec::new();

    let offset_y = offset;
    let marker_offset_x = sx * mx;
    let top_width = dx - mx - mx;
    let top_cells = top_width * my;
    for i in 0..top_cells {
        let x = (i % top_width) * sx + marker_offset_x + offset;
        let y = (i / top_width) * sy + offset_y;
        res.push((x, y));
    }

    let mid_y = my * sy;
    let mid_width = dx;
    let mid_height = dy - my - my;
    for i in 0..mid_width * mid_height {
        let x = (i % mid_width) * sx + offset;
        let y = (i / mid_width) * sy + mid_y + offset_y;
        res.push((x, y));
    }

    let bottom_y = (dy - my) * sy;
    let bottom_width = top_width;
    let bottom_cells = bottom_width * my;
    for i in 0..bottom_cells {
        let x = (i % bottom_width) * sx + marker_offset_x + offset;
        let y = (i / bottom_width) * sy + bottom_y + offset_y;
        res.push((x, y));
    }
    res
}

/// `compute`: linear layout, then interleaved when `interleave_blocks != 0`.
pub fn compute(
    spacing: VecXy,
    dimensions: VecXy,
    offset: i32,
    marker_size: VecXy,
    interleave_blocks: usize,
    interleave_partitions: usize,
) -> Vec<Coordinate> {
    let pos = compute_linear(spacing, dimensions, offset, marker_size);
    if interleave_blocks != 0 {
        interleave(&pos, interleave_blocks, interleave_partitions)
    } else {
        pos
    }
}

/// Iterator-style cursor over the computed cell origins.
#[derive(Debug, Clone)]
pub struct CellPositions {
    index: usize,
    positions: Vec<Coordinate>,
}

impl CellPositions {
    pub fn new(
        spacing: VecXy,
        dimensions: VecXy,
        offset: i32,
        marker_size: VecXy,
        interleave_blocks: usize,
        interleave_partitions: usize,
    ) -> Self {
        Self {
            index: 0,
            positions: compute(spacing, dimensions, offset, marker_size, interleave_blocks, interleave_partitions),
        }
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn count(&self) -> usize {
        self.positions.len()
    }

    pub fn reset(&mut self) {
        self.index = 0;
    }

    pub fn done(&self) -> bool {
        self.index >= self.positions.len()
    }

    /// Returns the next origin. Panics when `done()`, where C++ reads out of bounds.
    pub fn next(&mut self) -> Coordinate {
        let c = self.positions[self.index];
        self.index += 1;
        c
    }

    pub fn positions(&self) -> &[Coordinate] {
        &self.positions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cimb_translator::interleave::{interleave_indices, interleave_reverse};

    const SPACING: VecXy = VecXy { x: 9, y: 9 };
    const DIMS: VecXy = VecXy { x: 112, y: 112 };
    const MARKER: VecXy = VecXy { x: 6, y: 6 };

    fn fnv(list: impl Iterator<Item = i32>) -> u64 {
        let mut h: u64 = 1469598103934665603;
        for v in list {
            for b in v.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(1099511628211);
            }
        }
        h
    }

    // CellPositionsTest/testSimple
    #[test]
    fn first_cell_and_count() {
        let mut cells = CellPositions::new(SPACING, DIMS, 8, MARKER, 0, 1);
        assert!(!cells.done());
        assert_eq!(cells.next(), (62, 8));
        let mut count = 1;
        while !cells.done() {
            cells.next();
            count += 1;
        }
        assert_eq!(count, 12400);
        cells.reset();
        assert_eq!(cells.index(), 0);
    }

    /// CimbReader samples `cell_size - 2` windows at each origin + 1 (C++ CimbReader.cpp:213), on the layout built
    /// from `Config` (spacing, cells_per_col, cell_offset, corner padding). Check that every window is inside the
    /// image for all five conf variants. Zero grid padding is the tightest case (C++ `_gridPadding` only grows the image).
    #[test]
    fn reader_windows_stay_inside_image() {
        use crate::config::Conf;
        let confs = [
            Conf::conf5x5(),
            Conf::conf5x5d(),
            Conf::conf8x8(),
            Conf::conf8x8_micro(),
            Conf::conf8x8_mini(),
        ];
        for c in confs {
            let pos = compute(
                VecXy { x: c.cell_spacing_x, y: c.cell_spacing_y },
                VecXy { x: c.cells_per_col_x, y: c.cells_per_col_y },
                c.cell_offset as i32,
                VecXy { x: c.corner_padding_x(), y: c.corner_padding_y() },
                0,
                1,
            );
            let w = c.cell_size as i32 - 2;
            let (iw, ih) = (c.image_size_x as i32, c.image_size_y as i32);
            for (x, y) in pos {
                let (x0, y0) = (x + 1, y + 1);
                assert!(x0 >= 0 && y0 >= 0 && x0 + w <= iw && y0 + w <= ih, "window ({x0},{y0}) size {w} outside {iw}x{ih}");
            }
        }
    }

    /// Origins and index maps against the C++ build (oracle_positions.cpp), by FNV-1a hash.
    #[test]
    fn matches_cpp_hashes() {
        let golden = include_str!("../../tests/data/cimb_translator/positions.txt");
        let cfgs = [
            ((9, 9), (112, 112), 8, (6, 6), 0usize, 1usize),
            ((9, 9), (112, 112), 8, (6, 6), 155, 2),
            ((8, 8), (80, 60), 3, (4, 4), 0, 1),
            ((9, 9), (96, 96), 8, (6, 6), 4, 2),
        ];
        let vx = |(x, y): (u32, u32)| VecXy { x, y };
        let mut n_lines = 0;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            match t[0] {
                "IDX" | "REV" => {
                    let v: Vec<usize> = t[1..4].iter().map(|x| x.parse().unwrap()).collect();
                    let list = if t[0] == "IDX" {
                        interleave_indices(v[0], v[1], v[2])
                    } else {
                        interleave_reverse(v[0], v[1], v[2])
                    };
                    let h = fnv(list.iter().map(|&i| i as i32));
                    assert_eq!(h, t[4].parse::<u64>().unwrap(), "{line}");
                    assert_eq!(list.len(), t[5].parse::<usize>().unwrap(), "{line}");
                }
                "LIN" | "POS" => {
                    let cfg = cfgs[t[1].parse::<usize>().unwrap()];
                    let (s, d, off, m, blocks, parts) = cfg;
                    let pos = if t[0] == "LIN" {
                        compute_linear(vx((s.0, s.1)), vx((d.0, d.1)), off, vx((m.0, m.1)))
                    } else {
                        compute(vx((s.0, s.1)), vx((d.0, d.1)), off, vx((m.0, m.1)), blocks, parts)
                    };
                    let h = fnv(pos.iter().flat_map(|&(x, y)| [x, y]));
                    assert_eq!(h, t[2].parse::<u64>().unwrap(), "{line}");
                    assert_eq!(pos.len(), t[3].parse::<usize>().unwrap(), "{line}");
                    if t[0] == "POS" {
                        let f = pos[0];
                        let l = *pos.last().unwrap();
                        let want = (t[4].parse::<i32>().unwrap(), t[5].parse::<i32>().unwrap());
                        let wl = (t[6].parse::<i32>().unwrap(), t[7].parse::<i32>().unwrap());
                        assert_eq!((f, l), (want, wl), "{line}");
                    }
                }
                other => panic!("unknown line kind {other}"),
            }
            n_lines += 1;
        }
        // 2 * 5 * 6 * 3 index lines + 2 per config
        assert_eq!(n_lines, 2 * 5 * 6 * 3 + 2 * 4);
    }
}

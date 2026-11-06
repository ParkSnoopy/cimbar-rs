//! Port of extractor/Scanner.{h,cpp}, binary-image part: finder-pattern scans (rows, columns, diagonals,
//! confirmations), candidate filtering and ordering, bottom-right search, and edge refinement.
//! The grayscale/blur/threshold preprocessing is separate (`preprocess`), so this module takes a
//! 1-channel binary `Mat` (0 or 255) directly.
//!
//! Known deviations from C++ (all cases where C++ reads out of bounds or never terminates):
//! - `test_pixel` outside the image returns inactive (C++ reads past the buffer).
//! - a scan step of 0 (image smaller than 60 px) is clamped to 1 (C++ loops forever).

use super::anchor::Anchor;
use super::corners::Corners;
use super::edge_scan_state::{EdgeScanState, NOOP as EDGE_NOOP};
use super::geometry::calculate_midpoints;
use super::midpoints::Midpoints;
use super::point::Point;
use super::scan_state::ScanState;
use crate::imgproc::{adaptive_threshold_mean_c, gaussian_blur, otsu_threshold, rgb2gray};
use crate::mat::Mat;

/// `Scanner::nextPowerOfTwoPlusOne`: smallest 2^k + 1 that is >= v (minimum 3).
pub fn next_power_of_two_plus_one(v: u32) -> u32 {
    let mut v = v.wrapping_sub(1);
    v |= v >> 1;
    v |= v >> 2;
    v |= v >> 4;
    v |= v >> 8;
    v |= v >> 16;
    3.max(v.wrapping_add(2))
}

pub struct Scanner {
    img: Mat,
    cols: i32,
    rows: i32,
    dark: bool,
    skip: i32,
    merge_cutoff: i32,
    anchor_size: i32,
}

/// Fresh state machine for one scan (C++ `SCANTYPE state;`).
type MakeState = fn() -> ScanState;

impl Scanner {
    /// `img` must be 1-channel binary. `skip == 0` picks `min(rows, cols) / 60` as in C++.
    pub fn from_binary(img: Mat, dark: bool, skip: i32) -> Self {
        let (cols, rows) = (img.cols as i32, img.rows as i32);
        let skip = if skip != 0 { skip } else { cols.min(rows) / 60 };
        Self { img, cols, rows, dark, skip, merge_cutoff: cols / 30, anchor_size: 30 }
    }

    /// C++ `Scanner(img, fast, dark, skip)`: preprocesses a colour or gray image, then scans it.
    /// `skip == 0` picks `min(rows, cols) / 60`; the merge cutoff uses the input width.
    pub fn new(img: &Mat, fast: bool, dark: bool, skip: i32) -> Self {
        let (cols, rows) = (img.cols as i32, img.rows as i32);
        let skip = if skip != 0 { skip } else { cols.min(rows) / 60 };
        Self { img: preprocess_image(img, fast), cols, rows, dark, skip, merge_cutoff: cols / 30, anchor_size: 30 }
    }

    pub fn anchor_size(&self) -> i32 {
        self.anchor_size
    }

    fn test_pixel(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.cols || y >= self.rows {
            return false;
        }
        let pixel = self.img.data[y as usize * self.cols as usize + x as usize];
        if self.dark {
            pixel > 127
        } else {
            pixel < 127
        }
    }

    pub fn deduplicate_candidates(&self, candidates: &[Anchor]) -> Vec<Anchor> {
        let mut merged: Vec<Anchor> = Vec::new();
        for c in candidates {
            let mut found = false;
            for m in merged.iter_mut() {
                if m.is_mergeable(c, self.merge_cutoff) {
                    found = true;
                    m.merge(c);
                    break;
                }
            }
            if !found {
                merged.push(*c);
            }
        }
        merged
    }

    /// Keeps the best three by size (descending) and returns the size cutoff (avg / 2 of the top three).
    /// Uses a stable sort; C++ `std::sort` is stable for <= 16 elements (insertion sort), so ties match there.
    pub fn filter_candidates(&self, candidates: &mut Vec<Anchor>) -> u32 {
        if candidates.len() < 3 {
            return 0;
        }
        candidates.sort_by(|a, b| b.size().cmp(&a.size()));
        let mut cutoff: u32 = 0;
        for c in candidates.iter().take(3) {
            cutoff = cutoff.wrapping_add(c.size() as u32);
        }
        cutoff /= 8;

        let mut i = 0usize;
        while i < candidates.len() {
            if candidates[i].size() < cutoff as u64 {
                break;
            }
            i += 1;
        }
        if i > 3 {
            i = 3;
        }
        if i < candidates.len() {
            candidates.truncate(i);
        }
        cutoff
    }

    /// Orders three anchors as (top-left, top-right, bottom-left).
    pub fn sort_top_to_bottom(anchors: &mut Vec<Anchor>) -> bool {
        if anchors.len() < 3 {
            return false;
        }
        let edges = [
            anchors[1].center() - anchors[2].center(),
            anchors[2].center() - anchors[0].center(),
            anchors[0].center() - anchors[1].center(),
        ];
        // the index of the longest edge is also the index of the anchor opposite it
        let mut top_left = 0usize;
        let mut max_d = 0;
        for (i, e) in edges.iter().enumerate() {
            let d = e.dot(e);
            if d > max_d {
                top_left = i;
                max_d = d;
            }
        }
        let fix = |i: i64| -> usize {
            if i < 0 {
                2
            } else if i >= 3 {
                0
            } else {
                i as usize
            }
        };
        let departing = edges[fix(top_left as i64 - 1)];
        let incoming = edges[fix(top_left as i64 + 1)];
        let incoming = Point::new(-incoming.y(), incoming.x()); // rotate
        let overlap = departing - incoming;

        let (top_right, bottom_left) = if overlap.dot(&overlap) < departing.dot(&departing) {
            (fix(top_left as i64 + 1), fix(top_left as i64 - 1))
        } else {
            (fix(top_left as i64 - 1), fix(top_left as i64 + 1))
        };
        *anchors = vec![anchors[top_left], anchors[top_right], anchors[bottom_left]];
        true
    }

    /// Horizontal scan of row `y` over [xstart, xend); `-1` bounds mean the full row, as in C++.
    fn scan_horizontal(&self, points: &mut Vec<Anchor>, make: MakeState, y: i32, xstart: i32, xend: i32) -> bool {
        let xstart = xstart.max(0);
        let xend = if xend < 0 || xend > self.cols { self.cols } else { xend };
        let init = points.len();
        let mut state = make();
        for x in xstart..xend {
            let res = state.process(self.test_pixel(x, y));
            if res > 0 {
                points.push(Anchor::new(x - res, x - 1, y, y));
            }
        }
        // if the pattern is at the edge of the range
        let res = state.process(false);
        if res > 0 {
            let x = xend;
            points.push(Anchor::new(x - res, x - 1, y, y));
        }
        init != points.len()
    }

    fn scan_vertical(&self, points: &mut Vec<Anchor>, make: MakeState, x: i32, xmax: i32, ystart: i32, yend: i32) -> bool {
        let xmax = if xmax < 0 { x } else { xmax };
        let xavg = (x + xmax) / 2;
        let ystart = ystart.max(0);
        let yend = if yend < 0 || yend > self.rows { self.rows } else { yend };
        let init = points.len();
        let mut state = make();
        for y in ystart..yend {
            let res = state.process(self.test_pixel(xavg, y));
            if res > 0 {
                points.push(Anchor::new(xavg, xavg, y - res, y - 1));
            }
        }
        let res = state.process(false);
        if res > 0 {
            let y = yend;
            points.push(Anchor::new(xavg, xavg, y - res, y - 1));
        }
        init != points.len()
    }

    fn scan_diagonal(&self, points: &mut Vec<Anchor>, make: MakeState, xstart: i32, xend: i32, ystart: i32, yend: i32) -> bool {
        let xend = xend.min(self.cols);
        let yend = yend.min(self.rows);
        let (mut xstart, mut ystart) = (xstart, ystart);
        // roll the scan forward until we're inside the top/left bounds
        if xstart < 0 {
            let offset = -xstart;
            xstart += offset;
            ystart += offset;
        }
        if ystart < 0 {
            let offset = -ystart;
            xstart += offset;
            ystart += offset;
        }
        let init = points.len();
        let mut state = make();
        let (mut x, mut y) = (xstart, ystart);
        while x < xend && y < yend {
            let res = state.process(self.test_pixel(x, y));
            if res > 0 {
                points.push(Anchor::new(x - res, x - 1, y - res, y - 1));
            }
            x += 1;
            y += 1;
        }
        let res = state.process(false);
        if res > 0 {
            points.push(Anchor::new(x - res, x - 1, y - res, y - 1));
        }
        init != points.len()
    }

    /// Row scan over `y` in steps of `skip`; returns every run found.
    fn t1_scan_rows(&self, make: MakeState, skip: i32, y: i32, yend: i32, xstart: i32, xend: i32) -> Vec<Anchor> {
        let mut skip = if skip <= 0 { self.skip } else { skip };
        if skip <= 0 {
            skip = 1; // C++ would loop forever here
        }
        let mut y = if y < 0 { skip } else { y };
        let yend = if yend < 0 || yend > self.rows { self.rows } else { yend };
        let mut points = Vec::new();
        while y < yend {
            self.scan_horizontal(&mut points, make, y, xstart, xend);
            y += skip;
        }
        points
    }

    fn t2_scan_column(&self, hint: &Anchor, make: MakeState) -> Vec<Anchor> {
        let mut points = Vec::new();
        let ystart = hint.y() - 3 * hint.xrange();
        let yend = hint.ymax() + 3 * hint.xrange();
        self.scan_vertical(&mut points, make, hint.x(), hint.xmax(), ystart, yend);
        points
    }

    fn t3_scan_diagonal(&self, hint: &Anchor, make: MakeState) -> Option<Anchor> {
        let mut confirms = Vec::new();
        let xstart = hint.xavg() - 2 * hint.yrange();
        let xend = hint.xavg() + 2 * hint.yrange();
        let ystart = hint.y() - hint.yrange();
        let yend = hint.ymax() + hint.yrange();
        if !self.scan_diagonal(&mut confirms, make, xstart, xend, ystart, yend) {
            return None;
        }
        let mut confirm = false;
        let mut merged = *hint;
        for co in &confirms {
            if co.is_mergeable(hint, self.merge_cutoff) {
                confirm = true;
                merged.merge(co);
            }
        }
        if confirm {
            Some(merged)
        } else {
            None
        }
    }

    /// Confirms a hint with horizontal and vertical scans through its centre; `None` if rejected.
    fn t4_confirm_scan(&self, mut hint: Anchor, merge_confirms: bool, make: MakeState) -> Option<Anchor> {
        // horizontal: three rows around the centre
        {
            let mut confirms = Vec::new();
            let xstart = hint.x() - hint.xrange();
            let xend = hint.xmax() + hint.xrange();
            let yavg = hint.yavg();
            for y in [yavg - 1, yavg, yavg + 1] {
                if !self.scan_horizontal(&mut confirms, make, y, xstart, xend) {
                    return None;
                }
            }
            let mut confirm = false;
            for co in &confirms {
                if co.is_mergeable(&hint, self.merge_cutoff) {
                    confirm = true;
                    if !merge_confirms {
                        break;
                    }
                    hint.merge(co);
                }
            }
            if !confirm {
                return None;
            }
        }
        // vertical: three columns around the centre
        {
            let mut confirms = Vec::new();
            let ystart = hint.y() - hint.yrange();
            let yend = hint.ymax() + hint.yrange();
            let xavg = hint.xavg();
            for x in [xavg - 1, xavg, xavg + 1] {
                if !self.scan_vertical(&mut confirms, make, x, x, ystart, yend) {
                    return None;
                }
            }
            let mut confirm = false;
            for co in &confirms {
                if co.is_mergeable(&hint, self.merge_cutoff) {
                    confirm = true;
                    if !merge_confirms {
                        break;
                    }
                    hint.merge(co);
                }
            }
            if !confirm {
                return None;
            }
        }
        Some(hint)
    }

    fn on_t1_scan(&self, found: &Anchor, candidates: &mut Vec<Anchor>, make: MakeState, merge_confirms: bool) {
        if candidates.iter().any(|c| c.is_mergeable(found, self.merge_cutoff)) {
            return;
        }
        for p1 in self.t2_scan_column(found, make) {
            if let Some(p2) = self.t3_scan_diagonal(&p1, make) {
                if let Some(p3) = self.t4_confirm_scan(p2, merge_confirms, make) {
                    candidates.push(p3);
                }
            }
        }
    }

    fn scan_primary(&self, candidates: &mut Vec<Anchor>) -> u32 {
        let rows = self.t1_scan_rows(ScanState::new_114, 0, -1, -1, -1, -1);
        for p in rows {
            self.on_t1_scan(&p, candidates, ScanState::new_114, true);
        }
        let cutoff = self.filter_candidates(candidates);
        Self::sort_top_to_bottom(candidates);
        cutoff
    }

    /// Finds the top-left, top-right and bottom-left finder anchors; adds the bottom-right when the three are found.
    pub fn scan(&self) -> Vec<Anchor> {
        let mut candidates = Vec::new();
        let cutoff = self.scan_primary(&mut candidates);
        if candidates.len() == 3 && cutoff != 0 {
            self.add_bottom_right_corner(&mut candidates, cutoff);
        }
        candidates
    }

    fn add_bottom_right_corner(&self, anchors: &mut Vec<Anchor>, cutoff: u32) -> bool {
        let (a0, a1, a2) = (anchors[0], anchors[1], anchors[2]);
        let top_scalar = a2.max_range() as f64 / a1.max_range().max(a0.max_range()) as f64;
        let top_edge = scale_trunc(a1.center() - a0.center(), top_scalar);
        let guess1 = a2.center() + top_edge;

        let left_scalar = a1.max_range() as f64 / a2.max_range().max(a0.max_range()) as f64;
        let left_edge = scale_trunc(a2.center() - a0.center(), left_scalar);
        let guess2 = a1.center() + left_edge;

        let center = (guess1 + guess2) / 2;

        // the scan area
        let uncertainty: f32 = 2.0;
        let range = (a0.max_range().max(a1.max_range()).max(a2.max_range()) as f32 * uncertainty) as i32;

        // the secondary anchor centre is about half the size of the primary one, so scan at 2x granularity
        let skip = self.skip / 2;

        let ystart = center.y() - range;
        let yend = center.y() + range;
        let xstart = center.x() - range;
        let xend = center.x() + range;

        let mut candidates = Vec::new();
        for p in self.t1_scan_rows(ScanState::new_122, skip, ystart, yend, xstart, xend) {
            self.on_t1_scan(&p, &mut candidates, ScanState::new_122, false);
        }
        if candidates.is_empty() {
            return false;
        }
        for c in candidates {
            if c.size() > cutoff as u64 {
                anchors.push(c);
                return true;
            }
        }
        false
    }

    fn chase_edge(&self, start: Point<f64>, unit: Point<f64>) -> bool {
        // test 4 points. If we get 2/4, success
        let mut success = 0;
        for i in [-2i32, -1, 1, 2] {
            let x = (start.x() + unit.x() * i as f64) as i32;
            let y = (start.y() + unit.y() * i as f64) as i32;
            if self.test_pixel(x, y) {
                success += 1;
            }
        }
        success >= 2
    }

    fn find_edge(&self, u: Point<i32>, v: Point<i32>, mid: Point<f64>) -> Point<i32> {
        let distance_v = v.to_float() - u.to_float();
        let distance_unit = distance_v / 512.0;
        let out_v = Point::new(distance_v.y() / 64.0, distance_v.x() / -64.0);
        let in_v = Point::new(-out_v.x(), -out_v.y());

        let mut mid = mid;
        if mid == Point::<f64>::none() {
            mid = u.to_float() + distance_v / 2.0;
        }
        let mid_point_anchor_adjust = out_v * (self.anchor_size as f64 / 16.0);
        mid = mid + mid_point_anchor_adjust;

        for check in [out_v, in_v] {
            let max_check = check.x().abs().max(check.y().abs());
            let unit = check / max_check;

            let mut state = EdgeScanState::default();
            let (mut i, mut j) = (0.0f64, 0.0f64);
            while i.abs() <= check.x().abs() && j.abs() <= check.y().abs() {
                let x = mid.x() + i;
                let y = mid.y() + j;
                if x < 0.0 || x >= self.cols as f64 || y < 0.0 || y >= self.rows as f64 {
                    i += unit.x();
                    j += unit.y();
                    continue;
                }
                let active = self.test_pixel(x as i32, y as i32);
                let size = state.process(active);
                if size > EDGE_NOOP && size > 0 {
                    let edge = Point::new(x - unit.x() * size as f64 / 2.0, y - unit.y() * size as f64 / 2.0);
                    if self.chase_edge(edge, distance_unit) {
                        return edge.to_int();
                    }
                }
                i += unit.x();
                j += unit.y();
            }
        }
        Point::none()
    }

    /// Edge points between the four corners (top, right, bottom, left). Empty when the midpoints are incomplete.
    pub fn scan_edges(&self, corners: &Corners, mps: &mut Midpoints) -> Vec<Point<i32>> {
        *mps = calculate_midpoints(corners);
        if mps.is_incomplete() {
            return Vec::new();
        }
        vec![
            self.find_edge(corners.top_left(), corners.top_right(), mps.top()),
            self.find_edge(corners.top_right(), corners.bottom_right(), mps.right()),
            self.find_edge(corners.bottom_right(), corners.bottom_left(), mps.bottom()),
            self.find_edge(corners.bottom_left(), corners.top_left(), mps.left()),
        ]
    }
}

/// `Scanner::preprocess_image`: grayscale (3+ channels only), GaussianBlur with an odd kernel derived from
/// the image size, then Otsu (`fast`) or mean adaptive threshold (C = -10) to a 0/255 image.
/// Exact for images up to about 2000 px on the short side (kernels <= 7 use OpenCV's fixed tables).
pub fn preprocess_image(img: &Mat, fast: bool) -> Mat {
    let gray = if img.channels >= 3 { rgb2gray(img) } else { img.clone() };
    let unit = (img.cols.min(img.rows) as f64 * 0.002) as u32;
    let k = next_power_of_two_plus_one(unit).max(3) as usize;
    let blurred = gaussian_blur(&gray, k);
    if fast {
        otsu_threshold(&blurred).1
    } else {
        let unit = (img.cols.min(img.rows) as f64 * 0.05) as u32;
        adaptive_threshold_mean_c(&blurred, next_power_of_two_plus_one(unit) as usize, -10)
    }
}

/// `Scanner::will_it_scan`: true when the four finder corners sit within 50 px of the image corners.
pub fn will_it_scan(img: &Mat) -> bool {
    let points = Scanner::new(img, true, true, 0).scan();
    if points.len() < 4 {
        return false;
    }
    let limit = 50;
    let (cols, rows) = (img.cols as i32, img.rows as i32);
    let c = Corners::from_anchors(&points);
    let (tl, tr, bl, br) = (c.top_left(), c.top_right(), c.bottom_left(), c.bottom_right());
    if tl.x() > limit || tl.y() > limit {
        return false;
    }
    if tr.x() < cols - limit || tr.y() > limit {
        return false;
    }
    if bl.x() > limit || bl.y() < rows - limit {
        return false;
    }
    !(br.x() < cols - limit || br.y() < rows - limit)
}

/// C++ `point<int> * double`: each component is multiplied in double, then truncated to int.
fn scale_trunc(p: Point<i32>, s: f64) -> Point<i32> {
    Point::new((p.x() as f64 * s) as i32, (p.y() as f64 * s) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extractor::corners::Corners;

    struct Lcg(u32);

    impl Lcg {
        fn next(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
            self.0 >> 8
        }
    }

    /// oracle_scanner.cpp `make_image`: sparse noise, then 3 or 4 finders (the bottom-right one is the
    /// 1:1:1:1:1 secondary pattern), then the skip value. Same draw order as the C++.
    fn make_image(idx: u32, lcg: &mut Lcg) -> (Mat, i32) {
        lcg.0 = 500u32.wrapping_add(idx.wrapping_mul(131));
        let w = 200 + (lcg.next() % 300) as usize;
        let h = 200 + (lcg.next() % 300) as usize;
        let dens = lcg.next() % 6;
        let mut img = Mat::new(w, h, 1);
        for y in 0..h {
            for x in 0..w {
                img.data[y * w + x] = if lcg.next() % 100 < dens { 255 } else { 0 };
            }
        }
        let nfinder = 3 + lcg.next() % 2;
        for c in 0..nfinder {
            let m = (2 + lcg.next() % 4) as usize;
            let secondary = c == 3;
            let sz = if secondary { 5 } else { 7 } * m;
            let jx = (lcg.next() % 20) as usize;
            let jy = (lcg.next() % 20) as usize;
            let (x0, y0) = match c {
                0 => (5 + jx, 5 + jy),
                1 => (w - sz - 5 - jx, 5 + jy),
                2 => (5 + jx, h - sz - 5 - jy),
                _ => (w - sz - 5 - jx, h - sz - 5 - jy),
            };
            for yy in 0..sz {
                for xx in 0..sz {
                    let (cx, cy) = (xx / m, yy / m);
                    let active = if secondary {
                        (cx == 0 || cx == 4 || cy == 0 || cy == 4) || (cx == 2 && cy == 2)
                    } else {
                        (cx == 0 || cx == 6 || cy == 0 || cy == 6) || (cx >= 2 && cx <= 4 && cy >= 2 && cy <= 4)
                    };
                    img.data[(y0 + yy) * w + x0 + xx] = if active { 255 } else { 0 };
                }
            }
        }
        let skip = if idx % 2 == 0 { 0 } else { 2 + (lcg.next() % 4) as i32 };
        (img, skip)
    }

    fn flatten(v: &[Anchor]) -> Vec<i64> {
        v.iter().flat_map(|a| [a.x(), a.xmax(), a.y(), a.ymax()].map(i64::from)).collect()
    }

    /// Full binary-image scanner against oracle_scanner.cpp (`tests/data/extractor/scanner.txt`): scan,
    /// scan_edges, deduplicate, filter and sort on 64 synthetic images.
    #[test]
    fn scanner_matches_cpp_golden() {
        let golden = include_str!("../../tests/data/extractor/scanner.txt");
        let mut lcg = Lcg(1);
        let mut scanner: Option<Scanner> = None;
        let mut pts: Vec<Anchor> = Vec::new();
        let mut cand: Vec<Anchor> = Vec::new();
        let (mut n_img, mut n_scan, mut n_edges, mut n_dedup, mut n_filter, mut n_sort) = (0, 0, 0, 0, 0, 0);
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            let num = |i: usize| -> i64 { t[i].parse().unwrap() };
            // anchor list starts after the header fields: `FILTER` carries cutoff and count before it
            let want_from = |k: usize| -> Vec<i64> { t[k..].iter().filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect() };
            let want_list = || want_from(3);
            match t[0] {
                "IMG" => {
                    let (img, skip) = make_image(num(1) as u32, &mut lcg);
                    assert_eq!((img.cols as i64, img.rows as i64, skip as i64), (num(2), num(3), num(4)), "{line}");
                    scanner = Some(Scanner::from_binary(img, true, skip));
                    n_img += 1;
                }
                "SCAN" => {
                    pts = scanner.as_ref().unwrap().scan();
                    assert_eq!(pts.len() as i64, num(2), "{line}");
                    assert_eq!(flatten(&pts), want_list(), "{line}");
                    n_scan += 1;
                }
                "EDGES" => {
                    let mut mps = Midpoints::default();
                    let edges = scanner.as_ref().unwrap().scan_edges(&Corners::from_anchors(&pts), &mut mps);
                    assert_eq!(mps.is_incomplete() as i64, num(2), "{line}");
                    let want: Vec<Point<i32>> = t[3..]
                        .chunks(2)
                        .map(|c| {
                            if c[0] == "NONE" {
                                Point::none()
                            } else {
                                Point::new(c[0].parse().unwrap(), c[1].parse().unwrap())
                            }
                        })
                        .collect();
                    let got = if edges.is_empty() { vec![Point::none(); 4] } else { edges };
                    assert_eq!(got, want, "{line}");
                    n_edges += 1;
                }
                "DEDUP" => {
                    cand = (0..12)
                        .map(|_| {
                            let x = (lcg.next() % 200) as i32;
                            let w = 1 + (lcg.next() % 60) as i32;
                            let y = (lcg.next() % 200) as i32;
                            let h = 1 + (lcg.next() % 60) as i32;
                            Anchor::new(x, x + w, y, y + h)
                        })
                        .collect();
                    let got = scanner.as_ref().unwrap().deduplicate_candidates(&cand);
                    assert_eq!(got.len() as i64, num(2), "{line}");
                    assert_eq!(flatten(&got), want_list(), "{line}");
                    n_dedup += 1;
                }
                "FILTER" => {
                    let mut ff = cand.clone();
                    let cutoff = scanner.as_ref().unwrap().filter_candidates(&mut ff);
                    assert_eq!(cutoff as i64, num(2), "{line}");
                    assert_eq!(ff.len() as i64, num(3), "{line}");
                    assert_eq!(flatten(&ff), want_from(4), "{line}");
                    n_filter += 1;
                }
                "SORT" => {
                    let mut sr = cand[0..3].to_vec();
                    let ok = Scanner::sort_top_to_bottom(&mut sr);
                    assert_eq!(ok as i64, num(2), "{line}");
                    assert_eq!(flatten(&sr), want_list(), "{line}");
                    n_sort += 1;
                }
                other => panic!("unknown line kind {other}"),
            }
        }
        assert_eq!((n_img, n_scan, n_dedup, n_filter, n_sort), (64, 64, 64, 64, 64));
        assert_eq!(n_edges, 5);
    }

    #[test]
    fn next_power_of_two_plus_one_matches_cpp() {
        // Scanner::nextPowerOfTwoPlusOne: smallest 2^k + 1 >= v, minimum 3
        assert_eq!(next_power_of_two_plus_one(0), 3);
        assert_eq!(next_power_of_two_plus_one(1), 3);
        assert_eq!(next_power_of_two_plus_one(3), 5);
        assert_eq!(next_power_of_two_plus_one(4), 5);
        assert_eq!(next_power_of_two_plus_one(5), 9);
        assert_eq!(next_power_of_two_plus_one(100), 129);
    }

    /// Colour input: the gray image from `make_image`, then per-pixel jitter (oracle_pre.cpp), same LCG stream.
    fn make_color(idx: u32) -> (Mat, i32) {
        let mut lcg = Lcg(1);
        let (gray, skip) = make_image(idx, &mut lcg);
        let (w, h) = (gray.cols, gray.rows);
        let mut rgb = Mat::new(w, h, 3);
        for y in 0..h {
            for x in 0..w {
                let base = gray.data[y * w + x] as i32;
                let v = (base + (lcg.next() % 9) as i32 - 4).clamp(0, 255);
                let g = (v + (lcg.next() % 9) as i32 - 4).clamp(0, 255);
                let o = (y * w + x) * 3;
                rgb.data[o] = v as u8;
                rgb.data[o + 1] = g as u8;
                rgb.data[o + 2] = v as u8;
            }
        }
        (rgb, skip)
    }

    fn fnv_bytes(data: &[u8]) -> u64 {
        let mut h: u64 = 1469598103934665603;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        h
    }

    /// Preprocessing (Otsu and adaptive paths), Scanner on colour input, and will_it_scan against
    /// oracle_pre.cpp (`tests/data/extractor/preprocess.txt`), 32 images.
    #[test]
    fn preprocess_and_entry_points_match_cpp() {
        let golden = include_str!("../../tests/data/extractor/preprocess.txt");
        let (mut n_pre, mut n_pscan, mut n_will, mut n_gray, mut n_blur) = (0, 0, 0, 0, 0);
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            let num = |i: usize| -> i64 { t[i].parse().unwrap() };
            let idx = num(1) as u32;
            match t[0] {
                "PRE" => {
                    let (rgb, _) = make_color(idx);
                    let pre = preprocess_image(&rgb, num(2) == 1);
                    let ones = pre.data.iter().filter(|&&b| b == 255).count() as i64;
                    assert_eq!((fnv_bytes(&pre.data), ones), (t[3].parse::<u64>().unwrap(), num(4)), "{line}");
                    n_pre += 1;
                }
                "PSCAN" => {
                    let (rgb, skip) = make_color(idx);
                    let pts = Scanner::new(&rgb, num(2) == 1, true, skip).scan();
                    assert_eq!(pts.len() as i64, num(3), "{line}");
                    let want: Vec<i64> = t[4..].iter().map(|s| s.parse().unwrap()).collect();
                    assert_eq!(flatten(&pts), want, "{line}");
                    n_pscan += 1;
                }
                "WILL" => {
                    let (rgb, _) = make_color(idx);
                    assert_eq!(will_it_scan(&rgb) as i64, num(2), "{line}");
                    n_will += 1;
                }
                "GRAY" => {
                    // GRAY <i> <hash>: cv::cvtColor(RGB2GRAY)
                    let (rgb, _) = make_color(idx);
                    assert_eq!(fnv_bytes(&rgb2gray(&rgb).data), t[2].parse::<u64>().unwrap(), "{line}");
                    n_gray += 1;
                }
                "BLUR" => {
                    // BLUR <i> <k> <hash>: GaussianBlur(gray, Size(k, k), 0)
                    let (rgb, _) = make_color(idx);
                    let blurred = gaussian_blur(&rgb2gray(&rgb), num(2) as usize);
                    assert_eq!(fnv_bytes(&blurred.data), t[3].parse::<u64>().unwrap(), "{line}");
                    n_blur += 1;
                }
                other => panic!("unknown line kind {other}"),
            }
        }
        assert_eq!((n_pre, n_pscan, n_will, n_gray, n_blur), (64, 64, 32, 32, 32));
    }
}

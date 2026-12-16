//! Port of libcimbar's extractor module (locate and deskew the code in a photo).

pub mod anchor;
pub mod corners;
pub mod deskewer;
pub mod distortion;
pub mod edge_scan_state;
pub mod extractor;
pub mod extractor_plus;
pub mod geometry;
pub mod midpoints;
pub mod point;
pub mod scan_state;
pub mod scanner;
pub mod undistort;

#[cfg(test)]
mod golden_tests {
    use super::corners::Corners;
    use super::geometry::calculate_midpoints;
    use super::point::Point;

    /// Midpoints against the C++ `Geometry::calculate_midpoints` (oracle_geometry.cpp):
    /// two `CornersTest` cases at full precision, and 300 pseudo-random quads by bit-pattern hash.
    #[test]
    fn midpoints_match_cpp() {
        let golden = include_str!("../../tests/data/extractor/midpoints.txt");
        let mut s: u32 = 1;
        let mut next_coord = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            ((s >> 8) % 1000) as i32
        };
        let mut mid_lines = 0;
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            match t[0] {
                "UNIT" => {
                    let corners = if t[1] == "a" {
                        Corners::new(Point::new(1, 1), Point::new(20, 1), Point::new(1, 30), Point::new(40, 40))
                    } else {
                        Corners::new(Point::new(69, 192), Point::new(840, 156), Point::new(148, 890), Point::new(809, 884))
                    };
                    let mids = calculate_midpoints(&corners);
                    assert_eq!(t[2].parse::<usize>().unwrap(), mids.points().len());
                    for (k, tok) in t[3..].iter().filter(|s| !s.is_empty()).enumerate() {
                        let (x, y) = tok.split_once(',').unwrap();
                        let want = Point::new(x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap());
                        assert_eq!(mids.points()[k], want, "UNIT {} point {k}", t[1]);
                    }
                }
                "MID" => {
                    let i: usize = t[1].parse().unwrap();
                    let corners = Corners::new(
                        Point::new(next_coord(), next_coord()),
                        Point::new(next_coord(), next_coord()),
                        Point::new(next_coord(), next_coord()),
                        Point::new(next_coord(), next_coord()),
                    );
                    let mids = calculate_midpoints(&corners);
                    let mut h: u64 = 1469598103934665603;
                    let mut mix = |v: u64| {
                        for b in v.to_le_bytes() {
                            h ^= b as u64;
                            h = h.wrapping_mul(1099511628211);
                        }
                    };
                    for p in mids.points() {
                        mix(p.x().to_bits());
                        mix(p.y().to_bits());
                    }
                    assert_eq!(mids.points().len(), t[2].parse::<usize>().unwrap(), "quad {i}");
                    assert_eq!(h, t[3].parse::<u64>().unwrap(), "quad {i}");
                    mid_lines += 1;
                }
                other => panic!("unknown line kind {other}"),
            }
        }
        assert_eq!(mid_lines, 300);
    }

    use super::anchor::Anchor;
    use super::edge_scan_state::{EdgeScanState, NOOP as EDGE_NOOP};
    use super::scan_state::{ScanState, NOOP};

    fn fnv(h: &mut u64, v: u32) {
        for b in v.to_le_bytes() {
            *h ^= b as u64;
            *h = h.wrapping_mul(1099511628211);
        }
    }

    /// Same bit stream as oracle_scan.cpp `make_stream`: random runs mixed with jittered 1:1:3:1:1 patterns.
    fn make_stream(seq: u32) -> Vec<bool> {
        let mut s: u32 = 1000u32.wrapping_add(seq.wrapping_mul(7919));
        let mut rnd = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s >> 8
        };
        let mut out = Vec::new();
        let mut active = false;
        while out.len() < 3000 {
            if rnd() % 3 == 0 {
                let k = 1 + rnd() % 4;
                let pat = [1i64, 1, 3, 1, 1];
                for p in pat {
                    let mut len = p * k as i64 + (rnd() % 3) as i64 - 1;
                    if len < 1 {
                        len = 1;
                    }
                    for _ in 0..len {
                        out.push(active);
                    }
                    active = !active;
                }
            } else {
                let len = 1 + rnd() % 12;
                for _ in 0..len {
                    out.push(active);
                }
                active = !active;
            }
        }
        out
    }

    /// Anchor fields, pairwise merge / mergeable / ordering, and the three scanners over 24 streams,
    /// all against oracle_scan.cpp (`tests/data/extractor/anchor_scan.txt`).
    #[test]
    fn anchor_and_scan_match_cpp() {
        let golden = include_str!("../../tests/data/extractor/anchor_scan.txt");
        let mut anchors: Vec<Anchor> = Vec::new();
        let (mut n_afields, mut n_pairs, mut n_scans) = (0, 0, 0);
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            let num = |i: usize| -> i64 { t[i].parse().unwrap() };
            match t[0] {
                "ANCHOR" => anchors.push(Anchor::new(num(1) as i32, num(2) as i32, num(3) as i32, num(4) as i32)),
                "AFIELDS" => {
                    let a = anchors[num(1) as usize];
                    let c = a.center();
                    let got = [c.x() as i64, c.y() as i64, a.xrange() as i64, a.yrange() as i64, a.size() as i64, a.max_range() as i64];
                    let want = [num(2), num(3), num(4), num(5), num(6), num(7)];
                    assert_eq!(got, want, "{line}");
                    n_afields += 1;
                }
                "PAIR" => {
                    let (i, j) = (num(1) as usize, num(2) as usize);
                    let (a, b) = (anchors[i], anchors[j]);
                    let mut m = a;
                    m.merge(&b);
                    assert_eq!(
                        [m.x() as i64, m.xmax() as i64, m.y() as i64, m.ymax() as i64],
                        [num(6), num(7), num(8), num(9)],
                        "{line}"
                    );
                    assert_eq!(a.less_than(&b) as i64, num(5), "{line}");
                    if t[3] != "NA" {
                        assert_eq!(a.is_mergeable(&b, 5) as i64, num(3), "{line}");
                        assert_eq!(a.is_mergeable(&b, 50) as i64, num(4), "{line}");
                    }
                    n_pairs += 1;
                }
                "SCAN114" | "SCAN122" | "EDGE" => {
                    let seq = num(1) as u32;
                    let bits = make_stream(seq);
                    let mut h: u64 = 1469598103934665603;
                    let mut hits = 0i64;
                    match t[0] {
                        "EDGE" => {
                            let mut st = EdgeScanState::default();
                            for (k, &b) in bits.iter().enumerate() {
                                let r = st.process(b);
                                if r != EDGE_NOOP {
                                    fnv(&mut h, k as u32);
                                    fnv(&mut h, r as u32);
                                    hits += 1;
                                }
                            }
                        }
                        kind => {
                            let mut st = if kind == "SCAN114" { ScanState::new_114() } else { ScanState::new_122() };
                            for (k, &b) in bits.iter().enumerate() {
                                let r = st.process(b);
                                if r != NOOP {
                                    fnv(&mut h, k as u32);
                                    fnv(&mut h, r as u32);
                                    hits += 1;
                                }
                            }
                        }
                    }
                    assert_eq!(hits, num(2), "{line}");
                    assert_eq!(h, t[3].parse::<u64>().unwrap(), "{line}");
                    n_scans += 1;
                }
                other => panic!("unknown line kind {other}"),
            }
        }
        assert_eq!((anchors.len(), n_afields, n_pairs, n_scans), (40, 40, 780, 72));
    }
}

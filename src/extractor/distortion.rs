//! Port of extractor/DistortionParameters.h and SimpleCameraCalibration.{h,cpp}.

use super::corners::Corners;
use super::midpoints::Midpoints;
use super::point::Point;
use super::scanner::Scanner;
use crate::mat::Mat;

/// Camera matrix (row-major 3x3) and radial/tangential distortion coefficients.
/// C++ `DistortionParameters` is "valid" when it has a camera matrix; that is `Option::Some` here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistortionParameters {
    pub camera: [f64; 9],
    pub distortion: [f64; 4],
}

fn dist_int(a: Point<i32>, b: Point<i32>) -> f64 {
    (a.squared_distance(&b) as f64).sqrt()
}

fn dist_float(a: Point<f64>, b: Point<f64>) -> f64 {
    a.squared_distance(&b).sqrt()
}

/// `edge_to_anchor_ratio` in SimpleCameraCalibration.cpp: expected ratio of edge distance to anchor width.
fn edge_to_anchor_ratio(size: i32, anchor_size: i32, edge_distance: i32) -> f64 {
    let o0 = Point::new(anchor_size, anchor_size);
    let o4 = Point::new(size / 2, edge_distance);
    let o1 = Point::new(size - anchor_size, anchor_size);
    let omid = Point::new(size / 2, anchor_size);
    dist_int(o4, omid) / dist_int(o0, o1)
}

pub struct SimpleCameraCalibration {
    target_ratio: f64,
}

impl Default for SimpleCameraCalibration {
    fn default() -> Self {
        Self::new()
    }
}

impl SimpleCameraCalibration {
    pub fn new() -> Self {
        // C++ uses _size = 1024 with a 30 px anchor and edge distance 3
        Self { target_ratio: edge_to_anchor_ratio(1024, 30, 3) }
    }

    pub fn target_ratio(&self) -> f64 {
        self.target_ratio
    }

    /// Finds the anchors and edges in `img` and estimates the radial distortion. `None` when the image
    /// does not give four anchors and four edge points.
    pub fn scan(&self, img: &Mat) -> Option<DistortionParameters> {
        let scanner = Scanner::new(img, true, true, 0);
        let anchors = scanner.scan();
        if anchors.len() < 4 {
            return None;
        }
        let corners = Corners::from_anchors(&anchors);
        let mut mps = Midpoints::default();
        let edges = scanner.scan_edges(&corners, &mut mps);
        if edges.len() < 4 {
            return None;
        }
        let factor = self.calculate_distortion_factor(&corners, &mps, &edges);
        Some(naive_radial_undistort(img.cols as i32, img.rows as i32, factor))
    }

    /// Mean deviation of the observed edge/anchor ratios from the target; returns the signed deviation with
    /// the smallest magnitude (the mean is used as the starting value). 0 when no edge is valid.
    pub fn calculate_distortion_factor(&self, corners: &Corners, mps: &Midpoints, edges: &[Point<i32>]) -> f64 {
        let mut ratios = Vec::new();
        get_distortion_factor(&mut ratios, edges[0], mps.top(), corners.top_left(), corners.top_right());
        get_distortion_factor(&mut ratios, edges[1], mps.right(), corners.top_right(), corners.bottom_right());
        get_distortion_factor(&mut ratios, edges[2], mps.bottom(), corners.bottom_right(), corners.bottom_left());
        get_distortion_factor(&mut ratios, edges[3], mps.left(), corners.bottom_left(), corners.top_left());

        if ratios.is_empty() {
            return 0.0;
        }
        let total: f64 = ratios.iter().sum();
        let mut smallest = self.target_ratio - (total / ratios.len() as f64);
        for r in &ratios {
            let dist = self.target_ratio - r;
            if dist.abs() < smallest.abs() {
                smallest = dist;
            }
        }
        smallest
    }
}

/// Adds `observed / expected` distance ratio when the observed edge point is valid.
fn get_distortion_factor(ratios: &mut Vec<f64>, observed: Point<i32>, expected: Point<f64>, start: Point<i32>, end: Point<i32>) {
    if !observed.is_valid() {
        return;
    }
    let rat = dist_float(observed.to_float(), expected) / dist_int(start, end);
    ratios.push(rat);
}

/// Treats `distortion_factor` as k1 with a fixed camera matrix (focal width/4, height/4, centre at half size).
pub fn naive_radial_undistort(width: i32, height: i32, distortion_factor: f64) -> DistortionParameters {
    DistortionParameters {
        camera: [
            (width / 4) as f64,
            0.0,
            (width / 2) as f64,
            0.0,
            (height / 4) as f64,
            (height / 2) as f64,
            0.0,
            0.0,
            1.0,
        ],
        distortion: [distortion_factor, 0.0, 0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses `%.17g` output, which round-trips exactly.
    fn f(s: &str) -> f64 {
        s.parse().unwrap()
    }

    /// Calibration maths against oracle_scc.cpp (`tests/data/extractor/distortion.txt`): the target ratio,
    /// the distortion factor for 200 synthetic corner/midpoint/edge sets (NONE edges included), and the
    /// naive camera matrix for four image sizes. Every value must match bit for bit.
    #[test]
    fn distortion_matches_cpp_golden() {
        let golden = include_str!("../../tests/data/extractor/distortion.txt");
        let cal = SimpleCameraCalibration::new();
        let (mut n_in, mut n_factor, mut n_params) = (0, 0, 0);
        let mut inputs: Vec<(Corners, Midpoints, Vec<Point<i32>>)> = Vec::new();
        for line in golden.lines() {
            let t: Vec<&str> = line.split(' ').collect();
            match t[0] {
                "TARGET" => assert_eq!(cal.target_ratio(), f(t[1]), "{line}"),
                "IN" => {
                    let i = |k: usize| -> i32 { t[k].parse().unwrap() };
                    let corners = Corners::new(
                        Point::new(i(2), i(3)),
                        Point::new(i(4), i(5)),
                        Point::new(i(6), i(7)),
                        Point::new(i(8), i(9)),
                    );
                    let mids: Vec<Point<f64>> = (0..4).map(|k| Point::new(f(t[10 + 2 * k]), f(t[11 + 2 * k]))).collect();
                    let edges: Vec<Point<i32>> = (0..4)
                        .map(|k| Point::new(i(18 + 2 * k), i(19 + 2 * k)))
                        .collect();
                    inputs.push((corners, Midpoints::new(mids), edges));
                    n_in += 1;
                }
                "FACTOR" => {
                    let idx: usize = t[1].parse().unwrap();
                    let (corners, mps, edges) = &inputs[idx];
                    let got = cal.calculate_distortion_factor(corners, mps, edges);
                    assert_eq!(got, f(t[2]), "{line}");
                    n_factor += 1;
                }
                "PARAMS" => {
                    let (w, h): (i32, i32) = (t[2].parse().unwrap(), t[3].parse().unwrap());
                    let dist0 = f(t[13]);
                    let got = naive_radial_undistort(w, h, dist0);
                    for k in 0..9 {
                        assert_eq!(got.camera[k], f(t[4 + k]), "{line} camera[{k}]");
                    }
                    for k in 0..4 {
                        assert_eq!(got.distortion[k], f(t[13 + k]), "{line} dist[{k}]");
                    }
                    n_params += 1;
                }
                other => panic!("unknown line kind {other}"),
            }
        }
        assert_eq!((n_in, n_factor, n_params), (200, 200, 12));
    }
}

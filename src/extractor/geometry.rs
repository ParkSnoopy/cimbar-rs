//! Port of extractor/Geometry.h: line intersection and quad midpoints.

use super::corners::Corners;
use super::midpoints::Midpoints;
use super::point::Point;

/// A line through two points, as `std::pair<floating_point, floating_point>`.
pub type Line = (Point<f64>, Point<f64>);

/// Intersection of two lines, or `Point::none()` when they are (nearly) parallel.
pub fn line_intersection(line_a: Line, line_b: Line) -> Point<f64> {
    // (xdiff, ydiff, determinant) for the line through p and q
    let compute = |p: Point<f64>, q: Point<f64>| {
        let xdiff = q.x() - p.x();
        let ydiff = p.y() - q.y();
        let determinant = q.x() * p.y() - p.x() * q.y();
        (xdiff, ydiff, determinant)
    };
    let (ax, ay, adet) = compute(line_a.0, line_a.1);
    let (bx, by, bdet) = compute(line_b.0, line_b.1);
    let d = ay * bx - ax * by;
    if d.abs() < 1e-8 {
        return Point::none();
    }
    let dx = adet * bx - ax * bdet;
    let dy = ay * bdet - adet * by;
    Point::new(dx / d, dy / d)
}

/// Midpoints of the quad's four edges (top, right, bottom, left), found as where each edge meets
/// the diagonal-intersection-centred axes. Empty when any intersection is undefined; NONE entries
/// are kept when only the final edge intersections fail, as in C++.
pub fn calculate_midpoints(sq: &Corners) -> Midpoints {
    let tl = sq.top_left().to_float();
    let tr = sq.top_right().to_float();
    let bl = sq.bottom_left().to_float();
    let br = sq.bottom_right().to_float();

    let cross1 = (tl, br);
    let cross2 = (tr, bl);
    let center = line_intersection(cross1, cross2);
    if !center.is_valid() {
        return Midpoints::default();
    }
    let right = (tr, br);
    let left = (tl, bl);
    let left_right_inf = line_intersection(right, left);
    if !left_right_inf.is_valid() {
        return Midpoints::default();
    }
    let vertical = (center, left_right_inf);
    let top = (tl, tr);
    let bottom = (bl, br);
    let top_bottom_inf = line_intersection(top, bottom);
    if !top_bottom_inf.is_valid() {
        return Midpoints::default();
    }
    let horizontal = (center, top_bottom_inf);

    let mids = vec![
        line_intersection(top, vertical),
        line_intersection(right, horizontal),
        line_intersection(bottom, vertical),
        line_intersection(left, horizontal),
    ];
    Midpoints::new(mids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f64, y: f64) -> Point<f64> {
        Point::new(x, y)
    }

    #[test]
    fn parallel_lines_have_no_intersection() {
        let a = (pt(0.0, 0.0), pt(1.0, 0.0));
        let b = (pt(0.0, 1.0), pt(1.0, 1.0));
        assert!(!line_intersection(a, b).is_valid());
        let c = (pt(0.0, 0.0), pt(1.0, 1.0));
        let d = (pt(0.0, 1.0), pt(1.0, 0.0));
        assert_eq!(line_intersection(c, d), pt(0.5, 0.5));
    }
}

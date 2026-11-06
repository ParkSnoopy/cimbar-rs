//! Port of extractor/Point.h: a 2-D point over `i32` or `f64`.
//! `NONE` is the sentinel the C++ uses for "no point" (`INT_MIN` or infinity).

use std::ops::{Add, Div, Mul, Sub};

/// Scalar types a `Point` can hold, with the C++ conversions and sentinel.
pub trait Scalar:
    Copy + PartialEq + std::fmt::Debug + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self> + Div<Output = Self>
{
    const NONE: Self;
    fn to_f64(self) -> f64;
    /// C++ implicit conversion from double: truncation toward zero.
    fn from_f64_trunc(v: f64) -> Self;
}

impl Scalar for i32 {
    const NONE: Self = i32::MIN;
    fn to_f64(self) -> f64 {
        self as f64
    }
    fn from_f64_trunc(v: f64) -> Self {
        v as i32
    }
}

impl Scalar for f64 {
    const NONE: Self = f64::INFINITY;
    fn to_f64(self) -> f64 {
        self
    }
    fn from_f64_trunc(v: f64) -> Self {
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point<V> {
    x: V,
    y: V,
}

impl<V: Scalar> Point<V> {
    pub const fn new(x: V, y: V) -> Self {
        Self { x, y }
    }

    pub fn none() -> Self {
        Self { x: V::NONE, y: V::NONE }
    }

    pub fn x(&self) -> V {
        self.x
    }

    pub fn y(&self) -> V {
        self.y
    }

    /// C++ `operator bool`: true unless this is the NONE sentinel.
    pub fn is_valid(&self) -> bool {
        !(self.x == V::NONE && self.y == V::NONE)
    }

    pub fn dot(&self, rhs: &Self) -> V {
        rhs.x * self.x + rhs.y * self.y
    }

    /// `std::pow(dx, 2) + std::pow(dy, 2)` computed in double, then converted to V (truncating), as C++ does.
    pub fn squared_distance(&self, rhs: &Self) -> V {
        let dx = (rhs.x - self.x).to_f64();
        let dy = (rhs.y - self.y).to_f64();
        V::from_f64_trunc(dx * dx + dy * dy)
    }

    pub fn to_float(&self) -> Point<f64> {
        Point::new(self.x.to_f64(), self.y.to_f64())
    }

    pub fn to_int(&self) -> Point<i32> {
        Point::new(i32::from_f64_trunc(self.x.to_f64()), i32::from_f64_trunc(self.y.to_f64()))
    }
}

impl<V: Scalar> Add for Point<V> {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl<V: Scalar> Sub for Point<V> {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl<V: Scalar> Add<V> for Point<V> {
    type Output = Self;
    fn add(self, s: V) -> Self {
        Self::new(self.x + s, self.y + s)
    }
}

impl<V: Scalar> Sub<V> for Point<V> {
    type Output = Self;
    fn sub(self, s: V) -> Self {
        Self::new(self.x - s, self.y - s)
    }
}

impl<V: Scalar> Mul<V> for Point<V> {
    type Output = Self;
    fn mul(self, s: V) -> Self {
        Self::new(self.x * s, self.y * s)
    }
}

impl<V: Scalar> Div<V> for Point<V> {
    type Output = Self;
    fn div(self, d: V) -> Self {
        Self::new(self.x / d, self.y / d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentinels_and_validity() {
        assert!(!Point::<i32>::none().is_valid());
        assert!(!Point::<f64>::none().is_valid());
        assert!(Point::new(0i32, 0).is_valid());
        assert!(Point::new(f64::INFINITY, 1.0).is_valid());
    }

    #[test]
    fn arithmetic_matches_cpp_semantics() {
        let a = Point::new(7i32, -7);
        let b = Point::new(2i32, 3);
        assert_eq!(a + b, Point::new(9, -4));
        assert_eq!(a - b, Point::new(5, -10));
        assert_eq!(a + 1, Point::new(8, -6));
        assert_eq!(a * 2, Point::new(14, -14));
        // integer division truncates toward zero, as C++ does
        assert_eq!(a / 2, Point::new(3, -3));
        assert_eq!(a.dot(&b), 7 * 2 + (-7) * 3);
        assert_eq!(Point::new(0i32, 0).squared_distance(&Point::new(3, 4)), 25);
        // double-to-int conversion truncates (C++ implicit conversion)
        assert_eq!(Point::new(2.9f64, -2.9).to_int(), Point::new(2, -2));
        assert_eq!(Point::new(1i32, 2).to_float(), Point::new(1.0, 2.0));
    }
}

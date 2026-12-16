//! Two-dimensional fixed-point vector.

use crate::angle::Angle;
use crate::fixed::Fixed;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

/// A position, velocity or acceleration in playfield units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Vec2Fx {
    pub x: Fixed,
    pub y: Fixed,
}

impl Vec2Fx {
    pub const ZERO: Vec2Fx = Vec2Fx::new(Fixed::ZERO, Fixed::ZERO);

    #[inline]
    pub const fn new(x: Fixed, y: Fixed) -> Self {
        Vec2Fx { x, y }
    }

    #[inline]
    pub const fn from_ints(x: i32, y: i32) -> Self {
        Vec2Fx::new(Fixed::from_int(x), Fixed::from_int(y))
    }

    /// A vector of length `magnitude` pointing along `angle`.
    #[inline]
    pub fn from_angle(angle: Angle, magnitude: Fixed) -> Self {
        let (sin, cos) = angle.sin_cos();
        Vec2Fx::new(cos * magnitude, sin * magnitude)
    }

    #[inline]
    pub fn scale(self, s: Fixed) -> Self {
        Vec2Fx::new(self.x * s, self.y * s)
    }

    /// Rotate by `angle` (positive rotates from +x toward +y).
    #[inline]
    pub fn rotate(self, angle: Angle) -> Self {
        let (sin, cos) = angle.sin_cos();
        Vec2Fx::new(self.x * cos - self.y * sin, self.x * sin + self.y * cos)
    }

    /// Exact dot product in Q32.32 (raw `i64`), for collision maths.
    #[inline]
    pub fn dot_raw(self, other: Vec2Fx) -> i64 {
        self.x.0 as i64 * other.x.0 as i64 + self.y.0 as i64 * other.y.0 as i64
    }

    /// Exact squared length in Q32.32.
    #[inline]
    pub fn length_squared_raw(self) -> i64 {
        self.dot_raw(self)
    }

    /// Length, rounded down.
    pub fn length(self) -> Fixed {
        Fixed((self.length_squared_raw() as u64).isqrt() as i32)
    }

    /// Direction of the vector.
    #[inline]
    pub fn angle(self) -> Angle {
        Angle::atan2(self.y, self.x)
    }

    /// Lossy conversion for presentation.
    #[inline]
    pub fn to_f32(self) -> [f32; 2] {
        [self.x.to_f32(), self.y.to_f32()]
    }
}

impl Add for Vec2Fx {
    type Output = Vec2Fx;
    #[inline]
    fn add(self, rhs: Vec2Fx) -> Vec2Fx {
        Vec2Fx::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl AddAssign for Vec2Fx {
    #[inline]
    fn add_assign(&mut self, rhs: Vec2Fx) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

impl Sub for Vec2Fx {
    type Output = Vec2Fx;
    #[inline]
    fn sub(self, rhs: Vec2Fx) -> Vec2Fx {
        Vec2Fx::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl SubAssign for Vec2Fx {
    #[inline]
    fn sub_assign(&mut self, rhs: Vec2Fx) {
        self.x -= rhs.x;
        self.y -= rhs.y;
    }
}

impl Neg for Vec2Fx {
    type Output = Vec2Fx;
    #[inline]
    fn neg(self) -> Vec2Fx {
        Vec2Fx::new(-self.x, -self.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_by_quarter_turn() {
        let v = Vec2Fx::from_ints(10, 0).rotate(Angle::QUARTER);
        assert_eq!(v, Vec2Fx::from_ints(0, 10));
    }

    #[test]
    fn length_of_pythagorean_triple() {
        assert_eq!(Vec2Fx::from_ints(3, 4).length(), Fixed::from_int(5));
    }

    #[test]
    fn from_angle_points_down() {
        let v = Vec2Fx::from_angle(Angle::DOWN, Fixed::from_int(2));
        assert_eq!(v, Vec2Fx::from_ints(0, 2));
    }
}

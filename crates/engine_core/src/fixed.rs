//! Signed Q16.16 fixed-point scalar.
//!
//! The playfield is 720 × 960 units and gameplay values stay well inside
//! ±32 768, so 16 integer bits are plenty while 16 fractional bits give a
//! resolution of ~0.000015 units. Multiplication and division widen to `i64`.
//!
//! Rounding rule: every operation that drops fractional bits rounds toward
//! negative infinity (an arithmetic right shift). This is the single,
//! documented rounding mode of the simulation.

use std::fmt;
use std::ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign};

/// Q16.16 fixed-point number.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Fixed(pub i32);

impl Fixed {
    pub const FRAC_BITS: u32 = 16;
    pub const SCALE: i32 = 1 << Self::FRAC_BITS;

    pub const ZERO: Fixed = Fixed(0);
    pub const ONE: Fixed = Fixed(Self::SCALE);
    pub const HALF: Fixed = Fixed(Self::SCALE / 2);
    pub const MAX: Fixed = Fixed(i32::MAX);
    pub const MIN: Fixed = Fixed(i32::MIN);

    /// Construct from a whole number.
    #[inline]
    pub const fn from_int(value: i32) -> Self {
        Fixed(value << Self::FRAC_BITS)
    }

    /// Construct from the raw Q16.16 bit pattern.
    #[inline]
    pub const fn from_raw(raw: i32) -> Self {
        Fixed(raw)
    }

    /// The raw Q16.16 bit pattern.
    #[inline]
    pub const fn raw(self) -> i32 {
        self.0
    }

    /// `num / den` as a fixed-point value, rounded toward negative infinity.
    ///
    /// Useful for exact authoring constants such as "340 units per second at
    /// 120 Hz": `Fixed::from_ratio(340, 120)`.
    #[inline]
    pub const fn from_ratio(num: i32, den: i32) -> Self {
        Fixed((((num as i64) << Self::FRAC_BITS).div_euclid(den as i64)) as i32)
    }

    /// Convert an authoring constant. Deterministic: IEEE multiplication and
    /// `round` are exact operations.
    #[inline]
    pub fn from_f64(value: f64) -> Self {
        Fixed((value * Self::SCALE as f64).round() as i32)
    }

    /// Lossy conversion for presentation (rendering, debug output).
    #[inline]
    pub fn to_f32(self) -> f32 {
        self.0 as f32 / Self::SCALE as f32
    }

    /// Integer part, rounded toward negative infinity.
    #[inline]
    pub const fn floor_int(self) -> i32 {
        self.0 >> Self::FRAC_BITS
    }

    #[inline]
    pub const fn abs(self) -> Self {
        Fixed(self.0.abs())
    }

    #[inline]
    pub const fn signum(self) -> i32 {
        self.0.signum()
    }

    #[inline]
    pub fn min(self, other: Self) -> Self {
        Ord::min(self, other)
    }

    #[inline]
    pub fn max(self, other: Self) -> Self {
        Ord::max(self, other)
    }

    #[inline]
    pub fn clamp(self, lo: Self, hi: Self) -> Self {
        Ord::clamp(self, lo, hi)
    }

    /// Square root; negative inputs return zero.
    pub fn sqrt(self) -> Self {
        if self.0 <= 0 {
            return Fixed::ZERO;
        }
        // sqrt(raw / 2^16) * 2^16 == sqrt(raw * 2^16)
        let widened = (self.0 as u64) << Self::FRAC_BITS;
        Fixed(widened.isqrt() as i32)
    }

    /// Multiply then shift; the widened product never overflows.
    #[inline]
    const fn mul_raw(a: i32, b: i32) -> i32 {
        (((a as i64) * (b as i64)) >> Self::FRAC_BITS) as i32
    }
}

impl fmt::Debug for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}fx", self.to_f32())
    }
}

impl fmt::Display for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_f32())
    }
}

impl Add for Fixed {
    type Output = Fixed;
    #[inline]
    fn add(self, rhs: Fixed) -> Fixed {
        Fixed(self.0 + rhs.0)
    }
}

impl AddAssign for Fixed {
    #[inline]
    fn add_assign(&mut self, rhs: Fixed) {
        self.0 += rhs.0;
    }
}

impl Sub for Fixed {
    type Output = Fixed;
    #[inline]
    fn sub(self, rhs: Fixed) -> Fixed {
        Fixed(self.0 - rhs.0)
    }
}

impl SubAssign for Fixed {
    #[inline]
    fn sub_assign(&mut self, rhs: Fixed) {
        self.0 -= rhs.0;
    }
}

impl Neg for Fixed {
    type Output = Fixed;
    #[inline]
    fn neg(self) -> Fixed {
        Fixed(-self.0)
    }
}

impl Mul for Fixed {
    type Output = Fixed;
    #[inline]
    fn mul(self, rhs: Fixed) -> Fixed {
        Fixed(Self::mul_raw(self.0, rhs.0))
    }
}

impl MulAssign for Fixed {
    #[inline]
    fn mul_assign(&mut self, rhs: Fixed) {
        *self = *self * rhs;
    }
}

impl Mul<i32> for Fixed {
    type Output = Fixed;
    #[inline]
    fn mul(self, rhs: i32) -> Fixed {
        Fixed(self.0 * rhs)
    }
}

impl Div for Fixed {
    type Output = Fixed;
    /// Division rounds toward negative infinity. Panics on division by zero.
    #[allow(clippy::suspicious_arithmetic_impl)] // the shift is the fixed-point rescale
    #[inline]
    fn div(self, rhs: Fixed) -> Fixed {
        Fixed((((self.0 as i64) << Self::FRAC_BITS).div_euclid(rhs.0 as i64)) as i32)
    }
}

impl Div<i32> for Fixed {
    type Output = Fixed;
    #[inline]
    fn div(self, rhs: i32) -> Fixed {
        Fixed(self.0.div_euclid(rhs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_round_trips() {
        let a = Fixed::from_int(3);
        let b = Fixed::HALF;
        assert_eq!(a * b, Fixed::from_ratio(3, 2));
        assert_eq!(a / b, Fixed::from_int(6));
        assert_eq!(a + b - b, a);
        assert_eq!(-a, Fixed::from_int(-3));
    }

    #[test]
    fn rounding_is_toward_negative_infinity() {
        // -1 raw unit halved must floor to -1, not truncate to 0.
        assert_eq!(Fixed(-1) * Fixed::HALF, Fixed(-1));
        assert_eq!(Fixed::from_ratio(-1, 3).raw(), -21846);
        assert_eq!(Fixed::from_ratio(-1, 1 << 17).raw(), -1);
    }

    #[test]
    fn sqrt_is_exact_for_squares() {
        assert_eq!(Fixed::from_int(81).sqrt(), Fixed::from_int(9));
        assert_eq!(Fixed::from_ratio(1, 4).sqrt(), Fixed::HALF);
        assert_eq!(Fixed::from_int(-4).sqrt(), Fixed::ZERO);
    }

    #[test]
    fn authoring_conversions() {
        assert_eq!(Fixed::from_f64(1.5), Fixed::from_ratio(3, 2));
        assert!((Fixed::from_ratio(340, 120).to_f32() - 2.8333).abs() < 1e-4);
    }
}

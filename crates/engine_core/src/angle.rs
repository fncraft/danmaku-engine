//! Binary angles and deterministic trigonometry.
//!
//! An [`Angle`] stores a fraction of a full turn in a `u32`, where `2^32`
//! is one revolution. Addition wraps naturally, so spirals can rotate forever
//! without drift or range reduction.
//!
//! Orientation follows the playfield's screen coordinates: `0` points along
//! +x (right) and angles increase toward +y (down). A quarter turn therefore
//! aims straight down the screen.
//!
//! `sin`/`cos` use a quarter-wave lookup table generated at compile time and
//! linear interpolation in integer arithmetic. `atan2` uses CORDIC. Neither
//! touches the platform's libm, so results are bit-identical everywhere.

use crate::fixed::Fixed;
use std::f64::consts::PI;
use std::fmt;
use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

/// A fraction of a full turn (`2^32` = 360°).
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Angle(pub u32);

/// log2 of the number of table steps per quarter turn.
const QUARTER_BITS: u32 = 12;
const QUARTER_STEPS: usize = 1 << QUARTER_BITS;
/// Bits of the angle that select a table step over a full turn.
const INDEX_BITS: u32 = QUARTER_BITS + 2;
/// Bits remaining below the index, used for interpolation.
const FRAC_BITS: u32 = 32 - INDEX_BITS;

/// `sin(i/QUARTER_STEPS * π/2)` in Q16.16 for `i` in `0..=QUARTER_STEPS`.
static QUARTER_SINE: [i32; QUARTER_STEPS + 1] = build_quarter_sine();

const fn const_sin(x: f64) -> f64 {
    // Taylor series; x ∈ [0, π/2] so 12 terms are far below Q16.16 resolution.
    let x2 = x * x;
    let mut term = x;
    let mut sum = x;
    let mut n = 1.0;
    let mut i = 0;
    while i < 12 {
        term = -term * x2 / ((n + 1.0) * (n + 2.0));
        sum += term;
        n += 2.0;
        i += 1;
    }
    sum
}

const fn build_quarter_sine() -> [i32; QUARTER_STEPS + 1] {
    let mut table = [0i32; QUARTER_STEPS + 1];
    let mut i = 0;
    while i <= QUARTER_STEPS {
        let x = (i as f64) * (PI / 2.0) / (QUARTER_STEPS as f64);
        // Values are non-negative, so +0.5 then truncation rounds to nearest.
        table[i] = (const_sin(x) * 65536.0 + 0.5) as i32;
        i += 1;
    }
    table
}

/// `sin` at a full-turn table index in `0..4*QUARTER_STEPS` (wrapping).
#[inline]
fn table_sin(index: u32) -> i32 {
    let index = index as usize & (4 * QUARTER_STEPS - 1);
    let quadrant = index / QUARTER_STEPS;
    let offset = index % QUARTER_STEPS;
    match quadrant {
        0 => QUARTER_SINE[offset],
        1 => QUARTER_SINE[QUARTER_STEPS - offset],
        2 => -QUARTER_SINE[offset],
        _ => -QUARTER_SINE[QUARTER_STEPS - offset],
    }
}

/// CORDIC rotation angles `atan(2^-i)` as binary angles.
static CORDIC_ATAN: [u32; 30] = build_cordic_table();

const fn const_atan_small(x: f64) -> f64 {
    // Series converges for |x| <= 1/2; x = 1 is handled exactly by the caller.
    let x2 = x * x;
    let mut power = x;
    let mut sum = 0.0;
    let mut k = 0;
    while k < 40 {
        let denom = (2 * k + 1) as f64;
        if k % 2 == 0 {
            sum += power / denom;
        } else {
            sum -= power / denom;
        }
        power *= x2;
        k += 1;
    }
    sum
}

const fn build_cordic_table() -> [u32; 30] {
    let mut table = [0u32; 30];
    table[0] = 1 << 29; // atan(1) = π/4 = 1/8 turn
    let mut i = 1;
    while i < 30 {
        let x = 1.0 / ((1u64 << i) as f64);
        let turns = const_atan_small(x) / (2.0 * PI);
        table[i] = (turns * 4294967296.0 + 0.5) as u32;
        i += 1;
    }
    table
}

impl Angle {
    pub const ZERO: Angle = Angle(0);
    pub const QUARTER: Angle = Angle(1 << 30);
    pub const HALF: Angle = Angle(1 << 31);
    /// Straight down the playfield.
    pub const DOWN: Angle = Self::QUARTER;
    /// Straight up the playfield.
    pub const UP: Angle = Angle(3 << 30);

    /// Exact rational fraction of a turn: `num / den` revolutions.
    #[inline]
    pub const fn from_turns(num: i64, den: i64) -> Self {
        Angle(((num << 32) / den) as u32)
    }

    /// Whole degrees (exact up to the angle's resolution).
    #[inline]
    pub const fn degrees(deg: i64) -> Self {
        Self::from_turns(deg, 360)
    }

    /// Authoring conversion from fractional degrees.
    pub fn from_degrees_f64(deg: f64) -> Self {
        let turns = deg / 360.0;
        let frac = turns - turns.floor();
        Angle((frac * 4294967296.0).round() as u64 as u32)
    }

    /// Lossy conversion for presentation.
    pub fn to_radians_f32(self) -> f32 {
        (self.0 as f64 / 4294967296.0 * 2.0 * PI) as f32
    }

    pub fn to_degrees_f64(self) -> f64 {
        self.0 as f64 / 4294967296.0 * 360.0
    }

    /// Deterministic sine in Q16.16.
    pub fn sin(self) -> Fixed {
        let index = self.0 >> FRAC_BITS;
        let frac = (self.0 & ((1 << FRAC_BITS) - 1)) as i64;
        let a = table_sin(index) as i64;
        let b = table_sin(index.wrapping_add(1)) as i64;
        Fixed((a + (((b - a) * frac) >> FRAC_BITS)) as i32)
    }

    /// Deterministic cosine in Q16.16.
    #[inline]
    pub fn cos(self) -> Fixed {
        (self + Self::QUARTER).sin()
    }

    /// `(cos, sin)` pair.
    #[inline]
    pub fn sin_cos(self) -> (Fixed, Fixed) {
        (self.sin(), self.cos())
    }

    /// Angle of the vector `(x, y)`. Returns [`Angle::ZERO`] for the zero vector.
    pub fn atan2(y: Fixed, x: Fixed) -> Angle {
        let (mut x, mut y) = (x.0 as i64, y.0 as i64);
        if x == 0 && y == 0 {
            return Angle::ZERO;
        }
        // Widen for precision during the shifts.
        x <<= 16;
        y <<= 16;
        // Rotate into the right half-plane; CORDIC converges for |θ| < ~99°.
        let mut z: u32 = 0;
        if x < 0 {
            x = -x;
            y = -y;
            z = Self::HALF.0;
        }
        for (i, &step) in CORDIC_ATAN.iter().enumerate() {
            let (dx, dy) = (y >> i, x >> i);
            if y > 0 {
                x += dx;
                y -= dy;
                z = z.wrapping_add(step);
            } else {
                x -= dx;
                y += dy;
                z = z.wrapping_sub(step);
            }
        }
        Angle(z)
    }

    /// Signed difference `self - other` in the range `[-½ turn, ½ turn)`.
    #[inline]
    pub fn signed_delta(self, other: Angle) -> i32 {
        self.0.wrapping_sub(other.0) as i32
    }
}

impl fmt::Debug for Angle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.3}°", self.to_degrees_f64())
    }
}

impl Add for Angle {
    type Output = Angle;
    #[inline]
    fn add(self, rhs: Angle) -> Angle {
        Angle(self.0.wrapping_add(rhs.0))
    }
}

impl AddAssign for Angle {
    #[inline]
    fn add_assign(&mut self, rhs: Angle) {
        self.0 = self.0.wrapping_add(rhs.0);
    }
}

impl Sub for Angle {
    type Output = Angle;
    #[inline]
    fn sub(self, rhs: Angle) -> Angle {
        Angle(self.0.wrapping_sub(rhs.0))
    }
}

impl SubAssign for Angle {
    #[inline]
    fn sub_assign(&mut self, rhs: Angle) {
        self.0 = self.0.wrapping_sub(rhs.0);
    }
}

impl Neg for Angle {
    type Output = Angle;
    #[inline]
    fn neg(self) -> Angle {
        Angle(self.0.wrapping_neg())
    }
}

impl Mul<i32> for Angle {
    type Output = Angle;
    #[inline]
    fn mul(self, rhs: i32) -> Angle {
        Angle(self.0.wrapping_mul(rhs as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Fixed, b: f64, tolerance: f64) -> bool {
        (a.to_f32() as f64 - b).abs() <= tolerance
    }

    #[test]
    fn cardinal_values_are_exact() {
        assert_eq!(Angle::ZERO.sin(), Fixed::ZERO);
        assert_eq!(Angle::QUARTER.sin(), Fixed::ONE);
        assert_eq!(Angle::HALF.sin(), Fixed::ZERO);
        assert_eq!(Angle::UP.sin(), -Fixed::ONE);
        assert_eq!(Angle::ZERO.cos(), Fixed::ONE);
    }

    #[test]
    fn sine_matches_libm_closely() {
        for deg in (0..3600).step_by(7) {
            let a = Angle::from_degrees_f64(deg as f64 / 10.0);
            let expected = (deg as f64 / 10.0).to_radians().sin();
            assert!(
                close(a.sin(), expected, 3e-5),
                "sin({}) = {:?}",
                deg,
                a.sin()
            );
        }
    }

    #[test]
    fn atan2_inverts_sin_cos() {
        for deg in (0..360).step_by(5) {
            let a = Angle::degrees(deg);
            let back = Angle::atan2(a.sin() * 100, a.cos() * 100);
            let err = back.signed_delta(a).unsigned_abs();
            // within ~0.01°
            assert!(
                err < ((1u64 << 32) / 36_000) as u32,
                "deg {deg}: got {back:?}"
            );
        }
    }

    #[test]
    fn angles_wrap() {
        assert_eq!(Angle::UP + Angle::QUARTER, Angle::ZERO);
        assert_eq!(Angle::degrees(-90), Angle::UP);
        assert_eq!(Angle::degrees(45) * 8, Angle::ZERO);
    }
}

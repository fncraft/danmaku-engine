//! Deterministic pseudo-random numbers (PCG32, XSH-RR variant).
//!
//! Gameplay keeps separate streams per responsibility (encounters, patterns,
//! drops) so that, for example, adding a pickup cannot change a boss attack.
//! Cosmetic randomness must never use these generators.

use crate::angle::Angle;
use crate::fixed::Fixed;
use crate::hash::StateHasher;

const MULTIPLIER: u64 = 6364136223846793005;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeterministicRng {
    state: u64,
    increment: u64,
}

impl DeterministicRng {
    /// Create a generator from a seed and a stream selector. Distinct
    /// `stream` values give statistically independent sequences.
    pub fn new(seed: u64, stream: u64) -> Self {
        let mut rng = DeterministicRng {
            state: 0,
            increment: (stream << 1) | 1,
        };
        rng.next_u32();
        rng.state = rng.state.wrapping_add(seed);
        rng.next_u32();
        rng
    }

    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(MULTIPLIER).wrapping_add(self.increment);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    /// Uniform integer in `0..bound` (multiply-shift; `bound` must be > 0).
    pub fn below(&mut self, bound: u32) -> u32 {
        ((self.next_u32() as u64 * bound as u64) >> 32) as u32
    }

    /// Uniform value in `[0, 1)`.
    pub fn unit(&mut self) -> Fixed {
        Fixed((self.next_u32() >> 16) as i32)
    }

    /// Uniform value in `[lo, hi)`.
    pub fn range(&mut self, lo: Fixed, hi: Fixed) -> Fixed {
        lo + (hi - lo) * self.unit()
    }

    /// Uniformly distributed angle.
    pub fn angle(&mut self) -> Angle {
        Angle(self.next_u32())
    }

    pub fn hash_into(&self, hasher: &mut StateHasher) {
        hasher.write_u64(self.state);
        hasher.write_u64(self.increment);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = DeterministicRng::new(42, 1);
        let mut b = DeterministicRng::new(42, 1);
        for _ in 0..1000 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
    }

    #[test]
    fn streams_differ() {
        let mut a = DeterministicRng::new(42, 1);
        let mut b = DeterministicRng::new(42, 2);
        let same = (0..64).filter(|_| a.next_u32() == b.next_u32()).count();
        assert!(same < 4);
    }

    #[test]
    fn below_stays_in_range() {
        let mut rng = DeterministicRng::new(7, 0);
        assert!((0..10_000).all(|_| rng.below(13) < 13));
    }
}

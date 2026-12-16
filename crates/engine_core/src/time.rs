//! Simulation time.
//!
//! The simulation advances in fixed 120 Hz ticks. Every gameplay duration is
//! expressed in ticks; no gameplay system may read the wall clock.
//!
//! [`FixedStepClock`] converts real elapsed time into a whole number of ticks
//! using exact rational accounting (nanoseconds × tick rate), so no rounding
//! error accumulates however long the game runs.

use std::time::Duration;

/// Simulation ticks per second.
pub const TICK_RATE: u32 = 120;

/// An absolute simulation tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tick(pub u64);

/// A span of simulation ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DurationTicks(pub u32);

impl DurationTicks {
    /// Whole seconds as ticks.
    pub const fn seconds(s: u32) -> Self {
        DurationTicks(s * TICK_RATE)
    }

    /// Milliseconds as ticks, rounded to the nearest tick.
    pub const fn millis(ms: u32) -> Self {
        DurationTicks((ms * TICK_RATE + 500) / 1000)
    }
}

const NANOS_PER_SECOND: u128 = 1_000_000_000;

/// Accumulates wall-clock time and releases it as fixed simulation steps.
#[derive(Clone, Debug)]
pub struct FixedStepClock {
    /// Unconsumed time, in units of `1 / (TICK_RATE × 10^9)` seconds.
    accumulator: u128,
    /// Upper bound on ticks released per [`advance`](Self::advance) call.
    max_ticks_per_advance: u32,
}

impl FixedStepClock {
    /// `max_ticks_per_advance` bounds catch-up after a stall (window drag,
    /// breakpoint, slow frame). Excess time is discarded instead of making the
    /// game fast-forward — the "spiral of death" guard.
    pub fn new(max_ticks_per_advance: u32) -> Self {
        FixedStepClock {
            accumulator: 0,
            max_ticks_per_advance,
        }
    }

    /// Add elapsed wall-clock time; returns how many ticks to simulate now.
    pub fn advance(&mut self, elapsed: Duration) -> u32 {
        self.accumulator += elapsed.as_nanos() * TICK_RATE as u128;
        let available = self.accumulator / NANOS_PER_SECOND;
        let ticks = available.min(self.max_ticks_per_advance as u128);
        if available > ticks {
            // Drop the backlog, keeping only the sub-tick remainder.
            self.accumulator %= NANOS_PER_SECOND;
        } else {
            self.accumulator -= ticks * NANOS_PER_SECOND;
        }
        ticks as u32
    }

    /// Progress toward the next tick in `[0, 1)`, for render interpolation.
    pub fn alpha(&self) -> f32 {
        (self.accumulator as f64 / NANOS_PER_SECOND as f64) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_rational_accounting() {
        let mut clock = FixedStepClock::new(u32::MAX);
        // 1/60 s does not divide into nanoseconds evenly; after 60 frames we
        // must have produced exactly 120 ticks with no drift.
        let frame = Duration::from_nanos(16_666_667);
        let total: u32 = (0..60).map(|_| clock.advance(frame)).sum();
        assert_eq!(total, 120);
        assert!(clock.alpha() < 0.001);
    }

    #[test]
    fn stalls_are_clamped() {
        let mut clock = FixedStepClock::new(8);
        assert_eq!(clock.advance(Duration::from_secs(5)), 8);
        assert_eq!(clock.advance(Duration::ZERO), 0);
    }

    #[test]
    fn durations() {
        assert_eq!(DurationTicks::millis(300), DurationTicks(36));
        assert_eq!(DurationTicks::seconds(2), DurationTicks(240));
    }
}

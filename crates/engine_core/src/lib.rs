//! # engine_core
//!
//! The lowest layer of the workspace: deterministic numeric types, simulation
//! time, random number generation and state hashing.
//!
//! Everything in this crate is **platform independent and bit-exact**. Gameplay
//! code must express positions, velocities, angles and durations using these
//! types so that identical inputs produce identical simulations on every
//! machine (see PLAN.md §14, "Determinism and replays").
//!
//! Floating point appears in exactly two places:
//!
//! * `const` evaluation of lookup tables, which the compiler performs
//!   deterministically, and
//! * explicit `from_f64` / `to_f32` conversions used for authoring constants
//!   and for handing data to the renderer. IEEE-754 basic operations and
//!   rounding are correctly rounded, so these are reproducible too.

pub mod angle;
pub mod fixed;
pub mod hash;
pub mod rng;
pub mod time;
pub mod vec2;

pub use angle::Angle;
pub use fixed::Fixed;
pub use hash::{StateHash, StateHasher};
pub use rng::DeterministicRng;
pub use time::{DurationTicks, FixedStepClock, TICK_RATE, Tick};
pub use vec2::Vec2Fx;

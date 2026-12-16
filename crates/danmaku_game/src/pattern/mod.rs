//! The pattern builder API.
//!
//! Attacks are ordinary Rust functions that describe a timeline:
//!
//! ```
//! use danmaku::Layer;
//! use danmaku_game::pattern::{PatternBuilder, Shot};
//! use engine_core::Angle;
//!
//! fn eightfold(p: &mut PatternBuilder) {
//!     p.tempo(144);
//!     p.repeat(32, |p, i| {
//!         let rotation = Angle::degrees(4) * i as i32;
//!         p.ring(8, Shot::new(Layer(0)).speed(90).angle(rotation));
//!         p.ring(8, Shot::new(Layer(1)).speed(110).angle(-rotation));
//!         p.wait_beats(1, 4);
//!     });
//! }
//!
//! let pattern = danmaku_game::pattern::compile("eightfold", eightfold).unwrap();
//! assert_eq!(pattern.len(), 64);
//! ```
//!
//! Compilation runs the function once and records every emission at an
//! exact rational time, so musical subdivisions that do not divide 120 Hz
//! evenly (a quarter beat at 144 BPM is 12.5 ticks) stay aligned forever.
//! The compiled [`Pattern`] is plain data, validated up front (zero-length
//! loops, empty formations, unknown sprites, excessive simultaneous
//! emission), and replayed by a [`PatternRunner`] that loops it.
//!
//! Anything decided at emission time — aiming at the player, random
//! angles, random positions — is described declaratively in the [`Shot`]
//! and resolved by the runner using the pattern random stream.

mod builder;
mod runner;
mod shot;

pub use builder::{
    Action, Ease, Formation, MAX_SPAWNS_PER_TICK, Pattern, PatternBuilder, PatternError, Tracks,
    compile, compile_with_sprites,
};
pub use runner::{EmitContext, MoveOrder, PatternId, PatternLibrary, PatternRunner};
pub use shot::{Aim, Origin, Shot, ShotStyle};

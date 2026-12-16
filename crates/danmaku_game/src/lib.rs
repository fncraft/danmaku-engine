//! # danmaku_game
//!
//! A deterministic, headless framework for danmaku (bullet hell) games. It
//! has no window, GPU, audio device or wall clock: feed a [`Run`] one
//! [`InputFrame`] per tick and it advances exactly 1/120 s, identically on
//! every machine. A whole campaign can be simulated in a terminal, tested,
//! benchmarked and replayed.
//!
//! What it provides:
//!
//! * [`pattern`]: attacks written as Rust functions on a timeline (rings,
//!   fans, lines, circles, growing squares; aimed, random or fixed;
//!   curving, accelerating, changing layer), compiled to exact tick
//!   schedules and validated up front;
//! * [`stage`]: stages as timelines of waves, waits and a boss;
//! * [`enemy`]: enemies following scripted paths and firing patterns;
//! * [`boss`]: bosses as state machines over phases (named attacks,
//!   health, timeouts, capture bonuses, movement);
//! * [`Run`]: the player, lives, shots, score items, extends, collisions,
//!   grazing and the campaign, from the first stage to the outcome.
//!
//! What the game provides, through [`GameRules`]: its content (patterns,
//! stages, bosses), its [`Settings`], how the player shoots, and any
//! mechanics of its own (bombs, layer switching, meters, abilities).
//! Projectile *layers* are plain numbers (`danmaku::Layer`); the rules
//! decide which ones can hurt the player at any moment.
//!
//! ```
//! use danmaku::{BulletTemplate, Layer, SpriteId};
//! use danmaku_game::dialogue::Line;
//! use danmaku_game::boss::{BossDef, BossPhase, Movement};
//! use danmaku_game::pattern::{PatternLibrary, Shot};
//! use danmaku_game::stage::{BossFn, StageDef, StageEvent, StageFn};
//! use danmaku_game::{
//!     Difficulty, GameRules, InputFrame, Run, RunConfig, Settings, World,
//! };
//! use engine_core::{Angle, DurationTicks, Fixed, Vec2Fx};
//!
//! struct Minimal;
//!
//! fn boss(lib: &PatternLibrary, _: Difficulty) -> BossDef {
//!     BossDef {
//!         name: "boss".into(),
//!         title: "boss.title".into(),
//!         home: Vec2Fx::from_ints(360, 200),
//!         radius: Fixed::from_int(30),
//!         phases: vec![BossPhase {
//!             name: None,
//!             health: 300,
//!             timeout: DurationTicks::seconds(20),
//!             pattern: lib.id("ring").unwrap(),
//!             movement: Movement::Still,
//!             survival: false,
//!             no_bomb: false,
//!             capture_bonus: 10_000,
//!         }],
//!         repeat: false,
//!     }
//! }
//!
//! const INTRO: &[Line] = &[Line::new("Pilot", "Here they come!")];
//! fn stage() -> StageDef {
//!     StageDef {
//!         title: "stage".into(),
//!         subtitle: "".into(),
//!         timeline: vec![
//!             (0, StageEvent::Dialogue(INTRO)),
//!             (0, StageEvent::Boss(boss)),
//!             (0, StageEvent::End),
//!         ],
//!     }
//! }
//!
//! impl GameRules for Minimal {
//!     fn settings() -> &'static Settings {
//!         &Settings::DEFAULT
//!     }
//!     fn library(_: Difficulty) -> PatternLibrary {
//!         let mut lib = PatternLibrary::new();
//!         lib.add("ring", |p| {
//!             p.ring(16, Shot::new(Layer(0)).speed(100));
//!             p.wait_seconds(1, 1);
//!         });
//!         lib
//!     }
//!     fn campaign() -> &'static [StageFn] {
//!         &[stage]
//!     }
//!     fn bosses() -> &'static [BossFn] {
//!         &[boss]
//!     }
//!     fn practice_target(lib: &PatternLibrary, _: &str, _: bool) -> BossDef {
//!         boss(lib, Difficulty::Normal)
//!     }
//!     fn new(_: &RunConfig) -> Self {
//!         Minimal
//!     }
//!     fn fire(&mut self, world: &mut World, _: InputFrame) {
//!         let shot = BulletTemplate::new(Fixed::from_int(5), Layer(0), SpriteId(0));
//!         let speed = Fixed::from_int(15);
//!         world.shots.queue(shot.spawn(world.player.position, Angle::UP, speed));
//!     }
//! }
//!
//! let mut run = Run::<Minimal>::new(&RunConfig::default());
//! run.tick(InputFrame::NONE);
//! run.tick(InputFrame::SHOOT); // reveal
//! run.tick(InputFrame::SHOOT); // holding does not dismiss
//! assert!(run.dialogue.as_ref().unwrap().complete());
//! assert!(run.boss.is_none());
//! run.tick(InputFrame::NONE);
//! run.tick(InputFrame::SHOOT); // dismiss
//! assert!(run.dialogue.is_none());
//! for _ in 0..600 {
//!     run.tick(InputFrame::SHOOT);
//! }
//! assert!(run.boss.is_some());
//! ```

pub mod boss;
pub mod dialogue;
pub mod difficulty;
pub mod enemy;
pub mod input;
pub mod pattern;
pub mod pickups;
pub mod player;
pub mod run;
pub mod settings;
pub mod stage;

pub use boss::{Boss, BossState};
pub use difficulty::Difficulty;
pub use enemy::{Enemy, EnemySpec, EnemyType, EnemyWorld};
pub use input::InputFrame;
pub use pickups::PickupWorld;
pub use player::Player;
pub use run::{
    FrameEvents, GameRules, Mode, Outcome, RandomStreams, Run, RunConfig, Score, Stats, World,
    practice_phases,
};
pub use settings::{ItemValues, PlayerSettings, Settings};

/// Re-exported so games need not depend on them directly.
pub use danmaku;
pub use engine_core;

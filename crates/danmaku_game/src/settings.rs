//! Numbers a game fixes once: playfield size, player movement, scoring and
//! run pacing. Every value has a sensible default ([`Settings::DEFAULT`]),
//! so a game only overrides what it cares about:
//!
//! ```
//! use danmaku_game::Settings;
//!
//! static SETTINGS: Settings = Settings {
//!     starting_lives: [4, 3, 2, 2],
//!     ..Settings::DEFAULT
//! };
//! ```
//!
//! Speeds are in units per tick (the simulation runs at
//! [`TICK_RATE`] ticks per second) and are usually written with
//! `Fixed::from_ratio(units_per_second, TICK_RATE as i32)`.

use engine_core::{DurationTicks, Fixed, TICK_RATE, Vec2Fx};

/// How the player moves and where it appears.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerSettings {
    /// Where the player starts and respawns.
    pub spawn: Vec2Fx,
    /// Collision radius of the player's hitbox.
    pub hitbox_radius: Fixed,
    /// Closest the player's centre may come to a playfield edge.
    pub margin: Fixed,
    /// Units per tick, unfocused and focused (holding FOCUS).
    pub speed: Fixed,
    pub focused_speed: Fixed,
    /// Invulnerability after a miss.
    pub respawn_protection: DurationTicks,
    /// Ticks between volleys while SHOOT is held.
    pub shot_interval: u32,
}

/// Point values of the score items the engine itself drops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemValues {
    /// One per enemy projectile cancelled when a boss phase ends.
    pub cancelled_bullet: u32,
    /// Each of the items a defeated enemy drops.
    pub enemy_drop: u32,
}

/// Fixed parameters of a game. See the [module docs](self).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Playfield size in units; the origin is the top-left corner and y
    /// grows downwards.
    pub playfield: Vec2Fx,
    /// Projectiles, shots and departing enemies are removed this far
    /// outside the playfield.
    pub cleanup_margin: Fixed,
    pub player: PlayerSettings,
    /// Projectiles that pass within this distance of the hitbox are offered
    /// to [`GameRules::grazes`](crate::GameRules::grazes).
    pub graze_radius: Fixed,
    /// Lives at the start of a run, by difficulty (Easy to Lunatic).
    pub starting_lives: [u32; 4],
    /// Scores at which an extra life is awarded, in increasing order.
    pub extends: &'static [u64],
    pub items: ItemValues,
    /// Projectile capacity of a run. Spawns beyond it are dropped and
    /// counted, never reallocated.
    pub bullet_capacity: usize,
    pub shot_capacity: usize,
    /// A practice pattern used as a benchmark: it gets
    /// [`benchmark_capacity`](Self::benchmark_capacity), and misses and
    /// phase ends never clear its projectiles.
    pub benchmark_pattern: Option<&'static str>,
    pub benchmark_capacity: usize,
    /// Ticks between the end of a run and its [`Outcome`](crate::Outcome).
    pub outro_ticks: u32,
    /// Pause between one stage's end and the next stage's start.
    pub stage_change_ticks: u32,
    /// How long a defeated boss lingers before the stage continues.
    pub boss_defeat_ticks: u32,
}

impl Settings {
    /// A 720 × 960 playfield, a 4-unit hitbox moving at 340 units/s (150
    /// focused), 3 lives (5 on Easy) and extends at 2, 5 and 9 million.
    pub const DEFAULT: Settings = Settings {
        playfield: Vec2Fx::from_ints(720, 960),
        cleanup_margin: Fixed::from_int(64),
        player: PlayerSettings {
            spawn: Vec2Fx::from_ints(360, 840),
            hitbox_radius: Fixed::from_int(4),
            margin: Fixed::from_int(12),
            speed: Fixed::from_ratio(340, TICK_RATE as i32),
            focused_speed: Fixed::from_ratio(150, TICK_RATE as i32),
            respawn_protection: DurationTicks::seconds(2),
            shot_interval: 5,
        },
        graze_radius: Fixed::from_int(24),
        starting_lives: [5, 3, 3, 3],
        extends: &[2_000_000, 5_000_000, 9_000_000],
        items: ItemValues {
            cancelled_bullet: 100,
            enemy_drop: 500,
        },
        bullet_capacity: 25_000,
        shot_capacity: 512,
        benchmark_pattern: None,
        benchmark_capacity: 100_000,
        outro_ticks: 150,
        stage_change_ticks: 240,
        boss_defeat_ticks: 120,
    };
}

impl Default for Settings {
    fn default() -> Self {
        Settings::DEFAULT
    }
}

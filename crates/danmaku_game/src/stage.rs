//! Stages: a timeline of waves, pauses and a boss.
//!
//! A game's campaign is a list of [`StageFn`]s; a run plays them in order,
//! carrying score, lives and the rules' state from one to the next.

use crate::boss::BossDef;
use crate::difficulty::Difficulty;
use crate::enemy::{EnemySpec, EnemyWorld};
use crate::pattern::PatternLibrary;
use engine_core::StateHasher;

/// What a wave function may use to spawn enemies.
pub struct WaveContext<'a> {
    pub library: &'a PatternLibrary,
    pub difficulty: Difficulty,
    pub(crate) enemies: &'a mut EnemyWorld,
}

impl WaveContext<'_> {
    pub fn spawn(&mut self, spec: EnemySpec) {
        self.enemies.spawn(spec);
    }

    /// A pattern by name. Panics if missing (content error).
    pub fn pattern(&self, name: &str) -> crate::pattern::PatternId {
        self.library
            .id(name)
            .unwrap_or_else(|| panic!("unknown pattern `{name}`"))
    }
}

pub type WaveFn = fn(&mut WaveContext<'_>);
pub type BossFn = fn(&PatternLibrary, Difficulty) -> BossDef;
/// Builds a stage (called when the stage starts).
pub type StageFn = fn() -> StageDef;

#[derive(Clone)]
pub enum StageEvent {
    /// Show the stage's title card (presentation only).
    Title,
    /// Freeze combat after this tick. Press Shoot to reveal or advance.
    Dialogue(&'static [crate::dialogue::Line]),
    /// Precompiled content, shared across restarts.
    Scene(crate::dialogue::Dialogue),
    Spawn(std::sync::Arc<[EnemySpec]>),
    Encounter(std::sync::Arc<BossDef>),
    Music(Option<String>),
    Wave(WaveFn),
    /// Hold the timeline until every enemy is gone.
    WaitUntilClear,
    /// Start the boss and hold until it is defeated.
    Boss(BossFn),
    /// The stage is complete.
    End,
}

pub struct StageDef {
    /// Localisation keys.
    pub title: String,
    pub subtitle: String,
    /// Events with the delay in ticks since the previous event.
    pub timeline: Vec<(u32, StageEvent)>,
}

/// Progress through a stage's timeline.
#[derive(Clone, Debug, Default)]
pub struct StageRunner {
    /// Index of the next event.
    pub next: usize,
    /// Ticks since the previous event fired (paused while holding).
    pub waited: u32,
    /// Holding for enemies to clear or a boss to fall.
    pub holding: bool,
}

impl StageRunner {
    pub fn hash_into(&self, h: &mut StateHasher) {
        h.write_u64(self.next as u64);
        h.write_u32(self.waited);
        h.write_u8(self.holding as u8);
    }
}

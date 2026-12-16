//! One run of a game: a campaign from its first stage to the last (or a game
//! over), or a practice session of one boss phase or pattern.
//!
//! A [`Run`] is generic over the game's [`GameRules`]. The engine owns
//! everything common to danmaku games: the player's movement, enemies,
//! bosses, stages, projectiles, shots, score items, lives, extends and the
//! run's outcome. The rules supply the content (patterns, stages, bosses)
//! and decide everything a game makes its own: how the player shoots, what
//! its special actions do, which projectile layers are dangerous, what
//! grazing earns, and what a miss costs beyond a life.
//!
//! A run derefs to its [`World`], so `run.player`, `run.bullets` and
//! `run.score` all work; the rules' own state is `run.rules`.

use crate::boss::{Boss, BossDef, BossEvent, BossState};
use crate::dialogue::Dialogue;
use crate::difficulty::Difficulty;
use crate::enemy::{EnemyArea, EnemyWorld};
use crate::input::InputFrame;
use crate::pattern::PatternLibrary;
use crate::pickups::PickupWorld;
use crate::player::Player;
use crate::settings::Settings;
use crate::stage::{BossFn, StageDef, StageEvent, StageFn, StageRunner, WaveContext};
use danmaku::{Bounds, BulletId, BulletWorld, LayerMask, SweptCircle};
use engine_core::{DeterministicRng, Fixed, StateHash, StateHasher, Tick, Vec2Fx};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// Independent random streams, so one system's draws cannot perturb another.
#[derive(Clone, Debug)]
pub struct RandomStreams {
    /// Boss movement and other encounter decisions.
    pub encounters: DeterministicRng,
    /// Everything patterns decide at emission time.
    pub patterns: DeterministicRng,
    /// Free for the game's rules (drops, effects with gameplay meaning).
    pub drops: DeterministicRng,
}

impl RandomStreams {
    pub fn new(seed: u64) -> Self {
        RandomStreams {
            encounters: DeterministicRng::new(seed, 1),
            patterns: DeterministicRng::new(seed, 2),
            drops: DeterministicRng::new(seed, 3),
        }
    }

    fn hash_into(&self, h: &mut StateHasher) {
        self.encounters.hash_into(h);
        self.patterns.hash_into(h);
        self.drops.hash_into(h);
    }
}

/// What a run consists of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The campaign, from [`RunConfig::first_stage`].
    Stage,
    /// One boss phase (see [`practice_phases`]) on repeat. Lives are not
    /// lost.
    PracticePhase(usize),
    /// One pattern by name, fired by [`GameRules::practice_target`].
    /// Lives are not lost.
    Pattern(&'static str),
}

/// Parameters fixed at the start of a run (and recorded in replays).
#[derive(Clone, Debug)]
pub struct RunConfig {
    pub seed: u64,
    pub difficulty: Difficulty,
    pub mode: Mode,
    /// Misses are counted but never cost a life (testing aid).
    pub invincible: bool,
    /// Index into [`GameRules::campaign`] where a stage run starts.
    pub first_stage: usize,
}

impl Default for RunConfig {
    fn default() -> Self {
        RunConfig {
            seed: 0x15_7A_4B_01,
            difficulty: Difficulty::Normal,
            mode: Mode::Stage,
            invincible: false,
            first_stage: 0,
        }
    }
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The last stage of the campaign was cleared.
    StageClear,
    GameOver,
}

/// Things that happened during the last tick, for presentation (sound,
/// flashes, UI) and same-tick rewards. Cleared at the start of every tick.
/// The rules keep their own events alongside.
#[derive(Clone, Debug, Default)]
pub struct FrameEvents {
    pub player_hit: bool,
    pub items_collected: u32,
    pub enemies_killed: u32,
    /// Where player shots struck an enemy or the boss.
    pub impacts: Vec<Vec2Fx>,
    /// Where enemies were defeated.
    pub defeats: Vec<Vec2Fx>,
    pub stage_title: bool,
    pub boss_appeared: bool,
    pub boss_phase_started: Option<usize>,
    /// A boss phase ended; `Some(bonus)` if it was captured without a miss.
    pub boss_phase_ended: Option<Option<u64>>,
    pub boss_defeated: bool,
    /// A stage ended and the next one follows.
    pub stage_cleared: bool,
    pub extend: bool,
    pub bullets_cancelled: usize,
}

/// Running totals.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub misses: u32,
    pub enemies_killed: u32,
    pub phases_captured: u32,
    pub clean_captures: u32,
    pub phases_timed_out: u32,
}

/// Points and collected items.
#[derive(Clone, Debug, Default)]
pub struct Score {
    pub points: u64,
    pub items: u32,
}

/// The engine-owned state of a run. Rules hooks receive it mutably.
pub struct World {
    /// Counts all input frames, including dialogue.
    pub tick: Tick,
    pub dialogue: Option<Dialogue>,
    /// Current music cue for presentation.
    pub music: Option<String>,
    compiled: Vec<Arc<StageDef>>,
    pub config: RunConfig,
    pub settings: Settings,
    pub player: Player,
    pub lives: u32,
    /// Enemy projectiles.
    pub bullets: BulletWorld,
    /// The player's shots.
    pub shots: BulletWorld,
    pub pickups: PickupWorld,
    pub enemies: EnemyWorld,
    pub boss: Option<Boss>,
    pub score: Score,
    pub stats: Stats,
    pub rng: RandomStreams,
    pub events: FrameEvents,
    pub outcome: Option<Outcome>,
    /// The stage being played, if any.
    pub stage: Option<Arc<StageDef>>,
    /// Index of `stage` in the campaign.
    pub stage_index: usize,
    /// Counting down to the next stage.
    stage_change: Option<u32>,
    library: Arc<PatternLibrary>,
    campaign: &'static [StageFn],
    stage_runner: StageRunner,
    /// Counting down to an outcome.
    ending: Option<(Outcome, u32)>,
    extends_awarded: usize,
    previous_input: InputFrame,
    /// Projectiles within graze range of the player this tick.
    near_player: Vec<BulletId>,
    /// Reused buffer for collision query results (no per-tick allocation).
    scratch: Vec<BulletId>,
    bounds: Bounds,
}

/// Everything a game decides. Implement it on a struct holding the game's
/// own per-run state (meters, timers, ability charges); every hook but the
/// content ones has a default, so a minimal game only supplies content and
/// [`fire`](Self::fire).
///
/// Hooks run inside [`Run::tick`] in this order:
///
/// 1. [`begin_tick`](Self::begin_tick), then the player moves, then
///    [`after_player_moved`](Self::after_player_moved);
/// 2. [`actions`](Self::actions) with the buttons pressed this tick;
/// 3. [`fire`](Self::fire), if SHOOT is held and the shot interval allows;
/// 4. [`before_encounters`](Self::before_encounters), then the stage
///    timeline, enemies and boss run and fire;
/// 5. everything moves, then [`after_motion`](Self::after_motion) (steer
///    homing shots here) and score items are collected;
/// 6. collisions: projectiles on [`dangerous_layers`](Self::dangerous_layers),
///    enemy bodies and the boss hit the player (calling
///    [`on_miss`](Self::on_miss)); projectiles that passed close go to
///    [`grazes`](Self::grazes); player shots hit enemies and the boss;
/// 7. cleanup, extends and the run's ending.
///
/// Rules must be deterministic: no wall clock, no floating point that
/// affects gameplay, randomness only from [`World::rng`].
pub trait GameRules: Sized {
    // ---- content ----

    /// The game's fixed parameters.
    fn settings() -> &'static Settings;
    /// Compile every pattern for `difficulty`.
    fn library(difficulty: Difficulty) -> PatternLibrary;
    /// The stages of a full run, in order.
    fn campaign() -> &'static [StageFn];
    /// Each boss in campaign order, for practice. See [`practice_phases`].
    fn bosses() -> &'static [BossFn];
    /// A target that fires `pattern` on repeat (for [`Mode::Pattern`]).
    /// `endless`: never defeated (used for the benchmark).
    fn practice_target(library: &PatternLibrary, pattern: &str, endless: bool) -> BossDef;

    // ---- state ----

    /// The rules' state at the start of a run.
    fn new(config: &RunConfig) -> Self;

    /// Start of every tick: clear the rules' own per-tick events.
    fn begin_tick(&mut self) {}
    /// After the player moved (tick the game's own player timers here).
    fn after_player_moved(&mut self, _world: &mut World, _input: InputFrame) {}
    /// One-shot actions: `pressed` holds the buttons that went down this
    /// tick (bombs, abilities, layer switches...).
    fn actions(&mut self, _world: &mut World, _pressed: InputFrame) {}
    /// Whether to shoot this tick, subject to the normal cooldown.
    fn wants_fire(&self, input: InputFrame) -> bool {
        input.contains(InputFrame::SHOOT)
    }
    /// Fire a volley into [`World::shots`] (firing requested, the shot
    /// interval has passed and the run is not ending).
    fn fire(&mut self, world: &mut World, input: InputFrame);
    /// Before the stage, enemies and boss act (tick fields, meters...).
    fn before_encounters(&mut self, _world: &mut World) {}
    /// After everything moved, before collisions (steer homing shots...).
    fn after_motion(&mut self, _world: &mut World) {}
    /// Projectile layers that can hit the player right now.
    fn dangerous_layers(&self, _world: &World) -> LayerMask {
        LayerMask::ALL
    }
    /// Projectiles (on any layer) that swept within
    /// [`Settings::graze_radius`] of the hitbox this tick, while the player
    /// is vulnerable. Use [`BulletWorld::marks`] to award each once.
    fn grazes(&mut self, _world: &mut World, _near: &[BulletId]) {}
    /// Return true to absorb a collision before a life is lost.
    fn prevent_miss(&mut self, _world: &mut World) -> bool {
        false
    }
    /// The player was hit. The engine has already respawned them, cleared
    /// projectiles and taken a life.
    fn on_miss(&mut self, _world: &mut World) {}
    /// Award item, defeat and phase rewards after collisions, before extends.
    fn rewards(&mut self, _world: &mut World) {}
    /// Add the rules' state to the run's state hash.
    fn hash_into(&self, _h: &mut StateHasher) {}
}

/// Every boss phase in the campaign, in order: practice phase `i` is
/// `(boss, phase)`.
pub fn practice_phases<R: GameRules>(lib: &PatternLibrary, d: Difficulty) -> Vec<(BossFn, usize)> {
    R::bosses()
        .iter()
        .flat_map(|&boss| (0..boss(lib, d).phases.len()).map(move |i| (boss, i)))
        .collect()
}

/// A run: the engine's [`World`] plus the game's rules.
pub struct Run<R: GameRules> {
    pub world: World,
    pub rules: R,
}

impl<R: GameRules> Deref for Run<R> {
    type Target = World;
    fn deref(&self) -> &World {
        &self.world
    }
}

impl<R: GameRules> DerefMut for Run<R> {
    fn deref_mut(&mut self) -> &mut World {
        &mut self.world
    }
}

/// Touching an enemy or boss uses this fraction of its radius.
const BODY_CONTACT: Fixed = Fixed::from_ratio(3, 5);

impl<R: GameRules> Run<R> {
    pub fn new(config: &RunConfig) -> Self {
        Self::with_library(config, R::library(config.difficulty))
    }

    /// Start with a library prepared by the caller, e.g. from editable files.
    /// Include every name used by the rules and reuse the same content for replays.
    pub fn with_library(config: &RunConfig, library: PatternLibrary) -> Self {
        Self::build(config, library, Vec::new())
    }

    /// Use a compiled campaign in place of the rules' stage factories.
    pub fn with_stages(
        config: &RunConfig,
        library: PatternLibrary,
        stages: Vec<Arc<StageDef>>,
    ) -> Self {
        assert!(!stages.is_empty() && config.mode == Mode::Stage);
        Self::build(config, library, stages)
    }

    fn build(config: &RunConfig, library: PatternLibrary, compiled: Vec<Arc<StageDef>>) -> Self {
        let settings = R::settings();
        let library = Arc::new(library);
        let campaign = R::campaign();
        let count = if compiled.is_empty() {
            campaign.len()
        } else {
            compiled.len()
        };
        assert!(count > 0, "the campaign has no stages");
        let stage_index = config.first_stage.min(count - 1);
        let benchmark = is_benchmark(settings, config);
        let (stage, boss) = match config.mode {
            Mode::Stage => (
                Some(
                    compiled
                        .get(stage_index)
                        .cloned()
                        .unwrap_or_else(|| Arc::new(campaign[stage_index]())),
                ),
                None,
            ),
            Mode::PracticePhase(i) => {
                let phases = practice_phases::<R>(&library, config.difficulty);
                let (make, phase) = phases[i.min(phases.len() - 1)];
                let mut def = make(&library, config.difficulty);
                let phase = def.phases[phase].clone();
                def.phases = vec![phase];
                def.repeat = true;
                (None, Some(Boss::new(Arc::new(def))))
            }
            Mode::Pattern(name) => {
                let def = R::practice_target(&library, name, benchmark);
                (None, Some(Boss::new(Arc::new(def))))
            }
        };
        let capacity = if benchmark {
            settings.benchmark_capacity
        } else {
            settings.bullet_capacity
        };
        let world = World {
            tick: Tick(0),
            dialogue: None,
            music: None,
            compiled,
            settings: *settings,
            player: Player::new(settings),
            lives: settings.starting_lives[config.difficulty.index() as usize],
            bullets: BulletWorld::with_capacity(capacity),
            shots: BulletWorld::with_capacity(settings.shot_capacity),
            pickups: PickupWorld::new(),
            enemies: EnemyWorld::default(),
            boss,
            score: Score::default(),
            stats: Stats::default(),
            rng: RandomStreams::new(config.seed),
            events: FrameEvents::default(),
            outcome: None,
            stage,
            stage_index,
            stage_change: None,
            library,
            campaign,
            stage_runner: StageRunner::default(),
            ending: None,
            extends_awarded: 0,
            previous_input: InputFrame::NONE,
            near_player: Vec::with_capacity(1024),
            scratch: Vec::with_capacity(1024),
            bounds: Bounds::with_margin(settings.playfield, settings.cleanup_margin),
            config: config.clone(),
        };
        Run {
            rules: R::new(config),
            world,
        }
    }

    /// Advance the simulation by exactly one tick (see [`GameRules`] for
    /// the order). Does nothing once the run has an [`Outcome`].
    ///
    /// Actions happen *before* collisions, so an action that protects the
    /// player works on the very tick a projectile arrives. Collisions are
    /// resolved after both the player and the projectiles have moved, using
    /// swept tests over the whole tick.
    pub fn tick(&mut self, input: InputFrame) {
        let Run { world: w, rules } = self;
        if w.outcome.is_some() {
            return;
        }
        w.events = FrameEvents::default();
        rules.begin_tick();
        let pressed = input.pressed_since(w.previous_input);
        w.previous_input = input;

        if let Some(scene) = &mut w.dialogue {
            if scene.tick(pressed.contains(InputFrame::SHOOT)) {
                w.dialogue = None;
            }
            w.tick.0 += 1;
            return;
        }

        w.player.update(input, &w.settings);
        rules.after_player_moved(w, input);
        rules.actions(w, pressed);
        if rules.wants_fire(input) && w.player.shot_cooldown == 0 && w.ending.is_none() {
            w.player.shot_cooldown = w.settings.player.shot_interval;
            rules.fire(w, input);
        }
        rules.before_encounters(w);

        w.advance_stage();
        let area = w.enemy_area();
        w.enemies.tick(
            &w.library,
            &mut w.rng.patterns,
            &mut w.bullets,
            w.player.position,
            &area,
        );
        w.update_boss();

        w.bullets.commit_spawns();
        w.shots.commit_spawns();
        w.bullets.update();
        w.bullets.apply_transforms(w.player.position);
        w.shots.update();
        rules.after_motion(w);
        w.collect_pickups();

        w.query_near_player();
        if w.player_hit(rules.dangerous_layers(w)) && !rules.prevent_miss(w) {
            w.player_missed();
            rules.on_miss(w);
        }
        if w.player.invulnerable == 0 {
            let near = std::mem::take(&mut w.near_player);
            rules.grazes(w, &near);
            w.near_player = near;
        }
        w.resolve_shots();
        if w.events.items_collected > 0
            || w.events.enemies_killed > 0
            || w.events.boss_phase_ended.is_some()
        {
            rules.rewards(w);
        }

        w.bullets.cleanup(&w.bounds);
        w.shots.cleanup(&w.bounds);
        w.enemies.remove_departed(&area);
        w.award_extends();
        w.advance_ending();
        w.tick.0 += 1;
    }

    /// Canonical hash of all simulation-relevant state.
    pub fn state_hash(&self) -> StateHash {
        let mut h = StateHasher::new();
        self.world.hash_into(&mut h);
        self.rules.hash_into(&mut h);
        h.finish()
    }
}

fn is_benchmark(settings: &Settings, config: &RunConfig) -> bool {
    matches!(config.mode, Mode::Pattern(name) if Some(name) == settings.benchmark_pattern)
}

impl World {
    /// The run's compiled patterns.
    pub fn library(&self) -> &PatternLibrary {
        &self.library
    }

    pub fn stage_count(&self) -> usize {
        if self.compiled.is_empty() {
            self.campaign.len()
        } else {
            self.compiled.len()
        }
    }

    /// The rules' built-in campaign factories.
    pub fn campaign(&self) -> &'static [StageFn] {
        self.campaign
    }

    /// Lives are only at stake in a real stage run.
    pub fn lives_matter(&self) -> bool {
        self.config.mode == Mode::Stage && !self.config.invincible
    }

    /// This run fires the benchmark pattern.
    pub fn benchmark(&self) -> bool {
        is_benchmark(&self.settings, &self.config)
    }

    /// The outcome the run is wrapping up towards (no more shooting or
    /// damage), if any.
    pub fn ending(&self) -> Option<Outcome> {
        self.ending.map(|(o, _)| o)
    }

    /// Points the player can shoot at: active enemies that have come on
    /// screen, and the boss while vulnerable (for homing shots).
    pub fn targets(&self) -> impl Iterator<Item = Vec2Fx> + '_ {
        let enemies = self
            .enemies
            .enemies
            .iter()
            .filter(|e| e.active() && e.position.y > Fixed::ZERO)
            .map(|e| e.position);
        let boss = self
            .boss
            .as_ref()
            .filter(|b| b.vulnerable())
            .map(|b| b.position);
        enemies.chain(boss)
    }

    /// The player's swept hitbox over the last tick, grown by `extra`.
    pub fn player_sweep(&self, extra: Fixed) -> SweptCircle {
        SweptCircle {
            start: self.player.previous_position,
            end: self.player.position,
            radius: self.settings.player.hitbox_radius + extra,
        }
    }

    fn enemy_area(&self) -> EnemyArea {
        EnemyArea {
            size: self.settings.playfield,
            margin: self.settings.cleanup_margin,
        }
    }

    fn collect_pickups(&mut self) {
        let (count, value) = self.pickups.update(self.player.position);
        self.score.items += count;
        self.score.points += value;
        self.events.items_collected = count;
    }

    // ---- stage and boss ----

    fn advance_stage(&mut self) {
        if let Some(left) = &mut self.stage_change {
            *left = left.saturating_sub(1);
            if *left > 0 {
                return;
            }
            // On to the next stage: score, lives and the rules carry over.
            self.stage_change = None;
            self.stage_index += 1;
            self.stage = Some(
                self.compiled
                    .get(self.stage_index)
                    .cloned()
                    .unwrap_or_else(|| Arc::new(self.campaign[self.stage_index]())),
            );
            self.stage_runner = StageRunner::default();
            self.bullets.clear();
        }
        let Some(stage) = self.stage.clone() else {
            return;
        };
        loop {
            let Some((delay, event)) = stage.timeline.get(self.stage_runner.next) else {
                return;
            };
            let runner = &mut self.stage_runner;
            if runner.holding {
                let released = match event {
                    StageEvent::WaitUntilClear => self.enemies.is_empty(),
                    StageEvent::Boss(_) | StageEvent::Encounter(_) => self.boss.is_none(),
                    _ => true,
                };
                if !released {
                    return;
                }
                runner.holding = false;
                runner.next += 1;
                runner.waited = 0;
                continue;
            }
            if runner.waited < *delay {
                runner.waited += 1;
                return;
            }
            runner.waited = 0;
            match event {
                StageEvent::Music(cue) => {
                    self.music.clone_from(cue);
                    runner.next += 1;
                }
                StageEvent::Spawn(specs) => {
                    runner.next += 1;
                    for spec in specs.iter() {
                        self.enemies.spawn(spec.clone());
                    }
                }
                StageEvent::Encounter(def) => {
                    runner.holding = true;
                    self.boss = Some(Boss::new(def.clone()));
                    self.events.boss_appeared = true;
                }
                StageEvent::Dialogue(_) | StageEvent::Scene(_) => {
                    runner.next += 1;
                    if self.ending.is_none() {
                        self.dialogue = match event {
                            StageEvent::Dialogue(lines) => Dialogue::new(lines),
                            StageEvent::Scene(scene) => Some(scene.clone()),
                            _ => unreachable!(),
                        };
                        if self.dialogue.is_some() {
                            return;
                        }
                    }
                }
                StageEvent::Title => {
                    self.events.stage_title = true;
                    runner.next += 1;
                }
                StageEvent::Wave(wave) => {
                    runner.next += 1;
                    wave(&mut WaveContext {
                        library: &self.library,
                        difficulty: self.config.difficulty,
                        enemies: &mut self.enemies,
                    });
                }
                StageEvent::WaitUntilClear => runner.holding = true,
                StageEvent::Boss(make) => {
                    runner.holding = true;
                    let def = make(&self.library, self.config.difficulty);
                    self.boss = Some(Boss::new(Arc::new(def)));
                    self.events.boss_appeared = true;
                }
                StageEvent::End => {
                    runner.next += 1;
                    if self.stage_index + 1 < self.stage_count() {
                        self.stage_change = Some(self.settings.stage_change_ticks);
                        self.events.stage_cleared = true;
                    } else {
                        self.begin_ending(Outcome::StageClear);
                    }
                    return;
                }
            }
        }
    }

    fn update_boss(&mut self) {
        let Some(boss) = &mut self.boss else {
            return;
        };
        if boss.state == BossState::Defeated {
            boss.previous_position = boss.position;
            boss.state_ticks += 1;
            if boss.state_ticks >= self.settings.boss_defeat_ticks {
                self.boss = None;
            }
            return;
        }
        let event = boss.tick(
            &self.library,
            &mut self.rng.patterns,
            &mut self.rng.encounters,
            &mut self.bullets,
            self.player.position,
            self.settings.playfield,
        );
        match event {
            Some(BossEvent::PhaseStarted(i)) => self.events.boss_phase_started = Some(i),
            Some(BossEvent::PhaseEnded { phase, captured }) => {
                let bonus = boss.def.phases[phase].capture_bonus;
                let missed = boss.missed;
                let awarded = (captured && !missed).then_some(bonus);
                if captured {
                    self.stats.phases_captured += 1;
                } else {
                    self.stats.phases_timed_out += 1;
                }
                if let Some(bonus) = awarded {
                    self.stats.clean_captures += 1;
                    self.score.points += bonus;
                }
                self.events.boss_phase_ended = Some(awarded);
                if !self.benchmark() {
                    self.cancel_bullets_into_items();
                }
            }
            Some(BossEvent::Defeated) => {
                self.events.boss_defeated = true;
                self.cancel_bullets_into_items();
                self.enemies.clear();
            }
            None => {}
        }
    }

    /// Every enemy projectile turns into a small score item.
    pub fn cancel_bullets_into_items(&mut self) {
        self.events.bullets_cancelled += self.bullets.len();
        let value = self.settings.items.cancelled_bullet;
        for &p in self.bullets.positions() {
            self.pickups.spawn(p, value);
        }
        self.bullets.clear();
    }

    // ---- collisions ----

    /// One pass over all projectiles: collect those that came within graze
    /// range of the player this tick. Both damage and grazing then only look
    /// at these candidates instead of scanning every projectile twice.
    fn query_near_player(&mut self) {
        self.near_player.clear();
        let sweep = self.player_sweep(self.settings.graze_radius);
        let near = &mut self.near_player;
        self.bullets
            .for_each_hit(sweep, LayerMask::ALL, |id| near.push(id));
    }

    /// Did a dangerous projectile, an enemy or the boss touch the player?
    fn player_hit(&self, dangerous: LayerMask) -> bool {
        if self.player.invulnerable > 0 || self.ending.is_some() {
            return false;
        }
        let hitbox = self.player_sweep(Fixed::ZERO);
        let by_projectile = self.near_player.iter().any(|&id| {
            let i = self.bullets.index_of(id).expect("queried this tick");
            dangerous.contains(self.bullets.layers()[i])
                && danmaku::collision::swept_hit(
                    self.bullets.previous_positions()[i],
                    self.bullets.positions()[i],
                    hitbox.start,
                    hitbox.end,
                    self.bullets.radii()[i] + hitbox.radius,
                )
        });
        let touches = |prev: Vec2Fx, pos: Vec2Fx, radius: Fixed| {
            danmaku::collision::swept_hit(
                prev,
                pos,
                hitbox.start,
                hitbox.end,
                radius * BODY_CONTACT + hitbox.radius,
            )
        };
        let by_enemy = self
            .enemies
            .enemies
            .iter()
            .any(|e| e.active() && touches(e.previous_position, e.position, e.kind.radius()));
        let by_boss = self.boss.as_ref().is_some_and(|b| {
            b.state != BossState::Defeated && touches(b.previous_position, b.position, b.def.radius)
        });
        by_projectile || by_enemy || by_boss
    }

    fn player_missed(&mut self) {
        self.events.player_hit = true;
        self.stats.misses += 1;
        self.player.invulnerable = self.settings.player.respawn_protection.0;
        self.player.respawn(&self.settings);
        if let Some(boss) = &mut self.boss {
            boss.missed = true;
        }
        // The benchmark must keep its density to be useful.
        if !self.benchmark() {
            self.events.bullets_cancelled += self.bullets.len();
            self.bullets.clear();
        }
        if self.lives_matter() {
            self.lives = self.lives.saturating_sub(1);
            if self.lives == 0 {
                self.player.invulnerable = u32::MAX;
                self.begin_ending(Outcome::GameOver);
            }
        }
    }

    /// Player shots against enemies and the boss.
    fn resolve_shots(&mut self) {
        let World {
            enemies,
            shots,
            scratch,
            boss,
            events,
            ..
        } = self;
        let mut strike = |shots: &mut BulletWorld, id| {
            let at = shots.index_of(id).map(|i| shots.positions()[i]);
            let removed = shots.remove(id);
            if let (true, Some(at)) = (removed, at) {
                events.impacts.push(at);
            }
            removed
        };

        for e in enemies.enemies.iter_mut().filter(|e| e.active()) {
            let body = SweptCircle {
                start: e.previous_position,
                end: e.position,
                radius: e.kind.radius(),
            };
            scratch.clear();
            shots.for_each_hit(body, LayerMask::ALL, |id| scratch.push(id));
            for &id in scratch.iter() {
                if e.health > 0 && strike(shots, id) {
                    e.health -= 1;
                    e.hit_flash = 0;
                }
            }
        }

        if let Some(b) = boss
            && b.vulnerable()
        {
            let body = SweptCircle {
                start: b.previous_position,
                end: b.position,
                radius: b.def.radius,
            };
            scratch.clear();
            shots.for_each_hit(body, LayerMask::ALL, |id| scratch.push(id));
            for &id in scratch.iter() {
                if strike(shots, id) {
                    b.damage(1);
                }
            }
        }

        // Defeated enemies: score and drops, in spawn order.
        let drop_value = self.settings.items.enemy_drop;
        let mut i = 0;
        while i < self.enemies.enemies.len() {
            let e = &self.enemies.enemies[i];
            if e.health > 0 {
                i += 1;
                continue;
            }
            let removed = self.enemies.enemies.remove(i);
            let (kind, at) = (removed.kind, removed.position);
            self.score.points += kind.score;
            self.stats.enemies_killed += 1;
            self.events.enemies_killed += 1;
            self.events.defeats.push(at);
            let drops = kind.drops as i32;
            for k in 0..drops {
                let spread = Vec2Fx::from_ints((k - drops / 2) * 10, 0);
                self.pickups.spawn(at + spread, drop_value);
            }
        }
    }

    // ---- run flow ----

    fn award_extends(&mut self) {
        while let Some(&threshold) = self.settings.extends.get(self.extends_awarded) {
            if self.score.points < threshold {
                break;
            }
            self.extends_awarded += 1;
            self.lives += 1;
            self.events.extend = true;
        }
    }

    /// Start the run's outro; the outcome is reported after
    /// [`Settings::outro_ticks`].
    pub fn begin_ending(&mut self, outcome: Outcome) {
        if self.ending.is_none() {
            self.dialogue = None;
            self.ending = Some((outcome, self.settings.outro_ticks));
        }
    }

    fn advance_ending(&mut self) {
        if let Some((outcome, ticks)) = &mut self.ending {
            *ticks -= 1;
            if *ticks == 0 {
                self.outcome = Some(*outcome);
            }
        }
    }

    fn hash_into(&self, h: &mut StateHasher) {
        h.write_u64(self.tick.0);
        h.write_u8(self.config.difficulty.index());
        self.player.hash_into(h);
        h.write_u32(self.lives);
        self.bullets.hash_into(h);
        self.shots.hash_into(h);
        self.pickups.hash_into(h);
        self.enemies.hash_into(h);
        match &self.boss {
            Some(b) => {
                h.write_u8(1);
                b.hash_into(h);
            }
            None => h.write_u8(0),
        }
        h.write_u64(self.config.first_stage as u64);
        h.write_u64(self.stage_index as u64);
        h.write_u32(self.stage_change.unwrap_or(u32::MAX));
        self.stage_runner.hash_into(h);
        if let Some(scene) = &self.dialogue {
            scene.hash_into(h);
        }
        h.write_u64(self.score.points);
        h.write_u32(self.score.items);
        h.write_u32(self.previous_input.0 as u32);
        h.write_u32(self.stats.misses);
        h.write_u32(self.stats.enemies_killed);
        h.write_u32(self.stats.phases_captured);
        h.write_u32(self.stats.clean_captures);
        h.write_u32(self.stats.phases_timed_out);
        h.write_u64(self.extends_awarded as u64);
        if let Some((o, t)) = self.ending {
            h.write_u8(o as u8 + 1);
            h.write_u32(t);
        }
        self.rng.hash_into(h);
    }
}

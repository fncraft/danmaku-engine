//! Deterministic in-editor simulation runner wrapping `danmaku_game::Run`.

use crate::compile::{CompileReport, base_pattern_library, compile_single_pattern};
use crate::model::{DiagramProject, NodeId};
use danmaku_app::danmaku_game::{
    Difficulty, GameRules, InputFrame, Run, RunConfig, Settings, World,
    boss::{BossDef, BossPhase, BossState, Movement},
    danmaku::{BulletId, BulletTemplate, Layer, SpriteId},
    pattern::PatternLibrary,
    stage::{BossFn, StageFn},
};
use danmaku_app::script::{AbilityState, Campaign, Event, Gameplay};
use engine_core::{Angle, DurationTicks, Fixed, StateHasher, TICK_RATE, Vec2Fx};
use std::collections::BTreeSet;

const BOMB: InputFrame = InputFrame::ACTION_1;
const SHOT_SPRITE: SpriteId = SpriteId(3);

#[derive(Clone, Debug)]
pub struct EditorRules {
    pub gameplay: Gameplay,
    bombs_used: u32,
    pub bombs: u32,
    pub grazes: u32,
    pub bombed: bool,
    pub abilities: Vec<AbilityState>,
}

impl EditorRules {
    pub fn configure(&mut self, gameplay: Gameplay) {
        self.gameplay = gameplay;
        self.bombs = self.bombs_per_life();
        self.abilities = self.gameplay.ability_states();
    }

    fn bombs_per_life(&self) -> u32 {
        if !self.gameplay.bomb_enabled() {
            return 0;
        }
        self.gameplay.player.bombs.map(u32::from).unwrap_or(3)
    }
}

impl GameRules for EditorRules {
    fn settings() -> &'static Settings {
        &Settings::DEFAULT
    }

    fn library(difficulty: Difficulty) -> PatternLibrary {
        base_pattern_library(difficulty)
    }

    fn campaign() -> &'static [StageFn] {
        &[]
    }

    fn bosses() -> &'static [BossFn] {
        &[]
    }

    fn practice_target(lib: &PatternLibrary, pattern: &str, _endless: bool) -> BossDef {
        let id = lib.id(pattern).expect("preview pattern exists");
        BossDef {
            name: pattern.into(),
            title: "Pattern Preview".into(),
            home: Vec2Fx::from_ints(360, 220),
            radius: Fixed::from_int(28),
            phases: vec![BossPhase {
                name: Some(pattern.into()),
                health: 999_999,
                timeout: DurationTicks::seconds(600),
                pattern: id,
                movement: Movement::Still,
                survival: false,
                no_bomb: false,
                capture_bonus: 0,
            }],
            repeat: true,
        }
    }

    fn new(_config: &RunConfig) -> Self {
        Self {
            gameplay: Gameplay::default(),
            bombs_used: 0,
            bombs: 3,
            grazes: 0,
            bombed: false,
            abilities: Vec::new(),
        }
    }

    fn begin_tick(&mut self) {
        self.bombed = false;
    }

    fn after_player_moved(&mut self, _world: &mut World, _input: InputFrame) {
        Gameplay::tick_abilities(&mut self.abilities);
    }

    fn actions(&mut self, world: &mut World, pressed: InputFrame) {
        if world.ending().is_none() {
            self.gameplay
                .use_abilities(&mut self.abilities, pressed, world);
        }
        if pressed.contains(BOMB)
            && self.gameplay.bomb_enabled()
            && self.bombs > 0
            && world.ending().is_none()
        {
            if let Some(boss) = &mut world.boss
                && boss.state == BossState::Combat
                && boss.current_phase().no_bomb
            {
                boss.missed = true;
            }
            self.bombs -= 1;
            self.bombed = true;
            self.bombs_used += 1;
            if let Some(damage) = self.gameplay.player.bomb_damage.filter(|&d| d > 0) {
                for e in world.enemies.enemies.iter_mut().filter(|e| e.active()) {
                    e.health = e.health.saturating_sub(damage.into());
                    e.hit_flash = 0;
                }
                if let Some(boss) = &mut world.boss {
                    boss.damage(damage.into());
                }
            }
            if self.gameplay.player.bomb_clear.unwrap_or(true) {
                world.cancel_bullets_into_items();
            }
            let ticks = self
                .gameplay
                .player
                .bomb_ticks
                .map(u32::from)
                .unwrap_or(TICK_RATE);
            world.player.invulnerable = world.player.invulnerable.max(ticks);
            self.gameplay
                .react(Event::Bomb, self.bombs_used, world, &mut self.bombs);
        }
    }

    fn wants_fire(&self, input: InputFrame) -> bool {
        self.gameplay.player.auto_fire == Some(true) || input.contains(InputFrame::SHOOT)
    }

    fn fire(&mut self, world: &mut World, input: InputFrame) {
        world.player.shot_cooldown = self
            .gameplay
            .shot_interval(&self.abilities, world.player.shot_cooldown);
        if self.gameplay.fire(world, input, SHOT_SPRITE) {
            return;
        }
        let template = BulletTemplate::new(Fixed::from_int(6), Layer(0), SHOT_SPRITE);
        let speed = Fixed::from_ratio(1500, TICK_RATE as i32);
        let spread = if input.contains(InputFrame::FOCUS) { 3 } else { 10 };
        for k in [-1i64, 0, 1] {
            let at = world.player.position + Vec2Fx::from_ints(k as i32 * 10, -16);
            let angle = Angle::UP + Angle::degrees(k * spread);
            world.shots.queue(template.spawn(at, angle, speed));
        }
    }

    fn grazes(&mut self, world: &mut World, near: &[BulletId]) {
        const GRAZED: u8 = 1;
        for &id in near {
            let Some(i) = world.bullets.index_of(id) else {
                continue;
            };
            if world.bullets.marks()[i] & GRAZED == 0 {
                world.bullets.add_marks(i, GRAZED);
                self.grazes += 1;
                world.score.points += self
                    .gameplay
                    .player
                    .graze_points
                    .map(u64::from)
                    .unwrap_or(50);
                self.gameplay.graze_abilities(&mut self.abilities);
                self.gameplay
                    .react(Event::Graze, self.grazes, world, &mut self.bombs);
            }
        }
    }

    fn prevent_miss(&mut self, world: &mut World) -> bool {
        if self.gameplay.player.auto_bomb != Some(true)
            || !self.gameplay.bomb_enabled()
            || self.bombs == 0
            || self.bombed
        {
            return false;
        }
        self.actions(world, BOMB);
        self.bombed
    }

    fn rewards(&mut self, world: &mut World) {
        if world.ending().is_some() {
            return;
        }
        for (event, total, gained) in [
            (Event::Item, world.score.items, world.events.items_collected),
            (
                Event::Kill,
                world.stats.enemies_killed,
                world.events.enemies_killed,
            ),
            (
                Event::Capture,
                world.stats.clean_captures,
                u32::from(matches!(world.events.boss_phase_ended, Some(Some(_)))),
            ),
        ] {
            for previous in total - gained..total {
                self.gameplay
                    .react(event, previous + 1, world, &mut self.bombs);
            }
        }
    }

    fn on_miss(&mut self, world: &mut World) {
        self.bombs = self.bombs_per_life();
        if world.ending().is_none() {
            self.gameplay
                .react(Event::Miss, world.stats.misses, world, &mut self.bombs);
        }
    }

    fn hash_into(&self, h: &mut StateHasher) {
        h.write_u32(self.bombs);
        h.write_u32(self.grazes);
        h.write_u32(self.bombs_used);
        for a in &self.abilities {
            h.write_u8(a.charges);
            h.write_u32(a.active);
            h.write_u32(a.grazes);
        }
    }
}

pub type EditorRun = Run<EditorRules>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewMode {
    FullCampaign,
    SelectedPattern,
}

pub struct LiveSim {
    pub mode: PreviewMode,
    pub difficulty: Difficulty,
    pub invincible: bool,
    pub auto_skip_dialogue: bool,
    pub playing: bool,
    pub speed: f32,
    pub tick_accumulator: f32,
    pub run: Option<EditorRun>,
    pub peak_bullets: usize,
    pub status_error: Option<String>,
    /// Pattern NodeId currently isolated in `SelectedPattern` mode.
    pub isolated_pattern: Option<NodeId>,
    pub scrub_max_ticks: u64,
}

impl Default for LiveSim {
    fn default() -> Self {
        Self {
            mode: PreviewMode::FullCampaign,
            difficulty: Difficulty::Normal,
            invincible: true,
            auto_skip_dialogue: false,
            playing: true,
            speed: 1.0,
            tick_accumulator: 0.0,
            run: None,
            peak_bullets: 0,
            status_error: None,
            isolated_pattern: None,
            scrub_max_ticks: 3600,
        }
    }
}

impl LiveSim {
    pub fn rebuild(
        &mut self,
        project: &DiagramProject,
        report: &CompileReport,
        selected_pattern: Option<NodeId>,
    ) {
        self.peak_bullets = 0;
        self.tick_accumulator = 0.0;
        match self.mode {
            PreviewMode::FullCampaign => {
                self.isolated_pattern = None;
                if let Some(campaign) = &report.campaign {
                    self.run = Some(start_campaign_run(campaign, self.difficulty, self.invincible));
                    self.status_error = None;
                } else {
                    self.run = None;
                    self.status_error = Some(
                        report
                            .global_errors
                            .first()
                            .or_else(|| report.node_errors.values().next())
                            .cloned()
                            .unwrap_or_else(|| "Fix diagram errors to preview".into()),
                    );
                }
            }
            PreviewMode::SelectedPattern => {
                let target = selected_pattern.or_else(|| {
                    project
                        .nodes
                        .values()
                        .find(|n| matches!(n.kind, crate::model::NodeKind::Pattern(_)))
                        .map(|n| n.id)
                });
                self.isolated_pattern = target;
                let Some(pat_id) = target else {
                    self.run = None;
                    self.status_error = Some("Add or select a Pattern node to preview".into());
                    return;
                };
                match compile_single_pattern(project, pat_id, self.difficulty) {
                    Ok((lib, pat_name, _)) => {
                        let id = lib.id(&pat_name).or_else(|| {
                            lib.iter().next().map(|p| lib.id(&p.name).unwrap())
                        });
                        if let Some(pid) = id {
                            let pat_name = lib.get(pid).name.clone();
                            let boss = std::sync::Arc::new(BossDef {
                                name: pat_name.clone(),
                                title: "Isolated Pattern".into(),
                                home: Vec2Fx::from_ints(360, 220),
                                radius: Fixed::from_int(26),
                                phases: vec![BossPhase {
                                    name: Some(pat_name),
                                    health: 999_999,
                                    timeout: DurationTicks::seconds(600),
                                    pattern: pid,
                                    movement: Movement::Still,
                                    survival: false,
                                    no_bomb: false,
                                    capture_bonus: 0,
                                }],
                                repeat: true,
                            });
                            let stage = std::sync::Arc::new(danmaku_app::danmaku_game::stage::StageDef {
                                title: "Pattern Lab".into(),
                                subtitle: String::new(),
                                timeline: vec![
                                    (0, danmaku_app::danmaku_game::stage::StageEvent::Encounter(boss)),
                                    (0, danmaku_app::danmaku_game::stage::StageEvent::End),
                                ],
                            });
                            let mut run: EditorRun = Run::with_stages(
                                &RunConfig {
                                    difficulty: self.difficulty,
                                    invincible: self.invincible,
                                    ..RunConfig::default()
                                },
                                lib,
                                vec![stage],
                            );
                            if let Some(c) = &report.campaign {
                                let gp = c.gameplay_for(self.difficulty).clone();
                                run.rules.configure(gp);
                            }
                            // Fast-forward past boss entrance + telegraph so bullets appear immediately!
                            for _ in 0..226 {
                                run.tick(InputFrame::NONE);
                            }
                            self.run = Some(run);
                            self.status_error = None;
                        } else {
                            self.run = None;
                            self.status_error = Some("Pattern compiled empty".into());
                        }
                    }
                    Err(e) => {
                        self.run = None;
                        self.status_error = Some(format!("{e:#}"));
                    }
                }
            }
        }
    }

    pub fn step_ticks(&mut self, n: u32, input: InputFrame) {
        let Some(run) = &mut self.run else { return };
        for i in 0..n {
            let mut frame = input;
            if self.auto_skip_dialogue && run.dialogue.is_some() && i % 2 == 0 {
                frame |= InputFrame::SHOOT;
            }
            run.tick(frame);
            self.peak_bullets = self.peak_bullets.max(run.bullets.len());
            if run.tick.0 + 300 > self.scrub_max_ticks {
                self.scrub_max_ticks = run.tick.0 + 600;
            }
        }
    }

    /// Deterministically jump to any tick by restarting from tick 0 and fast-forwarding.
    pub fn scrub_to(
        &mut self,
        target_tick: u64,
        project: &DiagramProject,
        report: &CompileReport,
        selected_pattern: Option<NodeId>,
    ) {
        self.rebuild(project, report, selected_pattern);
        let Some(run) = &mut self.run else { return };
        let start = run.tick.0;
        let to_run = target_tick.saturating_sub(start).min(36_000);
        for step in 0..to_run {
            let input = if run.dialogue.is_some() && step % 2 == 0 {
                InputFrame::SHOOT
            } else {
                InputFrame::NONE
            };
            run.tick(input);
            self.peak_bullets = self.peak_bullets.max(run.bullets.len());
        }
    }

    /// Nodes currently active in the simulation (highlighted live on the diagram canvas!).
    pub fn active_nodes(&self, report: &CompileReport) -> BTreeSet<NodeId> {
        let mut set = BTreeSet::new();
        let Some(run) = &self.run else {
            return set;
        };
        if self.mode == PreviewMode::SelectedPattern {
            if let Some(pid) = self.isolated_pattern {
                set.insert(pid);
            }
            return set;
        }
        if let Some(events) = report.stage_event_nodes.get(run.stage_index)
            && let Some(Some(stage_nid)) = events.first()
        {
            set.insert(*stage_nid);
        }
        if let Some(boss) = &run.boss {
            if let Some(&boss_nid) =
                report.boss_name_nodes.get(&(run.stage_index, boss.def.name.clone()))
            {
                set.insert(boss_nid);
            }
            if let Some(&phase_nid) =
                report
                    .boss_phase_nodes
                    .get(&(run.stage_index, boss.def.name.clone(), boss.phase))
            {
                set.insert(phase_nid);
            }
            let pat_name = &run.library().get(boss.current_phase().pattern).name;
            if let Some(&pat_nid) = report.pattern_name_nodes.get(pat_name) {
                set.insert(pat_nid);
            }
        }
        for e in run.enemies.enemies.iter().filter(|e| e.active()) {
            if let Some(&enemy_nid) = report.enemy_name_nodes.get(&e.kind.name) {
                set.insert(enemy_nid);
            }
        }
        set
    }
}

pub fn start_campaign_run(
    campaign: &Campaign,
    difficulty: Difficulty,
    invincible: bool,
) -> EditorRun {
    let config = RunConfig {
        difficulty,
        invincible,
        ..RunConfig::default()
    };
    let mut run: EditorRun = campaign.start(&config);
    run.rules
        .configure(campaign.gameplay_for(difficulty).clone());
    run
}

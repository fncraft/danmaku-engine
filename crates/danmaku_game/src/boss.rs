//! Bosses: a state machine over authored phases.
//!
//! ```text
//! Entrance → Telegraph → Combat ─┬─ health depleted (captured) ─┐
//!                ▲               └─ timer expired ──────────────┤
//!                └──────── Transition ◄─────────────────────────┘
//!                              │ final phase
//!                              ▼
//!                           Defeated
//! ```
//!
//! The boss owns phase transitions and movement; patterns own projectile
//! choreography; the presentation layer owns names, portraits and effects.
//! Every phase has a timeout, so no fight can last forever.

use crate::pattern::{Ease, EmitContext, PatternId, PatternLibrary, PatternRunner};
use danmaku::BulletWorld;
use engine_core::{Angle, DeterministicRng, DurationTicks, Fixed, StateHasher, Vec2Fx};
use std::sync::Arc;

/// Ticks spent flying in.
pub const ENTRANCE_TICKS: u32 = 150;
/// Pause before a phase starts, while its name is shown.
pub const TELEGRAPH_TICKS: u32 = 75;
/// Pause between phases.
pub const TRANSITION_TICKS: u32 = 90;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Movement {
    Still,
    /// Side to side around home: `amplitude` units, one cycle per `period` ticks.
    Sway {
        amplitude: i32,
        period: u32,
    },
    /// Every `interval` ticks, glide to a random point near home.
    Wander {
        interval: u32,
    },
}

#[derive(Clone, Debug)]
pub struct BossPhase {
    /// Localisation key of the attack's name. Named attacks are the
    /// equivalent of spell cards; unnamed phases are ordinary attacks.
    pub name: Option<String>,
    pub health: u32,
    pub timeout: DurationTicks,
    pub pattern: PatternId,
    pub movement: Movement,
    /// Survive until the timer expires instead of dealing damage.
    pub survival: bool,
    /// Using a bomb during combat forfeits the bonus.
    pub no_bomb: bool,
    /// Awarded for completing the phase without a miss.
    pub capture_bonus: u64,
}

#[derive(Clone, Debug)]
pub struct BossDef {
    /// Localisation keys.
    pub name: String,
    pub title: String,
    pub home: Vec2Fx,
    pub radius: Fixed,
    pub phases: Vec<BossPhase>,
    /// Loop the phases forever instead of being defeated (practice).
    pub repeat: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BossState {
    Entrance,
    Telegraph,
    Combat,
    Transition,
    Defeated,
}

/// Something the game must react to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BossEvent {
    PhaseStarted(usize),
    /// Combat ended. Survival phases succeed on timeout.
    PhaseEnded {
        phase: usize,
        captured: bool,
    },
    Defeated,
}

#[derive(Clone, Debug)]
pub struct Boss {
    pub def: Arc<BossDef>,
    pub position: Vec2Fx,
    pub previous_position: Vec2Fx,
    pub health: u32,
    pub phase: usize,
    pub state: BossState,
    /// Ticks in the current state.
    pub state_ticks: u32,
    /// Ticks of combat in the current phase.
    pub combat_ticks: u32,
    /// The player lost bonus eligibility through a miss or a prohibited bomb.
    pub missed: bool,
    runner: Option<PatternRunner>,
    move_from: Vec2Fx,
    move_to: Vec2Fx,
    move_ticks: u32,
    move_length: u32,
    move_ease: Ease,
    /// The phase's pattern moved the boss, which overrides the phase's
    /// own movement until the phase ends.
    scripted: bool,
}

/// Interpolation from `a` to `b` at `t/len`.
fn glide(a: Vec2Fx, b: Vec2Fx, t: u32, len: u32, ease: Ease) -> Vec2Fx {
    a + (b - a).scale(ease.at(t, len))
}

impl Boss {
    pub fn new(def: Arc<BossDef>) -> Self {
        let start = Vec2Fx::new(def.home.x, Fixed::from_int(-80));
        Boss {
            position: start,
            previous_position: start,
            health: def.phases[0].health,
            phase: 0,
            state: BossState::Entrance,
            state_ticks: 0,
            combat_ticks: 0,
            missed: false,
            runner: None,
            move_from: start,
            move_to: def.home,
            move_ticks: 0,
            move_length: ENTRANCE_TICKS,
            move_ease: Ease::Out,
            scripted: false,
            def,
        }
    }

    pub fn current_phase(&self) -> &BossPhase {
        &self.def.phases[self.phase]
    }

    /// Can be damaged right now.
    pub fn vulnerable(&self) -> bool {
        self.state == BossState::Combat && !self.current_phase().survival
    }

    /// Ticks left before the current phase times out.
    pub fn time_left(&self) -> u32 {
        self.current_phase()
            .timeout
            .0
            .saturating_sub(self.combat_ticks)
    }

    pub fn damage(&mut self, amount: u32) {
        if self.vulnerable() {
            self.health = self.health.saturating_sub(amount);
        }
    }

    fn set_state(&mut self, state: BossState) {
        self.state = state;
        self.state_ticks = 0;
    }

    fn glide_to(&mut self, to: Vec2Fx, ticks: u32) {
        self.glide_eased(to, ticks, Ease::Out);
    }

    fn glide_eased(&mut self, to: Vec2Fx, ticks: u32, ease: Ease) {
        self.move_from = self.position;
        self.move_to = to;
        self.move_ticks = 0;
        self.move_length = ticks;
        self.move_ease = ease;
    }

    fn glide(&self) -> Vec2Fx {
        glide(
            self.move_from,
            self.move_to,
            self.move_ticks,
            self.move_length,
            self.move_ease,
        )
    }

    fn update_movement(&mut self, rng: &mut DeterministicRng) {
        self.move_ticks += 1;
        if self.state != BossState::Combat || self.scripted {
            self.position = self.glide();
            return;
        }
        let home = self.def.home;
        match self.current_phase().movement {
            Movement::Still => self.position = self.glide(),
            Movement::Sway { amplitude, period } => {
                let phase = Angle::from_turns(self.combat_ticks as i64, period.max(1) as i64);
                let x = home.x + Fixed::from_int(amplitude) * phase.sin();
                self.position = Vec2Fx::new(x, home.y);
            }
            Movement::Wander { interval } => {
                if self.combat_ticks.is_multiple_of(interval.max(1)) {
                    let dx = Fixed::from_int(rng.below(321) as i32 - 160);
                    let dy = Fixed::from_int(rng.below(81) as i32 - 40);
                    self.glide_to(home + Vec2Fx::new(dx, dy), 70);
                }
                self.position = self.glide();
            }
        }
    }

    /// Advance one tick. Fires the phase's pattern during combat.
    pub fn tick(
        &mut self,
        library: &PatternLibrary,
        pattern_rng: &mut DeterministicRng,
        movement_rng: &mut DeterministicRng,
        bullets: &mut BulletWorld,
        player: Vec2Fx,
        playfield: Vec2Fx,
    ) -> Option<BossEvent> {
        self.previous_position = self.position;
        self.state_ticks += 1;
        self.update_movement(movement_rng);

        match self.state {
            BossState::Entrance => {
                if self.state_ticks >= ENTRANCE_TICKS {
                    self.set_state(BossState::Telegraph);
                }
                None
            }
            BossState::Telegraph => {
                if self.state_ticks >= TELEGRAPH_TICKS {
                    self.set_state(BossState::Combat);
                    self.combat_ticks = 0;
                    self.runner = Some(PatternRunner::new(self.current_phase().pattern));
                    return Some(BossEvent::PhaseStarted(self.phase));
                }
                None
            }
            BossState::Combat => {
                if self.health == 0 || self.combat_ticks >= self.current_phase().timeout.0 {
                    let captured = self.health == 0 || self.current_phase().survival;
                    self.runner = None;
                    self.scripted = false;
                    self.set_state(BossState::Transition);
                    self.glide_to(self.def.home, TRANSITION_TICKS);
                    return Some(BossEvent::PhaseEnded {
                        phase: self.phase,
                        captured,
                    });
                }
                if let Some(runner) = &mut self.runner {
                    let mut cx = EmitContext {
                        playfield,
                        origin: self.position,
                        player,
                        rng: pattern_rng,
                        bullets,
                        movement: None,
                    };
                    runner.tick(library, &mut cx);
                    if let Some(order) = cx.movement {
                        self.scripted = true;
                        self.glide_eased(order.to, order.ticks, order.ease);
                    }
                }
                self.combat_ticks += 1;
                None
            }
            BossState::Transition => {
                if self.state_ticks < TRANSITION_TICKS {
                    return None;
                }
                let next = self.phase + 1;
                if next < self.def.phases.len() || self.def.repeat {
                    self.phase = next % self.def.phases.len();
                    self.health = self.current_phase().health;
                    self.missed = false;
                    self.set_state(BossState::Telegraph);
                    None
                } else {
                    self.set_state(BossState::Defeated);
                    Some(BossEvent::Defeated)
                }
            }
            BossState::Defeated => None,
        }
    }

    pub fn hash_into(&self, h: &mut StateHasher) {
        for v in [
            self.position,
            self.previous_position,
            self.move_from,
            self.move_to,
        ] {
            h.write_i32(v.x.raw());
            h.write_i32(v.y.raw());
        }
        h.write_u32(self.health);
        h.write_u64(self.phase as u64);
        h.write_u8(self.state as u8);
        h.write_u32(self.state_ticks);
        h.write_u32(self.combat_ticks);
        h.write_u8(self.missed as u8);
        h.write_u32(self.move_ticks);
        h.write_u32(self.move_length);
        // Only scripted glides use other easings; leaving the default out
        // keeps the hashes of runs that never use move() unchanged.
        if self.scripted {
            h.write_u8(1);
            h.write_u8(self.move_ease as u8);
        }
        if let Some(r) = &self.runner {
            r.hash_into(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(repeat: bool) -> Arc<BossDef> {
        let mut lib = PatternLibrary::new();
        let idle = lib.add("idle", |p| p.wait_ticks(1));
        let phase = |health| BossPhase {
            name: None,
            health,
            timeout: DurationTicks(100),
            pattern: idle,
            movement: Movement::Still,
            survival: false,
            no_bomb: false,
            capture_bonus: 0,
        };
        Arc::new(BossDef {
            name: "boss".into(),
            title: "boss.title".into(),
            home: Vec2Fx::from_ints(360, 200),
            radius: Fixed::from_int(30),
            phases: vec![phase(10), phase(20)],
            repeat,
        })
    }

    fn run(boss: &mut Boss, ticks: u32, events: &mut Vec<BossEvent>) {
        let lib = {
            let mut l = PatternLibrary::new();
            l.add("idle", |p| p.wait_ticks(1));
            l
        };
        let mut r1 = DeterministicRng::new(0, 1);
        let mut r2 = DeterministicRng::new(0, 2);
        let mut bullets = BulletWorld::with_capacity(8);
        for _ in 0..ticks {
            let size = Vec2Fx::from_ints(720, 960);
            if let Some(e) = boss.tick(&lib, &mut r1, &mut r2, &mut bullets, Vec2Fx::ZERO, size) {
                events.push(e);
            }
        }
    }

    #[test]
    fn phases_end_by_capture_or_timeout_then_defeat() {
        let mut boss = Boss::new(def(false));
        let mut events = vec![];
        run(&mut boss, ENTRANCE_TICKS + TELEGRAPH_TICKS, &mut events);
        assert_eq!(events, vec![BossEvent::PhaseStarted(0)]);
        assert_eq!(boss.position, boss.def.home);

        boss.damage(10); // capture phase 0
        run(
            &mut boss,
            1 + TRANSITION_TICKS + TELEGRAPH_TICKS,
            &mut events,
        );
        assert_eq!(
            &events[1..],
            &[
                BossEvent::PhaseEnded {
                    phase: 0,
                    captured: true
                },
                BossEvent::PhaseStarted(1)
            ]
        );

        // Phase 1 times out after 100 ticks.
        run(&mut boss, 101 + TRANSITION_TICKS, &mut events);
        assert_eq!(
            &events[3..],
            &[
                BossEvent::PhaseEnded {
                    phase: 1,
                    captured: false
                },
                BossEvent::Defeated
            ]
        );
    }

    #[test]
    fn damage_only_lands_in_combat() {
        let mut boss = Boss::new(def(false));
        boss.damage(5);
        assert_eq!(boss.health, 10);
    }

    #[test]
    fn repeating_bosses_never_die() {
        let mut boss = Boss::new(def(true));
        let mut events = vec![];
        run(&mut boss, 3000, &mut events);
        assert!(!events.contains(&BossEvent::Defeated));
        assert!(
            events
                .iter()
                .filter(|e| matches!(e, BossEvent::PhaseStarted(_)))
                .count()
                >= 5
        );
    }

    #[test]
    fn patterns_steer_the_boss_until_the_phase_ends() {
        let mut lib = PatternLibrary::new();
        let dance = lib.add("dance", |p| {
            p.move_to(Some(120), None, 100, Ease::Smooth);
            p.wait_ticks(400);
        });
        let mut def = (*def(false)).clone();
        for phase in &mut def.phases {
            phase.pattern = dance;
            phase.timeout = DurationTicks(300);
            phase.movement = Movement::Sway {
                amplitude: 100,
                period: 240,
            };
        }
        let mut boss = Boss::new(Arc::new(def));
        let mut r1 = DeterministicRng::new(0, 1);
        let mut r2 = DeterministicRng::new(0, 2);
        let mut bullets = BulletWorld::with_capacity(8);
        let size = Vec2Fx::from_ints(720, 960);
        let mut step = |boss: &mut Boss, n: u32| {
            for _ in 0..n {
                boss.tick(&lib, &mut r1, &mut r2, &mut bullets, Vec2Fx::ZERO, size);
            }
        };
        // The first combat tick issues the move.
        step(&mut boss, ENTRANCE_TICKS + TELEGRAPH_TICKS + 1);
        assert_eq!(boss.state, BossState::Combat);
        step(&mut boss, 50);
        // Halfway through a smooth glide from 360 to 120.
        assert_eq!(boss.position.x, Fixed::from_int(240));
        step(&mut boss, 60);
        assert_eq!(boss.position, Vec2Fx::from_ints(120, 200));
        // Sway would have moved it by now; the script holds it still.
        step(&mut boss, 100);
        assert_eq!(boss.position, Vec2Fx::from_ints(120, 200));
        // After the phase, the boss returns home.
        boss.damage(10);
        step(&mut boss, 1 + TRANSITION_TICKS);
        assert_eq!(boss.position, boss.def.home);
    }
}

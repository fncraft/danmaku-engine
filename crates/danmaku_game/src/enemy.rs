//! Stage enemies. An enemy follows a scripted path of legs, fires one
//! pattern while it is on screen, and is removed when it dies or leaves.
//!
//! What kinds of enemy exist is up to the game: each is an [`EnemyType`],
//! usually a `static`:
//!
//! ```
//! use danmaku_game::EnemyType;
//!
//! pub static FAIRY: EnemyType = EnemyType {
//!     id: 0,
//!     name: "fairy",
//!     health: 24,
//!     radius: 14,
//!     score: 1_000,
//!     drops: 1,
//! };
//! ```

use crate::pattern::{EmitContext, PatternId, PatternLibrary, PatternRunner};
use danmaku::{Bounds, BulletWorld};
use engine_core::{DeterministicRng, Fixed, StateHasher, TICK_RATE, Vec2Fx};
use std::sync::Arc;

/// A kind of enemy: its toughness, size and reward.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnemyType<N = &'static str> {
    /// Distinguishes kinds in the state hash and for presentation; unique
    /// within a game.
    pub id: u16,
    /// For debugging and tools.
    pub name: N,
    /// Hits it takes (every player shot does 1 damage).
    pub health: u32,
    /// Collision radius in units, for shots. Touching the player uses
    /// three fifths of it, so grazing a body is possible.
    pub radius: i32,
    /// Points for shooting it down.
    pub score: u64,
    /// Score items it drops when shot down.
    pub drops: u32,
}

impl<N> EnemyType<N> {
    pub fn radius(&self) -> Fixed {
        Fixed::from_int(self.radius)
    }
}

/// One step of an enemy's path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leg {
    /// Glide to a point over `ticks`, slowing down on arrival.
    MoveTo {
        to: Vec2Fx,
        ticks: u32,
    },
    Wait(u32),
    /// Move with a constant velocity (units per tick) forever.
    Drift(Vec2Fx),
}

/// Recipe for an enemy, built by stage waves.
#[derive(Clone, Debug)]
pub struct EnemySpec {
    pub kind: Arc<EnemyType<String>>,
    pub start: Vec2Fx,
    pub legs: Vec<Leg>,
    pub pattern: Option<PatternId>,
    /// Ticks after appearing before the pattern starts.
    pub fire_delay: u32,
    /// Ticks after the wave starts before the enemy appears.
    pub delay: u32,
}

impl EnemySpec {
    pub fn new(kind: &'static EnemyType, x: i32, y: i32) -> Self {
        Self::from_template(
            Arc::new(EnemyType {
                id: kind.id,
                name: kind.name.into(),
                health: kind.health,
                radius: kind.radius,
                score: kind.score,
                drops: kind.drops,
            }),
            x,
            y,
        )
    }

    pub fn from_template(kind: Arc<EnemyType<String>>, x: i32, y: i32) -> Self {
        EnemySpec {
            kind,
            start: Vec2Fx::from_ints(x, y),
            legs: Vec::new(),
            pattern: None,
            fire_delay: TICK_RATE / 2,
            delay: 0,
        }
    }

    /// Glide to `(x, y)` over `ticks`.
    pub fn move_to(mut self, x: i32, y: i32, ticks: u32) -> Self {
        self.legs.push(Leg::MoveTo {
            to: Vec2Fx::from_ints(x, y),
            ticks: ticks.max(1),
        });
        self
    }

    pub fn wait(mut self, ticks: u32) -> Self {
        self.legs.push(Leg::Wait(ticks));
        self
    }

    /// Drift forever at `(vx, vy)` units per second.
    pub fn drift(mut self, vx: i32, vy: i32) -> Self {
        let t = TICK_RATE as i32;
        self.legs.push(Leg::Drift(Vec2Fx::new(
            Fixed::from_ratio(vx, t),
            Fixed::from_ratio(vy, t),
        )));
        self
    }

    pub fn fires(mut self, pattern: PatternId, after_ticks: u32) -> Self {
        self.pattern = Some(pattern);
        self.fire_delay = after_ticks;
        self
    }

    pub fn delayed(mut self, ticks: u32) -> Self {
        self.delay = ticks;
        self
    }
}

#[derive(Clone, Debug)]
pub struct Enemy {
    pub kind: Arc<EnemyType<String>>,
    pub position: Vec2Fx,
    pub previous_position: Vec2Fx,
    pub health: u32,
    legs: Vec<Leg>,
    leg: usize,
    leg_tick: u32,
    leg_from: Vec2Fx,
    runner: Option<PatternRunner>,
    fire_delay: u32,
    /// Ticks until it appears.
    delay: u32,
    /// Ticks since it appeared.
    pub age: u32,
    /// Has been inside the playfield at least once.
    entered: bool,
    /// Ticks since it was last hit (for a flash).
    pub hit_flash: u32,
}

/// Where enemies live and stop firing.
#[derive(Clone, Copy, Debug)]
pub struct EnemyArea {
    /// Playfield size.
    pub size: Vec2Fx,
    /// Enemies that left after appearing are removed this far outside.
    pub margin: Fixed,
}

impl EnemyArea {
    /// Enemies don't fire in the bottom third of the playfield.
    fn fire_floor(&self) -> Fixed {
        self.size.y * 2 / 3
    }
}

impl Enemy {
    pub fn new(spec: EnemySpec) -> Self {
        Enemy {
            position: spec.start,
            previous_position: spec.start,
            health: spec.kind.health,
            kind: spec.kind,
            legs: spec.legs,
            leg: 0,
            leg_tick: 0,
            leg_from: spec.start,
            runner: spec.pattern.map(PatternRunner::new),
            fire_delay: spec.fire_delay,
            delay: spec.delay,
            age: 0,
            entered: false,
            hit_flash: u32::MAX,
        }
    }

    /// Visible, collidable and moving.
    pub fn active(&self) -> bool {
        self.delay == 0
    }

    fn advance_path(&mut self) {
        loop {
            let Some(&leg) = self.legs.get(self.leg) else {
                return;
            };
            match leg {
                Leg::MoveTo { to, ticks } => {
                    self.leg_tick += 1;
                    // Ease out: e = 1 - (1 - t)².
                    let t = Fixed::from_ratio(self.leg_tick as i32, ticks as i32);
                    let inv = Fixed::ONE - t;
                    let e = Fixed::ONE - inv * inv;
                    self.position = self.leg_from + (to - self.leg_from).scale(e);
                    if self.leg_tick >= ticks {
                        self.position = to;
                        self.next_leg();
                    }
                    return;
                }
                Leg::Wait(ticks) => {
                    if self.leg_tick >= ticks {
                        self.next_leg();
                        continue;
                    }
                    self.leg_tick += 1;
                    return;
                }
                Leg::Drift(v) => {
                    self.position += v;
                    return;
                }
            }
        }
    }

    fn next_leg(&mut self) {
        self.leg += 1;
        self.leg_tick = 0;
        self.leg_from = self.position;
    }

    /// Move and fire for one tick.
    fn tick(
        &mut self,
        library: &PatternLibrary,
        rng: &mut DeterministicRng,
        bullets: &mut BulletWorld,
        player: Vec2Fx,
        area: &EnemyArea,
    ) {
        if self.delay > 0 {
            self.delay -= 1;
            return;
        }
        self.previous_position = self.position;
        self.age += 1;
        self.hit_flash = self.hit_flash.saturating_add(1);
        self.advance_path();

        let on_screen = Bounds::with_margin(area.size, Fixed::ZERO).contains(self.position);
        self.entered |= on_screen;
        if let Some(runner) = &mut self.runner
            && on_screen
            && self.age >= self.fire_delay
            && self.position.y < area.fire_floor()
        {
            runner.tick(
                library,
                &mut EmitContext {
                    playfield: area.size,
                    origin: self.position,
                    player,
                    rng,
                    bullets,
                    movement: None,
                },
            );
        }
    }

    fn gone(&self, area: &EnemyArea) -> bool {
        let bounds = Bounds::with_margin(area.size, area.margin);
        self.entered && !bounds.contains(self.position)
    }

    fn hash_into(&self, h: &mut StateHasher) {
        h.write_u32(self.kind.id as u32);
        for v in [self.position, self.previous_position, self.leg_from] {
            h.write_i32(v.x.raw());
            h.write_i32(v.y.raw());
        }
        h.write_u32(self.health);
        h.write_u64(self.leg as u64);
        h.write_u32(self.leg_tick);
        h.write_u32(self.delay);
        h.write_u32(self.age);
        h.write_u8(self.entered as u8);
        if let Some(r) = &self.runner {
            r.hash_into(h);
        }
    }
}

/// All live enemies, in spawn order.
#[derive(Clone, Debug, Default)]
pub struct EnemyWorld {
    pub enemies: Vec<Enemy>,
}

impl EnemyWorld {
    pub fn spawn(&mut self, spec: EnemySpec) {
        self.enemies.push(Enemy::new(spec));
    }

    pub fn is_empty(&self) -> bool {
        self.enemies.is_empty()
    }

    pub fn len(&self) -> usize {
        self.enemies.len()
    }

    pub fn tick(
        &mut self,
        library: &PatternLibrary,
        rng: &mut DeterministicRng,
        bullets: &mut BulletWorld,
        player: Vec2Fx,
        area: &EnemyArea,
    ) {
        for e in &mut self.enemies {
            e.tick(library, rng, bullets, player, area);
        }
    }

    /// Remove enemies that flew away (no reward). Order is preserved.
    pub fn remove_departed(&mut self, area: &EnemyArea) {
        self.enemies.retain(|e| !e.gone(area));
    }

    pub fn clear(&mut self) {
        self.enemies.clear();
    }

    pub fn hash_into(&self, h: &mut StateHasher) {
        h.write_u64(self.enemies.len() as u64);
        for e in &self.enemies {
            e.hash_into(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static CAT: EnemyType = EnemyType {
        id: 0,
        name: "cat",
        health: 10,
        radius: 14,
        score: 100,
        drops: 1,
    };

    fn step(e: &mut Enemy, n: u32) {
        let lib = PatternLibrary::new();
        let mut rng = DeterministicRng::new(0, 0);
        let mut bullets = BulletWorld::with_capacity(1);
        let area = EnemyArea {
            size: Vec2Fx::from_ints(720, 960),
            margin: Fixed::from_int(64),
        };
        for _ in 0..n {
            e.tick(&lib, &mut rng, &mut bullets, Vec2Fx::ZERO, &area);
        }
    }

    #[test]
    fn follows_its_path() {
        let mut e = Enemy::new(
            EnemySpec::new(&CAT, 0, 0)
                .move_to(100, 50, 10)
                .wait(5)
                .drift(120, 0),
        );
        step(&mut e, 10);
        assert_eq!(e.position, Vec2Fx::from_ints(100, 50));
        step(&mut e, 5);
        assert_eq!(e.position, Vec2Fx::from_ints(100, 50));
        step(&mut e, 1);
        assert_eq!(e.position, Vec2Fx::from_ints(101, 50));
    }

    #[test]
    fn delayed_enemies_wait_invisibly() {
        let mut e = Enemy::new(EnemySpec::new(&CAT, 0, 0).drift(120, 0).delayed(3));
        assert!(!e.active());
        step(&mut e, 3);
        assert!(e.active());
        assert_eq!(e.position, Vec2Fx::ZERO);
        step(&mut e, 1);
        assert_eq!(e.position, Vec2Fx::from_ints(1, 0));
    }
}

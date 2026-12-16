//! Playing compiled patterns.

use super::builder::{Action, Ease, Formation, Pattern, PatternError};
use super::shot::{Aim, Origin};
use danmaku::{BulletTemplate, BulletWorld, emit};
use engine_core::{Angle, DeterministicRng, Fixed, StateHasher, Vec2Fx};
use std::collections::HashMap;
use std::sync::Arc;

/// Index of a pattern in a [`PatternLibrary`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PatternId(pub u16);

/// Every pattern a run can use, compiled once at the start of the run.
#[derive(Clone, Debug)]
pub struct PatternLibrary {
    patterns: Vec<Arc<Pattern>>,
    by_name: HashMap<String, PatternId>,
    sprite_count: u16,
}

impl Default for PatternLibrary {
    fn default() -> Self {
        Self::with_sprite_count(u16::MAX)
    }
}

impl PatternLibrary {
    /// A library that accepts any sprite id.
    pub fn new() -> Self {
        Self::default()
    }

    /// A library whose patterns may only use sprite ids below
    /// `sprite_count` (the ones the game knows how to draw).
    pub fn with_sprite_count(sprite_count: u16) -> Self {
        PatternLibrary {
            patterns: Vec::new(),
            by_name: HashMap::new(),
            sprite_count,
        }
    }

    /// Compile and register a pattern. Panics on an invalid pattern: content
    /// errors are programming errors, and every pattern is compiled by the
    /// test suite.
    pub fn add(&mut self, name: &str, body: impl FnOnce(&mut super::PatternBuilder)) -> PatternId {
        match self.try_add(name, body) {
            Ok(id) => id,
            Err(e) => panic!("pattern `{name}`: {e}"),
        }
    }

    pub fn try_add(
        &mut self,
        name: &str,
        body: impl FnOnce(&mut super::PatternBuilder),
    ) -> Result<PatternId, PatternError> {
        let pattern = super::builder::compile_with_sprites(name, self.sprite_count, body)?;
        let id = PatternId(self.patterns.len() as u16);
        self.patterns.push(Arc::new(pattern));
        self.by_name.insert(name.into(), id);
        Ok(id)
    }

    pub fn get(&self, id: PatternId) -> &Pattern {
        &self.patterns[id.0 as usize]
    }

    /// Reuse a campaign's compiled attacks after the level-specific built-ins.
    /// The timeline refers to pattern IDs, so the built-in slots must match.
    pub fn share_campaign_patterns(&mut self, source: &Self, builtin_count: usize) -> bool {
        if self.sprite_count != source.sprite_count
            || self.patterns.len() != builtin_count
            || !self
                .iter()
                .map(|p| &p.name)
                .eq(source.iter().take(builtin_count).map(|p| &p.name))
        {
            return false;
        }
        self.patterns
            .extend_from_slice(&source.patterns[builtin_count..]);
        self.by_name.clone_from(&source.by_name);
        true
    }

    /// Look up a pattern by name.
    pub fn id(&self, name: &str) -> Option<PatternId> {
        self.by_name.get(name).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Pattern> {
        self.patterns.iter().map(|p| &**p)
    }
}

/// What an emission can read and write.
pub struct EmitContext<'a> {
    /// Playfield size (for [`Origin::RandomTop`]).
    pub playfield: Vec2Fx,
    pub origin: Vec2Fx,
    pub player: Vec2Fx,
    pub rng: &'a mut DeterministicRng,
    pub bullets: &'a mut BulletWorld,
    /// Set when the pattern asks its emitter to move. Bosses obey; other
    /// emitters may ignore it.
    pub movement: Option<MoveOrder>,
}

/// A request from a pattern to glide its emitter somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveOrder {
    pub to: Vec2Fx,
    pub ticks: u32,
    pub ease: Ease,
}

/// Plays one pattern on a loop.
#[derive(Clone, Debug)]
pub struct PatternRunner {
    pub pattern: PatternId,
    /// Ticks since the runner started.
    elapsed: u64,
    iteration: u64,
    next: usize,
}

impl PatternRunner {
    pub fn new(pattern: PatternId) -> Self {
        PatternRunner {
            pattern,
            elapsed: 0,
            iteration: 0,
            next: 0,
        }
    }

    /// Emit everything scheduled for this tick, then advance one tick.
    pub fn tick(&mut self, library: &PatternLibrary, cx: &mut EmitContext<'_>) {
        let p = library.get(self.pattern);
        while !p.actions.is_empty() {
            let (time, action) = &p.actions[self.next];
            let due = (time + self.iteration * p.period) / p.den;
            if due > self.elapsed {
                break;
            }
            execute(action, cx);
            self.next += 1;
            if self.next == p.actions.len() {
                self.next = 0;
                self.iteration += 1;
            }
        }
        self.elapsed += 1;
    }

    pub fn hash_into(&self, h: &mut StateHasher) {
        h.write_u32(self.pattern.0 as u32);
        h.write_u64(self.elapsed);
        h.write_u64(self.iteration);
        h.write_u64(self.next as u64);
    }
}

/// A uniformly random angle in `[-spread/2, spread/2)`.
fn random_offset(rng: &mut DeterministicRng, spread: Angle) -> Angle {
    let r = (rng.next_u32() as u64 * spread.0 as u64) >> 32;
    Angle((r as u32).wrapping_sub(spread.0 / 2))
}

fn execute(action: &Action, cx: &mut EmitContext<'_>) {
    if let Formation::Move { x, y, ticks, ease } = action.formation {
        cx.movement = Some(MoveOrder {
            to: Vec2Fx::new(x.unwrap_or(cx.origin.x), y.unwrap_or(cx.origin.y)),
            ticks,
            ease,
        });
        return;
    }
    let shot = &action.shot;
    let origin = match shot.origin {
        Origin::Emitter => cx.origin,
        Origin::Offset(o) => cx.origin + o,
        Origin::Absolute(p) => p,
        Origin::RandomTop => Vec2Fx::new(
            cx.rng.range(Fixed::ZERO, cx.playfield.x),
            Fixed::from_int(-8),
        ),
    };
    let angle = match shot.aim {
        Aim::Angle(a) => a,
        Aim::AtPlayer(offset) => (cx.player - origin).angle() + offset,
        Aim::Random { base, spread } => base + random_offset(cx.rng, spread),
    };
    let mut speed = shot.speed;
    if shot.speed_jitter > Fixed::ZERO {
        speed += cx.rng.range(Fixed::ZERO, shot.speed_jitter);
    }
    let template = BulletTemplate {
        radius: shot.radius,
        layer: shot.layer,
        sprite: shot.sprite,
        lifetime: shot.lifetime,
        angular_velocity: shot.curve,
        acceleration: shot.acceleration,
        gravity: shot.gravity,
        layer_change: shot
            .becomes
            .map(|(to, at_age)| danmaku::LayerChange { at_age, to }),
        transform: shot.then,
    };

    match action.formation {
        Formation::Single => cx.bullets.queue(template.spawn(origin, angle, speed)),
        Formation::Ring { count } => emit::ring(cx.bullets, origin, count, angle, speed, &template),
        Formation::Fan { count, spread } => {
            emit::fan(cx.bullets, origin, count, angle, spread, speed, &template)
        }
        Formation::Line { count, step } => {
            let step = Vec2Fx::new(step.0, step.1);
            let mut at = origin;
            for _ in 0..count {
                cx.bullets.queue(template.spawn(at, angle, speed));
                at += step;
            }
        }
        Formation::Circle { count, radius } => {
            for k in 0..count as i64 {
                let around = Angle::from_turns(k, count as i64);
                let at = origin + Vec2Fx::from_angle(around, radius);
                cx.bullets.queue(template.spawn(at, angle, speed));
            }
        }
        Formation::Move { .. } => unreachable!("handled above"),
        Formation::Square {
            per_side,
            half_size,
        } => {
            // Points along each side from one corner towards the next; the
            // velocity of each is its offset scaled so mid-sides move at
            // `speed`, which keeps the square's shape as it grows.
            let scale = speed / half_size;
            let n = per_side as i32;
            for side in 0..4 {
                let rot = angle + Angle::QUARTER * side;
                for k in 0..n {
                    // From -half to +half (exclusive), along the side.
                    let along = Fixed::from_raw(
                        ((i64::from(half_size.raw()) * 2 * i64::from(k)) / i64::from(n)) as i32,
                    ) - half_size;
                    let local = Vec2Fx::new(half_size, along);
                    let offset = local.rotate(rot);
                    let mut spawn = template.spawn(origin + offset, Angle::ZERO, Fixed::ZERO);
                    spawn.velocity = offset.scale(scale);
                    cx.bullets.queue(spawn);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::Shot;
    use danmaku::Layer;

    fn context<'a>(rng: &'a mut DeterministicRng, bullets: &'a mut BulletWorld) -> EmitContext<'a> {
        EmitContext {
            playfield: Vec2Fx::from_ints(720, 960),
            origin: Vec2Fx::from_ints(360, 200),
            player: Vec2Fx::from_ints(360, 800),
            rng,
            bullets,
            movement: None,
        }
    }

    #[test]
    fn runner_loops_and_emits_on_exact_ticks() {
        let mut lib = PatternLibrary::new();
        let id = lib.add("pulse", |p| {
            p.single(Shot::new(Layer(2)));
            p.wait_ticks(10);
        });
        let mut rng = DeterministicRng::new(1, 1);
        let mut bullets = BulletWorld::with_capacity(64);
        let mut runner = PatternRunner::new(id);
        let mut emitted_at = vec![];
        for t in 0..35 {
            let before = bullets.len();
            runner.tick(&lib, &mut context(&mut rng, &mut bullets));
            bullets.commit_spawns();
            if bullets.len() > before {
                emitted_at.push(t);
            }
        }
        assert_eq!(emitted_at, vec![0, 10, 20, 30]);
    }

    #[test]
    fn aimed_shots_point_at_the_player() {
        let mut lib = PatternLibrary::new();
        let id = lib.add("aim", |p| {
            p.single(Shot::new(Layer(2)).aimed());
            p.wait_ticks(1);
        });
        let mut rng = DeterministicRng::new(1, 1);
        let mut bullets = BulletWorld::with_capacity(4);
        PatternRunner::new(id).tick(&lib, &mut context(&mut rng, &mut bullets));
        bullets.commit_spawns();
        let v = bullets.velocities()[0];
        // Straight down, to within the CORDIC rounding of atan2.
        assert!(v.x.abs() <= Fixed::from_raw(2), "{v:?}");
        assert!(v.y > Fixed::ZERO);
    }

    #[test]
    fn squares_keep_their_shape_while_expanding() {
        let mut lib = PatternLibrary::new();
        let id = lib.add("box", |p| {
            p.square(4, 20, Shot::new(Layer(0)).speed(120));
            p.wait_ticks(1);
        });
        let mut rng = DeterministicRng::new(1, 1);
        let mut bullets = BulletWorld::with_capacity(32);
        PatternRunner::new(id).tick(&lib, &mut context(&mut rng, &mut bullets));
        bullets.commit_spawns();
        assert_eq!(bullets.len(), 16);
        for _ in 0..60 {
            bullets.update();
        }
        // Every projectile is still on a square around the origin: its
        // larger coordinate offset is the same for all of them.
        let origin = Vec2Fx::from_ints(360, 200);
        let extents: Vec<i32> = bullets
            .positions()
            .iter()
            .map(|p| {
                let d = *p - origin;
                d.x.abs().max(d.y.abs()).raw() >> 12
            })
            .collect();
        assert!(
            extents.windows(2).all(|w| (w[0] - w[1]).abs() <= 1),
            "{extents:?}"
        );
    }
}

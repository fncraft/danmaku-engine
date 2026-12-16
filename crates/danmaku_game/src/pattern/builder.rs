//! Building and compiling patterns.

use super::shot::Shot;
use engine_core::{Angle, Fixed, TICK_RATE};
use std::fmt;

/// Upper bound on projectiles emitted by one pattern on a single tick.
pub const MAX_SPAWNS_PER_TICK: u64 = 1500;

/// The arrangement of projectiles emitted together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Formation {
    Single,
    /// Evenly spaced around a full circle, the first along the aim.
    Ring {
        count: u32,
    },
    /// Spread over an arc centred on the aim.
    Fan {
        count: u32,
        spread: Angle,
    },
    /// `count` projectiles at `origin + k·step`, all moving along the aim.
    /// Walls, columns, rows.
    Line {
        count: u32,
        step: (Fixed, Fixed),
    },
    /// Projectiles placed on a circle of `radius` around the origin, all
    /// moving with the *same* velocity: a drifting ring-shaped zone.
    Circle {
        count: u32,
        radius: Fixed,
    },
    /// The perimeter of a square (rotated by the aim) with `per_side`
    /// projectiles per side, expanding uniformly: each projectile's
    /// velocity is proportional to its offset, so the shape is preserved.
    /// `speed` is the speed at the middle of a side.
    Square {
        per_side: u32,
        half_size: Fixed,
    },
    /// Not projectiles: ask the emitter to glide to `(x, y)` (a missing
    /// coordinate stays where it is) over `ticks`. Bosses obey.
    Move {
        x: Option<Fixed>,
        y: Option<Fixed>,
        ticks: u32,
        ease: Ease,
    },
}

/// How a glide speeds up and slows down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ease {
    /// Constant speed.
    Linear,
    /// Start slowly, end fast.
    In,
    /// Start fast, end slowly.
    Out,
    /// Start and end slowly.
    #[default]
    Smooth,
}

impl Ease {
    /// Progress in `[0, 1]` after `t` of `len` ticks.
    pub fn at(self, t: u32, len: u32) -> Fixed {
        let t = Fixed::from_ratio(t.min(len) as i32, len.max(1) as i32);
        match self {
            Ease::Linear => t,
            Ease::In => t * t,
            Ease::Out => {
                let inv = Fixed::ONE - t;
                Fixed::ONE - inv * inv
            }
            Ease::Smooth => t * t * (Fixed::from_int(3) - t - t),
        }
    }
}

impl Formation {
    fn count(&self) -> u64 {
        match *self {
            Formation::Single => 1,
            Formation::Ring { count }
            | Formation::Fan { count, .. }
            | Formation::Line { count, .. }
            | Formation::Circle { count, .. } => count as u64,
            Formation::Square { per_side, .. } => 4 * per_side as u64,
            Formation::Move { .. } => 0,
        }
    }
}

/// One emission in a compiled pattern.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Action {
    pub formation: Formation,
    pub shot: Shot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatternError {
    /// The pattern emits but takes no time, so looping it would never end.
    ZeroLengthLoop,
    /// A formation with no projectiles in it.
    EmptyFormation {
        at_tick: u64,
    },
    /// A sprite id the presentation layer does not know.
    UnknownSprite {
        sprite: u16,
    },
    /// Too many projectiles on one tick.
    TooManySpawns {
        at_tick: u64,
        count: u64,
    },
    InvalidTempo,
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PatternError::ZeroLengthLoop => write!(f, "pattern emits but takes no time"),
            PatternError::EmptyFormation { at_tick } => {
                write!(f, "empty formation at tick {at_tick}")
            }
            PatternError::UnknownSprite { sprite } => write!(f, "unknown sprite {sprite}"),
            PatternError::TooManySpawns { at_tick, count } => write!(
                f,
                "{count} projectiles at tick {at_tick} (limit {MAX_SPAWNS_PER_TICK})"
            ),
            PatternError::InvalidTempo => write!(f, "tempo must be positive"),
        }
    }
}

impl std::error::Error for PatternError {}

/// An exact rational number of ticks.
#[derive(Clone, Copy, Debug)]
struct Time {
    num: u128,
    den: u128,
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Time {
    const ZERO: Time = Time { num: 0, den: 1 };

    fn new(num: u128, den: u128) -> Time {
        let g = gcd(num, den).max(1);
        Time {
            num: num / g,
            den: den / g,
        }
    }

    fn add(self, other: Time) -> Time {
        Time::new(
            self.num * other.den + other.num * self.den,
            self.den * other.den,
        )
    }

    fn max(self, other: Time) -> Time {
        if self.num * other.den >= other.num * self.den {
            self
        } else {
            other
        }
    }

    fn floor_ticks(self) -> u64 {
        (self.num / self.den) as u64
    }
}

/// Records a pattern's timeline. See the [module docs](super).
pub struct PatternBuilder {
    sprite_count: u16,
    time: Time,
    tempo: u32,
    actions: Vec<(Time, Action)>,
    error: Option<PatternError>,
}

impl PatternBuilder {
    fn new(sprite_count: u16) -> Self {
        PatternBuilder {
            sprite_count,
            time: Time::ZERO,
            tempo: 120,
            actions: Vec::new(),
            error: None,
        }
    }

    fn emit(&mut self, formation: Formation, shot: Shot) {
        if formation.count() == 0 && !matches!(formation, Formation::Move { .. }) {
            self.fail(PatternError::EmptyFormation {
                at_tick: self.time.floor_ticks(),
            });
        }
        for sprite in [Some(shot.sprite), shot.then.and_then(|t| t.sprite)]
            .into_iter()
            .flatten()
        {
            if sprite.0 >= self.sprite_count {
                self.fail(PatternError::UnknownSprite { sprite: sprite.0 });
            }
        }
        self.actions.push((self.time, Action { formation, shot }));
    }

    fn fail(&mut self, error: PatternError) {
        self.error.get_or_insert(error);
    }

    // ---- formations ----

    pub fn single(&mut self, shot: Shot) {
        self.emit(Formation::Single, shot);
    }

    pub fn ring(&mut self, count: u32, shot: Shot) {
        self.emit(Formation::Ring { count }, shot);
    }

    pub fn fan(&mut self, count: u32, spread: Angle, shot: Shot) {
        self.emit(Formation::Fan { count, spread }, shot);
    }

    /// `count` projectiles spaced `(dx, dy)` units apart, starting at the
    /// shot's origin.
    pub fn line(&mut self, count: u32, dx: i32, dy: i32, shot: Shot) {
        let step = (Fixed::from_int(dx), Fixed::from_int(dy));
        self.emit(Formation::Line { count, step }, shot);
    }

    pub fn circle(&mut self, count: u32, radius: i32, shot: Shot) {
        let radius = Fixed::from_int(radius);
        self.emit(Formation::Circle { count, radius }, shot);
    }

    pub fn square(&mut self, per_side: u32, half_size: i32, shot: Shot) {
        let half_size = Fixed::from_int(half_size);
        self.emit(
            Formation::Square {
                per_side,
                half_size,
            },
            shot,
        );
    }

    /// Ask the emitter to glide to `(x, y)` in playfield units over
    /// `ticks`; `None` keeps that coordinate. The glide does not hold up
    /// the pattern: wait afterwards to fire on arrival. Bosses obey.
    pub fn move_to(&mut self, x: Option<i32>, y: Option<i32>, ticks: u32, ease: Ease) {
        let formation = Formation::Move {
            x: x.map(Fixed::from_int),
            y: y.map(Fixed::from_int),
            ticks: ticks.max(1),
            ease,
        };
        let shot = Shot::new(danmaku::Layer(0));
        self.actions.push((self.time, Action { formation, shot }));
    }

    // ---- time ----

    /// Beats per minute used by [`wait_beats`](Self::wait_beats).
    pub fn tempo(&mut self, bpm: u32) {
        if bpm == 0 {
            self.fail(PatternError::InvalidTempo);
            return;
        }
        self.tempo = bpm;
    }

    /// Wait `num/den` beats at the current tempo.
    pub fn wait_beats(&mut self, num: u32, den: u32) {
        // One beat = 60 s / bpm = 60·TICK_RATE / bpm ticks.
        let ticks = Time::new(
            num as u128 * 60 * TICK_RATE as u128,
            den.max(1) as u128 * self.tempo as u128,
        );
        self.time = self.time.add(ticks);
    }

    pub fn wait_ticks(&mut self, ticks: u32) {
        self.time = self.time.add(Time::new(ticks as u128, 1));
    }

    /// Wait `num/den` seconds.
    pub fn wait_seconds(&mut self, num: u32, den: u32) {
        let ticks = Time::new(num as u128 * TICK_RATE as u128, den.max(1) as u128);
        self.time = self.time.add(ticks);
    }

    // ---- structure ----

    /// Run `body` `count` times in sequence with the iteration index.
    pub fn repeat(&mut self, count: u32, mut body: impl FnMut(&mut PatternBuilder, u32)) {
        for i in 0..count {
            body(self, i);
        }
    }

    /// Run several tracks starting at the same moment. Afterwards, time
    /// continues from the end of the longest track.
    pub fn parallel(&mut self, tracks: impl FnOnce(&mut Tracks<'_>)) {
        let start = self.time;
        let mut t = Tracks {
            builder: self,
            start,
            end: start,
        };
        tracks(&mut t);
        let end = t.end;
        self.time = end;
    }
}

/// Parallel tracks; see [`PatternBuilder::parallel`].
pub struct Tracks<'a> {
    builder: &'a mut PatternBuilder,
    start: Time,
    end: Time,
}

impl Tracks<'_> {
    pub fn track(&mut self, body: impl FnOnce(&mut PatternBuilder)) {
        self.builder.time = self.start;
        body(self.builder);
        self.end = self.end.max(self.builder.time);
    }
}

/// A compiled, validated, loopable pattern.
#[derive(Clone, Debug)]
pub struct Pattern {
    pub name: String,
    /// Emissions sorted by time; times are numerators over `den` ticks.
    pub(super) actions: Vec<(u64, Action)>,
    pub(super) den: u64,
    /// Loop length, as a numerator over `den` ticks.
    pub(super) period: u64,
}

impl Pattern {
    /// Number of emissions per loop.
    pub fn len(&self) -> usize {
        self.actions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }

    /// Loop length in ticks (rounded down).
    pub fn period_ticks(&self) -> u64 {
        self.period / self.den
    }

    /// The tick (within the first loop) of every emission, in order.
    /// Movement steps are not emissions.
    pub fn emission_ticks(&self) -> impl Iterator<Item = u64> + '_ {
        self.actions
            .iter()
            .filter(|(_, a)| !matches!(a.formation, Formation::Move { .. }))
            .map(|(t, _)| t / self.den)
    }

    /// Projectiles emitted per loop.
    pub fn projectiles_per_loop(&self) -> u64 {
        self.actions.iter().map(|(_, a)| a.formation.count()).sum()
    }
}

fn lcm(a: u128, b: u128) -> u128 {
    a / gcd(a, b) * b
}

/// Run `body` once and compile what it recorded. Any sprite id is valid.
pub fn compile(
    name: &str,
    body: impl FnOnce(&mut PatternBuilder),
) -> Result<Pattern, PatternError> {
    compile_with_sprites(name, u16::MAX, body)
}

/// Like [`compile`], rejecting sprite ids of `sprite_count` and above.
pub fn compile_with_sprites(
    name: &str,
    sprite_count: u16,
    body: impl FnOnce(&mut PatternBuilder),
) -> Result<Pattern, PatternError> {
    let mut b = PatternBuilder::new(sprite_count);
    body(&mut b);
    if let Some(e) = b.error {
        return Err(e);
    }
    let end = b.time;
    if !b.actions.is_empty() && end.num == 0 {
        return Err(PatternError::ZeroLengthLoop);
    }

    // Express every time over one common denominator.
    let den = b.actions.iter().fold(end.den, |d, (t, _)| lcm(d, t.den));
    let mut actions: Vec<(u64, Action)> = b
        .actions
        .into_iter()
        .map(|(t, a)| ((t.num * (den / t.den)) as u64, a))
        .collect();
    // Stable sort keeps authoring order for simultaneous emissions.
    actions.sort_by_key(|(t, _)| *t);
    let den = den as u64;

    // Spawn budget per tick.
    let mut i = 0;
    while i < actions.len() {
        let tick = actions[i].0 / den;
        let mut count = 0;
        while i < actions.len() && actions[i].0 / den == tick {
            count += actions[i].1.formation.count();
            i += 1;
        }
        if count > MAX_SPAWNS_PER_TICK {
            return Err(PatternError::TooManySpawns {
                at_tick: tick,
                count,
            });
        }
    }

    Ok(Pattern {
        name: name.into(),
        actions,
        den,
        period: (end.num * (den as u128 / end.den)) as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmaku::Layer;

    fn shot() -> Shot {
        Shot::new(Layer(0))
    }

    #[test]
    fn quarter_beats_at_144_bpm_alternate_12_and_13_ticks() {
        let p = compile("q", |p| {
            p.tempo(144);
            p.repeat(8, |p, _| {
                p.single(shot());
                p.wait_beats(1, 4);
            });
        })
        .unwrap();
        let ticks: Vec<u64> = p.emission_ticks().collect();
        assert_eq!(ticks, vec![0, 12, 25, 37, 50, 62, 75, 87]);
        assert_eq!(p.period_ticks(), 100);
    }

    #[test]
    fn parallel_tracks_start_together_and_end_with_the_longest() {
        let p = compile("par", |p| {
            p.parallel(|t| {
                t.track(|p| {
                    p.single(shot());
                    p.wait_ticks(10);
                    p.single(shot());
                });
                t.track(|p| {
                    p.single(shot());
                    p.wait_ticks(30);
                });
            });
            p.single(shot());
            p.wait_ticks(1);
        })
        .unwrap();
        let ticks: Vec<u64> = p.emission_ticks().collect();
        assert_eq!(ticks, vec![0, 0, 10, 30]);
        assert_eq!(p.period_ticks(), 31);
    }

    #[test]
    fn validation_errors() {
        assert_eq!(
            compile("zero", |p| p.single(shot())).unwrap_err(),
            PatternError::ZeroLengthLoop
        );
        assert!(matches!(
            compile("empty", |p| {
                p.ring(0, shot());
                p.wait_ticks(1);
            }),
            Err(PatternError::EmptyFormation { .. })
        ));
        assert!(matches!(
            compile("flood", |p| {
                p.ring(1000, shot());
                p.ring(1000, shot());
                p.wait_ticks(1);
            }),
            Err(PatternError::TooManySpawns { count: 2000, .. })
        ));
        assert!(matches!(
            compile_with_sprites("sprite", 8, |p| {
                p.single(shot().sprite(danmaku::SpriteId(999)));
                p.wait_ticks(1);
            }),
            Err(PatternError::UnknownSprite { sprite: 999 })
        ));
    }

    #[test]
    fn an_empty_pattern_is_valid() {
        let p = compile("idle", |p| p.wait_ticks(60)).unwrap();
        assert!(p.is_empty());
    }
}

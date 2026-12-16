//! Author attacks as JSON arrays of volleys. The same compiler accepts
//! embedded files (`include_str!`) and source read by a native editor.
//!
//! ```
//! use danmaku_app::{pattern_file, danmaku_game::{danmaku::Layer, pattern::PatternLibrary}};
//! let mut lib = PatternLibrary::new();
//! let source = r#"[{"shape":"ring","count":8,"wait":30}]"#;
//! let id = pattern_file::add(&mut lib, "bloom", Layer(1), source).unwrap();
//! assert_eq!(lib.get(id).projectiles_per_loop(), 8);
//! ```

use anyhow::{Result, ensure};
use danmaku_game::danmaku::{Layer, SpriteId, Transform, TransformAim};
use danmaku_game::pattern::{Ease, PatternId, PatternLibrary, Shot};
use engine_core::{Angle, Fixed, TICK_RATE, Vec2Fx};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shape {
    Ring,
    Fan,
    Rain,
    Line,
    Circle,
    Square,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Volley {
    shape: Shape,
    count: u16,
    wait: u16,
    repeat: Option<u16>,
    turn: Option<i16>,
    angle: Option<i16>,
    aimed: Option<bool>,
    spread: Option<u16>,
    speed: Option<u16>,
    curve: Option<i16>,
    acceleration: Option<i16>,
    radius: Option<u8>,
    sprite: Option<u16>,
    x: Option<i16>,
    y: Option<i16>,
    dx: Option<i16>,
    dy: Option<i16>,
    size: Option<u16>,
    gravity_x: Option<i16>,
    gravity_y: Option<i16>,
    lifetime: Option<u16>,
    jitter: Option<u16>,
    /// Ticks until each projectile transforms; the `split` and `then_`
    /// options describe what it becomes.
    after: Option<u16>,
    split: Option<u16>,
    then_spread: Option<u16>,
    then_speed: Option<u16>,
    then_aimed: Option<bool>,
    then_turn: Option<i16>,
    then_sprite: Option<u16>,
}

/// One entry of a pattern: a volley, or a boss movement.
#[derive(Clone)]
pub(crate) enum Step {
    Volley(Volley),
    Move(Glide),
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum EaseName {
    Linear,
    In,
    Out,
    Smooth,
}

/// Glide the boss to a playfield position. Does not hold up the pattern.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Glide {
    x: Option<i16>,
    y: Option<i16>,
    /// Ticks the glide takes.
    time: Option<u16>,
    ease: Option<EaseName>,
    /// Ticks before the pattern's next step.
    wait: u16,
}

impl Glide {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.x.is_none_or(|x| (0..=720).contains(&x))
                && self.y.is_none_or(|y| (0..=960).contains(&y)),
            "move() x must be 0 to 720 and y 0 to 960"
        );
        ensure!(
            self.x.is_some() || self.y.is_some(),
            "move() needs x, y or both"
        );
        Ok(())
    }
}

impl Volley {
    pub(crate) fn tune(&mut self, speed: Option<u16>, density: Option<u16>) -> Result<()> {
        self.validate()?;
        let scale = |n: u16, percent: u16| {
            let value = (u32::from(n) * u32::from(percent) + 50) / 100;
            u16::try_from(value.max(u32::from(n != 0)))
        };
        if let Some(percent) = speed {
            self.speed = Some(scale(self.speed.unwrap_or(120), percent)?);
            if let Some(then) = self.then_speed {
                self.then_speed = Some(scale(then, percent)?);
            }
        }
        if let Some(percent) = density {
            self.count = scale(self.count, percent)?;
        }
        Ok(())
    }

    fn transform(&self, after: u16) -> Transform {
        let split = self.split.unwrap_or(1);
        let degrees = self.then_spread.unwrap_or(if split > 1 { 30 } else { 0 });
        // A full circle would put the first and last pieces together.
        let spread = if degrees >= 360 {
            Angle::from_turns(i64::from(split) - 1, i64::from(split))
        } else {
            Angle::degrees(i64::from(degrees))
        };
        let turn = Angle::degrees(i64::from(self.then_turn.unwrap_or(0)));
        Transform {
            at_age: u32::from(after),
            split,
            spread,
            speed: self
                .then_speed
                .map(|s| Fixed::from_ratio(i32::from(s), TICK_RATE as i32)),
            aim: if self.then_aimed.unwrap_or(false) {
                TransformAim::Target(turn)
            } else {
                TransformAim::Heading(turn)
            },
            sprite: self.then_sprite.map(SpriteId),
        }
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.count > 0, "count must be positive");
        ensure!(self.repeat != Some(0), "repeat must be positive");
        ensure!(self.radius != Some(0), "radius must be positive");
        ensure!(
            self.spread.is_none() || matches!(self.shape, Shape::Fan),
            "spread only applies to fans"
        );
        ensure!(
            self.spread.unwrap_or(0) < 360,
            "spread must be below 360 degrees"
        );
        ensure!(
            u32::from(self.speed.unwrap_or(120)) + u32::from(self.jitter.unwrap_or(0)) <= 3000,
            "speed plus jitter exceeds 3000"
        );
        ensure!(
            self.size
                .is_none_or(|s| matches!(self.shape, Shape::Circle | Shape::Square)
                    && (1..=1024).contains(&s)),
            "size must be 1 to 1024 on circle or square"
        );
        ensure!(
            self.x
                .into_iter()
                .chain(self.y)
                .all(|n| n.unsigned_abs() <= 2048)
                && (!matches!(self.shape, Shape::Rain) || (self.x.is_none() && self.y.is_none())),
            "offsets must be within 2048 and cannot be used with rain"
        );
        ensure!(
            self.after.is_some()
                || (self.split.is_none()
                    && self.then_spread.is_none()
                    && self.then_speed.is_none()
                    && self.then_aimed.is_none()
                    && self.then_turn.is_none()
                    && self.then_sprite.is_none()),
            "split and the then_ options need `after`, the delay before bullets change"
        );
        ensure!(self.after != Some(0), "after must be positive");
        ensure!(
            self.split.is_none_or(|n| (1..=32).contains(&n)),
            "split must be 1 to 32"
        );
        ensure!(
            self.then_spread.unwrap_or(0) <= 360,
            "then_spread must be 0 to 360 degrees"
        );
        ensure!(
            self.then_speed.unwrap_or(0) <= 3000,
            "then_speed exceeds 3000"
        );
        if matches!(self.shape, Shape::Line) {
            for step in [self.dx.unwrap_or(24), self.dy.unwrap_or(0)] {
                ensure!(
                    u32::from(step.unsigned_abs()) * u32::from(self.count) <= 16384,
                    "line is too long"
                );
            }
        } else {
            ensure!(
                self.dx.is_none() && self.dy.is_none(),
                "dx and dy only apply to line"
            );
        }
        Ok(())
    }
}

/// Register a looping pattern. A matching name redirects future lookups
/// without changing existing IDs. Errors leave the library untouched.
/// Waits use 120 Hz ticks. Turn is added before each subsequent repeat.
pub fn add(lib: &mut PatternLibrary, name: &str, layer: Layer, source: &str) -> Result<PatternId> {
    add_steps(lib, name, layer, serde_json::from_str(source)?)
}

pub(crate) fn add_steps(
    lib: &mut PatternLibrary,
    name: &str,
    layer: Layer,
    steps: Vec<Volley>,
) -> Result<PatternId> {
    add_pattern(
        lib,
        name,
        layer,
        steps.into_iter().map(Step::Volley).collect(),
    )
}

/// Register a pattern of volleys and boss movements.
pub(crate) fn add_pattern(
    lib: &mut PatternLibrary,
    name: &str,
    layer: Layer,
    steps: Vec<Step>,
) -> Result<PatternId> {
    use anyhow::Context;
    let mut total = 0u64;
    for (i, step) in steps.iter().enumerate() {
        let step = match step {
            Step::Volley(v) => v,
            Step::Move(m) => {
                m.validate().with_context(|| format!("step {}", i + 1))?;
                continue;
            }
        };
        step.validate()
            .with_context(|| format!("volley {}", i + 1))?;
        let sides = if matches!(step.shape, Shape::Square) {
            4
        } else {
            1
        };
        total += sides
            * u64::from(step.count)
            * u64::from(step.repeat.unwrap_or(1))
            * u64::from(step.split.unwrap_or(1));
        ensure!(total <= 65536, "pattern exceeds 65536 projectiles per loop");
    }
    ensure!(
        steps.iter().any(|s| matches!(s, Step::Volley(_))),
        "add at least one volley"
    );
    let last_wait = match steps.last().unwrap() {
        Step::Volley(v) => v.wait,
        Step::Move(m) => m.wait,
    };
    ensure!(last_wait > 0, "end the last volley with a positive wait");
    Ok(lib.try_add(name, |p| {
        for v in steps {
            let v = match v {
                Step::Volley(v) => v,
                Step::Move(m) => {
                    let ease = match m.ease.unwrap_or(EaseName::Smooth) {
                        EaseName::Linear => Ease::Linear,
                        EaseName::In => Ease::In,
                        EaseName::Out => Ease::Out,
                        EaseName::Smooth => Ease::Smooth,
                    };
                    p.move_to(
                        m.x.map(i32::from),
                        m.y.map(i32::from),
                        u32::from(m.time.unwrap_or(120)),
                        ease,
                    );
                    p.wait_ticks(u32::from(m.wait));
                    continue;
                }
            };
            let aimed = v.aimed.unwrap_or(false);
            let shot = Shot::new(layer)
                .sprite(SpriteId(v.sprite.unwrap_or(0)))
                .radius(i32::from(v.radius.unwrap_or(6)))
                .speed(i32::from(v.speed.unwrap_or(120)))
                .from(Vec2Fx::from_ints(
                    v.x.unwrap_or(0).into(),
                    v.y.unwrap_or(0).into(),
                ))
                .gravity(
                    v.gravity_x.unwrap_or(0).into(),
                    v.gravity_y.unwrap_or(0).into(),
                )
                .lifetime_ticks(v.lifetime.unwrap_or(0).into())
                .speed_jitter(v.jitter.unwrap_or(0).into())
                .curve(i64::from(v.curve.unwrap_or(0)))
                .accelerate(i32::from(v.acceleration.unwrap_or(0)));
            let shot = match v.after {
                Some(after) => shot.then(v.transform(after)),
                None => shot,
            };
            for i in 0..v.repeat.unwrap_or(1) {
                let base = v.angle.unwrap_or(if aimed { 0 } else { 90 });
                let angle =
                    Angle::degrees(i64::from(base) + i64::from(i) * i64::from(v.turn.unwrap_or(0)));
                let shot = if aimed {
                    shot.aimed_offset(angle)
                } else {
                    shot.angle(angle)
                };
                let n = u32::from(v.count);
                match v.shape {
                    Shape::Ring => p.ring(n, shot),
                    Shape::Fan => p.fan(n, Angle::degrees(i64::from(v.spread.unwrap_or(45))), shot),
                    Shape::Line => {
                        p.line(n, v.dx.unwrap_or(24).into(), v.dy.unwrap_or(0).into(), shot)
                    }
                    Shape::Circle => p.circle(n, v.size.unwrap_or(48).into(), shot),
                    Shape::Square => p.square(n, v.size.unwrap_or(48).into(), shot),
                    Shape::Rain => {
                        for _ in 0..n {
                            p.single(shot.from_random_top());
                        }
                    }
                }
                p.wait_ticks(u32::from(v.wait));
            }
        }
    })?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_edits_without_replacing_current_pattern() {
        let mut lib = PatternLibrary::with_sprite_count(2);
        let id = add(
            &mut lib,
            "test",
            Layer(1),
            r#"[{"shape":"ring","count":4,"repeat":3,"wait":10,"turn":5}]"#,
        )
        .unwrap();
        assert_eq!(
            lib.get(id).emission_ticks().collect::<Vec<_>>(),
            [0, 10, 20]
        );
        assert_eq!(lib.get(id).projectiles_per_loop(), 12);
        for bad in [
            "[]",
            r#"[{"shape":"fan","count":3,"wait":0}]"#,
            r#"[{"shape":"rain","count":3,"wait":5,"sprite":2}]"#,
            r#"[{"shape":"ring","count":3,"wait":5,"speeed":20}]"#,
            r#"[{"shape":"rain","count":65535,"repeat":65535,"wait":1}]"#,
        ] {
            assert!(add(&mut lib, "test", Layer(1), bad).is_err());
            assert_eq!(lib.id("test"), Some(id));
        }
    }
}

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
use danmaku_game::danmaku::{Layer, SpriteId};
use danmaku_game::pattern::{PatternId, PatternLibrary, Shot};
use engine_core::Angle;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shape {
    Ring,
    Fan,
    Rain,
}

#[derive(Deserialize)]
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
}

impl Volley {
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
        ensure!(self.speed.unwrap_or(120) <= 3000, "speed exceeds 3000");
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
    use anyhow::Context;
    let mut total = 0u64;
    for (i, step) in steps.iter().enumerate() {
        step.validate()
            .with_context(|| format!("volley {}", i + 1))?;
        total += u64::from(step.count) * u64::from(step.repeat.unwrap_or(1));
        ensure!(total <= 65536, "pattern exceeds 65536 projectiles per loop");
    }
    ensure!(!steps.is_empty(), "add at least one volley");
    ensure!(
        steps.last().unwrap().wait > 0,
        "end the last volley with a positive wait"
    );
    Ok(lib.try_add(name, |p| {
        for v in steps {
            let aimed = v.aimed.unwrap_or(false);
            let shot = Shot::new(layer)
                .sprite(SpriteId(v.sprite.unwrap_or(0)))
                .radius(i32::from(v.radius.unwrap_or(6)))
                .speed(i32::from(v.speed.unwrap_or(120)))
                .curve(i64::from(v.curve.unwrap_or(0)))
                .accelerate(i32::from(v.acceleration.unwrap_or(0)));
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

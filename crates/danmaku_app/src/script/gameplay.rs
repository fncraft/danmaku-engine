//! Lua-authored player volleys and event responses. These contain data only,
//! so the same inputs can drive them on native and WebAssembly.
use anyhow::{Result, ensure};
use danmaku_game::{
    InputFrame, World,
    danmaku::{BulletTemplate, Layer, SpriteId},
};
use engine_core::{Angle, Fixed, TICK_RATE, Vec2Fx};
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerOptions {
    lives: Option<u8>,
    speed: Option<u16>,
    focus_speed: Option<u16>,
    hitbox: Option<u8>,
    graze_radius: Option<u8>,
    shot_interval: Option<u16>,
    protection: Option<u16>,
    pub bombs: Option<u8>,
    pub bomb_ticks: Option<u16>,
    pub bomb_clear: Option<bool>,
    pub graze_points: Option<u32>,
}

impl PlayerOptions {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            self.lives.is_none_or(|v| (1..=12).contains(&v)),
            "lives must be 1 to 12"
        );
        ensure!(self.bombs.unwrap_or(0) <= 12, "bombs must be at most 12");
        ensure!(
            self.speed.unwrap_or(1) <= 3000 && self.focus_speed.unwrap_or(1) <= 3000,
            "movement speed exceeds 3000"
        );
        ensure!(
            self.hitbox.is_none_or(|v| (1..=12).contains(&v)),
            "hitbox must be 1 to 12"
        );
        ensure!(
            self.shot_interval != Some(0),
            "shot_interval must be positive"
        );
        Ok(())
    }

    pub(super) fn apply(&self, world: &mut World) {
        let settings = &mut world.settings;
        if let Some(n) = self.lives {
            settings.starting_lives = [n.into(); 4];
            world.lives = n.into();
        }
        if let Some(r) = self.graze_radius {
            settings.graze_radius = Fixed::from_int(r.into());
        }
        let p = &mut settings.player;
        if let Some(speed) = self.speed {
            p.speed = velocity(speed);
        }
        if let Some(speed) = self.focus_speed {
            p.focused_speed = velocity(speed);
        }
        if let Some(radius) = self.hitbox {
            p.hitbox_radius = Fixed::from_int(radius.into());
        }
        if let Some(ticks) = self.shot_interval {
            p.shot_interval = ticks.into();
        }
        if let Some(ticks) = self.protection {
            p.respawn_protection.0 = ticks.into();
        }
    }
}

fn velocity(speed: u16) -> Fixed {
    Fixed::from_ratio(speed.into(), TICK_RATE as i32)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Weapon {
    x: Option<i16>,
    y: Option<i16>,
    angle: Option<i16>,
    focus_x: Option<i16>,
    focus_angle: Option<i16>,
    speed: Option<u16>,
    radius: Option<u8>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Event {
    Graze,
    Miss,
    Bomb,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reaction {
    event: Event,
    every: Option<u32>,
    points: Option<u32>,
    bombs: Option<u8>,
    lives: Option<u8>,
    shield: Option<u16>,
    cancel: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct Gameplay {
    pub player: PlayerOptions,
    weapons: Vec<Weapon>,
    reactions: Vec<Reaction>,
}

impl Gameplay {
    pub(super) fn add_weapon(&mut self, w: Weapon) -> Result<()> {
        ensure!(self.weapons.len() < 32, "at most 32 weapon emitters");
        ensure!(
            w.speed.is_none_or(|s| (1..=3000).contains(&s)),
            "weapon speed must be 1 to 3000"
        );
        ensure!(
            w.radius.is_none_or(|r| (1..=32).contains(&r)),
            "weapon radius must be 1 to 32"
        );
        ensure!(
            [w.x, w.y, w.focus_x]
                .into_iter()
                .flatten()
                .all(|n| n.unsigned_abs() <= 256),
            "weapon offset exceeds 256"
        );
        self.weapons.push(w);
        Ok(())
    }

    pub(super) fn add_reaction(&mut self, r: Reaction) -> Result<()> {
        ensure!(self.reactions.len() < 64, "at most 64 reactions");
        ensure!(r.every != Some(0), "every must be positive");
        self.reactions.push(r);
        Ok(())
    }

    /// Returns false when the host should use its default volley.
    pub fn fire(&self, world: &mut World, input: InputFrame, sprite: SpriteId) -> bool {
        let focused = input.contains(InputFrame::FOCUS);
        for w in &self.weapons {
            let x = if focused { w.focus_x.or(w.x) } else { w.x };
            let angle = if focused {
                w.focus_angle.or(w.angle)
            } else {
                w.angle
            };
            let at = world.player.position
                + Vec2Fx::from_ints(x.unwrap_or(0).into(), w.y.unwrap_or(-16).into());
            let shot = BulletTemplate::new(
                Fixed::from_int(w.radius.unwrap_or(6).into()),
                Layer(0),
                sprite,
            );
            world.shots.queue(shot.spawn(
                at,
                Angle::UP + Angle::degrees(angle.unwrap_or(0).into()),
                velocity(w.speed.unwrap_or(1500)),
            ));
        }
        !self.weapons.is_empty()
    }

    /// Evaluate rules in declaration order. The caller counts events from one.
    pub fn react(&self, event: Event, count: u32, world: &mut World, bombs: &mut u32) {
        for r in &self.reactions {
            if event != r.event || !count.is_multiple_of(r.every.unwrap_or(1)) {
                continue;
            }
            world.score.points += u64::from(r.points.unwrap_or(0));
            if let Some(n) = r.bombs {
                *bombs = (*bombs + u32::from(n)).min(12);
            }
            if let Some(n) = r.lives {
                world.lives += u32::from(n).min(12u32.saturating_sub(world.lives));
            }
            if let Some(n) = r.shield {
                world.player.invulnerable = world.player.invulnerable.max(n.into());
            }
            if r.cancel.unwrap_or(false) {
                world.cancel_bullets_into_items();
            }
        }
    }
}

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
    pub(super) lives: Option<u8>,
    spawn_x: Option<u16>,
    spawn_y: Option<u16>,
    pub size: Option<u8>,
    pub tilt: Option<u8>,
    pub show_hitbox: Option<bool>,
    speed: Option<u16>,
    focus_speed: Option<u16>,
    pub(super) hitbox: Option<u8>,
    graze_radius: Option<u8>,
    pub(super) shot_interval: Option<u16>,
    pub(super) protection: Option<u16>,
    pub bombs: Option<u8>,
    pub auto_fire: Option<bool>,
    pub auto_bomb: Option<bool>,
    pub bomb_ticks: Option<u16>,
    pub bomb_clear: Option<bool>,
    pub bomb_damage: Option<u16>,
    pub graze_points: Option<u32>,
}

impl PlayerOptions {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            self.lives.is_none_or(|v| (1..=12).contains(&v)),
            "lives must be 1 to 12"
        );
        ensure!(
            (12..=708).contains(&self.spawn_x.unwrap_or(360))
                && (12..=948).contains(&self.spawn_y.unwrap_or(840)),
            "spawn_x must be 12 to 708 and spawn_y 12 to 948"
        );
        ensure!(
            (8..=160).contains(&self.size.unwrap_or(64)),
            "player size must be 8 to 160"
        );
        ensure!(
            self.tilt.unwrap_or(0) <= 60,
            "player tilt must be 0 to 60 degrees"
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
        if let Some(x) = self.spawn_x {
            p.spawn.x = Fixed::from_int(x.into());
        }
        if let Some(y) = self.spawn_y {
            p.spawn.y = Fixed::from_int(y.into());
        }
        if self.spawn_x.is_some() || self.spawn_y.is_some() {
            world.player.respawn(settings);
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
    option: Option<bool>,
    items: Option<u32>,
    focused: Option<bool>,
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
    Item,
    Kill,
    Capture,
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

/// The action key an ability is bound to. X is also the bomb key, so an
/// ability on X replaces the bomb.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AbilityKey {
    X,
    #[default]
    C,
    V,
    B,
}

impl AbilityKey {
    pub fn input(self) -> InputFrame {
        match self {
            AbilityKey::X => InputFrame::ACTION_1,
            AbilityKey::C => InputFrame::ACTION_2,
            AbilityKey::V => InputFrame::ACTION_3,
            AbilityKey::B => InputFrame::ACTION_4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AbilityKey::X => "X",
            AbilityKey::C => "C",
            AbilityKey::V => "V",
            AbilityKey::B => "B",
        }
    }
}

/// How an active ability looks. Cosmetic only.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AbilityEffect {
    None,
    #[default]
    Halo,
}

/// A special move on its own key, with limited charges.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ability {
    pub name: String,
    key: Option<AbilityKey>,
    /// Ticks the ability lasts (the Lua API takes seconds).
    duration: u32,
    invincible: Option<bool>,
    /// Shooting speed while active, in percent (the Lua API takes a
    /// multiplier, so `fire_rate = 2` arrives as 200).
    fire_rate: Option<u16>,
    /// Uses held at the start, and the most that can be held.
    charges: Option<u8>,
    /// Grazes that restore one charge.
    recharge_grazes: Option<u32>,
    /// Turn enemy bullets into items, like a bomb.
    clear: Option<bool>,
    effect: Option<AbilityEffect>,
}

impl Ability {
    pub fn key(&self) -> AbilityKey {
        self.key.unwrap_or_default()
    }

    pub fn effect(&self) -> AbilityEffect {
        self.effect.unwrap_or_default()
    }

    pub fn max_charges(&self) -> u8 {
        self.charges.unwrap_or(1)
    }

    /// Ticks the ability lasts.
    pub fn duration(&self) -> u32 {
        self.duration
    }
}

/// An ability's state during a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AbilityState {
    pub charges: u8,
    /// Ticks left while active.
    pub active: u32,
    /// Grazes counted towards the next charge.
    pub grazes: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Gameplay {
    pub player: PlayerOptions,
    weapons: Vec<Weapon>,
    reactions: Vec<Reaction>,
    abilities: Vec<Ability>,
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

    pub(super) fn add_ability(&mut self, a: Ability) -> Result<()> {
        ensure!(self.abilities.len() < 4, "at most 4 abilities, one per key");
        ensure!(
            !a.name.trim().is_empty() && a.name.chars().count() <= 32,
            "ability name must be 1 to 32 characters"
        );
        ensure!(
            self.abilities.iter().all(|b| b.key() != a.key()),
            "two abilities use the {} key",
            a.key().label()
        );
        ensure!(
            (1..=60 * TICK_RATE).contains(&a.duration),
            "ability duration must be above 0 and at most 60 seconds"
        );
        ensure!(
            a.fire_rate.is_none_or(|p| (25..=1000).contains(&p)),
            "fire_rate must be 0.25 to 10"
        );
        ensure!(
            (1..=9).contains(&a.max_charges()),
            "ability charges must be 1 to 9"
        );
        ensure!(
            a.recharge_grazes != Some(0),
            "recharge_grazes must be positive"
        );
        self.abilities.push(a);
        Ok(())
    }

    pub fn abilities(&self) -> &[Ability] {
        &self.abilities
    }

    /// Full charges, nothing active.
    pub fn ability_states(&self) -> Vec<AbilityState> {
        self.abilities
            .iter()
            .map(|a| AbilityState {
                charges: a.max_charges(),
                ..AbilityState::default()
            })
            .collect()
    }

    /// The bomb keeps X unless an ability claims it.
    pub fn bomb_enabled(&self) -> bool {
        self.abilities.iter().all(|a| a.key() != AbilityKey::X)
    }

    /// Start abilities whose key went down this tick. Returns the last
    /// one started, for presentation.
    pub fn use_abilities(
        &self,
        states: &mut [AbilityState],
        pressed: InputFrame,
        world: &mut World,
    ) -> Option<usize> {
        let mut started = None;
        for (i, (a, s)) in self.abilities.iter().zip(states).enumerate() {
            if !pressed.contains(a.key().input()) || s.charges == 0 || s.active > 0 {
                continue;
            }
            s.charges -= 1;
            s.active = a.duration;
            if a.invincible.unwrap_or(false) {
                world.player.invulnerable = world.player.invulnerable.max(a.duration);
            }
            if a.clear.unwrap_or(false) {
                world.cancel_bullets_into_items();
            }
            started = Some(i);
        }
        started
    }

    /// Count down active abilities. Call once per gameplay tick.
    pub fn tick_abilities(states: &mut [AbilityState]) {
        for s in states {
            s.active = s.active.saturating_sub(1);
        }
    }

    /// The cooldown after a volley, shortened by active abilities.
    pub fn shot_interval(&self, states: &[AbilityState], base: u32) -> u32 {
        let percent = self
            .abilities
            .iter()
            .zip(states)
            .filter(|(_, s)| s.active > 0)
            .filter_map(|(a, _)| a.fire_rate)
            .max()
            .map_or(100, u32::from);
        (base * 100 / percent).max(1)
    }

    /// A graze counts towards each ability's next charge.
    pub fn graze_abilities(&self, states: &mut [AbilityState]) {
        for (a, s) in self.abilities.iter().zip(states) {
            let Some(needed) = a.recharge_grazes else {
                continue;
            };
            if s.charges >= a.max_charges() {
                s.grazes = 0;
                continue;
            }
            s.grazes += 1;
            if s.grazes >= needed {
                s.grazes = 0;
                s.charges += 1;
            }
        }
    }

    pub(super) fn add_reaction(&mut self, r: Reaction) -> Result<()> {
        ensure!(self.reactions.len() < 64, "at most 64 reactions");
        ensure!(r.every != Some(0), "every must be positive");
        self.reactions.push(r);
        Ok(())
    }

    fn emitters(&self, focused: bool, items: u32) -> impl Iterator<Item = (&Weapon, Vec2Fx)> {
        self.weapons.iter().filter_map(move |w| {
            if items < w.items.unwrap_or(0) || w.focused.is_some_and(|required| required != focused)
            {
                return None;
            }
            let x = if focused { w.focus_x.or(w.x) } else { w.x };
            Some((
                w,
                Vec2Fx::from_ints(x.unwrap_or(0).into(), w.y.unwrap_or(-16).into()),
            ))
        })
    }

    /// The same active offsets drive both satellite art and shot origins.
    pub fn satellites(&self, focused: bool, items: u32) -> impl Iterator<Item = Vec2Fx> {
        self.emitters(focused, items)
            .filter_map(|(w, offset)| (w.option == Some(true)).then_some(offset))
    }

    /// Returns false when the host should use its default volley.
    pub fn fire(&self, world: &mut World, input: InputFrame, sprite: SpriteId) -> bool {
        let focused = input.contains(InputFrame::FOCUS);
        for (w, offset) in self.emitters(focused, world.score.items) {
            let angle = if focused {
                w.focus_angle.or(w.angle)
            } else {
                w.angle
            };
            let at = world.player.position + offset;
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

//! Optional overrides applied to a fresh copy of the campaign for each level.
use super::PlayerOptions;
use anyhow::{Context, Result, ensure};
use danmaku_game::Difficulty;
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Level {
    name: String,
    pub default: bool,
    lives: Option<u8>,
    bombs: Option<u8>,
    hitbox: Option<u8>,
    protection: Option<u16>,
    bomb_ticks: Option<u16>,
    shot_interval: Option<u16>,
    auto_fire: Option<bool>,
    auto_bomb: Option<bool>,
    pub bullet_speed: Option<u16>,
    pub density: Option<u16>,
    pub enemy_health: Option<u16>,
    pub boss_health: Option<u16>,
}

impl Level {
    pub fn validate(&self) -> Result<Difficulty> {
        let difficulty =
            Difficulty::from_name(&self.name).context("expected easy, normal, hard or lunatic")?;
        for (field, value) in [
            ("bullet_speed", self.bullet_speed),
            ("density", self.density),
            ("enemy_health", self.enemy_health),
            ("boss_health", self.boss_health),
        ] {
            ensure!(
                (10..=200).contains(&value.unwrap_or(100)),
                "{field} must be 10 to 200 percent"
            );
        }
        let mut player = PlayerOptions::default();
        self.apply(&mut player);
        player.validate()?;
        Ok(difficulty)
    }

    pub fn apply(&self, player: &mut PlayerOptions) {
        player.lives = self.lives.or(player.lives);
        player.bombs = self.bombs.or(player.bombs);
        player.hitbox = self.hitbox.or(player.hitbox);
        player.protection = self.protection.or(player.protection);
        player.bomb_ticks = self.bomb_ticks.or(player.bomb_ticks);
        player.shot_interval = self.shot_interval.or(player.shot_interval);
        player.auto_fire = self.auto_fire.or(player.auto_fire);
        player.auto_bomb = self.auto_bomb.or(player.auto_bomb);
    }
}

pub(super) fn health(value: u32, percent: Option<u16>) -> Result<u32> {
    let scaled = (u64::from(value) * u64::from(percent.unwrap_or(100)) + 50) / 100;
    Ok(scaled.max(1).try_into()?)
}

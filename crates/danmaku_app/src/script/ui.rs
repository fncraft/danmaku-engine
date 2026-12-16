//! Campaign presentation settings. Omitted fields keep the runner defaults.
use serde::{Deserialize, Deserializer, de::Error};

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiOptions {
    /// None preserves the automatic layout based on game.hero.
    pub sides: Option<bool>,
    pub hud: bool,
    pub score: bool,
    pub lives: bool,
    pub bombs: bool,
    pub graze: bool,
    pub boss: bool,
    pub timer: bool,
    pub stage_title: bool,
    pub hints: bool,
    pub portraits: bool,
    /// Where dialogue portraits stand in the playfield (with `sides = false`).
    pub portrait_layout: PortraitLayout,
    /// Portrait size in pixels, both in the atlas and on screen. None
    /// keeps the automatic size.
    pub portrait_size: Option<u16>,
    /// Ability names and charges.
    pub abilities: bool,
    pub numbers: bool,
    pub items: bool,
    pub bonus: bool,
    #[serde(deserialize_with = "colour")]
    pub ink: Option<u32>,
    #[serde(deserialize_with = "colour")]
    pub accent: Option<u32>,
    #[serde(deserialize_with = "colour")]
    pub highlight: Option<u32>,
}

impl Default for UiOptions {
    fn default() -> Self {
        Self {
            sides: None,
            hud: true,
            score: true,
            lives: true,
            bombs: true,
            graze: true,
            boss: true,
            timer: true,
            stage_title: true,
            hints: true,
            portraits: true,
            portrait_layout: PortraitLayout::Behind,
            portrait_size: None,
            abilities: true,
            numbers: false,
            items: false,
            bonus: false,
            ink: None,
            accent: None,
            highlight: None,
        }
    }
}

/// Placement of the two dialogue portraits in the playfield.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortraitLayout {
    /// Standing behind the text box, their lower part hidden by it.
    #[default]
    Behind,
    /// Standing on top of the text box, fully visible.
    Above,
}

fn colour<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    let value = String::deserialize(d)?;
    let hex = value
        .strip_prefix('#')
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| D::Error::custom("expected a colour like #ffcc80"))?;
    let [_, r, g, b] = u32::from_str_radix(hex, 16)
        .map_err(D::Error::custom)?
        .to_be_bytes();
    Ok(Some(engine_render::rgba(r, g, b, 255)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttackEffect {
    None,
    #[default]
    Comet,
    Ribbon,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BombEffect {
    None,
    #[default]
    Nova,
    Lotus,
    Pillars,
}

/// Cosmetic choices only. Simulation effects live in PlayerOptions.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Effects {
    pub attack: AttackEffect,
    pub bomb: BombEffect,
    pub impacts: bool,
    pub defeats: bool,
    pub phases: bool,
    pub duration: u16,
    #[serde(deserialize_with = "colour")]
    pub attack_colour: Option<u32>,
    #[serde(deserialize_with = "colour")]
    pub bomb_colour: Option<u32>,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            attack: AttackEffect::Comet,
            bomb: BombEffect::Nova,
            impacts: true,
            defeats: true,
            phases: true,
            duration: 96,
            attack_colour: None,
            bomb_colour: None,
        }
    }
}

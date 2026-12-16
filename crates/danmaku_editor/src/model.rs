//! Full-scope node-diagram data model for authoring danmaku-engine games.
//!
//! A [`DiagramProject`] serializes cleanly to `.dmkgraph.json` and compiles
//! directly into engine Campaign JSON, standalone Pattern JSON, or idiomatic Lua.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type NodeId = u64;
pub type EdgeId = u64;

/// Focused view mode in Danmaku Studio.
/// Instead of dumping 50+ nodes and spaghetti cross-wires on one screen, each
/// Stage or Pattern gets its own crisp, readable diagram, while Setup & Cast
/// gets a clean visual form with a live weapon-spread diagram.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EditorView {
    /// Visual storyboard flow for a single Stage (no cross-stage spaghetti).
    Stage(NodeId),
    /// Visual bullet-choreography diagram for a single Pattern.
    Pattern(NodeId),
    /// Clean structured form for Game, Player, Weapons, Abilities, Reactions, Difficulties & Cast.
    Setup,
    /// Visual Assets, Sprite & Animation Slicer, Stage Backgrounds, and Dialogue Portraits.
    Assets,
    /// Optional bird's-eye overview of the whole campaign graph.
    Overview,
}

/// 1-click preset building blocks for Pattern authoring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackPreset {
    Spiral,
    AimedFan,
    CurvingRing,
    SplittingBurst,
    RainShower,
    ExpandingSquare,
    BossGlide,
}

impl AttackPreset {
    pub const ALL: [Self; 7] = [
        Self::Spiral,
        Self::AimedFan,
        Self::CurvingRing,
        Self::SplittingBurst,
        Self::RainShower,
        Self::ExpandingSquare,
        Self::BossGlide,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Spiral => "+ Spiral",
            Self::AimedFan => "+ Aimed Fan",
            Self::CurvingRing => "+ Curving Ring",
            Self::SplittingBurst => "+ Splitting Burst",
            Self::RainShower => "+ Rain",
            Self::ExpandingSquare => "+ Square",
            Self::BossGlide => "+ Boss Move",
        }
    }
}

/// Semantic wire types enforced during pin connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PortType {
    /// Execution order in a stage timeline (`Stage -> Wave -> Boss -> StageEnd`).
    StageFlow,
    /// Step order inside a bullet pattern (`Pattern -> Volley -> Glide -> ...`).
    PatternFlow,
    /// Reference to a compiled Pattern (`Pattern -> Enemy / Wave / BossPhase`).
    PatternRef,
    /// Reference to an Enemy template (`Enemy -> Wave`).
    EnemyRef,
    /// Delayed bullet split/transform attached to a Volley (`Volley -> Transform`).
    TransformRef,
    /// Ordered Boss phase chain (`Boss -> BossPhase -> BossPhase`).
    PhaseFlow,
    /// Optional visual link from Game Setup to Player/Weapon/Ability/Reaction/Difficulty.
    SetupRef,
}

impl PortType {
    pub fn label(self) -> &'static str {
        match self {
            Self::StageFlow => "Stage Flow",
            Self::PatternFlow => "Pattern Step",
            Self::PatternRef => "Pattern",
            Self::EnemyRef => "Enemy",
            Self::TransformRef => "After Transform",
            Self::PhaseFlow => "Boss Phase",
            Self::SetupRef => "Game Setup",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PortDir {
    In,
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PortDesc {
    pub slot: u8,
    pub dir: PortDir,
    pub port_type: PortType,
    pub label: &'static str,
    /// Whether multiple wires may attach to this port.
    pub multi: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PinRef {
    pub node: NodeId,
    pub slot: u8,
    pub dir: PortDir,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub id: EdgeId,
    pub from_node: NodeId,
    pub from_slot: u8,
    pub to_node: NodeId,
    pub to_slot: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeCategory {
    Setup,
    Pattern,
    Actor,
    Stage,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: NodeId,
    pub pos: [f32; 2],
    /// Optional lead-in wait (in 120 Hz ticks) before a stage step runs,
    /// avoiding extra standalone Wait boxes cluttering the storyboard.
    #[serde(default)]
    pub delay_before: u32,
    pub kind: NodeKind,
}

impl GraphNode {
    pub fn title(&self) -> String {
        match &self.kind {
            NodeKind::Game(g) => format!("Game: {}", g.title),
            NodeKind::Player(_) => "Player".into(),
            NodeKind::Weapon(w) => {
                if w.option {
                    "Weapon (Option)".into()
                } else {
                    format!("Weapon (x:{}, {}°)", w.x, w.angle)
                }
            }
            NodeKind::Ability(a) => format!("Ability [{}]: {}", a.key.label(), a.name),
            NodeKind::Reaction(r) => format!("On {}", r.event.label()),
            NodeKind::Difficulty(d) => format!("Difficulty: {}", d.name.label()),
            NodeKind::Pattern(p) => format!("Pattern: {}", p.name),
            NodeKind::Volley(v) => format!("Volley: {}", v.shape.label()),
            NodeKind::Transform(t) => format!("After {}t -> x{}", t.after, t.split),
            NodeKind::Glide(_) => "Boss Move".into(),
            NodeKind::Enemy(e) => format!("Enemy: {}", e.name),
            NodeKind::Stage(s) => format!("Stage {}: {}", s.order, s.title),
            NodeKind::Wave(w) => format!("Wave ({})", w.formation.label()),
            NodeKind::Wait(w) => format!("Wait {:.2}s", w.ticks as f32 / 120.0),
            NodeKind::Clear => "Wait Until Clear".into(),
            NodeKind::Dialogue(d) => format!("Dialogue ({} lines)", d.lines.len()),
            NodeKind::Music(m) => match &m.file {
                Some(f) if !f.is_empty() => format!("Music: {f}"),
                _ => "Music: Fade Out".into(),
            },
            NodeKind::Boss(b) => format!("Boss: {}", b.name),
            NodeKind::BossPhase(p) => match &p.name {
                Some(n) if !n.trim().is_empty() => format!("Spell: {n}"),
                _ => "Boss Phase".into(),
            },
            NodeKind::StageEnd => "Stage Clear".into(),
        }
    }

    pub fn summary(&self) -> String {
        match &self.kind {
            NodeKind::Game(g) => {
                if g.subtitle.is_empty() {
                    format!("Hero: {}", if g.hero.is_empty() { "Default" } else { &g.hero })
                } else {
                    g.subtitle.clone()
                }
            }
            NodeKind::Player(p) => format!(
                "{} lives · {} bombs · spd {}/{}",
                p.lives, p.bombs, p.speed, p.focus_speed
            ),
            NodeKind::Weapon(w) => format!(
                "pos ({},{}) -> focus ({},{}) · spd {}",
                w.x, w.y, w.focus_x, w.focus_angle, w.speed
            ),
            NodeKind::Ability(a) => format!(
                "{:.1}s · {} charges · {}% fire",
                a.duration as f32 / 120.0,
                a.charges,
                a.fire_rate
            ),
            NodeKind::Reaction(r) => {
                let mut parts = Vec::new();
                if r.every > 1 {
                    parts.push(format!("every {}", r.every));
                }
                if r.points > 0 {
                    parts.push(format!("+{} pts", r.points));
                }
                if r.bombs > 0 {
                    parts.push(format!("+{} bomb", r.bombs));
                }
                if r.lives > 0 {
                    parts.push(format!("+{} life", r.lives));
                }
                if r.shield > 0 {
                    parts.push(format!("shield {}t", r.shield));
                }
                if r.cancel {
                    parts.push("cancel bullets".into());
                }
                if parts.is_empty() {
                    "Configure reward...".into()
                } else {
                    parts.join(" · ")
                }
            }
            NodeKind::Difficulty(d) => format!(
                "spd {}% · dens {}% · boss {}%{}",
                d.bullet_speed,
                d.density,
                d.boss_health,
                if d.is_default { " [DEFAULT]" } else { "" }
            ),
            NodeKind::Pattern(_) => "Attach Volleys -> wire to Enemy/Boss".into(),
            NodeKind::Volley(v) => {
                let mut s = format!("x{} · spd {} · wait {}t", v.count, v.speed, v.wait);
                if v.repeat > 1 {
                    s.push_str(&format!(" · rep {} (turn {}°)", v.repeat, v.turn));
                }
                if v.aimed {
                    s.push_str(" · aimed");
                }
                if v.curve != 0 {
                    s.push_str(&format!(" · curve {}", v.curve));
                }
                s
            }
            NodeKind::Transform(t) => {
                let mut s = format!("after {}t · split {} · spread {}°", t.after, t.split, t.then_spread);
                if let Some(sp) = t.then_speed {
                    s.push_str(&format!(" · spd {sp}"));
                }
                if t.then_aimed {
                    s.push_str(" · aimed");
                }
                s
            }
            NodeKind::Glide(g) => format!(
                "to ({}, {}) in {}t ({}) · wait {}t",
                g.x.map_or("_".into(), |v| v.to_string()),
                g.y.map_or("_".into(), |v| v.to_string()),
                g.time,
                g.ease.label(),
                g.wait
            ),
            NodeKind::Enemy(e) => format!("HP {} · r={} · {} pts · {} drops", e.health, e.radius, e.score, e.drops),
            NodeKind::Stage(s) => {
                if s.subtitle.is_empty() {
                    "Stage Timeline Entry".into()
                } else {
                    s.subtitle.clone()
                }
            }
            NodeKind::Wave(w) => {
                if w.formation == FormationKind::Single {
                    format!("({}, {}) -> ({}, {}) · hold {}t", w.x, w.y, w.to_x, w.to_y, w.hold)
                } else {
                    format!(
                        "{} x{} · y={}->{} · every {}t",
                        w.formation.label(),
                        w.formation_count,
                        w.y,
                        w.to_y,
                        w.formation_every
                    )
                }
            }
            NodeKind::Wait(w) => format!("{} ticks (120 Hz)", w.ticks),
            NodeKind::Clear => "Pause timeline until screen clear".into(),
            NodeKind::Dialogue(d) => d
                .lines
                .first()
                .map(|l| {
                    let preview: String = l.text.chars().take(30).collect();
                    format!("{}: \"{preview}...\"", l.speaker)
                })
                .unwrap_or_else(|| "Empty conversation".into()),
            NodeKind::Music(m) => m
                .file
                .as_deref()
                .filter(|f| !f.is_empty())
                .map(|f| format!("Track: {f}"))
                .unwrap_or_else(|| "Silence / fade out".into()),
            NodeKind::Boss(b) => format!(
                "{} · home ({}, {}) · r={}",
                if b.title.is_empty() { "Encounter" } else { &b.title },
                b.x,
                b.y,
                b.radius
            ),
            NodeKind::BossPhase(p) => format!(
                "HP {} · {}s · {}{}",
                p.health,
                p.seconds,
                p.movement.short_label(),
                if p.survival { " · Survival" } else { "" }
            ),
            NodeKind::StageEnd => "Ends stage & advances campaign".into(),
        }
    }

    pub fn category(&self) -> NodeCategory {
        self.kind.category()
    }

    pub fn ports(&self) -> &'static [PortDesc] {
        self.kind.ports()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum NodeKind {
    Game(GameData),
    Player(PlayerData),
    Weapon(WeaponData),
    Ability(AbilityData),
    Reaction(ReactionData),
    Difficulty(DifficultyData),
    Pattern(PatternData),
    Volley(VolleyData),
    Transform(TransformData),
    Glide(GlideData),
    Enemy(EnemyData),
    Stage(StageData),
    Wave(WaveData),
    Wait(WaitData),
    Clear,
    Dialogue(DialogueData),
    Music(MusicData),
    Boss(BossData),
    BossPhase(BossPhaseData),
    StageEnd,
}

impl NodeKind {
    pub fn category(&self) -> NodeCategory {
        match self {
            Self::Game(_)
            | Self::Player(_)
            | Self::Weapon(_)
            | Self::Ability(_)
            | Self::Reaction(_)
            | Self::Difficulty(_) => NodeCategory::Setup,
            Self::Pattern(_) | Self::Volley(_) | Self::Transform(_) | Self::Glide(_) => {
                NodeCategory::Pattern
            }
            Self::Enemy(_) | Self::Boss(_) | Self::BossPhase(_) => NodeCategory::Actor,
            Self::Stage(_)
            | Self::Wave(_)
            | Self::Wait(_)
            | Self::Clear
            | Self::Dialogue(_)
            | Self::Music(_)
            | Self::StageEnd => NodeCategory::Stage,
        }
    }

    pub fn ports(&self) -> &'static [PortDesc] {
        use PortDir::*;
        use PortType::*;
        match self {
            Self::Game(_) => &[PortDesc {
                slot: 0,
                dir: Out,
                port_type: SetupRef,
                label: "Modules",
                multi: true,
            }],
            Self::Player(_)
            | Self::Weapon(_)
            | Self::Ability(_)
            | Self::Reaction(_)
            | Self::Difficulty(_) => &[PortDesc {
                slot: 0,
                dir: In,
                port_type: SetupRef,
                label: "Game",
                multi: false,
            }],
            Self::Pattern(_) => &[
                PortDesc {
                    slot: 0,
                    dir: Out,
                    port_type: PatternFlow,
                    label: "First Step",
                    multi: false,
                },
                PortDesc {
                    slot: 1,
                    dir: Out,
                    port_type: PatternRef,
                    label: "Use Pattern",
                    multi: true,
                },
            ],
            Self::Volley(_) => &[
                PortDesc {
                    slot: 0,
                    dir: In,
                    port_type: PatternFlow,
                    label: "Prev",
                    multi: false,
                },
                PortDesc {
                    slot: 0,
                    dir: Out,
                    port_type: PatternFlow,
                    label: "Next",
                    multi: false,
                },
                PortDesc {
                    slot: 1,
                    dir: Out,
                    port_type: TransformRef,
                    label: "After Split",
                    multi: false,
                },
            ],
            Self::Transform(_) => &[PortDesc {
                slot: 0,
                dir: In,
                port_type: TransformRef,
                label: "From Volley",
                multi: false,
            }],
            Self::Glide(_) => &[
                PortDesc {
                    slot: 0,
                    dir: In,
                    port_type: PatternFlow,
                    label: "Prev",
                    multi: false,
                },
                PortDesc {
                    slot: 0,
                    dir: Out,
                    port_type: PatternFlow,
                    label: "Next",
                    multi: false,
                },
            ],
            Self::Enemy(_) => &[
                PortDesc {
                    slot: 0,
                    dir: In,
                    port_type: PatternRef,
                    label: "Default Pattern",
                    multi: false,
                },
                PortDesc {
                    slot: 0,
                    dir: Out,
                    port_type: EnemyRef,
                    label: "Spawn As",
                    multi: true,
                },
            ],
            Self::Stage(_) => &[PortDesc {
                slot: 0,
                dir: Out,
                port_type: StageFlow,
                label: "Start",
                multi: false,
            }],
            Self::Wave(_) => &[
                PortDesc {
                    slot: 0,
                    dir: In,
                    port_type: StageFlow,
                    label: "In",
                    multi: false,
                },
                PortDesc {
                    slot: 1,
                    dir: In,
                    port_type: EnemyRef,
                    label: "Enemy",
                    multi: false,
                },
                PortDesc {
                    slot: 2,
                    dir: In,
                    port_type: PatternRef,
                    label: "Pattern Override",
                    multi: false,
                },
                PortDesc {
                    slot: 0,
                    dir: Out,
                    port_type: StageFlow,
                    label: "Next",
                    multi: false,
                },
            ],
            Self::Wait(_) | Self::Clear | Self::Dialogue(_) | Self::Music(_) => &[
                PortDesc {
                    slot: 0,
                    dir: In,
                    port_type: StageFlow,
                    label: "In",
                    multi: false,
                },
                PortDesc {
                    slot: 0,
                    dir: Out,
                    port_type: StageFlow,
                    label: "Next",
                    multi: false,
                },
            ],
            Self::Boss(_) => &[
                PortDesc {
                    slot: 0,
                    dir: In,
                    port_type: StageFlow,
                    label: "In",
                    multi: false,
                },
                PortDesc {
                    slot: 0,
                    dir: Out,
                    port_type: StageFlow,
                    label: "After Defeat",
                    multi: false,
                },
                PortDesc {
                    slot: 1,
                    dir: Out,
                    port_type: PhaseFlow,
                    label: "Phases",
                    multi: false,
                },
            ],
            Self::BossPhase(_) => &[
                PortDesc {
                    slot: 0,
                    dir: In,
                    port_type: PhaseFlow,
                    label: "Phase In",
                    multi: false,
                },
                PortDesc {
                    slot: 1,
                    dir: In,
                    port_type: PatternRef,
                    label: "Pattern",
                    multi: false,
                },
                PortDesc {
                    slot: 0,
                    dir: Out,
                    port_type: PhaseFlow,
                    label: "Next Phase",
                    multi: false,
                },
            ],
            Self::StageEnd => &[PortDesc {
                slot: 0,
                dir: In,
                port_type: StageFlow,
                label: "Finish",
                multi: false,
            }],
        }
    }

    pub fn port(&self, dir: PortDir, slot: u8) -> Option<PortDesc> {
        self.ports()
            .iter()
            .copied()
            .find(|p| p.dir == dir && p.slot == slot)
    }
}

// ---------------------------------------------------------------------------
// Node payload structs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttackFxKind {
    None,
    #[default]
    Comet,
    Ribbon,
}

impl AttackFxKind {
    pub const ALL: [Self; 3] = [Self::None, Self::Comet, Self::Ribbon];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Comet => "comet",
            Self::Ribbon => "ribbon",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BombFxKind {
    None,
    #[default]
    Nova,
    Lotus,
    Pillars,
}

impl BombFxKind {
    pub const ALL: [Self; 4] = [Self::None, Self::Nova, Self::Lotus, Self::Pillars];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Nova => "nova",
            Self::Lotus => "lotus",
            Self::Pillars => "pillars",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameData {
    pub title: String,
    pub subtitle: String,
    pub hero: String,
    pub theme: String,
    pub attack_fx: AttackFxKind,
    pub bomb_fx: BombFxKind,
    pub fx_duration: u16,
    pub ui_sides: Option<bool>,
    pub ui_numbers: bool,
    pub ui_items: bool,
    pub ui_bonus: bool,
}

impl Default for GameData {
    fn default() -> Self {
        Self {
            title: "Starlight Runway".into(),
            subtitle: "Crafted with Danmaku Studio".into(),
            hero: String::new(),
            theme: String::new(),
            attack_fx: AttackFxKind::Comet,
            bomb_fx: BombFxKind::Nova,
            fx_duration: 96,
            ui_sides: None,
            ui_numbers: false,
            ui_items: false,
            ui_bonus: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerData {
    pub lives: u8,
    pub bombs: u8,
    pub speed: u16,
    pub focus_speed: u16,
    pub hitbox: u8,
    pub graze_radius: u8,
    pub spawn_x: u16,
    pub spawn_y: u16,
    pub shot_interval: u16,
    pub protection: u16,
    pub auto_fire: bool,
    pub auto_bomb: bool,
    pub bomb_ticks: u16,
    pub bomb_clear: bool,
    pub bomb_damage: u16,
    pub graze_points: u32,
}

impl Default for PlayerData {
    fn default() -> Self {
        Self {
            lives: 4,
            bombs: 3,
            speed: 360,
            focus_speed: 145,
            hitbox: 4,
            graze_radius: 26,
            spawn_x: 360,
            spawn_y: 840,
            shot_interval: 6,
            protection: 180,
            auto_fire: false,
            auto_bomb: false,
            bomb_ticks: 150,
            bomb_clear: true,
            bomb_damage: 25,
            graze_points: 75,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeaponData {
    pub x: i16,
    pub y: i16,
    pub angle: i16,
    pub focus_x: i16,
    pub focus_angle: i16,
    pub speed: u16,
    pub radius: u8,
    pub option: bool,
    pub focused_only: Option<bool>,
    pub items: u32,
}

impl Default for WeaponData {
    fn default() -> Self {
        Self {
            x: 0,
            y: -12,
            angle: 0,
            focus_x: 0,
            focus_angle: 0,
            speed: 1500,
            radius: 6,
            option: false,
            focused_only: None,
            items: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbilityKeyKind {
    X,
    #[default]
    C,
    V,
    B,
}

impl AbilityKeyKind {
    pub const ALL: [Self; 4] = [Self::X, Self::C, Self::V, Self::B];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::C => "c",
            Self::V => "v",
            Self::B => "b",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::C => "C",
            Self::V => "V",
            Self::B => "B",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AbilityData {
    pub name: String,
    pub key: AbilityKeyKind,
    pub duration: u32,
    pub invincible: bool,
    pub fire_rate: u16,
    pub charges: u8,
    pub recharge_grazes: u32,
    pub clear: bool,
    pub halo: bool,
}

impl Default for AbilityData {
    fn default() -> Self {
        Self {
            name: "Overdrive".into(),
            key: AbilityKeyKind::C,
            duration: 360,
            invincible: true,
            fire_rate: 175,
            charges: 2,
            recharge_grazes: 40,
            clear: false,
            halo: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReactionEventKind {
    #[default]
    Graze,
    Miss,
    Bomb,
    Item,
    Kill,
    Capture,
}

impl ReactionEventKind {
    pub const ALL: [Self; 6] = [
        Self::Graze,
        Self::Miss,
        Self::Bomb,
        Self::Item,
        Self::Kill,
        Self::Capture,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Graze => "graze",
            Self::Miss => "miss",
            Self::Bomb => "bomb",
            Self::Item => "item",
            Self::Kill => "kill",
            Self::Capture => "capture",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Graze => "Graze",
            Self::Miss => "Miss",
            Self::Bomb => "Bomb",
            Self::Item => "Item",
            Self::Kill => "Kill",
            Self::Capture => "Capture",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReactionData {
    pub event: ReactionEventKind,
    pub every: u32,
    pub points: u32,
    pub bombs: u8,
    pub lives: u8,
    pub shield: u16,
    pub cancel: bool,
}

impl Default for ReactionData {
    fn default() -> Self {
        Self {
            event: ReactionEventKind::Graze,
            every: 20,
            points: 1000,
            bombs: 1,
            lives: 0,
            shield: 0,
            cancel: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DifficultyKind {
    Easy,
    #[default]
    Normal,
    Hard,
    Lunatic,
}

impl DifficultyKind {
    pub const ALL: [Self; 4] = [Self::Easy, Self::Normal, Self::Hard, Self::Lunatic];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
            Self::Lunatic => "lunatic",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Easy => "Easy",
            Self::Normal => "Normal",
            Self::Hard => "Hard",
            Self::Lunatic => "Lunatic",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DifficultyData {
    pub name: DifficultyKind,
    pub is_default: bool,
    pub bullet_speed: u16,
    pub density: u16,
    pub enemy_health: u16,
    pub boss_health: u16,
    pub lives: Option<u8>,
    pub bombs: Option<u8>,
    pub auto_fire: Option<bool>,
    pub auto_bomb: Option<bool>,
}

impl Default for DifficultyData {
    fn default() -> Self {
        Self {
            name: DifficultyKind::Easy,
            is_default: false,
            bullet_speed: 80,
            density: 70,
            enemy_health: 80,
            boss_health: 75,
            lives: Some(6),
            bombs: Some(4),
            auto_fire: None,
            auto_bomb: Some(true),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PatternData {
    pub name: String,
}

impl Default for PatternData {
    fn default() -> Self {
        Self {
            name: "new_pattern".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    #[default]
    Ring,
    Fan,
    Rain,
    Line,
    Circle,
    Square,
}

impl ShapeKind {
    pub const ALL: [Self; 6] = [
        Self::Ring,
        Self::Fan,
        Self::Rain,
        Self::Line,
        Self::Circle,
        Self::Square,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ring => "ring",
            Self::Fan => "fan",
            Self::Rain => "rain",
            Self::Line => "line",
            Self::Circle => "circle",
            Self::Square => "square",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Ring => "Ring",
            Self::Fan => "Fan",
            Self::Rain => "Rain",
            Self::Line => "Line",
            Self::Circle => "Circle",
            Self::Square => "Square",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VolleyData {
    pub shape: ShapeKind,
    pub count: u16,
    pub wait: u16,
    pub repeat: u16,
    pub turn: i16,
    pub angle: i16,
    pub aimed: bool,
    pub spread: u16,
    pub speed: u16,
    pub curve: i16,
    pub acceleration: i16,
    pub radius: u8,
    pub sprite: u16,
    pub x: i16,
    pub y: i16,
    pub dx: i16,
    pub dy: i16,
    pub size: u16,
    pub gravity_x: i16,
    pub gravity_y: i16,
    pub lifetime: u16,
    pub jitter: u16,
}

impl Default for VolleyData {
    fn default() -> Self {
        Self {
            shape: ShapeKind::Ring,
            count: 8,
            wait: 18,
            repeat: 1,
            turn: 0,
            angle: 90,
            aimed: false,
            spread: 45,
            speed: 150,
            curve: 0,
            acceleration: 0,
            radius: 6,
            sprite: 0,
            x: 0,
            y: 0,
            dx: 24,
            dy: 0,
            size: 48,
            gravity_x: 0,
            gravity_y: 0,
            lifetime: 0,
            jitter: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransformData {
    pub after: u16,
    pub split: u16,
    pub then_spread: u16,
    pub then_speed: Option<u16>,
    pub then_aimed: bool,
    pub then_turn: i16,
    pub then_sprite: Option<u16>,
}

impl Default for TransformData {
    fn default() -> Self {
        Self {
            after: 48,
            split: 3,
            then_spread: 60,
            then_speed: Some(180),
            then_aimed: false,
            then_turn: 0,
            then_sprite: Some(2),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EaseKind {
    Linear,
    In,
    Out,
    #[default]
    Smooth,
}

impl EaseKind {
    pub const ALL: [Self; 4] = [Self::Linear, Self::In, Self::Out, Self::Smooth];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::In => "in",
            Self::Out => "out",
            Self::Smooth => "smooth",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::In => "Ease In",
            Self::Out => "Ease Out",
            Self::Smooth => "Smooth",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlideData {
    pub x: Option<i16>,
    pub y: Option<i16>,
    pub time: u16,
    pub ease: EaseKind,
    pub wait: u16,
}

impl Default for GlideData {
    fn default() -> Self {
        Self {
            x: Some(360),
            y: Some(220),
            time: 90,
            ease: EaseKind::Smooth,
            wait: 60,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnemyData {
    pub name: String,
    pub health: u32,
    pub radius: u8,
    pub score: u32,
    pub drops: u8,
    pub fallback_pattern: String,
}

impl Default for EnemyData {
    fn default() -> Self {
        Self {
            name: "lantern".into(),
            health: 22,
            radius: 16,
            score: 750,
            drops: 2,
            fallback_pattern: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageData {
    pub title: String,
    pub subtitle: String,
    pub order: u16,
}

impl Default for StageData {
    fn default() -> Self {
        Self {
            title: "Stage 1".into(),
            subtitle: "Opening".into(),
            order: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FormationKind {
    #[default]
    Single,
    Row,
    V,
    Arc,
    Cross,
}

impl FormationKind {
    pub const ALL: [Self; 5] = [Self::Single, Self::Row, Self::V, Self::Arc, Self::Cross];
    pub fn label(self) -> &'static str {
        match self {
            Self::Single => "Single",
            Self::Row => "Row",
            Self::V => "V-Wing",
            Self::Arc => "Arc",
            Self::Cross => "Cross",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WaveData {
    pub fallback_enemy: String,
    pub fallback_pattern: Option<String>,
    pub formation: FormationKind,
    pub formation_count: u8,
    pub formation_every: u16,
    pub x: i16,
    pub y: i16,
    pub to_x: i16,
    pub to_y: i16,
    pub travel: u16,
    pub hold: u16,
    pub vx: i16,
    pub vy: i16,
    pub fire_delay: u16,
}

impl Default for WaveData {
    fn default() -> Self {
        Self {
            fallback_enemy: "drone".into(),
            fallback_pattern: None,
            formation: FormationKind::Row,
            formation_count: 4,
            formation_every: 42,
            x: 360,
            y: -24,
            to_x: 360,
            to_y: 160,
            travel: 80,
            hold: 160,
            vx: 0,
            vy: -120,
            fire_delay: 50,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WaitData {
    pub ticks: u32,
}

impl Default for WaitData {
    fn default() -> Self {
        Self { ticks: 120 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SideKind {
    #[default]
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DialogueLineData {
    pub speaker: String,
    pub text: String,
    pub side: SideKind,
    pub portrait: String,
    pub speed: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DialogueData {
    pub lines: Vec<DialogueLineData>,
}

impl Default for DialogueData {
    fn default() -> Self {
        Self {
            lines: vec![
                DialogueLineData {
                    speaker: "Pip".into(),
                    text: "Lights on the horizon!".into(),
                    side: SideKind::Left,
                    portrait: String::new(),
                    speed: 30,
                },
                DialogueLineData {
                    speaker: "Lux".into(),
                    text: "Let's see if you can weave through this.".into(),
                    side: SideKind::Right,
                    portrait: String::new(),
                    speed: 26,
                },
            ],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MusicData {
    pub file: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BossData {
    pub name: String,
    pub title: String,
    pub x: i16,
    pub y: i16,
    pub radius: u8,
}

impl Default for BossData {
    fn default() -> Self {
        Self {
            name: "Lux".into(),
            title: "Keeper of the Runway".into(),
            x: 360,
            y: 220,
            radius: 32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BossMovementKind {
    Still,
    Sway { amplitude: u16, period: u16 },
    Wander { interval: u16 },
}

impl Default for BossMovementKind {
    fn default() -> Self {
        Self::Sway {
            amplitude: 90,
            period: 480,
        }
    }
}

impl BossMovementKind {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Still => "Still",
            Self::Sway { .. } => "Sway",
            Self::Wander { .. } => "Wander",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BossPhaseData {
    pub name: Option<String>,
    pub health: u32,
    pub seconds: u16,
    pub bonus: u32,
    pub movement: BossMovementKind,
    pub survival: bool,
    pub no_bomb: bool,
    pub fallback_pattern: String,
}

impl Default for BossPhaseData {
    fn default() -> Self {
        Self {
            name: None,
            health: 450,
            seconds: 20,
            bonus: 50000,
            movement: BossMovementKind::default(),
            survival: false,
            no_bomb: false,
            fallback_pattern: String::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Visual Assets, Sprites, Animations, Backgrounds & Portraits
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BackgroundAsset {
    /// `0` = title screen cover, `1..` = stage 1, stage 2, ...
    pub stage: u16,
    pub file: String,
    /// 1-based column inside a multi-column sheet.
    pub column: u8,
    pub columns: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpriteAsset {
    /// Engine slot key: `"player"`, `"player.left"`, `"star"`, `"enemy.moth"`, `"boss.Mio"`, etc.
    pub name: String,
    /// Path relative to the game folder (e.g. `"motion.png"` or `"art/player.png"`).
    pub file: String,
    /// `1` = still image, `2..=64` = animated strip/row.
    pub frames: u8,
    /// Simulation ticks per animation frame (120 Hz).
    pub ticks: u16,
    /// Total rows in the sheet (1-based grid slicing).
    pub rows: u8,
    /// 1-based row index in the sheet.
    pub row: u8,
    /// Optional explicit `[x, y, w, h]` source rectangle (overrides grid slicing for frame 0).
    pub custom_rect: Option<[u16; 4]>,
    /// Optional explicit per-frame rectangles imported from raw JSON sprites.
    #[serde(default)]
    pub frame_rects: Vec<[u16; 4]>,
    /// Target atlas cell size (1..=256).
    pub pixels: u16,
    /// `true` = nearest-neighbor (pixel art), `false` = smooth.
    pub pixel_art: bool,
}

impl Default for SpriteAsset {
    fn default() -> Self {
        Self {
            name: "player".into(),
            file: String::new(),
            frames: 1,
            ticks: 10,
            rows: 1,
            row: 1,
            custom_rect: None,
            frame_rects: Vec::new(),
            pixels: 48,
            pixel_art: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CastAsset {
    pub name: String,
    pub portrait: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AssetManifest {
    /// Optional `assets("art")` convention folder.
    pub art_folder: Option<String>,
    pub backgrounds: Vec<BackgroundAsset>,
    pub sprites: Vec<SpriteAsset>,
    pub cast: Vec<CastAsset>,
}

impl AssetManifest {
    pub fn sprite(&self, name: &str) -> Option<&SpriteAsset> {
        self.sprites.iter().find(|s| s.name == name)
    }

    pub fn background_for_stage(&self, stage: u16) -> Option<&BackgroundAsset> {
        self.backgrounds.iter().find(|b| b.stage == stage)
    }

    pub fn portrait_for(&self, speaker: &str) -> Option<&str> {
        self.cast
            .iter()
            .find(|c| c.name == speaker)
            .map(|c| c.portrait.as_str())
    }
}

// ---------------------------------------------------------------------------
// Project container & graph helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiagramProject {
    pub version: u32,
    pub next_node_id: NodeId,
    pub next_edge_id: EdgeId,
    pub nodes: BTreeMap<NodeId, GraphNode>,
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub assets: AssetManifest,
}

impl Default for DiagramProject {
    fn default() -> Self {
        Self::starter_demo()
    }
}

impl DiagramProject {
    pub fn empty() -> Self {
        Self {
            version: 1,
            next_node_id: 1,
            next_edge_id: 1,
            nodes: BTreeMap::new(),
            edges: Vec::new(),
            assets: AssetManifest::default(),
        }
    }

    pub fn add_node(&mut self, pos: [f32; 2], kind: NodeKind) -> NodeId {
        let id = self.next_node_id;
        self.next_node_id += 1;
        self.nodes.insert(
            id,
            GraphNode {
                id,
                pos,
                delay_before: 0,
                kind,
            },
        );
        id
    }

    pub fn remove_node(&mut self, id: NodeId) {
        self.nodes.remove(&id);
        self.edges.retain(|e| e.from_node != id && e.to_node != id);
    }

    pub fn can_connect(&self, from: PinRef, to: PinRef) -> bool {
        if from.node == to.node || from.dir == to.dir {
            return false;
        }
        let (out_pin, in_pin) = if from.dir == PortDir::Out {
            (from, to)
        } else {
            (to, from)
        };
        let (Some(src), Some(dst)) = (self.nodes.get(&out_pin.node), self.nodes.get(&in_pin.node))
        else {
            return false;
        };
        let (Some(out_desc), Some(in_desc)) = (
            src.kind.port(PortDir::Out, out_pin.slot),
            dst.kind.port(PortDir::In, in_pin.slot),
        ) else {
            return false;
        };
        out_desc.port_type == in_desc.port_type
    }

    /// Connect an output pin to an input pin (direction-agnostic: normalizes Out -> In).
    /// Respects single-connection ports by replacing prior wires on non-multi pins.
    pub fn connect(&mut self, a: PinRef, b: PinRef) -> Option<EdgeId> {
        if !self.can_connect(a, b) {
            return None;
        }
        let (out_pin, in_pin) = if a.dir == PortDir::Out {
            (a, b)
        } else {
            (b, a)
        };
        if self.edges.iter().any(|e| {
            e.from_node == out_pin.node
                && e.from_slot == out_pin.slot
                && e.to_node == in_pin.node
                && e.to_slot == in_pin.slot
        }) {
            return None;
        }
        let out_multi = self.nodes[&out_pin.node]
            .kind
            .port(PortDir::Out, out_pin.slot)
            .is_some_and(|p| p.multi);
        let in_multi = self.nodes[&in_pin.node]
            .kind
            .port(PortDir::In, in_pin.slot)
            .is_some_and(|p| p.multi);

        if !out_multi {
            self.edges
                .retain(|e| !(e.from_node == out_pin.node && e.from_slot == out_pin.slot));
        }
        if !in_multi {
            self.edges
                .retain(|e| !(e.to_node == in_pin.node && e.to_slot == in_pin.slot));
        }

        let id = self.next_edge_id;
        self.next_edge_id += 1;
        self.edges.push(Edge {
            id,
            from_node: out_pin.node,
            from_slot: out_pin.slot,
            to_node: in_pin.node,
            to_slot: in_pin.slot,
        });
        Some(id)
    }

    pub fn connect_raw(
        &mut self,
        from_node: NodeId,
        from_slot: u8,
        to_node: NodeId,
        to_slot: u8,
    ) -> Option<EdgeId> {
        self.connect(
            PinRef {
                node: from_node,
                slot: from_slot,
                dir: PortDir::Out,
            },
            PinRef {
                node: to_node,
                slot: to_slot,
                dir: PortDir::In,
            },
        )
    }

    pub fn remove_edge(&mut self, edge_id: EdgeId) {
        self.edges.retain(|e| e.id != edge_id);
    }

    pub fn outgoing(&self, node: NodeId, slot: u8) -> Vec<NodeId> {
        self.edges
            .iter()
            .filter(|e| e.from_node == node && e.from_slot == slot)
            .map(|e| e.to_node)
            .collect()
    }

    pub fn incoming(&self, node: NodeId, slot: u8) -> Vec<NodeId> {
        self.edges
            .iter()
            .filter(|e| e.to_node == node && e.to_slot == slot)
            .map(|e| e.from_node)
            .collect()
    }

    pub fn duplicate_nodes(&mut self, ids: &[NodeId]) -> Vec<NodeId> {
        let mut map = BTreeMap::new();
        let mut created = Vec::new();
        for &id in ids {
            if let Some(node) = self.nodes.get(&id).cloned() {
                let mut kind = node.kind;
                // Disambiguate unique names on duplicate.
                match &mut kind {
                    NodeKind::Pattern(p) => p.name.push_str("_copy"),
                    NodeKind::Enemy(e) => e.name.push_str("_copy"),
                    _ => {}
                }
                let new_id = self.add_node([node.pos[0] + 40.0, node.pos[1] + 40.0], kind);
                if let Some(n) = self.nodes.get_mut(&new_id) {
                    n.delay_before = node.delay_before;
                }
                map.insert(id, new_id);
                created.push(new_id);
            }
        }
        let existing_edges = self.edges.clone();
        for e in existing_edges {
            if let (Some(&nf), Some(&nt)) = (map.get(&e.from_node), map.get(&e.to_node)) {
                self.connect_raw(nf, e.from_slot, nt, e.to_slot);
            }
        }
        created
    }

    pub fn stage_nodes_ordered(&self) -> Vec<NodeId> {
        let mut stages: Vec<(u16, NodeId)> = self
            .nodes
            .values()
            .filter_map(|n| match &n.kind {
                NodeKind::Stage(s) => Some((s.order, n.id)),
                _ => None,
            })
            .collect();
        stages.sort_by_key(|&(ord, id)| (ord, id));
        stages.into_iter().map(|(_, id)| id).collect()
    }

    pub fn pattern_nodes_ordered(&self) -> Vec<NodeId> {
        self.nodes
            .values()
            .filter(|n| matches!(n.kind, NodeKind::Pattern(_)))
            .map(|n| n.id)
            .collect()
    }

    pub fn nodes_in_pattern(&self, pattern_id: NodeId) -> BTreeSet<NodeId> {
        let mut set = BTreeSet::new();
        let mut cur = Some(pattern_id);
        while let Some(id) = cur {
            if !set.insert(id) {
                break;
            }
            if let Some(&tr_id) = self.outgoing(id, 1).first()
                && matches!(
                    self.nodes.get(&tr_id).map(|n| &n.kind),
                    Some(NodeKind::Transform(_))
                )
            {
                set.insert(tr_id);
            }
            cur = self.outgoing(id, 0).first().copied();
        }
        set
    }

    pub fn nodes_in_stage(&self, stage_id: NodeId) -> BTreeSet<NodeId> {
        let mut set = BTreeSet::new();
        let mut cur = Some(stage_id);
        while let Some(id) = cur {
            if !set.insert(id) {
                break;
            }
            if matches!(
                self.nodes.get(&id).map(|n| &n.kind),
                Some(NodeKind::Boss(_))
            ) {
                let mut p_cur = self.outgoing(id, 1).first().copied();
                while let Some(pid) = p_cur {
                    if !set.insert(pid) {
                        break;
                    }
                    p_cur = self.outgoing(pid, 0).first().copied();
                }
            }
            cur = self.outgoing(id, 0).first().copied();
        }
        set
    }

    pub fn pattern_tail(&self, pattern_id: NodeId) -> NodeId {
        let mut tail = pattern_id;
        let mut seen = BTreeSet::new();
        seen.insert(tail);
        while let Some(&next) = self.outgoing(tail, 0).first() {
            if !seen.insert(next) {
                break;
            }
            tail = next;
        }
        tail
    }

    pub fn stage_tail(&self, stage_id: NodeId) -> NodeId {
        let mut tail = stage_id;
        let mut seen = BTreeSet::new();
        seen.insert(tail);
        while let Some(&next) = self.outgoing(tail, 0).first() {
            if !seen.insert(next) {
                break;
            }
            tail = next;
        }
        tail
    }

    /// Append a 1-click attack preset onto the end of `pattern_id` and re-layout that pattern.
    pub fn append_attack_preset(&mut self, pattern_id: NodeId, preset: AttackPreset) -> NodeId {
        let tail = self.pattern_tail(pattern_id);
        let tail_pos = self.nodes.get(&tail).map_or([40.0, 40.0], |n| n.pos);
        let new_pos = [tail_pos[0] + 295.0, tail_pos[1]];
        let new_id = match preset {
            AttackPreset::Spiral => self.add_node(
                new_pos,
                NodeKind::Volley(VolleyData {
                    shape: ShapeKind::Ring,
                    count: 8,
                    speed: 145,
                    repeat: 20,
                    turn: 11,
                    wait: 8,
                    sprite: 1,
                    ..Default::default()
                }),
            ),
            AttackPreset::AimedFan => self.add_node(
                new_pos,
                NodeKind::Volley(VolleyData {
                    shape: ShapeKind::Fan,
                    count: 7,
                    spread: 60,
                    aimed: true,
                    angle: 0,
                    speed: 220,
                    wait: 55,
                    sprite: 2,
                    ..Default::default()
                }),
            ),
            AttackPreset::CurvingRing => self.add_node(
                new_pos,
                NodeKind::Volley(VolleyData {
                    shape: ShapeKind::Ring,
                    count: 14,
                    speed: 135,
                    curve: 22,
                    wait: 60,
                    sprite: 0,
                    ..Default::default()
                }),
            ),
            AttackPreset::SplittingBurst => {
                let vid = self.add_node(
                    new_pos,
                    NodeKind::Volley(VolleyData {
                        shape: ShapeKind::Ring,
                        count: 10,
                        speed: 140,
                        wait: 72,
                        sprite: 0,
                        ..Default::default()
                    }),
                );
                let tid = self.add_node(
                    [new_pos[0] + 25.0, new_pos[1] + 175.0],
                    NodeKind::Transform(TransformData {
                        after: 48,
                        split: 3,
                        then_spread: 50,
                        then_speed: Some(195),
                        then_aimed: false,
                        then_turn: 0,
                        then_sprite: Some(2),
                    }),
                );
                self.connect_raw(vid, 1, tid, 0);
                vid
            }
            AttackPreset::RainShower => self.add_node(
                new_pos,
                NodeKind::Volley(VolleyData {
                    shape: ShapeKind::Rain,
                    count: 5,
                    speed: 150,
                    acceleration: 40,
                    repeat: 8,
                    wait: 22,
                    sprite: 1,
                    ..Default::default()
                }),
            ),
            AttackPreset::ExpandingSquare => self.add_node(
                new_pos,
                NodeKind::Volley(VolleyData {
                    shape: ShapeKind::Square,
                    count: 5,
                    size: 46,
                    speed: 115,
                    curve: -14,
                    wait: 65,
                    sprite: 2,
                    ..Default::default()
                }),
            ),
            AttackPreset::BossGlide => self.add_node(new_pos, NodeKind::Glide(GlideData::default())),
        };
        self.connect_raw(tail, 0, new_id, 0);
        self.layout_pattern(pattern_id, tail_pos[1]);
        new_id
    }

    /// Append a new step before `StageEnd` (or at the tail) of `stage_id`.
    pub fn append_stage_step(&mut self, stage_id: NodeId, kind: NodeKind) -> NodeId {
        // If the stage currently ends with StageEnd, insert neatly right before it!
        let tail = self.stage_tail(stage_id);
        let stage_y = self.nodes.get(&stage_id).map_or(40.0, |n| n.pos[1]);
        let new_id = self.add_node([40.0, stage_y], kind);
        if matches!(self.nodes.get(&tail).map(|n| &n.kind), Some(NodeKind::StageEnd))
            && let Some(&prev) = self.incoming(tail, 0).first()
        {
            self.connect_raw(prev, 0, new_id, 0);
            if !matches!(self.nodes[&new_id].kind, NodeKind::StageEnd) {
                self.connect_raw(new_id, 0, tail, 0);
            }
        } else if tail != new_id {
            self.connect_raw(tail, 0, new_id, 0);
        }
        // If it's a Boss, automatically attach one starter Phase so it compiles right away!
        if matches!(self.nodes[&new_id].kind, NodeKind::Boss(_)) {
            let first_pat = self
                .nodes
                .values()
                .find_map(|n| match &n.kind {
                    NodeKind::Pattern(p) => Some((n.id, p.name.clone())),
                    _ => None,
                });
            let mut ph = BossPhaseData::default();
            if let Some((_, pname)) = &first_pat {
                ph.fallback_pattern = pname.clone();
            }
            let pid = self.add_node([40.0, stage_y + 180.0], NodeKind::BossPhase(ph));
            self.connect_raw(new_id, 1, pid, 0);
            if let Some((pat_id, _)) = first_pat {
                self.connect_raw(pat_id, 1, pid, 1);
            }
        }
        self.layout_stage(stage_id, stage_y);
        new_id
    }

    /// Replace all Weapon nodes with a clean symmetric N-way spread (matching Lua `weapon { shots = N, spread = S, focus_spread = F }`).
    pub fn replace_weapons_with_spread(
        &mut self,
        shots: u8,
        spread_deg: i16,
        focus_spread_deg: i16,
        gap: i16,
        speed: u16,
    ) {
        let old: Vec<NodeId> = self
            .nodes
            .values()
            .filter(|n| matches!(n.kind, NodeKind::Weapon(_)))
            .map(|n| n.id)
            .collect();
        for id in old {
            self.remove_node(id);
        }
        let game_id = self
            .nodes
            .values()
            .find(|n| matches!(n.kind, NodeKind::Game(_)))
            .map(|n| n.id);
        let n = shots.clamp(1, 16) as i32;
        for i in 0..n {
            let frac = if n > 1 {
                i as f32 / (n - 1) as f32 - 0.5
            } else {
                0.0
            };
            let offset_idx = i as f32 - (n - 1) as f32 * 0.5;
            let w = WeaponData {
                x: (offset_idx * gap as f32).round() as i16,
                y: -12,
                angle: (frac * spread_deg as f32).round() as i16,
                focus_x: (offset_idx * gap as f32 * 0.5).round() as i16,
                focus_angle: (frac * focus_spread_deg as f32).round() as i16,
                speed,
                radius: 6,
                option: false,
                focused_only: None,
                items: 0,
            };
            let id = self.add_node([320.0 + i as f32 * 240.0, 40.0], NodeKind::Weapon(w));
            if let Some(g) = game_id {
                self.connect_raw(g, 0, id, 0);
            }
        }
    }

    /// Clean horizontal layout for a single Pattern starting at `y_start`. Returns height used.
    pub fn layout_pattern(&mut self, root: NodeId, y_start: f32) -> f32 {
        let mut x = 40.0f32;
        let mut cur = Some(root);
        let mut placed = BTreeSet::new();
        let mut row_height = 195.0f32;
        while let Some(id) = cur {
            if !placed.insert(id) {
                break;
            }
            if let Some(n) = self.nodes.get_mut(&id) {
                n.pos = [x, y_start];
            }
            if let Some(&tr_id) = self.outgoing(id, 1).first()
                && matches!(
                    self.nodes.get(&tr_id).map(|n| &n.kind),
                    Some(NodeKind::Transform(_))
                )
                && placed.insert(tr_id)
            {
                if let Some(tn) = self.nodes.get_mut(&tr_id) {
                    tn.pos = [x + 16.0, y_start + 178.0];
                }
                row_height = 340.0;
            }
            cur = self.outgoing(id, 0).first().copied();
            x += 295.0;
        }
        row_height
    }

    /// Clean wrapped 4-cards-per-row storyboard layout for a single Stage starting at `y_start`.
    /// Keeps every card crisp and readable at ~100% zoom instead of stretching into a 16-card ribbon!
    pub fn layout_stage(&mut self, root: NodeId, y_start: f32) -> f32 {
        const MAX_COLS: usize = 4;
        const COL_W: f32 = 295.0;
        const ROW_H: f32 = 185.0;

        let mut placed = BTreeSet::new();
        let mut cur = Some(root);
        let mut col = 0usize;
        let mut row_y = y_start;
        let mut cur_row_h = ROW_H;

        while let Some(id) = cur {
            if !placed.insert(id) {
                break;
            }
            let is_boss = matches!(
                self.nodes.get(&id).map(|n| &n.kind),
                Some(NodeKind::Boss(_))
            );
            // If Boss has phases and we're at the end of a row, wrap so phases stay tidy underneath
            if col >= MAX_COLS || (is_boss && col >= 3) {
                row_y += cur_row_h;
                col = 0;
                cur_row_h = ROW_H;
            }
            let x = 40.0 + col as f32 * COL_W;
            if let Some(n) = self.nodes.get_mut(&id) {
                n.pos = [x, row_y];
            }
            if is_boss {
                let mut p_cur = self.outgoing(id, 1).first().copied();
                let mut px = x;
                while let Some(pid) = p_cur {
                    if !placed.insert(pid) {
                        break;
                    }
                    if let Some(pn) = self.nodes.get_mut(&pid) {
                        pn.pos = [px, row_y + 158.0];
                    }
                    px += COL_W;
                    cur_row_h = cur_row_h.max(330.0);
                    p_cur = self.outgoing(pid, 0).first().copied();
                }
            }
            cur = self.outgoing(id, 0).first().copied();
            col += 1;
        }
        (row_y + cur_row_h) - y_start + 30.0
    }

    /// Clean automatic wrapped layout for the whole project.
    pub fn auto_layout(&mut self) {
        let mut y_cursor = 40.0f32;
        let mut placed = BTreeSet::new();

        // Band 1: Stages (wrapped 4-per-row storyboards — most important!)
        for stage_id in self.stage_nodes_ordered() {
            let ids = self.nodes_in_stage(stage_id);
            let h = self.layout_stage(stage_id, y_cursor);
            placed.extend(ids);
            y_cursor += h + 20.0;
        }

        // Band 2: Patterns
        for pat_id in self.pattern_nodes_ordered() {
            let ids = self.nodes_in_pattern(pat_id);
            let h = self.layout_pattern(pat_id, y_cursor);
            placed.extend(ids);
            y_cursor += h;
        }

        // Band 3: Enemies
        let enemies: Vec<NodeId> = self
            .nodes
            .values()
            .filter(|n| matches!(n.kind, NodeKind::Enemy(_)))
            .map(|n| n.id)
            .collect();
        if !enemies.is_empty() {
            for (i, id) in enemies.into_iter().enumerate() {
                placed.insert(id);
                if let Some(n) = self.nodes.get_mut(&id) {
                    n.pos = [40.0 + (i % 5) as f32 * 280.0, y_cursor + (i / 5) as f32 * 145.0];
                }
            }
            y_cursor += 170.0;
        }

        // Band 4: Setup (4 per row)
        let setup_ids: Vec<NodeId> = self
            .nodes
            .values()
            .filter(|n| n.category() == NodeCategory::Setup)
            .map(|n| n.id)
            .collect();
        if !setup_ids.is_empty() {
            let rows = setup_ids.len().div_ceil(4);
            for (i, id) in setup_ids.into_iter().enumerate() {
                placed.insert(id);
                if let Some(n) = self.nodes.get_mut(&id) {
                    n.pos = [40.0 + (i % 4) as f32 * 280.0, y_cursor + (i / 4) as f32 * 135.0];
                }
            }
            y_cursor += rows as f32 * 145.0;
        }

        // Any remaining loose nodes
        let remaining: Vec<NodeId> = self
            .nodes
            .keys()
            .copied()
            .filter(|id| !placed.contains(id))
            .collect();
        for (i, id) in remaining.into_iter().enumerate() {
            if let Some(n) = self.nodes.get_mut(&id) {
                n.pos = [40.0 + (i % 4) as f32 * 280.0, y_cursor + (i / 4) as f32 * 150.0];
            }
        }
    }

    /// Rich playable full-game starter diagram showcasing Setup, Patterns, Splits, Glides,
    /// Enemies, Waves, Dialogue, and a Multi-Phase Boss.
    pub fn starter_demo() -> Self {
        let mut p = Self::empty();

        // Setup band
        let game = p.add_node([40.0, 40.0], NodeKind::Game(GameData::default()));
        let player = p.add_node([330.0, 40.0], NodeKind::Player(PlayerData::default()));
        let w_left = p.add_node(
            [620.0, 10.0],
            NodeKind::Weapon(WeaponData {
                x: -14,
                angle: -10,
                focus_x: -7,
                focus_angle: -2,
                ..Default::default()
            }),
        );
        let w_mid = p.add_node([620.0, 105.0], NodeKind::Weapon(WeaponData::default()));
        let w_right = p.add_node(
            [900.0, 10.0],
            NodeKind::Weapon(WeaponData {
                x: 14,
                angle: 10,
                focus_x: 7,
                focus_angle: 2,
                ..Default::default()
            }),
        );
        let react = p.add_node([900.0, 105.0], NodeKind::Reaction(ReactionData::default()));
        let ability = p.add_node([1180.0, 40.0], NodeKind::Ability(AbilityData::default()));

        for target in [player, w_left, w_mid, w_right, react, ability] {
            p.connect_raw(game, 0, target, 0);
        }

        // Pattern 1: Pinwheel Spiral + Boss Glide
        let pat_pinwheel = p.add_node(
            [40.0, 230.0],
            NodeKind::Pattern(PatternData {
                name: "pinwheel".into(),
            }),
        );
        let v_spin = p.add_node(
            [330.0, 230.0],
            NodeKind::Volley(VolleyData {
                shape: ShapeKind::Ring,
                count: 6,
                speed: 155,
                repeat: 18,
                turn: 11,
                wait: 8,
                sprite: 1,
                ..Default::default()
            }),
        );
        let g_shift = p.add_node(
            [620.0, 230.0],
            NodeKind::Glide(GlideData {
                x: Some(260),
                y: Some(200),
                time: 80,
                ease: EaseKind::Smooth,
                wait: 40,
            }),
        );
        let v_aim = p.add_node(
            [900.0, 230.0],
            NodeKind::Volley(VolleyData {
                shape: ShapeKind::Fan,
                count: 7,
                aimed: true,
                spread: 64,
                speed: 225,
                sprite: 2,
                wait: 60,
                ..Default::default()
            }),
        );
        p.connect_raw(pat_pinwheel, 0, v_spin, 0);
        p.connect_raw(v_spin, 0, g_shift, 0);
        p.connect_raw(g_shift, 0, v_aim, 0);

        // Pattern 2: Echo Blossom (with delayed bullet Split Transform!)
        let pat_echo = p.add_node(
            [40.0, 400.0],
            NodeKind::Pattern(PatternData {
                name: "echo_bloom".into(),
            }),
        );
        let v_ring = p.add_node(
            [330.0, 400.0],
            NodeKind::Volley(VolleyData {
                shape: ShapeKind::Ring,
                count: 10,
                speed: 140,
                curve: 18,
                sprite: 0,
                wait: 72,
                ..Default::default()
            }),
        );
        let tr_split = p.add_node(
            [620.0, 460.0],
            NodeKind::Transform(TransformData {
                after: 48,
                split: 3,
                then_spread: 50,
                then_speed: Some(195),
                then_aimed: false,
                then_turn: 0,
                then_sprite: Some(2),
            }),
        );
        let v_fan = p.add_node(
            [620.0, 355.0],
            NodeKind::Volley(VolleyData {
                shape: ShapeKind::Fan,
                count: 5,
                aimed: true,
                spread: 48,
                speed: 210,
                sprite: 2,
                wait: 60,
                ..Default::default()
            }),
        );
        p.connect_raw(pat_echo, 0, v_ring, 0);
        p.connect_raw(v_ring, 1, tr_split, 0);
        p.connect_raw(v_ring, 0, v_fan, 0);

        // Enemy template wired to echo_bloom
        let enemy = p.add_node(
            [40.0, 585.0],
            NodeKind::Enemy(EnemyData {
                name: "lantern".into(),
                health: 22,
                radius: 16,
                score: 750,
                drops: 2,
                fallback_pattern: "echo_bloom".into(),
            }),
        );
        p.connect_raw(pat_echo, 1, enemy, 0);

        // Stage 1 Flow
        let stage = p.add_node(
            [40.0, 740.0],
            NodeKind::Stage(StageData {
                title: "Night Shift".into(),
                subtitle: "Runway 04".into(),
                order: 1,
            }),
        );
        let dlg_intro = p.add_node([310.0, 740.0], NodeKind::Dialogue(DialogueData::default()));
        let wave1 = p.add_node(
            [585.0, 740.0],
            NodeKind::Wave(WaveData {
                fallback_enemy: "lantern".into(),
                fallback_pattern: None,
                formation: FormationKind::Row,
                formation_count: 4,
                formation_every: 42,
                x: 360,
                y: -20,
                to_x: 360,
                to_y: 160,
                travel: 80,
                hold: 150,
                vx: 0,
                vy: -120,
                fire_delay: 50,
            }),
        );
        let clear = p.add_node([860.0, 740.0], NodeKind::Clear);
        let boss = p.add_node([1125.0, 740.0], NodeKind::Boss(BossData::default()));
        let phase1 = p.add_node(
            [1125.0, 895.0],
            NodeKind::BossPhase(BossPhaseData {
                name: None,
                health: 450,
                seconds: 18,
                bonus: 50000,
                movement: BossMovementKind::Sway {
                    amplitude: 80,
                    period: 480,
                },
                survival: false,
                no_bomb: false,
                fallback_pattern: "pinwheel".into(),
            }),
        );
        let phase2 = p.add_node(
            [1410.0, 895.0],
            NodeKind::BossPhase(BossPhaseData {
                name: Some("Landing Lights".into()),
                health: 550,
                seconds: 22,
                bonus: 80000,
                movement: BossMovementKind::Wander { interval: 180 },
                survival: false,
                no_bomb: false,
                fallback_pattern: "echo_bloom".into(),
            }),
        );
        let stage_end = p.add_node([1410.0, 740.0], NodeKind::StageEnd);

        p.connect_raw(stage, 0, dlg_intro, 0);
        p.connect_raw(dlg_intro, 0, wave1, 0);
        p.connect_raw(enemy, 0, wave1, 1);
        p.connect_raw(wave1, 0, clear, 0);
        p.connect_raw(clear, 0, boss, 0);
        p.connect_raw(boss, 0, stage_end, 0);
        p.connect_raw(boss, 1, phase1, 0);
        p.connect_raw(phase1, 0, phase2, 0);
        p.connect_raw(pat_pinwheel, 1, phase1, 1);
        p.connect_raw(pat_echo, 1, phase2, 1);
        p.auto_layout();
        p
    }

    /// Minimal Pattern Sandbox preset for quick bullet-pattern prototyping.
    pub fn pattern_sandbox() -> Self {
        let mut p = Self::empty();
        let game = p.add_node(
            [40.0, 40.0],
            NodeKind::Game(GameData {
                title: "Pattern Sandbox".into(),
                subtitle: "Live Bullet Lab".into(),
                ..Default::default()
            }),
        );
        let player = p.add_node([320.0, 40.0], NodeKind::Player(PlayerData::default()));
        p.connect_raw(game, 0, player, 0);

        let pat = p.add_node(
            [40.0, 220.0],
            NodeKind::Pattern(PatternData {
                name: "lotus_spiral".into(),
            }),
        );
        let v1 = p.add_node(
            [330.0, 220.0],
            NodeKind::Volley(VolleyData {
                shape: ShapeKind::Ring,
                count: 8,
                speed: 145,
                repeat: 24,
                turn: 9,
                curve: 12,
                wait: 8,
                sprite: 0,
                ..Default::default()
            }),
        );
        let tr = p.add_node(
            [360.0, 360.0],
            NodeKind::Transform(TransformData {
                after: 60,
                split: 2,
                then_spread: 40,
                then_speed: Some(200),
                then_aimed: false,
                then_turn: 15,
                then_sprite: Some(1),
            }),
        );
        let v2 = p.add_node(
            [640.0, 220.0],
            NodeKind::Volley(VolleyData {
                shape: ShapeKind::Square,
                count: 5,
                size: 44,
                speed: 120,
                curve: -16,
                wait: 70,
                sprite: 2,
                ..Default::default()
            }),
        );
        p.connect_raw(pat, 0, v1, 0);
        p.connect_raw(v1, 1, tr, 0);
        p.connect_raw(v1, 0, v2, 0);

        let stage = p.add_node(
            [40.0, 520.0],
            NodeKind::Stage(StageData {
                title: "Sandbox".into(),
                subtitle: "Endless Practice".into(),
                order: 1,
            }),
        );
        let boss = p.add_node(
            [330.0, 520.0],
            NodeKind::Boss(BossData {
                name: "Target".into(),
                title: "Pattern Emitter".into(),
                x: 360,
                y: 220,
                radius: 28,
            }),
        );
        let phase = p.add_node(
            [330.0, 670.0],
            NodeKind::BossPhase(BossPhaseData {
                name: Some("Lotus Spiral".into()),
                health: 2000,
                seconds: 60,
                bonus: 100000,
                movement: BossMovementKind::Still,
                survival: false,
                no_bomb: false,
                fallback_pattern: "lotus_spiral".into(),
            }),
        );
        let end = p.add_node([640.0, 520.0], NodeKind::StageEnd);
        p.connect_raw(stage, 0, boss, 0);
        p.connect_raw(boss, 0, end, 0);
        p.connect_raw(boss, 1, phase, 0);
        p.connect_raw(pat, 1, phase, 1);
        p.auto_layout();
        p
    }
}

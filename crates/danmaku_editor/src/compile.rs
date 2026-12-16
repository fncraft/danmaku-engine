//! Compiles a [`DiagramProject`] into engine Campaign JSON, validates it through
//! `danmaku_app::script::Campaign`, exports idiomatic Lua and standalone Pattern
//! JSON, and imports existing JSON patterns/campaigns back into a diagram.

use crate::assets_cache::AssetCache;
use crate::model::*;
use anyhow::{Context, Result, bail, ensure};
use danmaku_app::danmaku_game::{
    Difficulty, EnemyType, danmaku::Layer, pattern::PatternLibrary,
};
use danmaku_app::{pattern_file, script::Campaign};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Built-in fallback enemies matching the Starfall host so imported scripts
/// referencing "drone" or "warden" work seamlessly.
pub static BUILTIN_DRONE: EnemyType = EnemyType {
    id: 0,
    name: "drone",
    health: 20,
    radius: 14,
    score: 500,
    drops: 1,
};

pub static BUILTIN_WARDEN: EnemyType = EnemyType {
    id: 1,
    name: "warden",
    health: 140,
    radius: 22,
    score: 4000,
    drops: 4,
};

pub const BUILTIN_ENEMIES: &[&EnemyType] = &[&BUILTIN_DRONE, &BUILTIN_WARDEN];

pub fn base_pattern_library(_difficulty: Difficulty) -> PatternLibrary {
    PatternLibrary::with_sprite_count(4)
}

#[derive(Clone, Debug, Default)]
pub struct PatternStats {
    pub projectiles_per_loop: u64,
    pub period_ticks: u64,
    pub error: Option<String>,
}

pub struct CompileReport {
    pub campaign: Option<Campaign>,
    pub campaign_json: String,
    pub lua_source: String,
    pub node_errors: BTreeMap<NodeId, String>,
    pub global_errors: Vec<String>,
    pub pattern_stats: BTreeMap<NodeId, PatternStats>,
    /// Maps `(stage_index, stage_timeline_event_index)` -> originating `NodeId`.
    pub stage_event_nodes: Vec<Vec<Option<NodeId>>>,
    /// Maps `(stage_index, boss_name, phase_index)` -> `BossPhase` `NodeId`.
    pub boss_phase_nodes: BTreeMap<(usize, String, usize), NodeId>,
    /// Maps `(stage_index, boss_name)` -> `Boss` `NodeId`.
    pub boss_name_nodes: BTreeMap<(usize, String), NodeId>,
    /// Maps enemy name -> `Enemy` `NodeId`.
    pub enemy_name_nodes: BTreeMap<String, NodeId>,
    /// Maps pattern name -> `Pattern` `NodeId`.
    pub pattern_name_nodes: BTreeMap<String, NodeId>,
}

impl CompileReport {
    pub fn is_ok(&self) -> bool {
        self.campaign.is_some() && self.node_errors.is_empty() && self.global_errors.is_empty()
    }

    pub fn total_errors(&self) -> usize {
        self.node_errors.len() + self.global_errors.len()
    }
}

fn sprite_name(id: u16) -> &'static str {
    match id {
        0 => "star",
        1 => "blue_orb",
        _ => "pearl",
    }
}

fn resolve_pattern_name(project: &DiagramProject, target_node: NodeId, slot: u8, fallback: &str) -> String {
    if let Some(&src) = project.incoming(target_node, slot).first()
        && let Some(node) = project.nodes.get(&src)
        && let NodeKind::Pattern(p) = &node.kind
    {
        return p.name.clone();
    }
    fallback.to_owned()
}

fn resolve_enemy_name(project: &DiagramProject, wave_node: NodeId, fallback: &str) -> String {
    if let Some(&src) = project.incoming(wave_node, 1).first()
        && let Some(node) = project.nodes.get(&src)
        && let NodeKind::Enemy(e) = &node.kind
    {
        return e.name.clone();
    }
    fallback.to_owned()
}

fn volley_to_json(
    v: &VolleyData,
    tr: Option<&TransformData>,
    include_op: bool,
    at_node: Option<NodeId>,
) -> Value {
    let mut m = Map::new();
    if let Some(id) = at_node {
        m.insert("at".into(), json!(format!("node:{id}")));
    }
    if include_op {
        m.insert("op".into(), json!("shot"));
    }
    m.insert("shape".into(), json!(v.shape.as_str()));
    m.insert("count".into(), json!(v.count));
    m.insert("wait".into(), json!(v.wait));
    if v.repeat > 1 {
        m.insert("repeat".into(), json!(v.repeat));
    }
    if v.turn != 0 {
        m.insert("turn".into(), json!(v.turn));
    }
    if v.aimed {
        m.insert("aimed".into(), json!(true));
        if v.angle != 0 {
            m.insert("angle".into(), json!(v.angle));
        }
    } else if v.angle != 90 {
        m.insert("angle".into(), json!(v.angle));
    }
    if matches!(v.shape, ShapeKind::Fan) {
        m.insert("spread".into(), json!(v.spread));
    }
    if v.speed != 120 {
        m.insert("speed".into(), json!(v.speed));
    }
    if v.curve != 0 {
        m.insert("curve".into(), json!(v.curve));
    }
    if v.acceleration != 0 {
        m.insert("acceleration".into(), json!(v.acceleration));
    }
    if v.radius != 6 {
        m.insert("radius".into(), json!(v.radius));
    }
    if v.sprite != 0 {
        m.insert("sprite".into(), json!(v.sprite));
    }
    if !matches!(v.shape, ShapeKind::Rain) {
        if v.x != 0 {
            m.insert("x".into(), json!(v.x));
        }
        if v.y != 0 {
            m.insert("y".into(), json!(v.y));
        }
    }
    if matches!(v.shape, ShapeKind::Line) {
        m.insert("dx".into(), json!(v.dx));
        m.insert("dy".into(), json!(v.dy));
    }
    if matches!(v.shape, ShapeKind::Circle | ShapeKind::Square) {
        m.insert("size".into(), json!(v.size));
    }
    if v.gravity_x != 0 {
        m.insert("gravity_x".into(), json!(v.gravity_x));
    }
    if v.gravity_y != 0 {
        m.insert("gravity_y".into(), json!(v.gravity_y));
    }
    if v.lifetime != 0 {
        m.insert("lifetime".into(), json!(v.lifetime));
    }
    if v.jitter != 0 {
        m.insert("jitter".into(), json!(v.jitter));
    }
    if let Some(t) = tr {
        m.insert("after".into(), json!(t.after));
        m.insert("split".into(), json!(t.split));
        m.insert("then_spread".into(), json!(t.then_spread));
        if let Some(sp) = t.then_speed {
            m.insert("then_speed".into(), json!(sp));
        }
        if t.then_aimed {
            m.insert("then_aimed".into(), json!(true));
        }
        if t.then_turn != 0 {
            m.insert("then_turn".into(), json!(t.then_turn));
        }
        if let Some(sp) = t.then_sprite {
            m.insert("then_sprite".into(), json!(sp));
        }
    }
    Value::Object(m)
}

fn glide_to_json(g: &GlideData, at_node: Option<NodeId>) -> Value {
    let mut m = Map::new();
    if let Some(id) = at_node {
        m.insert("at".into(), json!(format!("node:{id}")));
    }
    m.insert("op".into(), json!("move"));
    if let Some(x) = g.x {
        m.insert("x".into(), json!(x));
    }
    if let Some(y) = g.y {
        m.insert("y".into(), json!(y));
    }
    m.insert("time".into(), json!(g.time));
    m.insert("ease".into(), json!(g.ease.as_str()));
    m.insert("wait".into(), json!(g.wait));
    Value::Object(m)
}

/// Expand a Wave node's formation into `(x, y, to_x, to_y, delay_after_ticks)` tuples.
pub fn expand_wave_formation(w: &WaveData) -> Vec<(i16, i16, i16, i16, u16)> {
    let count = usize::from(w.formation_count.max(1));
    if w.formation == FormationKind::Single || count == 1 {
        return vec![(w.x, w.y, w.to_x, w.to_y, 0)];
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let frac = (i as f32 + 1.0) / (count as f32 + 1.0);
        let centered = if count > 1 {
            (i as f32 / (count - 1) as f32) * 2.0 - 1.0
        } else {
            0.0
        };
        let (sx, sy, tx, ty) = match w.formation {
            FormationKind::Single => (w.x, w.y, w.to_x, w.to_y),
            FormationKind::Row => {
                let x = (720.0 * frac).round() as i16;
                (x, w.y, x, w.to_y)
            }
            FormationKind::V => {
                let x = (720.0 * frac).round() as i16;
                let depth = (1.0 - centered.abs()) * 90.0;
                (x, w.y, x, (w.to_y as f32 + depth).round() as i16)
            }
            FormationKind::Arc => {
                let x = (720.0 * frac).round() as i16;
                let lift = (1.0 - centered * centered) * 80.0;
                (x, w.y, x, (w.to_y as f32 + lift).round() as i16)
            }
            FormationKind::Cross => {
                let from_left = i % 2 == 0;
                let sx = if from_left { -24 } else { 744 };
                let tx = if from_left { 560 } else { 160 };
                let row_y = w.to_y + ((i / 2) as i16) * 45;
                (sx, row_y.min(400), tx, row_y.min(400))
            }
        };
        let wait_after = if i + 1 < count { w.formation_every } else { 0 };
        out.push((sx, sy, tx, ty, wait_after));
    }
    out
}

/// Collect ordered steps (`Volley` / `Glide`) following `PatternFlow` from a `Pattern` node.
fn collect_pattern_chain(
    project: &DiagramProject,
    pattern_id: NodeId,
) -> (Vec<(NodeId, Option<NodeId>)>, Option<String>) {
    let mut chain = Vec::new();
    let mut visited = BTreeSet::new();
    visited.insert(pattern_id);
    let mut cur = project.outgoing(pattern_id, 0).first().copied();
    let mut cycle_err = None;
    while let Some(step_id) = cur {
        if !visited.insert(step_id) {
            cycle_err = Some("Pattern flow contains a cycle".into());
            break;
        }
        let Some(node) = project.nodes.get(&step_id) else {
            break;
        };
        match &node.kind {
            NodeKind::Volley(_) => {
                let tr = project
                    .outgoing(step_id, 1)
                    .first()
                    .copied()
                    .filter(|id| matches!(project.nodes.get(id).map(|n| &n.kind), Some(NodeKind::Transform(_))));
                chain.push((step_id, tr));
                cur = project.outgoing(step_id, 0).first().copied();
            }
            NodeKind::Glide(_) => {
                chain.push((step_id, None));
                cur = project.outgoing(step_id, 0).first().copied();
            }
            _ => break,
        }
    }
    (chain, cycle_err)
}

/// Export a single `Pattern` node to standalone `patterns/*.json` format (volleys only).
pub fn export_pattern_json(project: &DiagramProject, pattern_id: NodeId) -> Result<String> {
    let node = project
        .nodes
        .get(&pattern_id)
        .context("Pattern node not found")?;
    ensure!(
        matches!(node.kind, NodeKind::Pattern(_)),
        "Selected node is not a Pattern"
    );
    let (chain, cycle) = collect_pattern_chain(project, pattern_id);
    if let Some(err) = cycle {
        bail!("{err}");
    }
    let mut arr = Vec::new();
    for (step_id, tr_id) in chain {
        if let NodeKind::Volley(v) = &project.nodes[&step_id].kind {
            let tr = tr_id.and_then(|id| match &project.nodes[&id].kind {
                NodeKind::Transform(t) => Some(t),
                _ => None,
            });
            arr.push(volley_to_json(v, tr, false, None));
        }
    }
    ensure!(!arr.is_empty(), "Pattern has no Volley nodes connected");
    Ok(serde_json::to_string_pretty(&arr)?)
}

/// Build a single-pattern `PatternLibrary` containing just `pattern_id` for isolated pattern preview.
pub fn compile_single_pattern(
    project: &DiagramProject,
    pattern_id: NodeId,
    difficulty: Difficulty,
) -> Result<(PatternLibrary, String, PatternStats)> {
    let Some(node) = project.nodes.get(&pattern_id) else {
        bail!("Pattern node not found");
    };
    let NodeKind::Pattern(pat) = &node.kind else {
        bail!("Node is not a Pattern");
    };
    let (chain, cycle) = collect_pattern_chain(project, pattern_id);
    if let Some(err) = cycle {
        bail!("{err}");
    }
    let mut cmds = Vec::new();
    cmds.push(json!({ "op": "pattern", "name": pat.name }));
    for (step_id, tr_id) in &chain {
        match &project.nodes[step_id].kind {
            NodeKind::Volley(v) => {
                let tr = tr_id.and_then(|id| match &project.nodes[&id].kind {
                    NodeKind::Transform(t) => Some(t),
                    _ => None,
                });
                cmds.push(volley_to_json(v, tr, true, Some(*step_id)));
            }
            NodeKind::Glide(g) => cmds.push(glide_to_json(g, Some(*step_id))),
            _ => {}
        }
    }
    // Wrap in a minimal dummy stage so Campaign::with_libraries compiles Volley + Glide together!
    cmds.push(json!({ "op": "stage", "title": "Preview" }));
    cmds.push(json!({ "op": "boss", "name": "Emitter" }));
    cmds.push(json!({
        "op": "phase",
        "health": 99999,
        "seconds": 300,
        "pattern": pat.name
    }));
    cmds.push(json!({ "op": "end" }));

    let json_str = serde_json::to_string(&cmds)?;
    let campaign = Campaign::with_libraries(
        &json_str,
        base_pattern_library,
        BUILTIN_ENEMIES,
        Layer(1),
    )?;
    let _ = difficulty;
    let id = campaign
        .library
        .id(&pat.name)
        .context("compiled pattern missing")?;
    let p = campaign.library.get(id);
    let stats = PatternStats {
        projectiles_per_loop: p.projectiles_per_loop(),
        period_ticks: p.period_ticks(),
        error: None,
    };
    Ok((campaign.library, pat.name.clone(), stats))
}

fn parse_step_index_from_error(err_text: &str) -> Option<usize> {
    for prefix in ["volley ", "step "] {
        if let Some(idx) = err_text.find(prefix) {
            let rest = &err_text[idx + prefix.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(one_based) = digits.parse::<usize>()
                && one_based >= 1
            {
                return Some(one_based - 1);
            }
        }
    }
    None
}

fn parse_node_id_from_error(err_text: &str) -> Option<NodeId> {
    let idx = err_text.find("node:")?;
    let rest = &err_text[idx + 5..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// Compile the full [`DiagramProject`] into a validated engine [`Campaign`] + JSON + Lua + per-node diagnostics.
pub fn compile_project(project: &DiagramProject) -> CompileReport {
    compile_project_with_dir(project, None)
}

/// Compile with an optional `project_dir` so sprite sheets without explicit pixel rectangles
/// are sliced using their real PNG dimensions on disk.
pub fn compile_project_with_dir(project: &DiagramProject, project_dir: Option<&Path>) -> CompileReport {
    let mut cmds_with_at: Vec<Value> = Vec::new();
    let mut node_errors: BTreeMap<NodeId, String> = BTreeMap::new();
    let mut global_errors: Vec<String> = Vec::new();
    let mut pattern_stats: BTreeMap<NodeId, PatternStats> = BTreeMap::new();
    let mut stage_event_nodes: Vec<Vec<Option<NodeId>>> = Vec::new();
    let mut boss_phase_nodes: BTreeMap<(usize, String, usize), NodeId> = BTreeMap::new();
    let mut boss_name_nodes: BTreeMap<(usize, String), NodeId> = BTreeMap::new();
    let mut enemy_name_nodes: BTreeMap<String, NodeId> = BTreeMap::new();
    let mut pattern_name_nodes: BTreeMap<String, NodeId> = BTreeMap::new();

    // 0. Visual Assets: Backgrounds, Cast Portraits, Sprites & Animations
    for bg in &project.assets.backgrounds {
        if bg.file.trim().is_empty() {
            continue;
        }
        let mut m = Map::new();
        m.insert("op".into(), json!("background"));
        m.insert("stage".into(), json!(bg.stage));
        m.insert("file".into(), json!(bg.file));
        if bg.columns > 1 {
            m.insert("column".into(), json!(bg.column.clamp(1, bg.columns)));
            m.insert("columns".into(), json!(bg.columns));
        }
        cmds_with_at.push(Value::Object(m));
    }
    for cast in &project.assets.cast {
        if cast.name.trim().is_empty() || cast.portrait.trim().is_empty() {
            continue;
        }
        cmds_with_at.push(json!({
            "op": "cast",
            "name": cast.name,
            "portrait": cast.portrait,
        }));
    }
    for sp in &project.assets.sprites {
        if sp.name.trim().is_empty() || sp.file.trim().is_empty() {
            continue;
        }
        let rects: Vec<[u16; 4]> = if !sp.frame_rects.is_empty() {
            sp.frame_rects.clone()
        } else if let Some(r) = sp.custom_rect {
            vec![r]
        } else {
            let frames = sp.frames.max(1);
            let rows = sp.rows.max(1);
            let row = sp.row.clamp(1, rows) - 1;
            let [img_w, img_h] = AssetCache::png_dimensions(project_dir, &sp.file)
                .unwrap_or([u32::from(frames) * 64, u32::from(rows) * 64]);
            let fw = ((img_w / u32::from(frames)).max(1)).min(u32::from(u16::MAX)) as u16;
            let fh = ((img_h / u32::from(rows)).max(1)).min(u32::from(u16::MAX)) as u16;
            (0..frames)
                .map(|i| [u16::from(i).saturating_mul(fw), u16::from(row).saturating_mul(fh), fw, fh])
                .collect()
        };
        if rects.len() >= 2 {
            cmds_with_at.push(json!({
                "op": "clip",
                "name": sp.name,
                "ticks": sp.ticks.max(1),
                "count": rects.len().min(255),
            }));
        }
        for (i, [x, y, w, h]) in rects.iter().enumerate() {
            let frame_name = if i == 0 {
                sp.name.clone()
            } else {
                format!("{}#{}", sp.name, i + 1)
            };
            let mut m = Map::new();
            m.insert("op".into(), json!("sprite"));
            m.insert("name".into(), json!(frame_name));
            m.insert("file".into(), json!(sp.file));
            m.insert("x".into(), json!(x));
            m.insert("y".into(), json!(y));
            m.insert("w".into(), json!(w));
            m.insert("h".into(), json!(h));
            m.insert("pixels".into(), json!(sp.pixels.clamp(1, 256)));
            if sp.pixel_art {
                m.insert("filter".into(), json!("nearest"));
            }
            cmds_with_at.push(Value::Object(m));
        }
    }

    // 1. Game Setup (at most one)
    let mut game_seen = false;
    for node in project.nodes.values() {
        if let NodeKind::Game(g) = &node.kind {
            if game_seen {
                node_errors.insert(node.id, "Only one Game node is allowed".into());
                continue;
            }
            game_seen = true;
            let mut m = Map::new();
            m.insert("at".into(), json!(format!("node:{}", node.id)));
            m.insert("op".into(), json!("game"));
            m.insert("title".into(), json!(g.title));
            if !g.subtitle.is_empty() {
                m.insert("subtitle".into(), json!(g.subtitle));
            }
            if !g.hero.is_empty() {
                m.insert("hero".into(), json!(g.hero));
            }
            if !g.theme.is_empty() {
                m.insert("theme".into(), json!(g.theme));
            }
            cmds_with_at.push(Value::Object(m));

            cmds_with_at.push(json!({
                "at": format!("node:{}", node.id),
                "op": "effects",
                "attack": g.attack_fx.as_str(),
                "bomb": g.bomb_fx.as_str(),
                "duration": g.fx_duration.clamp(1, 600),
            }));

            let mut ui_map = Map::new();
            ui_map.insert("at".into(), json!(format!("node:{}", node.id)));
            ui_map.insert("op".into(), json!("ui"));
            if let Some(sides) = g.ui_sides {
                ui_map.insert("sides".into(), json!(sides));
            }
            ui_map.insert("numbers".into(), json!(g.ui_numbers));
            ui_map.insert("items".into(), json!(g.ui_items));
            ui_map.insert("bonus".into(), json!(g.ui_bonus));
            cmds_with_at.push(Value::Object(ui_map));
        }
    }

    // 2. Difficulties
    for node in project.nodes.values() {
        if let NodeKind::Difficulty(d) = &node.kind {
            let mut m = Map::new();
            m.insert("at".into(), json!(format!("node:{}", node.id)));
            m.insert("op".into(), json!("difficulty"));
            m.insert("name".into(), json!(d.name.as_str()));
            if d.is_default {
                m.insert("default".into(), json!(true));
            }
            m.insert("bullet_speed".into(), json!(d.bullet_speed));
            m.insert("density".into(), json!(d.density));
            m.insert("enemy_health".into(), json!(d.enemy_health));
            m.insert("boss_health".into(), json!(d.boss_health));
            if let Some(v) = d.lives {
                m.insert("lives".into(), json!(v));
            }
            if let Some(v) = d.bombs {
                m.insert("bombs".into(), json!(v));
            }
            if let Some(v) = d.auto_fire {
                m.insert("auto_fire".into(), json!(v));
            }
            if let Some(v) = d.auto_bomb {
                m.insert("auto_bomb".into(), json!(v));
            }
            cmds_with_at.push(Value::Object(m));
        }
    }

    // 3. Player (at most one)
    let mut player_seen = false;
    for node in project.nodes.values() {
        if let NodeKind::Player(p) = &node.kind {
            if player_seen {
                node_errors.insert(node.id, "Only one Player node is allowed".into());
                continue;
            }
            player_seen = true;
            cmds_with_at.push(json!({
                "at": format!("node:{}", node.id),
                "op": "player",
                "lives": p.lives,
                "bombs": p.bombs,
                "speed": p.speed,
                "focus_speed": p.focus_speed,
                "hitbox": p.hitbox,
                "graze_radius": p.graze_radius,
                "spawn_x": p.spawn_x,
                "spawn_y": p.spawn_y,
                "shot_interval": p.shot_interval,
                "protection": p.protection,
                "auto_fire": p.auto_fire,
                "auto_bomb": p.auto_bomb,
                "bomb_ticks": p.bomb_ticks,
                "bomb_clear": p.bomb_clear,
                "bomb_damage": p.bomb_damage,
                "graze_points": p.graze_points,
            }));
        }
    }

    // 4. Weapons, Abilities, Reactions
    for node in project.nodes.values() {
        match &node.kind {
            NodeKind::Weapon(w) => {
                let mut m = Map::new();
                m.insert("at".into(), json!(format!("node:{}", node.id)));
                m.insert("op".into(), json!("weapon"));
                m.insert("x".into(), json!(w.x));
                m.insert("y".into(), json!(w.y));
                m.insert("angle".into(), json!(w.angle));
                m.insert("focus_x".into(), json!(w.focus_x));
                m.insert("focus_angle".into(), json!(w.focus_angle));
                m.insert("speed".into(), json!(w.speed));
                m.insert("radius".into(), json!(w.radius));
                if w.option {
                    m.insert("option".into(), json!(true));
                }
                if let Some(f) = w.focused_only {
                    m.insert("focused".into(), json!(f));
                }
                if w.items > 0 {
                    m.insert("items".into(), json!(w.items));
                }
                cmds_with_at.push(Value::Object(m));
            }
            NodeKind::Ability(a) => {
                cmds_with_at.push(json!({
                    "at": format!("node:{}", node.id),
                    "op": "ability",
                    "name": a.name,
                    "key": a.key.as_str(),
                    "duration": a.duration,
                    "invincible": a.invincible,
                    "fire_rate": a.fire_rate,
                    "charges": a.charges,
                    "recharge_grazes": a.recharge_grazes,
                    "clear": a.clear,
                    "effect": if a.halo { "halo" } else { "none" },
                }));
            }
            NodeKind::Reaction(r) => {
                let mut m = Map::new();
                m.insert("at".into(), json!(format!("node:{}", node.id)));
                m.insert("op".into(), json!("reaction"));
                m.insert("event".into(), json!(r.event.as_str()));
                if r.every > 1 {
                    m.insert("every".into(), json!(r.every));
                }
                if r.points > 0 {
                    m.insert("points".into(), json!(r.points));
                }
                if r.bombs > 0 {
                    m.insert("bombs".into(), json!(r.bombs));
                }
                if r.lives > 0 {
                    m.insert("lives".into(), json!(r.lives));
                }
                if r.shield > 0 {
                    m.insert("shield".into(), json!(r.shield));
                }
                if r.cancel {
                    m.insert("cancel".into(), json!(true));
                }
                cmds_with_at.push(Value::Object(m));
            }
            _ => {}
        }
    }

    // 5. Enemies
    for node in project.nodes.values() {
        if let NodeKind::Enemy(e) = &node.kind {
            enemy_name_nodes.insert(e.name.clone(), node.id);
            let pat = resolve_pattern_name(project, node.id, 0, &e.fallback_pattern);
            let mut m = Map::new();
            m.insert("at".into(), json!(format!("node:{}", node.id)));
            m.insert("op".into(), json!("enemy"));
            m.insert("name".into(), json!(e.name));
            m.insert("health".into(), json!(e.health));
            m.insert("radius".into(), json!(e.radius));
            m.insert("score".into(), json!(e.score));
            m.insert("drops".into(), json!(e.drops));
            if !pat.trim().is_empty() {
                m.insert("pattern".into(), json!(pat));
            }
            cmds_with_at.push(Value::Object(m));
        }
    }

    // 6. Patterns (also validate each individually for immediate stats & per-pattern errors)
    for node in project.nodes.values() {
        if let NodeKind::Pattern(p) = &node.kind {
            pattern_name_nodes.insert(p.name.clone(), node.id);
            let (chain, cycle_err) = collect_pattern_chain(project, node.id);
            if let Some(err) = cycle_err {
                node_errors.insert(node.id, err.clone());
                pattern_stats.insert(
                    node.id,
                    PatternStats {
                        error: Some(err),
                        ..Default::default()
                    },
                );
                continue;
            }
            match compile_single_pattern(project, node.id, Difficulty::Normal) {
                Ok((_, _, stats)) => {
                    pattern_stats.insert(node.id, stats);
                }
                Err(err) => {
                    let msg = format!("{err:#}");
                    let target_id = parse_step_index_from_error(&msg)
                        .and_then(|idx| chain.get(idx).map(|(sid, _)| *sid))
                        .or_else(|| parse_node_id_from_error(&msg))
                        .unwrap_or(node.id);
                    node_errors.insert(target_id, msg.clone());
                    pattern_stats.insert(
                        node.id,
                        PatternStats {
                            error: Some(msg),
                            ..Default::default()
                        },
                    );
                }
            }
            cmds_with_at.push(json!({
                "at": format!("node:{}", node.id),
                "op": "pattern",
                "name": p.name,
            }));
            for (step_id, tr_id) in chain {
                match &project.nodes[&step_id].kind {
                    NodeKind::Volley(v) => {
                        let tr = tr_id.and_then(|id| match &project.nodes[&id].kind {
                            NodeKind::Transform(t) => Some(t),
                            _ => None,
                        });
                        cmds_with_at.push(volley_to_json(v, tr, true, Some(step_id)));
                    }
                    NodeKind::Glide(g) => {
                        cmds_with_at.push(glide_to_json(g, Some(step_id)));
                    }
                    _ => {}
                }
            }
        }
    }

    // 7. Stages (ordered by `StageData::order`, then `NodeId`)
    let mut stage_roots: Vec<(u16, NodeId)> = project
        .nodes
        .values()
        .filter_map(|n| match &n.kind {
            NodeKind::Stage(s) => Some((s.order, n.id)),
            _ => None,
        })
        .collect();
    stage_roots.sort_by_key(|&(ord, id)| (ord, id));

    for (stage_idx, (_, root_id)) in stage_roots.iter().enumerate() {
        let NodeKind::Stage(s) = &project.nodes[root_id].kind else {
            continue;
        };
        let mut st_map = Map::new();
        st_map.insert("at".into(), json!(format!("node:{root_id}")));
        st_map.insert("op".into(), json!("stage"));
        st_map.insert("title".into(), json!(s.title));
        if !s.subtitle.is_empty() {
            st_map.insert("subtitle".into(), json!(s.subtitle));
        }
        cmds_with_at.push(Value::Object(st_map));

        // Event 0 in `StageDef::timeline` is always `(0, StageEvent::Title)`.
        let mut event_nodes: Vec<Option<NodeId>> = vec![Some(*root_id)];
        let mut visited = BTreeSet::new();
        visited.insert(*root_id);
        let mut cur = project.outgoing(*root_id, 0).first().copied();
        let mut ended = false;

        while let Some(step_id) = cur {
            if !visited.insert(step_id) {
                node_errors.insert(step_id, "Stage flow contains a cycle".into());
                break;
            }
            let Some(node) = project.nodes.get(&step_id) else {
                break;
            };
            if node.delay_before > 0 {
                cmds_with_at.push(json!({
                    "at": format!("node:{step_id}"),
                    "op": "wait",
                    "ticks": node.delay_before,
                }));
            }
            match &node.kind {
                NodeKind::Wait(w) => {
                    cmds_with_at.push(json!({
                        "at": format!("node:{step_id}"),
                        "op": "wait",
                        "ticks": w.ticks,
                    }));
                }
                NodeKind::Clear => {
                    cmds_with_at.push(json!({
                        "at": format!("node:{step_id}"),
                        "op": "clear",
                    }));
                    event_nodes.push(Some(step_id));
                }
                NodeKind::Music(m) => {
                    let mut obj = Map::new();
                    obj.insert("at".into(), json!(format!("node:{step_id}")));
                    obj.insert("op".into(), json!("music"));
                    if let Some(f) = m.file.as_deref().filter(|s| !s.trim().is_empty()) {
                        obj.insert("file".into(), json!(f));
                    }
                    cmds_with_at.push(Value::Object(obj));
                    event_nodes.push(Some(step_id));
                }
                NodeKind::Dialogue(d) => {
                    if d.lines.is_empty() {
                        node_errors.insert(step_id, "Dialogue needs at least one line".into());
                    } else {
                        for line in &d.lines {
                            let mut obj = Map::new();
                            obj.insert("at".into(), json!(format!("node:{step_id}")));
                            obj.insert("op".into(), json!("say"));
                            obj.insert("speaker".into(), json!(line.speaker));
                            obj.insert("text".into(), json!(line.text));
                            obj.insert(
                                "side".into(),
                                json!(match line.side {
                                    SideKind::Left => "left",
                                    SideKind::Right => "right",
                                }),
                            );
                            if !line.portrait.trim().is_empty() {
                                obj.insert("portrait".into(), json!(line.portrait));
                            }
                            if line.speed != 30 {
                                obj.insert("speed".into(), json!(line.speed));
                            }
                            cmds_with_at.push(Value::Object(obj));
                        }
                        event_nodes.push(Some(step_id));
                    }
                }
                NodeKind::Wave(w) => {
                    let kind = resolve_enemy_name(project, step_id, &w.fallback_enemy);
                    let pat_override = resolve_pattern_name(
                        project,
                        step_id,
                        2,
                        w.fallback_pattern.as_deref().unwrap_or(""),
                    );
                    for (sx, sy, tx, ty, wait_after) in expand_wave_formation(w) {
                        let mut obj = Map::new();
                        obj.insert("at".into(), json!(format!("node:{step_id}")));
                        obj.insert("op".into(), json!("wave"));
                        obj.insert("kind".into(), json!(kind));
                        if !pat_override.trim().is_empty() {
                            obj.insert("pattern".into(), json!(pat_override));
                        }
                        obj.insert("x".into(), json!(sx));
                        obj.insert("y".into(), json!(sy));
                        obj.insert("to_x".into(), json!(tx));
                        obj.insert("to_y".into(), json!(ty));
                        obj.insert("travel".into(), json!(w.travel));
                        obj.insert("hold".into(), json!(w.hold));
                        obj.insert("vx".into(), json!(w.vx));
                        obj.insert("vy".into(), json!(w.vy));
                        obj.insert("fire_delay".into(), json!(w.fire_delay));
                        cmds_with_at.push(Value::Object(obj));
                        event_nodes.push(Some(step_id));
                        if wait_after > 0 {
                            cmds_with_at.push(json!({
                                "at": format!("node:{step_id}"),
                                "op": "wait",
                                "ticks": wait_after,
                            }));
                        }
                    }
                }
                NodeKind::Boss(b) => {
                    boss_name_nodes.insert((stage_idx, b.name.clone()), step_id);
                    let mut obj = Map::new();
                    obj.insert("at".into(), json!(format!("node:{step_id}")));
                    obj.insert("op".into(), json!("boss"));
                    obj.insert("name".into(), json!(b.name));
                    if !b.title.is_empty() {
                        obj.insert("title".into(), json!(b.title));
                    }
                    obj.insert("x".into(), json!(b.x));
                    obj.insert("y".into(), json!(b.y));
                    obj.insert("radius".into(), json!(b.radius));
                    cmds_with_at.push(Value::Object(obj));

                    // Traverse PhaseFlow chain off Boss output slot 1
                    let mut p_visited = BTreeSet::new();
                    let mut p_cur = project.outgoing(step_id, 1).first().copied();
                    let mut phase_idx = 0usize;
                    while let Some(pid) = p_cur {
                        if !p_visited.insert(pid) {
                            node_errors.insert(pid, "Boss phase chain contains a cycle".into());
                            break;
                        }
                        if let Some(pnode) = project.nodes.get(&pid)
                            && let NodeKind::BossPhase(ph) = &pnode.kind
                        {
                            let pat = resolve_pattern_name(project, pid, 1, &ph.fallback_pattern);
                            let mut pm = Map::new();
                            pm.insert("at".into(), json!(format!("node:{pid}")));
                            pm.insert("op".into(), json!("phase"));
                            if let Some(name) = ph.name.as_deref().filter(|s| !s.trim().is_empty()) {
                                pm.insert("name".into(), json!(name));
                            }
                            pm.insert("health".into(), json!(ph.health));
                            pm.insert("seconds".into(), json!(ph.seconds));
                            pm.insert("pattern".into(), json!(pat));
                            pm.insert("bonus".into(), json!(ph.bonus));
                            match ph.movement {
                                BossMovementKind::Still => {}
                                BossMovementKind::Sway { amplitude, period } => {
                                    pm.insert("sway".into(), json!(amplitude));
                                    pm.insert("period".into(), json!(period));
                                }
                                BossMovementKind::Wander { interval } => {
                                    pm.insert("wander".into(), json!(interval));
                                }
                            }
                            if ph.survival {
                                pm.insert("survival".into(), json!(true));
                            }
                            if ph.no_bomb {
                                pm.insert("no_bomb".into(), json!(true));
                            }
                            cmds_with_at.push(Value::Object(pm));
                            boss_phase_nodes.insert((stage_idx, b.name.clone(), phase_idx), pid);
                            phase_idx += 1;
                            p_cur = project.outgoing(pid, 0).first().copied();
                        } else {
                            break;
                        }
                    }
                    event_nodes.push(Some(step_id));
                }
                NodeKind::StageEnd => {
                    cmds_with_at.push(json!({
                        "at": format!("node:{step_id}"),
                        "op": "end",
                    }));
                    event_nodes.push(Some(step_id));
                    ended = true;
                    break;
                }
                _ => break,
            }
            cur = project.outgoing(step_id, 0).first().copied();
        }

        if !ended {
            cmds_with_at.push(json!({
                "at": format!("node:{root_id}"),
                "op": "end",
            }));
            event_nodes.push(None);
        }
        stage_event_nodes.push(event_nodes);
    }

    let raw_json_with_at = serde_json::to_string(&cmds_with_at).unwrap_or_else(|_| "[]".into());
    // Strip "at" metadata for clean portable export JSON
    let clean_cmds: Vec<Value> = cmds_with_at
        .into_iter()
        .map(|mut v| {
            if let Some(o) = v.as_object_mut() {
                o.remove("at");
            }
            v
        })
        .collect();
    let campaign_json = serde_json::to_string_pretty(&clean_cmds).unwrap_or_else(|_| "[]".into());
    let lua_source = export_lua(project);

    let campaign = match Campaign::with_libraries(
        &raw_json_with_at,
        base_pattern_library,
        BUILTIN_ENEMIES,
        Layer(1),
    ) {
        Ok(c) => Some(c),
        Err(err) => {
            let msg = format!("{err:#}");
            if node_errors.is_empty() {
                if let Some(bad_id) = parse_node_id_from_error(&msg) {
                    node_errors.entry(bad_id).or_insert(msg);
                } else {
                    global_errors.push(msg);
                }
            }
            None
        }
    };

    CompileReport {
        campaign,
        campaign_json,
        lua_source,
        node_errors,
        global_errors,
        pattern_stats,
        stage_event_nodes,
        boss_phase_nodes,
        boss_name_nodes,
        enemy_name_nodes,
        pattern_name_nodes,
    }
}

fn lua_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Export the full diagram to clean, readable, runnable `danmaku-engine` Lua.
pub fn export_lua(project: &DiagramProject) -> String {
    let mut out = String::new();
    out.push_str("-- Generated by Danmaku Studio (egui visual diagram editor)\n");
    out.push_str("-- Run with: danmaku run <folder>   |   Check with: danmaku check <folder>\n\n");

    // 0. Assets, Backgrounds, Sprites & Animations
    if let Some(folder) = project.assets.art_folder.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!("assets({})\n\n", lua_quote(folder)));
    }
    if !project.assets.backgrounds.is_empty() || !project.assets.sprites.is_empty() {
        for bg in &project.assets.backgrounds {
            if bg.file.trim().is_empty() {
                continue;
            }
            if bg.columns > 1 {
                out.push_str(&format!(
                    "background {{ stage = {}, file = {}, column = {}, columns = {} }}\n",
                    bg.stage,
                    lua_quote(&bg.file),
                    bg.column.clamp(1, bg.columns),
                    bg.columns
                ));
            } else if bg.stage == 0 {
                out.push_str(&format!("background(\"title\", {})\n", lua_quote(&bg.file)));
            } else {
                out.push_str(&format!("background({}, {})\n", bg.stage, lua_quote(&bg.file)));
            }
        }
        for sp in &project.assets.sprites {
            if sp.name.trim().is_empty() || sp.file.trim().is_empty() {
                continue;
            }
            let filter_opt = if sp.pixel_art { ", filter = \"nearest\"" } else { "" };
            if sp.frame_rects.len() >= 2 {
                let frames_lua: Vec<String> = sp
                    .frame_rects
                    .iter()
                    .map(|[x, y, w, h]| {
                        format!(
                            "{{ file = {}, x = {x}, y = {y}, w = {w}, h = {h}, pixels = {}{filter_opt} }}",
                            lua_quote(&sp.file),
                            sp.pixels.clamp(1, 256)
                        )
                    })
                    .collect();
                out.push_str(&format!(
                    "animation({}, {}, {{ {} }})\n",
                    lua_quote(&sp.name),
                    sp.ticks.max(1),
                    frames_lua.join(", ")
                ));
            } else if sp.frames >= 2 {
                out.push_str(&format!(
                    "animation({}, {}, {{ frames = {}, rows = {}, row = {}, ticks = {}, pixels = {}{filter_opt} }})\n",
                    lua_quote(&sp.name),
                    lua_quote(&sp.file),
                    sp.frames,
                    sp.rows.max(1),
                    sp.row.clamp(1, sp.rows.max(1)),
                    sp.ticks.max(1),
                    sp.pixels.clamp(1, 256)
                ));
            } else if let Some([x, y, w, h]) = sp.custom_rect.or_else(|| sp.frame_rects.first().copied()) {
                out.push_str(&format!(
                    "sprite({}, {{ file = {}, x = {x}, y = {y}, w = {w}, h = {h}, pixels = {}{filter_opt} }})\n",
                    lua_quote(&sp.name),
                    lua_quote(&sp.file),
                    sp.pixels.clamp(1, 256)
                ));
            } else {
                out.push_str(&format!(
                    "sprite({}, {}, {{ pixels = {}{filter_opt} }})\n",
                    lua_quote(&sp.name),
                    lua_quote(&sp.file),
                    sp.pixels.clamp(1, 256)
                ));
            }
        }
        out.push('\n');
    }

    // 1. Game + Effects + UI
    for node in project.nodes.values() {
        if let NodeKind::Game(g) = &node.kind {
            let mut fields = vec![format!("title = {}", lua_quote(&g.title))];
            if !g.subtitle.is_empty() {
                fields.push(format!("subtitle = {}", lua_quote(&g.subtitle)));
            }
            if !g.hero.is_empty() {
                fields.push(format!("hero = {}", lua_quote(&g.hero)));
            }
            if !g.theme.is_empty() {
                fields.push(format!("theme = {}", lua_quote(&g.theme)));
            }
            out.push_str(&format!("game {{ {} }}\n", fields.join(", ")));
            out.push_str(&format!(
                "effects {{ attack = {}, bomb = {}, duration = {} }}\n",
                lua_quote(g.attack_fx.as_str()),
                lua_quote(g.bomb_fx.as_str()),
                g.fx_duration.clamp(1, 600)
            ));
            let mut ui_f = Vec::new();
            if let Some(sides) = g.ui_sides {
                ui_f.push(format!("sides = {sides}"));
            }
            if g.ui_numbers {
                ui_f.push("numbers = true".into());
            }
            if g.ui_items {
                ui_f.push("items = true".into());
            }
            if g.ui_bonus {
                ui_f.push("bonus = true".into());
            }
            if !ui_f.is_empty() {
                out.push_str(&format!("ui {{ {} }}\n", ui_f.join(", ")));
            }
            out.push('\n');
            break;
        }
    }

    // 2. Difficulties
    for node in project.nodes.values() {
        if let NodeKind::Difficulty(d) = &node.kind {
            let mut f = vec![
                format!("bullet_speed = {}", d.bullet_speed),
                format!("density = {}", d.density),
                format!("enemy_health = {}", d.enemy_health),
                format!("boss_health = {}", d.boss_health),
            ];
            if d.is_default {
                f.insert(0, "default = true".into());
            }
            if let Some(v) = d.lives {
                f.push(format!("lives = {v}"));
            }
            if let Some(v) = d.bombs {
                f.push(format!("bombs = {v}"));
            }
            if let Some(v) = d.auto_fire {
                f.push(format!("auto_fire = {v}"));
            }
            if let Some(v) = d.auto_bomb {
                f.push(format!("auto_bomb = {v}"));
            }
            out.push_str(&format!(
                "difficulty({}, {{ {} }})\n",
                lua_quote(d.name.as_str()),
                f.join(", ")
            ));
        }
    }

    // 3. Player
    for node in project.nodes.values() {
        if let NodeKind::Player(p) = &node.kind {
            out.push_str(&format!(
                "player {{\n    lives = {}, bombs = {}, speed = {}, focus_speed = {}, hitbox = {}, graze_radius = {},\n    spawn_x = {}, spawn_y = {}, shot_interval = {}, protection = {},\n    auto_fire = {}, auto_bomb = {}, bomb_ticks = {}, bomb_clear = {}, bomb_damage = {}, graze_points = {}\n}}\n\n",
                p.lives, p.bombs, p.speed, p.focus_speed, p.hitbox, p.graze_radius,
                p.spawn_x, p.spawn_y, p.shot_interval, p.protection,
                p.auto_fire, p.auto_bomb, p.bomb_ticks, p.bomb_clear, p.bomb_damage, p.graze_points
            ));
            break;
        }
    }

    // 4. Weapons, Abilities, Reactions
    for node in project.nodes.values() {
        if let NodeKind::Weapon(w) = &node.kind {
            let mut f = vec![
                format!("x = {}", w.x),
                format!("y = {}", w.y),
                format!("angle = {}", w.angle),
                format!("focus_x = {}", w.focus_x),
                format!("focus_angle = {}", w.focus_angle),
                format!("speed = {}", w.speed),
                format!("radius = {}", w.radius),
            ];
            if w.option {
                f.push("option = true".into());
            }
            if let Some(foc) = w.focused_only {
                f.push(format!("focused = {foc}"));
            }
            if w.items > 0 {
                f.push(format!("items = {}", w.items));
            }
            out.push_str(&format!("weapon {{ {} }}\n", f.join(", ")));
        }
    }
    for node in project.nodes.values() {
        if let NodeKind::Ability(a) = &node.kind {
            out.push_str(&format!(
                "ability {{ name = {}, key = {}, duration = {:.3}, invincible = {}, fire_rate = {:.2}, charges = {}, recharge_grazes = {}, clear = {}, effect = {} }}\n",
                lua_quote(&a.name),
                lua_quote(a.key.as_str()),
                a.duration as f64 / 120.0,
                a.invincible,
                a.fire_rate as f64 / 100.0,
                a.charges,
                a.recharge_grazes,
                a.clear,
                lua_quote(if a.halo { "halo" } else { "none" })
            ));
        }
    }
    for node in project.nodes.values() {
        if let NodeKind::Reaction(r) = &node.kind {
            let mut f = Vec::new();
            if r.every > 1 {
                f.push(format!("every = {}", r.every));
            }
            if r.points > 0 {
                f.push(format!("points = {}", r.points));
            }
            if r.bombs > 0 {
                f.push(format!("bombs = {}", r.bombs));
            }
            if r.lives > 0 {
                f.push(format!("lives = {}", r.lives));
            }
            if r.shield > 0 {
                f.push(format!("shield = {}", r.shield));
            }
            if r.cancel {
                f.push("cancel = true".into());
            }
            out.push_str(&format!(
                "on({}, {{ {} }})\n",
                lua_quote(r.event.as_str()),
                f.join(", ")
            ));
        }
    }
    out.push('\n');

    // 5. Enemies
    for node in project.nodes.values() {
        if let NodeKind::Enemy(e) = &node.kind {
            let pat = resolve_pattern_name(project, node.id, 0, &e.fallback_pattern);
            let mut f = vec![
                format!("health = {}", e.health),
                format!("radius = {}", e.radius),
                format!("score = {}", e.score),
                format!("drops = {}", e.drops),
            ];
            if !pat.trim().is_empty() {
                f.push(format!("pattern = {}", lua_quote(&pat)));
            }
            out.push_str(&format!(
                "enemy({}, {{ {} }})\n",
                lua_quote(&e.name),
                f.join(", ")
            ));
        }
    }
    out.push('\n');

    // 6. Patterns
    for node in project.nodes.values() {
        if let NodeKind::Pattern(p) = &node.kind {
            let (chain, _) = collect_pattern_chain(project, node.id);
            out.push_str(&format!("pattern({}, function()\n", lua_quote(&p.name)));
            for (step_id, tr_id) in chain {
                match &project.nodes[&step_id].kind {
                    NodeKind::Volley(v) => {
                        let mut f = vec![
                            format!("count = {}", v.count),
                            format!("speed = {}", v.speed),
                            format!("sprite = {}", lua_quote(sprite_name(v.sprite))),
                        ];
                        if v.wait > 0 {
                            f.push(format!("wait = {}", v.wait));
                        }
                        if v.repeat > 1 {
                            f.push(format!("repeats = {}", v.repeat));
                        }
                        if v.turn != 0 {
                            f.push(format!("turn = {}", v.turn));
                        }
                        if v.aimed {
                            f.push("aimed = true".into());
                            if v.angle != 0 {
                                f.push(format!("angle = {}", v.angle));
                            }
                        } else if v.angle != 90 {
                            f.push(format!("angle = {}", v.angle));
                        }
                        if matches!(v.shape, ShapeKind::Fan) {
                            f.push(format!("spread = {}", v.spread));
                        }
                        if v.curve != 0 {
                            f.push(format!("curve = {}", v.curve));
                        }
                        if v.acceleration != 0 {
                            f.push(format!("acceleration = {}", v.acceleration));
                        }
                        if v.radius != 6 {
                            f.push(format!("radius = {}", v.radius));
                        }
                        if !matches!(v.shape, ShapeKind::Rain) {
                            if v.x != 0 {
                                f.push(format!("x = {}", v.x));
                            }
                            if v.y != 0 {
                                f.push(format!("y = {}", v.y));
                            }
                        }
                        if matches!(v.shape, ShapeKind::Line) {
                            f.push(format!("dx = {}", v.dx));
                            f.push(format!("dy = {}", v.dy));
                        }
                        if matches!(v.shape, ShapeKind::Circle | ShapeKind::Square) {
                            f.push(format!("size = {}", v.size));
                        }
                        if v.gravity_x != 0 {
                            f.push(format!("gravity_x = {}", v.gravity_x));
                        }
                        if v.gravity_y != 0 {
                            f.push(format!("gravity_y = {}", v.gravity_y));
                        }
                        if v.lifetime != 0 {
                            f.push(format!("lifetime = {}", v.lifetime));
                        }
                        if v.jitter != 0 {
                            f.push(format!("jitter = {}", v.jitter));
                        }
                        if let Some(tid) = tr_id
                            && let NodeKind::Transform(t) = &project.nodes[&tid].kind
                        {
                            let mut tf = vec![
                                format!("time = {:.4}", t.after as f64 / 120.0),
                                format!("split = {}", t.split),
                                format!("spread = {}", t.then_spread),
                            ];
                            if let Some(sp) = t.then_speed {
                                tf.push(format!("speed = {sp}"));
                            }
                            if t.then_aimed {
                                tf.push("aimed = true".into());
                            }
                            if t.then_turn != 0 {
                                tf.push(format!("turn = {}", t.then_turn));
                            }
                            if let Some(sp) = t.then_sprite {
                                tf.push(format!("sprite = {}", lua_quote(sprite_name(sp))));
                            }
                            f.push(format!("after = {{ {} }}", tf.join(", ")));
                        }
                        out.push_str(&format!("    {} {{ {} }}\n", v.shape.as_str(), f.join(", ")));
                    }
                    NodeKind::Glide(g) => {
                        let mut f = vec![
                            format!("time = {:.4}", g.time.max(1) as f64 / 120.0),
                            format!("ease = {}", lua_quote(g.ease.as_str())),
                        ];
                        if let Some(x) = g.x {
                            f.push(format!("x = {x}"));
                        }
                        if let Some(y) = g.y {
                            f.push(format!("y = {y}"));
                        }
                        out.push_str(&format!("    move {{ {} }}\n", f.join(", ")));
                        if g.wait > 0 {
                            out.push_str(&format!("    wait_ticks({})\n", g.wait));
                        }
                    }
                    _ => {}
                }
            }
            out.push_str("end)\n\n");
        }
    }

    // 7. Stages
    let mut stage_roots: Vec<(u16, NodeId)> = project
        .nodes
        .values()
        .filter_map(|n| match &n.kind {
            NodeKind::Stage(s) => Some((s.order, n.id)),
            _ => None,
        })
        .collect();
    stage_roots.sort_by_key(|&(ord, id)| (ord, id));

    for (_, root_id) in stage_roots {
        let NodeKind::Stage(s) = &project.nodes[&root_id].kind else {
            continue;
        };
        if s.subtitle.is_empty() {
            out.push_str(&format!("stage({}, function()\n", lua_quote(&s.title)));
        } else {
            out.push_str(&format!(
                "stage({}, {{ subtitle = {} }}, function()\n",
                lua_quote(&s.title),
                lua_quote(&s.subtitle)
            ));
        }

        let mut visited = BTreeSet::new();
        visited.insert(root_id);
        let mut cur = project.outgoing(root_id, 0).first().copied();
        let mut ended = false;
        while let Some(step_id) = cur {
            if !visited.insert(step_id) {
                break;
            }
            let node = &project.nodes[&step_id];
            if node.delay_before > 0 {
                out.push_str(&format!("    wait_ticks({})\n", node.delay_before));
            }
            match &node.kind {
                NodeKind::Wait(w) => {
                    out.push_str(&format!("    wait_ticks({})\n", w.ticks));
                }
                NodeKind::Clear => {
                    out.push_str("    wait_clear()\n");
                }
                NodeKind::Music(m) => match m.file.as_deref().filter(|s| !s.trim().is_empty()) {
                    Some(f) => out.push_str(&format!("    music({})\n", lua_quote(f))),
                    None => out.push_str("    music()\n"),
                },
                NodeKind::Dialogue(d) => {
                    for line in &d.lines {
                        let side = match line.side {
                            SideKind::Left => "left",
                            SideKind::Right => "right",
                        };
                        let mut opt = vec![
                            format!("side = {}", lua_quote(side)),
                            format!("speed = {}", line.speed),
                        ];
                        if !line.portrait.trim().is_empty() {
                            opt.push(format!("portrait = {}", lua_quote(&line.portrait)));
                        }
                        out.push_str(&format!(
                            "    say({}, {}, {{ {} }})\n",
                            lua_quote(&line.speaker),
                            lua_quote(&line.text),
                            opt.join(", ")
                        ));
                    }
                }
                NodeKind::Wave(w) => {
                    let kind = resolve_enemy_name(project, step_id, &w.fallback_enemy);
                    let pat_override = resolve_pattern_name(
                        project,
                        step_id,
                        2,
                        w.fallback_pattern.as_deref().unwrap_or(""),
                    );
                    for (sx, sy, tx, ty, wait_after) in expand_wave_formation(w) {
                        let mut f = vec![
                            format!("x = {sx}"),
                            format!("y = {sy}"),
                            format!("to_x = {tx}"),
                            format!("to_y = {ty}"),
                            format!("travel = {}", w.travel),
                            format!("hold = {}", w.hold),
                            format!("vx = {}", w.vx),
                            format!("vy = {}", w.vy),
                            format!("fire_delay = {}", w.fire_delay),
                        ];
                        if !pat_override.trim().is_empty() {
                            f.push(format!("pattern = {}", lua_quote(&pat_override)));
                        }
                        out.push_str(&format!(
                            "    wave({}, {{ {} }})\n",
                            lua_quote(&kind),
                            f.join(", ")
                        ));
                        if wait_after > 0 {
                            out.push_str(&format!("    wait_ticks({wait_after})\n"));
                        }
                    }
                }
                NodeKind::Boss(b) => {
                    out.push_str("    boss {\n");
                    out.push_str(&format!("        name = {},\n", lua_quote(&b.name)));
                    if !b.title.is_empty() {
                        out.push_str(&format!("        title = {},\n", lua_quote(&b.title)));
                    }
                    out.push_str(&format!(
                        "        x = {}, y = {}, radius = {},\n",
                        b.x, b.y, b.radius
                    ));
                    out.push_str("        phases = {\n");
                    let mut p_visited = BTreeSet::new();
                    let mut p_cur = project.outgoing(step_id, 1).first().copied();
                    while let Some(pid) = p_cur {
                        if !p_visited.insert(pid) {
                            break;
                        }
                        if let NodeKind::BossPhase(ph) = &project.nodes[&pid].kind {
                            let pat = resolve_pattern_name(project, pid, 1, &ph.fallback_pattern);
                            let mut pf = Vec::new();
                            if let Some(name) = ph.name.as_deref().filter(|s| !s.trim().is_empty()) {
                                pf.push(format!("name = {}", lua_quote(name)));
                            }
                            pf.push(format!("pattern = {}", lua_quote(&pat)));
                            pf.push(format!("health = {}", ph.health));
                            pf.push(format!("seconds = {}", ph.seconds));
                            pf.push(format!("bonus = {}", ph.bonus));
                            match ph.movement {
                                BossMovementKind::Still => {}
                                BossMovementKind::Sway { amplitude, period } => {
                                    pf.push(format!("sway = {amplitude}"));
                                    pf.push(format!("period = {period}"));
                                }
                                BossMovementKind::Wander { interval } => {
                                    pf.push(format!("wander = {interval}"));
                                }
                            }
                            if ph.survival {
                                pf.push("survival = true".into());
                            }
                            if ph.no_bomb {
                                pf.push("no_bomb = true".into());
                            }
                            out.push_str(&format!("            {{ {} }},\n", pf.join(", ")));
                            p_cur = project.outgoing(pid, 0).first().copied();
                        } else {
                            break;
                        }
                    }
                    out.push_str("        },\n    }\n");
                }
                NodeKind::StageEnd => {
                    out.push_str("    stage_clear()\n");
                    ended = true;
                    break;
                }
                _ => break,
            }
            cur = project.outgoing(step_id, 0).first().copied();
        }
        if !ended {
            out.push_str("    stage_clear()\n");
        }
        out.push_str("end)\n\n");
    }

    out
}

// ---------------------------------------------------------------------------
// Importers (standalone pattern JSON & full campaign JSON -> DiagramProject)
// ---------------------------------------------------------------------------

fn parse_shape(s: &str) -> ShapeKind {
    match s {
        "fan" => ShapeKind::Fan,
        "rain" => ShapeKind::Rain,
        "line" => ShapeKind::Line,
        "circle" => ShapeKind::Circle,
        "square" => ShapeKind::Square,
        _ => ShapeKind::Ring,
    }
}

fn parse_ease(s: &str) -> EaseKind {
    match s {
        "linear" => EaseKind::Linear,
        "in" => EaseKind::In,
        "out" => EaseKind::Out,
        _ => EaseKind::Smooth,
    }
}

fn volley_from_value(obj: &Map<String, Value>) -> (VolleyData, Option<TransformData>) {
    let aimed = obj.get("aimed").and_then(Value::as_bool).unwrap_or(false);
    let v = VolleyData {
        shape: parse_shape(obj.get("shape").and_then(Value::as_str).unwrap_or("ring")),
        count: obj.get("count").and_then(Value::as_u64).unwrap_or(8) as u16,
        wait: obj.get("wait").and_then(Value::as_u64).unwrap_or(18) as u16,
        repeat: obj.get("repeat").and_then(Value::as_u64).unwrap_or(1) as u16,
        turn: obj.get("turn").and_then(Value::as_i64).unwrap_or(0) as i16,
        angle: obj
            .get("angle")
            .and_then(Value::as_i64)
            .unwrap_or(if aimed { 0 } else { 90 }) as i16,
        aimed,
        spread: obj.get("spread").and_then(Value::as_u64).unwrap_or(45) as u16,
        speed: obj.get("speed").and_then(Value::as_u64).unwrap_or(120) as u16,
        curve: obj.get("curve").and_then(Value::as_i64).unwrap_or(0) as i16,
        acceleration: obj.get("acceleration").and_then(Value::as_i64).unwrap_or(0) as i16,
        radius: obj.get("radius").and_then(Value::as_u64).unwrap_or(6) as u8,
        sprite: obj.get("sprite").and_then(Value::as_u64).unwrap_or(0) as u16,
        x: obj.get("x").and_then(Value::as_i64).unwrap_or(0) as i16,
        y: obj.get("y").and_then(Value::as_i64).unwrap_or(0) as i16,
        dx: obj.get("dx").and_then(Value::as_i64).unwrap_or(24) as i16,
        dy: obj.get("dy").and_then(Value::as_i64).unwrap_or(0) as i16,
        size: obj.get("size").and_then(Value::as_u64).unwrap_or(48) as u16,
        gravity_x: obj.get("gravity_x").and_then(Value::as_i64).unwrap_or(0) as i16,
        gravity_y: obj.get("gravity_y").and_then(Value::as_i64).unwrap_or(0) as i16,
        lifetime: obj.get("lifetime").and_then(Value::as_u64).unwrap_or(0) as u16,
        jitter: obj.get("jitter").and_then(Value::as_u64).unwrap_or(0) as u16,
    };
    let tr = obj.get("after").and_then(Value::as_u64).map(|after| TransformData {
        after: after as u16,
        split: obj.get("split").and_then(Value::as_u64).unwrap_or(1) as u16,
        then_spread: obj.get("then_spread").and_then(Value::as_u64).unwrap_or(30) as u16,
        then_speed: obj.get("then_speed").and_then(Value::as_u64).map(|x| x as u16),
        then_aimed: obj.get("then_aimed").and_then(Value::as_bool).unwrap_or(false),
        then_turn: obj.get("then_turn").and_then(Value::as_i64).unwrap_or(0) as i16,
        then_sprite: obj.get("then_sprite").and_then(Value::as_u64).map(|x| x as u16),
    });
    (v, tr)
}

/// Import a standalone pattern JSON (e.g. `patterns/spiral.json`) into a ready-to-preview diagram.
pub fn import_pattern_json(name: &str, source: &str) -> Result<DiagramProject> {
    // Validate with the real engine first
    let mut lib = base_pattern_library(Difficulty::Normal);
    pattern_file::add(&mut lib, name, Layer(1), source)?;

    let rows: Vec<Value> = serde_json::from_str(source)?;
    let mut p = DiagramProject::empty();
    let game = p.add_node(
        [0.0, 0.0],
        NodeKind::Game(GameData {
            title: format!("Pattern: {name}"),
            subtitle: "Imported Pattern".into(),
            ..Default::default()
        }),
    );
    let player = p.add_node([0.0, 0.0], NodeKind::Player(PlayerData::default()));
    p.connect_raw(game, 0, player, 0);

    let pat = p.add_node([0.0, 0.0], NodeKind::Pattern(PatternData { name: name.into() }));
    let mut prev = pat;
    for row in rows {
        if let Some(obj) = row.as_object() {
            let (v, tr) = volley_from_value(obj);
            let vid = p.add_node([0.0, 0.0], NodeKind::Volley(v));
            p.connect_raw(prev, 0, vid, 0);
            if let Some(t) = tr {
                let tid = p.add_node([0.0, 0.0], NodeKind::Transform(t));
                p.connect_raw(vid, 1, tid, 0);
            }
            prev = vid;
        }
    }

    let stage = p.add_node(
        [0.0, 0.0],
        NodeKind::Stage(StageData {
            title: name.into(),
            subtitle: "Pattern Practice".into(),
            order: 1,
        }),
    );
    let boss = p.add_node([0.0, 0.0], NodeKind::Boss(BossData::default()));
    let phase = p.add_node(
        [0.0, 0.0],
        NodeKind::BossPhase(BossPhaseData {
            name: Some(name.into()),
            health: 2000,
            seconds: 60,
            movement: BossMovementKind::Still,
            fallback_pattern: name.into(),
            ..Default::default()
        }),
    );
    let end = p.add_node([0.0, 0.0], NodeKind::StageEnd);
    p.connect_raw(stage, 0, boss, 0);
    p.connect_raw(boss, 0, end, 0);
    p.connect_raw(boss, 1, phase, 0);
    p.connect_raw(pat, 1, phase, 1);

    p.auto_layout();
    Ok(p)
}

/// Import an engine campaign JSON (such as `scripts/first.json` or exported Lua) into a full diagram!
pub fn import_campaign_json(source: &str) -> Result<DiagramProject> {
    let rows: Vec<Value> = serde_json::from_str(source)?;
    let mut p = DiagramProject::empty();
    let mut game_id: Option<NodeId> = None;
    let mut pattern_ids: BTreeMap<String, NodeId> = BTreeMap::new();
    let mut enemy_ids: BTreeMap<String, NodeId> = BTreeMap::new();

    let mut cur_pat_tail: Option<NodeId> = None;
    let mut cur_stage_tail: Option<NodeId> = None;
    let mut cur_boss_phase_tail: Option<(NodeId, bool)> = None; // (node, is_boss_root)
    let mut pending_dialogue: Option<NodeId> = None;
    let mut pending_wait: u32 = 0;
    let mut stage_order = 0u16;
    let mut imported_clips: BTreeMap<String, (u16, u8)> = BTreeMap::new();
    let mut imported_sprites: BTreeMap<String, SpriteAsset> = BTreeMap::new();

    // Helper: collapse consecutive identical rotating ring shots (like Lua `for i = 0, 29`)?
    // Keeping exact steps ensures 100% fidelity, while grouping consecutive `say` into one Dialogue node.
    for row in rows {
        let Some(obj) = row.as_object() else { continue };
        let Some(op) = obj.get("op").and_then(Value::as_str) else {
            continue;
        };

        if op != "say" {
            pending_dialogue = None;
        }
        if op != "phase" {
            cur_boss_phase_tail = None;
        }

        match op {
            "background" => {
                let stage = obj.get("stage").and_then(Value::as_u64).unwrap_or(1) as u16;
                let file = obj.get("file").and_then(Value::as_str).unwrap_or("").to_owned();
                let column = obj.get("column").and_then(Value::as_u64).unwrap_or(1) as u8;
                let columns = obj.get("columns").and_then(Value::as_u64).unwrap_or(1) as u8;
                if !file.is_empty() {
                    p.assets.backgrounds.retain(|b| b.stage != stage);
                    p.assets.backgrounds.push(BackgroundAsset {
                        stage,
                        file,
                        column,
                        columns,
                    });
                }
            }
            "cast" => {
                let name = obj.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
                let portrait = obj.get("portrait").and_then(Value::as_str).unwrap_or("").to_owned();
                if !name.is_empty()
                    && !portrait.is_empty()
                    && !p.assets.cast.iter().any(|c| c.name == name)
                {
                    p.assets.cast.push(CastAsset { name, portrait });
                }
            }
            "clip" => {
                let name = obj.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
                let ticks = obj.get("ticks").and_then(Value::as_u64).unwrap_or(10) as u16;
                let count = obj.get("count").and_then(Value::as_u64).unwrap_or(2) as u8;
                if !name.is_empty() {
                    imported_clips.insert(name, (ticks, count));
                }
            }
            "sprite" => {
                let raw_name = obj.get("name").and_then(Value::as_str).unwrap_or("");
                let file = obj.get("file").and_then(Value::as_str).unwrap_or("").to_owned();
                let x = obj.get("x").and_then(Value::as_u64).unwrap_or(0) as u16;
                let y = obj.get("y").and_then(Value::as_u64).unwrap_or(0) as u16;
                let w = obj.get("w").and_then(Value::as_u64).unwrap_or(48) as u16;
                let h = obj.get("h").and_then(Value::as_u64).unwrap_or(48) as u16;
                let pixels = obj.get("pixels").and_then(Value::as_u64).unwrap_or(48) as u16;
                let pixel_art = obj.get("filter").and_then(Value::as_str) == Some("nearest");
                if !raw_name.is_empty() && !file.is_empty() {
                    let base = raw_name.split('#').next().unwrap_or(raw_name).to_owned();
                    let entry = imported_sprites.entry(base.clone()).or_insert_with(|| {
                        let (ticks, count) = imported_clips.get(&base).copied().unwrap_or((10, 1));
                        SpriteAsset {
                            name: base,
                            file,
                            frames: count,
                            ticks,
                            rows: 1,
                            row: 1,
                            custom_rect: None,
                            frame_rects: Vec::new(),
                            pixels,
                            pixel_art,
                        }
                    });
                    entry.frame_rects.push([x, y, w, h]);
                    entry.frames = entry.frame_rects.len().clamp(1, 64) as u8;
                }
            }
            "game" => {
                let id = p.add_node(
                    [0.0, 0.0],
                    NodeKind::Game(GameData {
                        title: obj.get("title").and_then(Value::as_str).unwrap_or("Game").into(),
                        subtitle: obj.get("subtitle").and_then(Value::as_str).unwrap_or("").into(),
                        hero: obj.get("hero").and_then(Value::as_str).unwrap_or("").into(),
                        theme: obj.get("theme").and_then(Value::as_str).unwrap_or("").into(),
                        ..Default::default()
                    }),
                );
                game_id = Some(id);
            }
            "player" => {
                let mut pd = PlayerData::default();
                if let Some(v) = obj.get("lives").and_then(Value::as_u64) { pd.lives = v as u8; }
                if let Some(v) = obj.get("bombs").and_then(Value::as_u64) { pd.bombs = v as u8; }
                if let Some(v) = obj.get("speed").and_then(Value::as_u64) { pd.speed = v as u16; }
                if let Some(v) = obj.get("focus_speed").and_then(Value::as_u64) { pd.focus_speed = v as u16; }
                if let Some(v) = obj.get("hitbox").and_then(Value::as_u64) { pd.hitbox = v as u8; }
                if let Some(v) = obj.get("graze_radius").and_then(Value::as_u64) { pd.graze_radius = v as u8; }
                if let Some(v) = obj.get("spawn_x").and_then(Value::as_u64) { pd.spawn_x = v as u16; }
                if let Some(v) = obj.get("spawn_y").and_then(Value::as_u64) { pd.spawn_y = v as u16; }
                if let Some(v) = obj.get("shot_interval").and_then(Value::as_u64) { pd.shot_interval = v as u16; }
                if let Some(v) = obj.get("protection").and_then(Value::as_u64) { pd.protection = v as u16; }
                if let Some(v) = obj.get("auto_fire").and_then(Value::as_bool) { pd.auto_fire = v; }
                if let Some(v) = obj.get("auto_bomb").and_then(Value::as_bool) { pd.auto_bomb = v; }
                if let Some(v) = obj.get("bomb_ticks").and_then(Value::as_u64) { pd.bomb_ticks = v as u16; }
                if let Some(v) = obj.get("bomb_clear").and_then(Value::as_bool) { pd.bomb_clear = v; }
                if let Some(v) = obj.get("bomb_damage").and_then(Value::as_u64) { pd.bomb_damage = v as u16; }
                if let Some(v) = obj.get("graze_points").and_then(Value::as_u64) { pd.graze_points = v as u32; }
                let id = p.add_node([0.0, 0.0], NodeKind::Player(pd));
                if let Some(g) = game_id { p.connect_raw(g, 0, id, 0); }
            }
            "weapon" => {
                let mut wd = WeaponData::default();
                if let Some(v) = obj.get("x").and_then(Value::as_i64) { wd.x = v as i16; }
                if let Some(v) = obj.get("y").and_then(Value::as_i64) { wd.y = v as i16; }
                if let Some(v) = obj.get("angle").and_then(Value::as_i64) { wd.angle = v as i16; }
                if let Some(v) = obj.get("focus_x").and_then(Value::as_i64) { wd.focus_x = v as i16; }
                if let Some(v) = obj.get("focus_angle").and_then(Value::as_i64) { wd.focus_angle = v as i16; }
                if let Some(v) = obj.get("speed").and_then(Value::as_u64) { wd.speed = v as u16; }
                if let Some(v) = obj.get("radius").and_then(Value::as_u64) { wd.radius = v as u8; }
                if let Some(v) = obj.get("option").and_then(Value::as_bool) { wd.option = v; }
                wd.focused_only = obj.get("focused").and_then(Value::as_bool);
                if let Some(v) = obj.get("items").and_then(Value::as_u64) { wd.items = v as u32; }
                let id = p.add_node([0.0, 0.0], NodeKind::Weapon(wd));
                if let Some(g) = game_id { p.connect_raw(g, 0, id, 0); }
            }
            "reaction" => {
                let ev = match obj.get("event").and_then(Value::as_str).unwrap_or("graze") {
                    "miss" => ReactionEventKind::Miss,
                    "bomb" => ReactionEventKind::Bomb,
                    "item" => ReactionEventKind::Item,
                    "kill" => ReactionEventKind::Kill,
                    "capture" => ReactionEventKind::Capture,
                    _ => ReactionEventKind::Graze,
                };
                let id = p.add_node(
                    [0.0, 0.0],
                    NodeKind::Reaction(ReactionData {
                        event: ev,
                        every: obj.get("every").and_then(Value::as_u64).unwrap_or(1) as u32,
                        points: obj.get("points").and_then(Value::as_u64).unwrap_or(0) as u32,
                        bombs: obj.get("bombs").and_then(Value::as_u64).unwrap_or(0) as u8,
                        lives: obj.get("lives").and_then(Value::as_u64).unwrap_or(0) as u8,
                        shield: obj.get("shield").and_then(Value::as_u64).unwrap_or(0) as u16,
                        cancel: obj.get("cancel").and_then(Value::as_bool).unwrap_or(false),
                    }),
                );
                if let Some(g) = game_id { p.connect_raw(g, 0, id, 0); }
            }
            "ability" => {
                let key = match obj.get("key").and_then(Value::as_str).unwrap_or("c") {
                    "x" => AbilityKeyKind::X,
                    "v" => AbilityKeyKind::V,
                    "b" => AbilityKeyKind::B,
                    _ => AbilityKeyKind::C,
                };
                let id = p.add_node(
                    [0.0, 0.0],
                    NodeKind::Ability(AbilityData {
                        name: obj.get("name").and_then(Value::as_str).unwrap_or("Ability").into(),
                        key,
                        duration: obj.get("duration").and_then(Value::as_u64).unwrap_or(120) as u32,
                        invincible: obj.get("invincible").and_then(Value::as_bool).unwrap_or(false),
                        fire_rate: obj.get("fire_rate").and_then(Value::as_u64).unwrap_or(100) as u16,
                        charges: obj.get("charges").and_then(Value::as_u64).unwrap_or(1) as u8,
                        recharge_grazes: obj.get("recharge_grazes").and_then(Value::as_u64).unwrap_or(0) as u32,
                        clear: obj.get("clear").and_then(Value::as_bool).unwrap_or(false),
                        halo: obj.get("effect").and_then(Value::as_str).unwrap_or("halo") != "none",
                    }),
                );
                if let Some(g) = game_id { p.connect_raw(g, 0, id, 0); }
            }
            "enemy" => {
                let name = obj.get("name").and_then(Value::as_str).unwrap_or("enemy").to_owned();
                let pat = obj.get("pattern").and_then(Value::as_str).unwrap_or("").to_owned();
                let id = p.add_node(
                    [0.0, 0.0],
                    NodeKind::Enemy(EnemyData {
                        name: name.clone(),
                        health: obj.get("health").and_then(Value::as_u64).unwrap_or(20) as u32,
                        radius: obj.get("radius").and_then(Value::as_u64).unwrap_or(14) as u8,
                        score: obj.get("score").and_then(Value::as_u64).unwrap_or(500) as u32,
                        drops: obj.get("drops").and_then(Value::as_u64).unwrap_or(1) as u8,
                        fallback_pattern: pat,
                    }),
                );
                enemy_ids.insert(name, id);
            }
            "pattern" => {
                let name = obj.get("name").and_then(Value::as_str).unwrap_or("pattern").to_owned();
                let id = p.add_node([0.0, 0.0], NodeKind::Pattern(PatternData { name: name.clone() }));
                pattern_ids.insert(name, id);
                cur_pat_tail = Some(id);
            }
            "shot" => {
                let (v, tr) = volley_from_value(obj);
                // Smart compression: if previous Volley in the same pattern is identical except
                // for a constant angle step, fold it into `repeat` + `turn` so Lua-looped JSON
                // (like `scripts/first.json`'s 30-step pinwheel) imports as ONE clean Volley node!
                let folded = if tr.is_none()
                    && let Some(prev_id) = cur_pat_tail
                    && let Some(prev_node) = p.nodes.get_mut(&prev_id)
                    && let NodeKind::Volley(pv) = &mut prev_node.kind
                    && pv.shape == v.shape
                    && pv.count == v.count
                    && pv.wait == v.wait
                    && pv.speed == v.speed
                    && pv.aimed == v.aimed
                    && pv.spread == v.spread
                    && pv.curve == v.curve
                    && pv.acceleration == v.acceleration
                    && pv.sprite == v.sprite
                    && pv.x == v.x
                    && pv.y == v.y
                    && v.repeat == 1
                {
                    let delta = v.angle - (pv.angle + (pv.repeat as i16 - 1) * pv.turn);
                    if pv.repeat == 1 || delta == pv.turn {
                        if pv.repeat == 1 {
                            pv.turn = delta;
                        }
                        pv.repeat = pv.repeat.saturating_add(1);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !folded {
                    let vid = p.add_node([0.0, 0.0], NodeKind::Volley(v));
                    if let Some(prev) = cur_pat_tail {
                        p.connect_raw(prev, 0, vid, 0);
                    }
                    if let Some(t) = tr {
                        let tid = p.add_node([0.0, 0.0], NodeKind::Transform(t));
                        p.connect_raw(vid, 1, tid, 0);
                    }
                    cur_pat_tail = Some(vid);
                }
            }
            "move" => {
                let gid = p.add_node(
                    [0.0, 0.0],
                    NodeKind::Glide(GlideData {
                        x: obj.get("x").and_then(Value::as_i64).map(|x| x as i16),
                        y: obj.get("y").and_then(Value::as_i64).map(|y| y as i16),
                        time: obj.get("time").and_then(Value::as_u64).unwrap_or(120) as u16,
                        ease: parse_ease(obj.get("ease").and_then(Value::as_str).unwrap_or("smooth")),
                        wait: obj.get("wait").and_then(Value::as_u64).unwrap_or(0) as u16,
                    }),
                );
                if let Some(prev) = cur_pat_tail {
                    p.connect_raw(prev, 0, gid, 0);
                }
                cur_pat_tail = Some(gid);
            }
            "stage" => {
                pending_wait = 0;
                stage_order += 1;
                let id = p.add_node(
                    [0.0, 0.0],
                    NodeKind::Stage(StageData {
                        title: obj.get("title").and_then(Value::as_str).unwrap_or("Stage").into(),
                        subtitle: obj.get("subtitle").and_then(Value::as_str).unwrap_or("").into(),
                        order: stage_order,
                    }),
                );
                cur_stage_tail = Some(id);
            }
            "wait" => {
                // Fold waits directly onto the next stage step (or into a Row wave's stagger gap)
                // instead of spawning redundant Wait boxes everywhere!
                let ticks = obj.get("ticks").and_then(Value::as_u64).unwrap_or(60) as u32;
                pending_wait = pending_wait.saturating_add(ticks);
            }
            "clear" => {
                let id = p.add_node([0.0, 0.0], NodeKind::Clear);
                if let Some(n) = p.nodes.get_mut(&id) {
                    n.delay_before = std::mem::take(&mut pending_wait);
                }
                if let Some(prev) = cur_stage_tail { p.connect_raw(prev, 0, id, 0); }
                cur_stage_tail = Some(id);
            }
            "music" => {
                let id = p.add_node(
                    [0.0, 0.0],
                    NodeKind::Music(MusicData {
                        file: obj.get("file").and_then(Value::as_str).map(str::to_owned),
                    }),
                );
                if let Some(n) = p.nodes.get_mut(&id) {
                    n.delay_before = std::mem::take(&mut pending_wait);
                }
                if let Some(prev) = cur_stage_tail { p.connect_raw(prev, 0, id, 0); }
                cur_stage_tail = Some(id);
            }
            "say" => {
                let line = DialogueLineData {
                    speaker: obj.get("speaker").and_then(Value::as_str).unwrap_or("").into(),
                    text: obj.get("text").and_then(Value::as_str).unwrap_or("").into(),
                    side: match obj.get("side").and_then(Value::as_str) {
                        Some("right") => SideKind::Right,
                        _ => SideKind::Left,
                    },
                    portrait: obj.get("portrait").and_then(Value::as_str).unwrap_or("").into(),
                    speed: obj.get("speed").and_then(Value::as_u64).unwrap_or(30) as u16,
                };
                if !line.speaker.is_empty()
                    && !line.portrait.is_empty()
                    && !p.assets.cast.iter().any(|c| c.name == line.speaker)
                {
                    p.assets.cast.push(CastAsset {
                        name: line.speaker.clone(),
                        portrait: line.portrait.clone(),
                    });
                }
                if let Some(did) = pending_dialogue && pending_wait == 0 {
                    if let Some(NodeKind::Dialogue(d)) = p.nodes.get_mut(&did).map(|n| &mut n.kind) {
                        d.lines.push(line);
                    }
                } else {
                    let id = p.add_node([0.0, 0.0], NodeKind::Dialogue(DialogueData { lines: vec![line] }));
                    if let Some(n) = p.nodes.get_mut(&id) {
                        n.delay_before = std::mem::take(&mut pending_wait);
                    }
                    if let Some(prev) = cur_stage_tail { p.connect_raw(prev, 0, id, 0); }
                    cur_stage_tail = Some(id);
                    pending_dialogue = Some(id);
                }
            }
            "wave" => {
                let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("drone").to_owned();
                let pat = obj.get("pattern").and_then(Value::as_str).map(str::to_owned);
                let x = obj.get("x").and_then(Value::as_i64).unwrap_or(360) as i16;
                let y = obj.get("y").and_then(Value::as_i64).unwrap_or(-20) as i16;
                let to_x = obj.get("to_x").and_then(Value::as_i64).unwrap_or(x as i64) as i16;
                let to_y = obj.get("to_y").and_then(Value::as_i64).unwrap_or(y as i64) as i16;
                let travel = obj.get("travel").and_then(Value::as_u64).unwrap_or(90) as u16;
                let hold = obj.get("hold").and_then(Value::as_u64).unwrap_or(180) as u16;
                let vx = obj.get("vx").and_then(Value::as_i64).unwrap_or(0) as i16;
                let vy = obj.get("vy").and_then(Value::as_i64).unwrap_or(-120) as i16;
                let fire_delay = obj.get("fire_delay").and_then(Value::as_u64).unwrap_or(60) as u16;

                // Smart folding: collapse consecutive identical-enemy rows (like `row("moth", { count = 5 })`
                // or `for i = 1, 4 do wave("lantern", ...) wait(0.35) end`) into ONE clean Row formation card!
                let folded_wave = if x == to_x
                    && pending_wait <= 150
                    && let Some(prev_id) = cur_stage_tail
                    && let Some(prev_node) = p.nodes.get_mut(&prev_id)
                    && let NodeKind::Wave(pw) = &mut prev_node.kind
                    && pw.fallback_enemy == kind
                    && pw.fallback_pattern == pat
                    && pw.y == y
                    && pw.to_y == to_y
                    && pw.travel == travel
                    && pw.hold == hold
                    && pw.vx == vx
                    && pw.vy == vy
                    && pw.fire_delay == fire_delay
                    && pw.formation_count < 16
                    && (pw.formation == FormationKind::Single
                        || (pw.formation == FormationKind::Row
                            && u32::from(pw.formation_every) == pending_wait))
                {
                    if pw.formation == FormationKind::Single {
                        pw.formation = FormationKind::Row;
                        pw.formation_count = 2;
                        pw.formation_every = pending_wait as u16;
                    } else {
                        pw.formation_count += 1;
                    }
                    pending_wait = 0;
                    true
                } else {
                    false
                };

                if !folded_wave {
                    let id = p.add_node(
                        [0.0, 0.0],
                        NodeKind::Wave(WaveData {
                            fallback_enemy: kind.clone(),
                            fallback_pattern: pat.clone(),
                            formation: FormationKind::Single,
                            formation_count: 1,
                            formation_every: 0,
                            x,
                            y,
                            to_x,
                            to_y,
                            travel,
                            hold,
                            vx,
                            vy,
                            fire_delay,
                        }),
                    );
                    if let Some(n) = p.nodes.get_mut(&id) {
                        n.delay_before = std::mem::take(&mut pending_wait);
                    }
                    if let Some(prev) = cur_stage_tail { p.connect_raw(prev, 0, id, 0); }
                    if let Some(&eid) = enemy_ids.get(&kind) { p.connect_raw(eid, 0, id, 1); }
                    if let Some(pn) = pat.as_deref()
                        && let Some(&pid) = pattern_ids.get(pn)
                    {
                        p.connect_raw(pid, 1, id, 2);
                    }
                    cur_stage_tail = Some(id);
                }
            }
            "boss" => {
                let id = p.add_node(
                    [0.0, 0.0],
                    NodeKind::Boss(BossData {
                        name: obj.get("name").and_then(Value::as_str).unwrap_or("Boss").into(),
                        title: obj.get("title").and_then(Value::as_str).unwrap_or("").into(),
                        x: obj.get("x").and_then(Value::as_i64).unwrap_or(360) as i16,
                        y: obj.get("y").and_then(Value::as_i64).unwrap_or(220) as i16,
                        radius: obj.get("radius").and_then(Value::as_u64).unwrap_or(32) as u8,
                    }),
                );
                if let Some(n) = p.nodes.get_mut(&id) {
                    n.delay_before = std::mem::take(&mut pending_wait);
                }
                if let Some(prev) = cur_stage_tail { p.connect_raw(prev, 0, id, 0); }
                cur_stage_tail = Some(id);
                cur_boss_phase_tail = Some((id, true));
            }
            "phase" => {
                let pat = obj.get("pattern").and_then(Value::as_str).unwrap_or("").to_owned();
                let movement = if let Some(amp) = obj.get("sway").and_then(Value::as_u64) {
                    BossMovementKind::Sway {
                        amplitude: amp as u16,
                        period: obj.get("period").and_then(Value::as_u64).unwrap_or(480) as u16,
                    }
                } else if let Some(iv) = obj.get("wander").and_then(Value::as_u64) {
                    BossMovementKind::Wander { interval: iv as u16 }
                } else {
                    BossMovementKind::Still
                };
                let id = p.add_node(
                    [0.0, 0.0],
                    NodeKind::BossPhase(BossPhaseData {
                        name: obj.get("name").and_then(Value::as_str).map(str::to_owned),
                        health: obj.get("health").and_then(Value::as_u64).unwrap_or(400) as u32,
                        seconds: obj.get("seconds").and_then(Value::as_u64).unwrap_or(20) as u16,
                        bonus: obj.get("bonus").and_then(Value::as_u64).unwrap_or(50000) as u32,
                        movement,
                        survival: obj.get("survival").and_then(Value::as_bool).unwrap_or(false),
                        no_bomb: obj.get("no_bomb").and_then(Value::as_bool).unwrap_or(false),
                        fallback_pattern: pat.clone(),
                    }),
                );
                if let Some((prev, is_boss)) = cur_boss_phase_tail {
                    p.connect_raw(prev, if is_boss { 1 } else { 0 }, id, 0);
                }
                if let Some(&pat_id) = pattern_ids.get(&pat) {
                    p.connect_raw(pat_id, 1, id, 1);
                }
                cur_boss_phase_tail = Some((id, false));
            }
            "end" => {
                let id = p.add_node([0.0, 0.0], NodeKind::StageEnd);
                if let Some(n) = p.nodes.get_mut(&id) {
                    n.delay_before = std::mem::take(&mut pending_wait);
                }
                if let Some(prev) = cur_stage_tail { p.connect_raw(prev, 0, id, 0); }
                cur_stage_tail = None;
            }
            _ => {}
        }
    }

    // Wire Enemy -> Pattern references for enemies defined before their patterns
    let enemy_pat_links: Vec<(NodeId, String)> = p
        .nodes
        .values()
        .filter_map(|n| match &n.kind {
            NodeKind::Enemy(e) if !e.fallback_pattern.is_empty() => {
                Some((n.id, e.fallback_pattern.clone()))
            }
            _ => None,
        })
        .collect();
    for (eid, pat_name) in enemy_pat_links {
        if let Some(&pid) = pattern_ids.get(&pat_name) {
            p.connect_raw(pid, 1, eid, 0);
        }
    }

    // Finalize imported sprites (keeping exact frame_rects and inferring grid row/rows if uniform)
    for mut sp in imported_sprites.into_values() {
        if sp.frame_rects.len() == 1 {
            sp.custom_rect = Some(sp.frame_rects[0]);
        }
        p.assets.sprites.push(sp);
    }
    p.assets.backgrounds.sort_by_key(|b| b.stage);

    p.auto_layout();
    Ok(p)
}

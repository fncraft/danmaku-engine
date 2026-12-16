//! Scoped, clutter-free visual diagram canvas with inline bullet/formation
//! radar previews, clickable reference pills, wrapped storyboard connectors,
//! and zero spaghetti cross-wires.

use crate::compile::{CompileReport, expand_wave_formation};
use crate::model::*;
use egui::{
    Align2, Color32, CornerRadius, FontId, Key, Painter, PointerButton, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2,
};
use std::collections::{BTreeMap, BTreeSet};

pub const NODE_WIDTH: f32 = 246.0;
const HEADER_HEIGHT: f32 = 28.0;
const PIN_ROW_HEIGHT: f32 = 22.0;
const BOTTOM_PAD: f32 = 8.0;

#[derive(Clone, Debug)]
pub struct Camera {
    pub pan: Vec2,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pan: Vec2::new(-16.0, -16.0),
            zoom: 1.0,
        }
    }
}

impl Camera {
    pub fn world_to_screen(&self, canvas_min: Pos2, w: [f32; 2]) -> Pos2 {
        Pos2::new(
            canvas_min.x + (w[0] - self.pan.x) * self.zoom,
            canvas_min.y + (w[1] - self.pan.y) * self.zoom,
        )
    }

    pub fn screen_to_world(&self, canvas_min: Pos2, s: Pos2) -> [f32; 2] {
        [
            (s.x - canvas_min.x) / self.zoom + self.pan.x,
            (s.y - canvas_min.y) / self.zoom + self.pan.y,
        ]
    }
}

#[derive(Clone, Debug)]
pub struct PendingSpawnMenu {
    pub screen_pos: Pos2,
    pub world_pos: [f32; 2],
    pub from_pin: Option<(PinRef, PortType)>,
}

#[derive(Default)]
pub struct CanvasState {
    pub cameras: BTreeMap<EditorView, Camera>,
    pub selected_nodes: BTreeSet<NodeId>,
    pub selected_edge: Option<EdgeId>,
    pub dragging_nodes: bool,
    pub drag_snapshot_taken: bool,
    pub dragging_wire: Option<(PinRef, PortType)>,
    pub marquee_start: Option<Pos2>,
    pub spawn_menu: Option<PendingSpawnMenu>,
    pub node_context_menu: Option<(NodeId, Pos2)>,
    /// In Overview mode, cross-section reference wires are hidden by default to prevent spaghetti.
    pub show_all_ref_wires: bool,
}

#[derive(Default)]
pub struct CanvasAction {
    pub mutated: bool,
    pub push_undo: bool,
    pub jump_to_pattern: Option<NodeId>,
    pub jump_to_setup: bool,
    pub delete_selected: bool,
    pub duplicate_selected: bool,
}

impl CanvasState {
    pub fn primary_selected(&self) -> Option<NodeId> {
        self.selected_nodes.iter().next().copied()
    }

    pub fn camera_mut(&mut self, view: EditorView) -> &mut Camera {
        self.cameras.entry(view).or_default()
    }

    pub fn fit_view(&mut self, view: EditorView, project: &DiagramProject, canvas_size: Vec2) {
        let visible = visible_node_set(view, project);
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &id in &visible {
            if let Some(n) = project.nodes.get(&id) {
                let h = node_height(n, view);
                min_x = min_x.min(n.pos[0]);
                min_y = min_y.min(n.pos[1] - if n.delay_before > 0 { 22.0 } else { 0.0 });
                max_x = max_x.max(n.pos[0] + NODE_WIDTH);
                max_y = max_y.max(n.pos[1] + h);
            }
        }
        if !min_x.is_finite() {
            return;
        }
        let pad = 48.0;
        let world_w = (max_x - min_x + pad * 2.0).max(260.0);
        let world_h = (max_y - min_y + pad * 2.0).max(200.0);
        let max_zoom = match view {
            EditorView::Overview => 1.0,
            _ => 1.15,
        };
        let zoom = (canvas_size.x / world_w)
            .min(canvas_size.y / world_h)
            .clamp(0.35, max_zoom);
        let center_x = (min_x + max_x) * 0.5;
        let center_y = (min_y + max_y) * 0.5;
        let cam = self.camera_mut(view);
        cam.zoom = zoom;
        cam.pan = Vec2::new(
            center_x - canvas_size.x / (2.0 * zoom),
            center_y - canvas_size.y / (2.0 * zoom),
        );
    }
}

pub fn visible_node_set(view: EditorView, project: &DiagramProject) -> BTreeSet<NodeId> {
    match view {
        EditorView::Stage(sid) => project.nodes_in_stage(sid),
        EditorView::Pattern(pid) => project.nodes_in_pattern(pid),
        EditorView::Setup | EditorView::Assets => BTreeSet::new(),
        EditorView::Overview => project
            .nodes
            .values()
            .filter(|n| n.category() != NodeCategory::Setup)
            .map(|n| n.id)
            .collect(),
    }
}

pub fn port_color(pt: PortType) -> Color32 {
    match pt {
        PortType::StageFlow => Color32::from_rgb(245, 197, 90),
        PortType::PatternFlow => Color32::from_rgb(78, 216, 245),
        PortType::PatternRef => Color32::from_rgb(82, 242, 182),
        PortType::EnemyRef => Color32::from_rgb(255, 110, 145),
        PortType::TransformRef => Color32::from_rgb(228, 123, 255),
        PortType::PhaseFlow => Color32::from_rgb(255, 156, 71),
        PortType::SetupRef => Color32::from_rgb(110, 212, 155),
    }
}

fn is_reference_port(pt: PortType) -> bool {
    matches!(pt, PortType::PatternRef | PortType::EnemyRef | PortType::SetupRef)
}

fn header_color(node: &GraphNode) -> Color32 {
    match &node.kind {
        NodeKind::Game(_) => Color32::from_rgb(35, 112, 86),
        NodeKind::Player(_)
        | NodeKind::Weapon(_)
        | NodeKind::Ability(_)
        | NodeKind::Reaction(_)
        | NodeKind::Difficulty(_) => Color32::from_rgb(42, 92, 74),
        NodeKind::Pattern(_) => Color32::from_rgb(24, 116, 148),
        NodeKind::Volley(_) => Color32::from_rgb(30, 88, 128),
        NodeKind::Transform(_) => Color32::from_rgb(122, 50, 148),
        NodeKind::Glide(_) => Color32::from_rgb(40, 108, 122),
        NodeKind::Enemy(_) => Color32::from_rgb(150, 52, 86),
        NodeKind::Boss(_) => Color32::from_rgb(176, 88, 30),
        NodeKind::BossPhase(_) => Color32::from_rgb(148, 72, 34),
        NodeKind::Stage(_) | NodeKind::StageEnd => Color32::from_rgb(86, 68, 162),
        NodeKind::Wave(_) => Color32::from_rgb(94, 58, 134),
        NodeKind::Dialogue(_) => Color32::from_rgb(56, 90, 140),
        NodeKind::Wait(_) | NodeKind::Clear | NodeKind::Music(_) => {
            Color32::from_rgb(64, 60, 118)
        }
    }
}

/// Visual body height before pins (holds mini-radar diagrams for Volley/Wave, or compact info).
fn body_visual_height(node: &GraphNode) -> f32 {
    match &node.kind {
        NodeKind::Volley(_) => 72.0,
        NodeKind::Wave(_) => 68.0,
        NodeKind::BossPhase(_) => 54.0,
        NodeKind::Dialogue(_) => 48.0,
        NodeKind::Transform(_) => 44.0,
        _ => 32.0,
    }
}

/// Ports displayed on a card in the active view (hides cross-section reference pins in focused
/// Stage/Pattern views since those are shown as clean clickable pills inside the card!).
fn visible_ports(node: &GraphNode, view: EditorView) -> Vec<PortDesc> {
    let focused = matches!(view, EditorView::Stage(_) | EditorView::Pattern(_));
    node.ports()
        .iter()
        .copied()
        .filter(|p| !focused || !is_reference_port(p.port_type))
        .collect()
}

pub fn node_height(node: &GraphNode, view: EditorView) -> f32 {
    let ports = visible_ports(node, view);
    let ins = ports.iter().filter(|p| p.dir == PortDir::In).count();
    let outs = ports.iter().filter(|p| p.dir == PortDir::Out).count();
    let rows = ins.max(outs).max(1) as f32;
    HEADER_HEIGHT + body_visual_height(node) + rows * PIN_ROW_HEIGHT + BOTTOM_PAD
}

fn pin_world_pos(node: &GraphNode, view: EditorView, dir: PortDir, slot: u8) -> Option<[f32; 2]> {
    let ports = visible_ports(node, view);
    let mut row = 0usize;
    for p in ports {
        if p.dir == dir {
            if p.slot == slot {
                let x = match dir {
                    PortDir::In => node.pos[0],
                    PortDir::Out => node.pos[0] + NODE_WIDTH,
                };
                let y = node.pos[1]
                    + HEADER_HEIGHT
                    + body_visual_height(node)
                    + (row as f32 + 0.5) * PIN_ROW_HEIGHT;
                return Some([x, y]);
            }
            row += 1;
        }
    }
    None
}

fn wire_polyline(p0: Pos2, p3: Pos2, zoom: f32) -> Vec<Pos2> {
    // When a wrapped storyboard connects Row 1 Col 4 -> Row 2 Col 1 (p3.x < p0.x - 40),
    // route cleanly around the row gap instead of looping back through cards!
    if p3.x < p0.x - 40.0 * zoom && p3.y > p0.y + 40.0 * zoom {
        let out_pad = 24.0 * zoom;
        let mid_y = (p0.y + p3.y) * 0.5;
        vec![
            p0,
            Pos2::new(p0.x + out_pad, p0.y),
            Pos2::new(p0.x + out_pad, mid_y),
            Pos2::new(p3.x - out_pad, mid_y),
            Pos2::new(p3.x - out_pad, p3.y),
            p3,
        ]
    } else {
        let dx = ((p3.x - p0.x).abs() * 0.48).clamp(32.0, 180.0);
        let pts = [
            p0,
            Pos2::new(p0.x + dx, p0.y),
            Pos2::new(p3.x - dx, p3.y),
            p3,
        ];
        let steps = 20;
        (0..=steps)
            .map(|i| eval_cubic(pts, i as f32 / steps as f32))
            .collect()
    }
}

fn eval_cubic(pts: [Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    let x = uu * u * pts[0].x
        + 3.0 * uu * t * pts[1].x
        + 3.0 * u * tt * pts[2].x
        + tt * t * pts[3].x;
    let y = uu * u * pts[0].y
        + 3.0 * uu * t * pts[1].y
        + 3.0 * u * tt * pts[2].y
        + tt * t * pts[3].y;
    Pos2::new(x, y)
}

fn dist_to_polyline(pts: &[Pos2], target: Pos2) -> f32 {
    let mut best = f32::INFINITY;
    for pair in pts.windows(2) {
        let d = dist_to_segment(target, pair[0], pair[1]);
        if d < best {
            best = d;
        }
    }
    best
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq < 1e-4 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn draw_wire(
    painter: &Painter,
    pts: [Pos2; 2],
    zoom: f32,
    color: Color32,
    width: f32,
    selected: bool,
    active: bool,
) {
    let poly = wire_polyline(pts[0], pts[1], zoom);
    if poly.len() < 2 {
        return;
    }
    if selected || active {
        let glow = if selected {
            Color32::from_rgba_unmultiplied(255, 255, 255, 95)
        } else {
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 105)
        };
        painter.add(Shape::line(poly.clone(), Stroke::new(width + 4.0, glow)));
    }
    painter.add(Shape::line(poly.clone(), Stroke::new(width, color)));

    // Midpoint chevron
    let mid_idx = poly.len() / 2;
    let a = poly[mid_idx.saturating_sub(1)];
    let b = poly[mid_idx.min(poly.len() - 1)];
    let dir = (b - a).normalized();
    if dir.length_sq() > 0.5 {
        let mid = a.lerp(b, 0.5);
        let perp = Vec2::new(-dir.y, dir.x);
        let tip = mid + dir * (4.5 + width);
        let left = mid - dir * 3.5 + perp * 4.0;
        let right = mid - dir * 3.5 - perp * 4.0;
        painter.add(Shape::convex_polygon(vec![tip, left, right], color, Stroke::NONE));
    }
}

/// Draw a live miniature bullet-pattern vector preview inside a Volley card!
fn draw_volley_mini_preview(painter: &Painter, rect: Rect, v: &VolleyData) {
    painter.rect_filled(rect, 4.0, Color32::from_rgb(13, 16, 26));
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, Color32::from_rgb(48, 56, 82)),
        StrokeKind::Inside,
    );
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36;
    let bullet_col = match v.sprite {
        0 => Color32::from_rgb(255, 105, 170),
        1 => Color32::from_rgb(80, 212, 255),
        _ => Color32::from_rgb(255, 212, 100),
    };
    let dot_r = (rect.width() * 0.048).clamp(1.6, 3.2);
    let base_rad = (v.angle as f32).to_radians();

    // Emitter center dot
    painter.circle_filled(c, dot_r * 0.85, Color32::from_rgb(255, 225, 140));

    match v.shape {
        ShapeKind::Ring => {
            let n = v.count.clamp(1, 20) as usize;
            let rings = if v.repeat > 1 { 2 } else { 1 };
            for ring in 0..rings {
                let rad_scale = if rings == 2 { 0.55 + ring as f32 * 0.45 } else { 0.88 };
                let turn_off = if ring == 1 {
                    (v.turn as f32 * 2.0 + v.curve as f32 * 0.4).to_radians()
                } else {
                    0.0
                };
                let alpha = if ring == 0 && rings == 2 { 140 } else { 255 };
                let col = Color32::from_rgba_unmultiplied(bullet_col.r(), bullet_col.g(), bullet_col.b(), alpha);
                for i in 0..n {
                    let a = base_rad + turn_off + std::f32::consts::TAU * (i as f32 / n as f32);
                    let pt = Pos2::new(c.x + a.cos() * r * rad_scale, c.y + a.sin() * r * rad_scale);
                    painter.circle_filled(pt, dot_r, col);
                }
            }
        }
        ShapeKind::Fan => {
            let n = v.count.clamp(1, 11) as usize;
            let sp = (v.spread as f32).to_radians();
            let dir_base = if v.aimed { std::f32::consts::FRAC_PI_2 } else { base_rad };
            for i in 0..n {
                let frac = if n > 1 { i as f32 / (n - 1) as f32 - 0.5 } else { 0.0 };
                let a = dir_base + frac * sp;
                let tip = Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r);
                painter.line_segment(
                    [c, tip],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(bullet_col.r(), bullet_col.g(), bullet_col.b(), 110)),
                );
                painter.circle_filled(tip, dot_r, bullet_col);
            }
        }
        ShapeKind::Rain => {
            let n = v.count.clamp(2, 8) as usize;
            for i in 0..n {
                let fx = (i as f32 + 0.5) / n as f32;
                let x = rect.min.x + 6.0 + fx * (rect.width() - 12.0);
                let y = rect.min.y + 8.0 + ((i * 19) % 24) as f32 * (rect.height() / 54.0);
                painter.line_segment(
                    [Pos2::new(x, rect.min.y + 4.0), Pos2::new(x, y)],
                    Stroke::new(1.1, Color32::from_rgba_unmultiplied(bullet_col.r(), bullet_col.g(), bullet_col.b(), 120)),
                );
                painter.circle_filled(Pos2::new(x, y), dot_r, bullet_col);
            }
        }
        ShapeKind::Line => {
            let n = v.count.clamp(2, 9) as usize;
            for i in 0..n {
                let t = i as f32 / (n - 1) as f32 - 0.5;
                let pt = Pos2::new(c.x + t * r * 1.8, c.y + base_rad.sin() * r * 0.45);
                painter.circle_filled(pt, dot_r, bullet_col);
            }
        }
        ShapeKind::Circle => {
            let n = v.count.clamp(4, 16) as usize;
            for i in 0..n {
                let a = std::f32::consts::TAU * (i as f32 / n as f32);
                let pt = Pos2::new(c.x + a.cos() * r * 0.65, c.y + a.sin() * r * 0.65);
                painter.circle_filled(pt, dot_r, bullet_col);
            }
        }
        ShapeKind::Square => {
            let half = r * 0.75;
            let corners = [
                Pos2::new(c.x - half, c.y - half),
                Pos2::new(c.x + half, c.y - half),
                Pos2::new(c.x + half, c.y + half),
                Pos2::new(c.x - half, c.y + half),
            ];
            for side in 0..4 {
                let a = corners[side];
                let b = corners[(side + 1) % 4];
                painter.line_segment([a, b], Stroke::new(1.0, Color32::from_rgba_unmultiplied(bullet_col.r(), bullet_col.g(), bullet_col.b(), 120)));
                let per = v.count.clamp(2, 5) as usize;
                for k in 0..per {
                    let pt = a.lerp(b, k as f32 / per as f32);
                    painter.circle_filled(pt, dot_r * 0.9, bullet_col);
                }
            }
        }
    }
}

/// Draw a tiny playfield radar inside a Wave card showing formation flight paths!
fn draw_wave_mini_preview(painter: &Painter, rect: Rect, w: &WaveData) {
    painter.rect_filled(rect, 4.0, Color32::from_rgb(13, 16, 26));
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, Color32::from_rgb(48, 56, 82)),
        StrokeKind::Inside,
    );
    let map = |wx: i16, wy: i16| -> Pos2 {
        let nx = (wx as f32 / 720.0).clamp(-0.05, 1.05);
        let ny = (wy as f32 / 960.0).clamp(-0.05, 1.05);
        Pos2::new(
            rect.min.x + 4.0 + nx * (rect.width() - 8.0),
            rect.min.y + 4.0 + ny * (rect.height() - 8.0),
        )
    };
    for (sx, sy, tx, ty, _) in expand_wave_formation(w).into_iter().take(12) {
        let a = map(sx, sy);
        let b = map(tx, ty);
        painter.line_segment(
            [a, b],
            Stroke::new(1.1, Color32::from_rgba_unmultiplied(255, 130, 175, 150)),
        );
        painter.circle_filled(b, (rect.width() * 0.055).clamp(1.8, 3.0), Color32::from_rgb(255, 115, 165));
    }
}

pub type SpawnEntry = (&'static str, &'static str, fn() -> NodeKind);

pub fn spawn_catalog() -> Vec<SpawnEntry> {
    vec![
        ("Stage Flow", "Enemy Wave / Formation", || NodeKind::Wave(WaveData::default())),
        ("Stage Flow", "Dialogue Scene", || NodeKind::Dialogue(DialogueData::default())),
        ("Stage Flow", "Boss Encounter", || NodeKind::Boss(BossData::default())),
        ("Stage Flow", "Boss Phase / Spell", || NodeKind::BossPhase(BossPhaseData::default())),
        ("Stage Flow", "Wait Until Clear", || NodeKind::Clear),
        ("Stage Flow", "Wait Delay", || NodeKind::Wait(WaitData::default())),
        ("Stage Flow", "Music Track", || NodeKind::Music(MusicData::default())),
        ("Stage Flow", "Stage Entry", || NodeKind::Stage(StageData::default())),
        ("Stage Flow", "Stage Clear (End)", || NodeKind::StageEnd),
        ("Patterns", "Pattern Entry", || NodeKind::Pattern(PatternData::default())),
        ("Patterns", "Volley (Ring/Fan/...)", || NodeKind::Volley(VolleyData::default())),
        ("Patterns", "Bullet Split / Transform", || NodeKind::Transform(TransformData::default())),
        ("Patterns", "Boss Glide Move", || NodeKind::Glide(GlideData::default())),
        ("Actors", "Enemy Template", || NodeKind::Enemy(EnemyData::default())),
    ]
}

fn find_pattern_id_by_name(project: &DiagramProject, name: &str) -> Option<NodeId> {
    project.nodes.values().find_map(|n| match &n.kind {
        NodeKind::Pattern(p) if p.name == name => Some(n.id),
        _ => None,
    })
}

fn resolve_display_enemy(project: &DiagramProject, wave_id: NodeId, fallback: &str) -> String {
    if let Some(&src) = project.incoming(wave_id, 1).first()
        && let Some(NodeKind::Enemy(e)) = project.nodes.get(&src).map(|n| &n.kind)
    {
        return e.name.clone();
    }
    fallback.to_owned()
}

fn resolve_display_pattern(
    project: &DiagramProject,
    node_id: NodeId,
    slot: u8,
    fallback: &str,
) -> (String, Option<NodeId>) {
    if let Some(&src) = project.incoming(node_id, slot).first()
        && let Some(NodeKind::Pattern(p)) = project.nodes.get(&src).map(|n| &n.kind)
    {
        return (p.name.clone(), Some(src));
    }
    let pid = find_pattern_id_by_name(project, fallback);
    (fallback.to_owned(), pid)
}

/// Render and interact with the scoped diagram canvas.
pub fn show_canvas(
    ui: &mut Ui,
    view: EditorView,
    project: &mut DiagramProject,
    report: &CompileReport,
    active_nodes: &BTreeSet<NodeId>,
    state: &mut CanvasState,
) -> CanvasAction {
    let mut action = CanvasAction::default();
    let avail = ui.available_size();
    let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 0.0, Color32::from_rgb(16, 18, 26));
    let cam = state.cameras.entry(view).or_default().clone();

    // Subtle adaptive dot grid (much calmer than heavy intersecting lines)
    let step = 32.0 * cam.zoom;
    if step >= 12.0 {
        let ox = (-cam.pan.x * cam.zoom).rem_euclid(step);
        let oy = (-cam.pan.y * cam.zoom).rem_euclid(step);
        let dot_col = Color32::from_rgba_unmultiplied(92, 104, 142, 65);
        let mut x = rect.min.x + ox;
        while x < rect.max.x {
            let mut y = rect.min.y + oy;
            while y < rect.max.y {
                painter.circle_filled(Pos2::new(x, y), 1.1, dot_col);
                y += step;
            }
            x += step;
        }
    }

    let visible_set = visible_node_set(view, project);
    let visible_ids: Vec<NodeId> = visible_set.iter().copied().collect();

    let pointer = ui.input(|i| i.pointer.hover_pos());
    let pointer_in_canvas = pointer.filter(|p| rect.contains(*p));
    let pin_hit_radius = (9.0 * cam.zoom).clamp(7.0, 14.0);

    // Hit-test pins
    let mut hovered_pin: Option<(PinRef, PortType, Pos2)> = None;
    if let Some(mp) = pointer_in_canvas {
        'pin_scan: for &nid in visible_ids.iter().rev() {
            let node = &project.nodes[&nid];
            for port in visible_ports(node, view) {
                if let Some(wp) = pin_world_pos(node, view, port.dir, port.slot) {
                    let sp = cam.world_to_screen(rect.min, wp);
                    if sp.distance(mp) <= pin_hit_radius + 3.0 {
                        hovered_pin = Some((
                            PinRef {
                                node: nid,
                                slot: port.slot,
                                dir: port.dir,
                            },
                            port.port_type,
                            sp,
                        ));
                        break 'pin_scan;
                    }
                }
            }
        }
    }

    // Hit-test nodes
    let mut hovered_node: Option<NodeId> = None;
    if hovered_pin.is_none()
        && let Some(mp) = pointer_in_canvas
    {
        for &nid in visible_ids.iter().rev() {
            let node = &project.nodes[&nid];
            let tl = cam.world_to_screen(rect.min, node.pos);
            let br = cam.world_to_screen(
                rect.min,
                [node.pos[0] + NODE_WIDTH, node.pos[1] + node_height(node, view)],
            );
            if Rect::from_min_max(tl, br).contains(mp) {
                hovered_node = Some(nid);
                break;
            }
        }
    }

    // Filter edges to draw (zero spaghetti: hide reference edges unless toggled or hovered/selected!)
    let mut drawn_edges: Vec<&Edge> = Vec::new();
    for edge in &project.edges {
        if !visible_set.contains(&edge.from_node) || !visible_set.contains(&edge.to_node) {
            continue;
        }
        let Some(src) = project.nodes.get(&edge.from_node) else {
            continue;
        };
        let ptype = src
            .kind
            .port(PortDir::Out, edge.from_slot)
            .map(|p| p.port_type)
            .unwrap_or(PortType::StageFlow);
        if is_reference_port(ptype) {
            if !matches!(view, EditorView::Overview) {
                continue;
            }
            let related = hovered_node == Some(edge.from_node)
                || hovered_node == Some(edge.to_node)
                || state.selected_nodes.contains(&edge.from_node)
                || state.selected_nodes.contains(&edge.to_node);
            if !state.show_all_ref_wires && !related {
                continue;
            }
        }
        drawn_edges.push(edge);
    }

    // Hit-test edges
    let mut hovered_edge: Option<EdgeId> = None;
    if hovered_pin.is_none()
        && hovered_node.is_none()
        && let Some(mp) = pointer_in_canvas
    {
        let mut best_d = 9.0f32;
        for edge in &drawn_edges {
            let (Some(src), Some(dst)) = (
                project.nodes.get(&edge.from_node),
                project.nodes.get(&edge.to_node),
            ) else {
                continue;
            };
            let (Some(p0w), Some(p3w)) = (
                pin_world_pos(src, view, PortDir::Out, edge.from_slot),
                pin_world_pos(dst, view, PortDir::In, edge.to_slot),
            ) else {
                continue;
            };
            let poly = wire_polyline(
                cam.world_to_screen(rect.min, p0w),
                cam.world_to_screen(rect.min, p3w),
                cam.zoom,
            );
            let d = dist_to_polyline(&poly, mp);
            if d < best_d {
                best_d = d;
                hovered_edge = Some(edge.id);
            }
        }
    }

    // Zoom (cursor-centered)
    if pointer_in_canvas.is_some() {
        let scroll_delta = ui.input(|i| i.smooth_scroll_delta.y);
        let zoom_delta = ui.input(|i| i.zoom_delta());
        let factor = if (zoom_delta - 1.0).abs() > 0.001 {
            zoom_delta
        } else if scroll_delta.abs() > 0.1 {
            (1.0 + scroll_delta * 0.0018).clamp(0.75, 1.35)
        } else {
            1.0
        };
        if (factor - 1.0).abs() > 0.001
            && let Some(mp) = pointer_in_canvas
        {
            let cam_mut = state.camera_mut(view);
            let before = cam_mut.screen_to_world(rect.min, mp);
            cam_mut.zoom = (cam_mut.zoom * factor).clamp(0.3, 2.2);
            let after = cam_mut.screen_to_world(rect.min, mp);
            cam_mut.pan.x += before[0] - after[0];
            cam_mut.pan.y += before[1] - after[1];
        }
    }

    // Pan
    let space_held = ui.input(|i| i.key_down(Key::Space));
    let pan_drag = response.dragged_by(PointerButton::Middle)
        || (space_held && response.dragged_by(PointerButton::Primary));
    if pan_drag {
        let delta = response.drag_delta();
        let cam_mut = state.camera_mut(view);
        cam_mut.pan -= delta / cam_mut.zoom;
    }

    if response.clicked_by(PointerButton::Primary) {
        state.spawn_menu = None;
        state.node_context_menu = None;
    }

    // Right-click handling
    if response.clicked_by(PointerButton::Secondary)
        && let Some(mp) = pointer_in_canvas
    {
        if let Some(eid) = hovered_edge {
            action.push_undo = true;
            project.remove_edge(eid);
            if state.selected_edge == Some(eid) {
                state.selected_edge = None;
            }
            action.mutated = true;
        } else if let Some(nid) = hovered_node {
            if !state.selected_nodes.contains(&nid) {
                state.selected_nodes.clear();
                state.selected_nodes.insert(nid);
            }
            state.selected_edge = None;
            state.spawn_menu = None;
            state.node_context_menu = Some((nid, mp));
        } else {
            state.node_context_menu = None;
            state.spawn_menu = Some(PendingSpawnMenu {
                screen_pos: mp,
                world_pos: state.camera_mut(view).screen_to_world(rect.min, mp),
                from_pin: None,
            });
        }
    }

    // Primary drag start
    if response.drag_started_by(PointerButton::Primary) && !space_held {
        state.spawn_menu = None;
        state.node_context_menu = None;
        if let Some((pin, ptype, _)) = hovered_pin {
            state.dragging_wire = Some((pin, ptype));
        } else if let Some(nid) = hovered_node {
            let shift = ui.input(|i| i.modifiers.shift);
            if !state.selected_nodes.contains(&nid) {
                if !shift {
                    state.selected_nodes.clear();
                }
                state.selected_nodes.insert(nid);
            }
            state.selected_edge = None;
            state.dragging_nodes = true;
            state.drag_snapshot_taken = false;
        } else if let Some(mp) = pointer_in_canvas {
            if !ui.input(|i| i.modifiers.shift) {
                state.selected_nodes.clear();
            }
            state.selected_edge = None;
            state.marquee_start = Some(mp);
        }
    }

    // Node dragging
    if state.dragging_nodes && response.dragged_by(PointerButton::Primary) {
        let delta = response.drag_delta();
        if delta.length_sq() > 0.01 {
            if !state.drag_snapshot_taken {
                action.push_undo = true;
                state.drag_snapshot_taken = true;
            }
            let zoom = state.camera_mut(view).zoom;
            let world_delta = delta / zoom;
            for &nid in &state.selected_nodes {
                if let Some(n) = project.nodes.get_mut(&nid) {
                    n.pos[0] += world_delta.x;
                    n.pos[1] += world_delta.y;
                }
            }
        }
    }

    // Drag stop
    if response.drag_stopped_by(PointerButton::Primary) {
        if let Some((from_pin, from_type)) = state.dragging_wire.take() {
            if let Some((to_pin, _, _)) = hovered_pin {
                if project.can_connect(from_pin, to_pin) {
                    action.push_undo = true;
                    if project.connect(from_pin, to_pin).is_some() {
                        action.mutated = true;
                    }
                }
            } else if let Some(mp) = pointer_in_canvas {
                state.spawn_menu = Some(PendingSpawnMenu {
                    screen_pos: mp,
                    world_pos: state.camera_mut(view).screen_to_world(rect.min, mp),
                    from_pin: Some((from_pin, from_type)),
                });
            }
        }
        if let Some(start) = state.marquee_start.take()
            && let Some(end) = pointer_in_canvas
        {
            let mrect = Rect::from_two_pos(start, end);
            let cam_now = state.camera_mut(view).clone();
            for &nid in &visible_ids {
                let node = &project.nodes[&nid];
                let tl = cam_now.world_to_screen(rect.min, node.pos);
                let br = cam_now.world_to_screen(
                    rect.min,
                    [node.pos[0] + NODE_WIDTH, node.pos[1] + node_height(node, view)],
                );
                if mrect.intersects(Rect::from_min_max(tl, br)) {
                    state.selected_nodes.insert(nid);
                }
            }
        }
        state.dragging_nodes = false;
        state.drag_snapshot_taken = false;
    }

    // Track clickable pattern/enemy pills rendered inside cards
    let mut pill_hits: Vec<(Rect, Option<NodeId>, bool)> = Vec::new(); // (rect, jump_pattern, jump_setup)

    // Keyboard shortcuts
    if !ui.ctx().egui_wants_keyboard_input() {
        if ui.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
            if let Some(eid) = state.selected_edge.take() {
                action.push_undo = true;
                project.remove_edge(eid);
                action.mutated = true;
            } else if !state.selected_nodes.is_empty() {
                action.delete_selected = true;
            }
        }
        if ui.input(|i| i.key_pressed(Key::F)) && pointer_in_canvas.is_some() {
            state.fit_view(view, project, rect.size());
        }
        if ui.input(|i| i.modifiers.command && i.key_pressed(Key::D))
            && !state.selected_nodes.is_empty()
        {
            action.duplicate_selected = true;
        }
    }

    let cam = state.cameras.entry(view).or_default().clone();

    // 1. Draw visible edges
    for edge in &project.edges {
        if !visible_set.contains(&edge.from_node) || !visible_set.contains(&edge.to_node) {
            continue;
        }
        let (Some(src), Some(dst)) = (
            project.nodes.get(&edge.from_node),
            project.nodes.get(&edge.to_node),
        ) else {
            continue;
        };
        let ptype = src
            .kind
            .port(PortDir::Out, edge.from_slot)
            .map(|p| p.port_type)
            .unwrap_or(PortType::StageFlow);
        if is_reference_port(ptype) {
            if !matches!(view, EditorView::Overview) {
                continue;
            }
            let related = hovered_node == Some(edge.from_node)
                || hovered_node == Some(edge.to_node)
                || state.selected_nodes.contains(&edge.from_node)
                || state.selected_nodes.contains(&edge.to_node);
            if !state.show_all_ref_wires && !related {
                continue;
            }
        }
        let (Some(p0w), Some(p3w)) = (
            pin_world_pos(src, view, PortDir::Out, edge.from_slot),
            pin_world_pos(dst, view, PortDir::In, edge.to_slot),
        ) else {
            continue;
        };
        let selected = state.selected_edge == Some(edge.id);
        let hovered = hovered_edge == Some(edge.id);
        let active = active_nodes.contains(&edge.from_node) || active_nodes.contains(&edge.to_node);
        let base_col = port_color(ptype);
        let col = if selected {
            Color32::WHITE
        } else if hovered {
            Color32::from_rgb(255, 240, 190)
        } else if is_reference_port(ptype) {
            Color32::from_rgba_unmultiplied(base_col.r(), base_col.g(), base_col.b(), 155)
        } else {
            base_col
        };
        let width = ((if selected || hovered { 3.2 } else { 2.3 }) * cam.zoom).clamp(1.3, 5.0);
        draw_wire(
            &painter,
            [
                cam.world_to_screen(rect.min, p0w),
                cam.world_to_screen(rect.min, p3w),
            ],
            cam.zoom,
            col,
            width,
            selected,
            active,
        );
    }

    // 2. Draw nodes with rich inline visual previews & pills
    let mut tooltip_error: Option<String> = None;
    for &nid in &visible_ids {
        let node = &project.nodes[&nid];
        let h = node_height(node, view);
        let tl = cam.world_to_screen(rect.min, node.pos);
        let br = cam.world_to_screen(rect.min, [node.pos[0] + NODE_WIDTH, node.pos[1] + h]);
        let nrect = Rect::from_min_max(tl, br);
        if !nrect.intersects(rect.expand(48.0)) {
            continue;
        }

        let is_selected = state.selected_nodes.contains(&nid);
        let is_active = active_nodes.contains(&nid);
        let node_err = report.node_errors.get(&nid);
        let rounding = CornerRadius::same((8.0 * cam.zoom).clamp(3.0, 12.0) as u8);

        // Inline delay badge (`after 2.0s`) floating neatly above top-left of card!
        if node.delay_before > 0 && cam.zoom >= 0.45 {
            let pill_h = 17.0 * cam.zoom;
            let pill_w = 88.0 * cam.zoom;
            let prect = Rect::from_min_size(
                Pos2::new(nrect.min.x + 6.0 * cam.zoom, nrect.min.y - pill_h - 3.0 * cam.zoom),
                Vec2::new(pill_w, pill_h),
            );
            painter.rect_filled(prect, CornerRadius::same(4), Color32::from_rgb(54, 44, 24));
            painter.rect_stroke(
                prect,
                CornerRadius::same(4),
                Stroke::new(1.0, Color32::from_rgb(230, 178, 72)),
                StrokeKind::Inside,
            );
            painter.text(
                prect.center(),
                Align2::CENTER_CENTER,
                format!("after {:.2}s", node.delay_before as f32 / 120.0),
                FontId::proportional((10.0 * cam.zoom).clamp(7.5, 13.0)),
                Color32::from_rgb(255, 224, 140),
            );
        }

        // Live execution glow
        if is_active {
            let pulse = (ui.input(|i| i.time) * 5.0).sin() as f32 * 0.5 + 0.5;
            let alpha = (95.0 + pulse * 95.0) as u8;
            painter.rect_stroke(
                nrect.expand(4.0 * cam.zoom),
                rounding,
                Stroke::new(
                    (3.0 * cam.zoom).max(2.0),
                    Color32::from_rgba_unmultiplied(110, 245, 255, alpha),
                ),
                StrokeKind::Outside,
            );
        }

        // Shadow + Card Body
        painter.rect_filled(
            nrect.translate(Vec2::new(3.0, 4.0) * cam.zoom),
            rounding,
            Color32::from_rgba_unmultiplied(0, 0, 0, 100),
        );
        painter.rect_filled(nrect, rounding, Color32::from_rgb(26, 30, 43));

        // Header
        let header_rect = Rect::from_min_max(
            nrect.min,
            Pos2::new(nrect.max.x, nrect.min.y + HEADER_HEIGHT * cam.zoom),
        );
        painter.rect_filled(
            header_rect,
            CornerRadius {
                nw: rounding.nw,
                ne: rounding.ne,
                sw: 0,
                se: 0,
            },
            header_color(node),
        );

        // Border
        let border_stroke = if node_err.is_some() {
            Stroke::new((2.2 * cam.zoom).max(1.5), Color32::from_rgb(255, 82, 92))
        } else if is_selected {
            Stroke::new((2.2 * cam.zoom).max(1.5), Color32::from_rgb(245, 224, 130))
        } else if hovered_node == Some(nid) {
            Stroke::new((1.5 * cam.zoom).max(1.0), Color32::from_rgb(138, 152, 198))
        } else {
            Stroke::new(1.0, Color32::from_rgb(56, 63, 88))
        };
        painter.rect_stroke(nrect, rounding, border_stroke, StrokeKind::Inside);

        // Always keep titles readable even when zoomed out!
        if cam.zoom >= 0.22 {
            let title_font = FontId::proportional((13.0 * cam.zoom).clamp(8.5, 19.0));
            let title_pos = Pos2::new(header_rect.min.x + 8.0 * cam.zoom, header_rect.center().y);
            let mut title = node.title();
            if title.len() > 26 {
                title.truncate(25);
                title.push('…');
            }
            painter.text(
                title_pos,
                Align2::LEFT_CENTER,
                title,
                title_font,
                Color32::from_rgb(246, 248, 255),
            );

            if let Some(err) = node_err {
                let badge = Pos2::new(header_rect.max.x - 11.0 * cam.zoom, header_rect.center().y);
                painter.circle_filled(badge, (7.5 * cam.zoom).max(5.0), Color32::from_rgb(235, 58, 72));
                painter.text(
                    badge,
                    Align2::CENTER_CENTER,
                    "!",
                    FontId::proportional((11.0 * cam.zoom).max(8.0)),
                    Color32::WHITE,
                );
                if hovered_node == Some(nid) {
                    tooltip_error = Some(err.clone());
                }
            } else if let Some(stats) = report.pattern_stats.get(&nid) {
                let tag = format!("{}b / {:.1}s", stats.projectiles_per_loop, stats.period_ticks as f32 / 120.0);
                painter.text(
                    Pos2::new(header_rect.max.x - 8.0 * cam.zoom, header_rect.center().y),
                    Align2::RIGHT_CENTER,
                    tag,
                    FontId::monospace((9.8 * cam.zoom).clamp(7.5, 14.0)),
                    Color32::from_rgb(195, 245, 255),
                );
            }
        }

        // Rich body visual area
        if cam.zoom >= 0.38 {
            let body_top = header_rect.max.y;
            let body_h = body_visual_height(node) * cam.zoom;
            let body_rect = Rect::from_min_size(
                Pos2::new(nrect.min.x + 8.0 * cam.zoom, body_top + 6.0 * cam.zoom),
                Vec2::new(nrect.width() - 16.0 * cam.zoom, (body_h - 10.0 * cam.zoom).max(10.0)),
            );
            let small_font = FontId::proportional((11.0 * cam.zoom).clamp(7.5, 16.0));
            let muted = Color32::from_rgb(176, 184, 214);

            match &node.kind {
                NodeKind::Volley(v) => {
                    let preview_side = (body_rect.height()).min(58.0 * cam.zoom);
                    let preview_rect = Rect::from_min_size(body_rect.min, Vec2::splat(preview_side));
                    draw_volley_mini_preview(&painter, preview_rect, v);

                    let tx = preview_rect.max.x + 8.0 * cam.zoom;
                    let line1 = format!("{} bullets · spd {}", v.count, v.speed);
                    let line2 = if v.repeat > 1 {
                        format!("×{} rep · turn {}°", v.repeat, v.turn)
                    } else if v.aimed {
                        format!("Aimed · spread {}°", v.spread)
                    } else {
                        format!("Angle {}° · r={}", v.angle, v.radius)
                    };
                    let mut line3 = format!("wait {:.2}s", v.wait as f32 / 120.0);
                    if v.curve != 0 {
                        line3.push_str(&format!(" · curve {}", v.curve));
                    } else if v.acceleration != 0 {
                        line3.push_str(&format!(" · accel {}", v.acceleration));
                    }
                    painter.text(
                        Pos2::new(tx, body_rect.min.y + 8.0 * cam.zoom),
                        Align2::LEFT_CENTER,
                        line1,
                        small_font.clone(),
                        Color32::from_rgb(232, 238, 255),
                    );
                    painter.text(
                        Pos2::new(tx, body_rect.min.y + 26.0 * cam.zoom),
                        Align2::LEFT_CENTER,
                        line2,
                        small_font.clone(),
                        Color32::from_rgb(142, 224, 255),
                    );
                    painter.text(
                        Pos2::new(tx, body_rect.min.y + 44.0 * cam.zoom),
                        Align2::LEFT_CENTER,
                        line3,
                        small_font.clone(),
                        muted,
                    );
                }

                NodeKind::Wave(w) => {
                    let radar_w = 42.0 * cam.zoom;
                    let radar_h = (body_rect.height()).min(56.0 * cam.zoom);
                    let radar_rect = Rect::from_min_size(body_rect.min, Vec2::new(radar_w, radar_h));
                    draw_wave_mini_preview(&painter, radar_rect, w);

                    let tx = radar_rect.max.x + 8.0 * cam.zoom;
                    let enemy_name = resolve_display_enemy(project, nid, &w.fallback_enemy);
                    let count_str = if w.formation == FormationKind::Single {
                        format!("1× {enemy_name}")
                    } else {
                        format!("{}× {enemy_name} ({})", w.formation_count, w.formation.label())
                    };
                    let enemy_pill = Rect::from_min_size(
                        Pos2::new(tx, body_rect.min.y + 1.0 * cam.zoom),
                        Vec2::new((body_rect.max.x - tx).max(40.0), 19.0 * cam.zoom),
                    );
                    painter.rect_filled(enemy_pill, 4.0, Color32::from_rgb(76, 34, 52));
                    painter.rect_stroke(enemy_pill, 4.0, Stroke::new(1.0, Color32::from_rgb(210, 95, 130)), StrokeKind::Inside);
                    painter.text(
                        Pos2::new(enemy_pill.min.x + 6.0 * cam.zoom, enemy_pill.center().y),
                        Align2::LEFT_CENTER,
                        count_str,
                        small_font.clone(),
                        Color32::from_rgb(255, 200, 218),
                    );
                    pill_hits.push((enemy_pill, None, true));

                    // Pattern pill (override or enemy's default pattern)
                    let (pat_name, pat_id) = resolve_display_pattern(
                        project,
                        nid,
                        2,
                        w.fallback_pattern.as_deref().unwrap_or(""),
                    );
                    if !pat_name.is_empty() {
                        let pat_pill = Rect::from_min_size(
                            Pos2::new(tx, body_rect.min.y + 24.0 * cam.zoom),
                            Vec2::new((body_rect.max.x - tx).max(40.0), 19.0 * cam.zoom),
                        );
                        painter.rect_filled(pat_pill, 4.0, Color32::from_rgb(22, 62, 74));
                        painter.rect_stroke(pat_pill, 4.0, Stroke::new(1.0, Color32::from_rgb(72, 210, 175)), StrokeKind::Inside);
                        painter.text(
                            Pos2::new(pat_pill.min.x + 6.0 * cam.zoom, pat_pill.center().y),
                            Align2::LEFT_CENTER,
                            format!("✦ {pat_name} ↗"),
                            small_font.clone(),
                            Color32::from_rgb(160, 250, 224),
                        );
                        if pat_id.is_some() {
                            pill_hits.push((pat_pill, pat_id, false));
                        }
                    } else {
                        painter.text(
                            Pos2::new(tx, body_rect.min.y + 33.0 * cam.zoom),
                            Align2::LEFT_CENTER,
                            format!("hold {:.1}s · gap {:.2}s", w.hold as f32 / 120.0, w.formation_every as f32 / 120.0),
                            small_font.clone(),
                            muted,
                        );
                    }
                }

                NodeKind::BossPhase(ph) => {
                    let (pat_name, pat_id) = resolve_display_pattern(project, nid, 1, &ph.fallback_pattern);
                    let pat_pill = Rect::from_min_size(
                        body_rect.min,
                        Vec2::new(body_rect.width(), 20.0 * cam.zoom),
                    );
                    painter.rect_filled(pat_pill, 4.0, Color32::from_rgb(22, 62, 74));
                    painter.rect_stroke(pat_pill, 4.0, Stroke::new(1.0, Color32::from_rgb(78, 224, 182)), StrokeKind::Inside);
                    painter.text(
                        Pos2::new(pat_pill.min.x + 7.0 * cam.zoom, pat_pill.center().y),
                        Align2::LEFT_CENTER,
                        if pat_name.is_empty() {
                            "✦ (select pattern)".into()
                        } else {
                            format!("✦ Pattern: {pat_name} ↗")
                        },
                        small_font.clone(),
                        Color32::from_rgb(165, 252, 228),
                    );
                    if pat_id.is_some() {
                        pill_hits.push((pat_pill, pat_id, false));
                    }
                    painter.text(
                        Pos2::new(body_rect.min.x, body_rect.min.y + 33.0 * cam.zoom),
                        Align2::LEFT_CENTER,
                        format!(
                            "HP {} · {}s · {}{}",
                            ph.health,
                            ph.seconds,
                            ph.movement.short_label(),
                            if ph.survival { " · Survival" } else { "" }
                        ),
                        small_font.clone(),
                        muted,
                    );
                }

                NodeKind::Dialogue(d) => {
                    for (idx, line) in d.lines.iter().take(2).enumerate() {
                        let snippet: String = line.text.chars().take(24).collect();
                        let col = if line.side == SideKind::Left {
                            Color32::from_rgb(135, 225, 255)
                        } else {
                            Color32::from_rgb(255, 195, 130)
                        };
                        painter.text(
                            Pos2::new(body_rect.min.x, body_rect.min.y + (9.0 + idx as f32 * 17.0) * cam.zoom),
                            Align2::LEFT_CENTER,
                            format!("{}: \"{snippet}\"", line.speaker),
                            small_font.clone(),
                            col,
                        );
                    }
                }

                _ => {
                    let mut summary = node.summary();
                    if summary.len() > 34 {
                        summary.truncate(33);
                        summary.push('…');
                    }
                    painter.text(
                        Pos2::new(body_rect.min.x, body_rect.center().y),
                        Align2::LEFT_CENTER,
                        summary,
                        small_font.clone(),
                        muted,
                    );
                }
            }
        }

        // Pins
        let pin_font = FontId::proportional((10.5 * cam.zoom).clamp(7.0, 15.0));
        for port in visible_ports(node, view) {
            let Some(wp) = pin_world_pos(node, view, port.dir, port.slot) else {
                continue;
            };
            let sp = cam.world_to_screen(rect.min, wp);
            let pin_ref = PinRef {
                node: nid,
                slot: port.slot,
                dir: port.dir,
            };
            let is_hovered = hovered_pin.is_some_and(|(p, _, _)| p == pin_ref);
            let compat = state
                .dragging_wire
                .map(|(from_pin, _)| project.can_connect(from_pin, pin_ref));

            let base_col = port_color(port.port_type);
            let col = match compat {
                Some(true) => Color32::WHITE,
                Some(false) => {
                    Color32::from_rgba_unmultiplied(base_col.r(), base_col.g(), base_col.b(), 45)
                }
                None => base_col,
            };
            let r = ((if is_hovered || compat == Some(true) { 6.2 } else { 4.8 }) * cam.zoom)
                .clamp(3.0, 9.5);
            painter.circle_filled(sp, r, col);
            painter.circle_stroke(sp, r, Stroke::new(1.2, Color32::from_rgb(16, 18, 26)));

            if cam.zoom >= 0.45 {
                let (align, tx) = match port.dir {
                    PortDir::In => (Align2::LEFT_CENTER, sp.x + 9.0 * cam.zoom),
                    PortDir::Out => (Align2::RIGHT_CENTER, sp.x - 9.0 * cam.zoom),
                };
                painter.text(
                    Pos2::new(tx, sp.y),
                    align,
                    port.label,
                    pin_font.clone(),
                    Color32::from_rgb(206, 212, 236),
                );
            }
        }
    }

    // Handle click on inline clickable pills (Pattern jump / Enemy setup jump) or node selection
    if response.clicked_by(PointerButton::Primary) && !space_held {
        let mut pill_clicked = false;
        if let Some(mp) = pointer_in_canvas {
            for (prect, pat_id, to_setup) in &pill_hits {
                if prect.contains(mp) {
                    if let Some(pid) = pat_id {
                        action.jump_to_pattern = Some(*pid);
                        pill_clicked = true;
                        break;
                    } else if *to_setup {
                        action.jump_to_setup = true;
                        pill_clicked = true;
                        break;
                    }
                }
            }
        }
        if !pill_clicked {
            let shift = ui.input(|i| i.modifiers.shift);
            if let Some(nid) = hovered_node {
                if shift {
                    if !state.selected_nodes.remove(&nid) {
                        state.selected_nodes.insert(nid);
                    }
                } else {
                    state.selected_nodes.clear();
                    state.selected_nodes.insert(nid);
                }
                state.selected_edge = None;
            } else if let Some(eid) = hovered_edge {
                state.selected_nodes.clear();
                state.selected_edge = Some(eid);
            } else if hovered_pin.is_none() {
                state.selected_nodes.clear();
                state.selected_edge = None;
            }
        }
    }

    // Double-click a Pattern node in Overview -> open its focused Pattern Diagram!
    if response.double_clicked_by(PointerButton::Primary)
        && let Some(nid) = hovered_node
        && matches!(project.nodes[&nid].kind, NodeKind::Pattern(_))
    {
        action.jump_to_pattern = Some(nid);
    }

    // 3. Active dragged wire
    if let Some((from_pin, from_type)) = state.dragging_wire
        && let Some(src_node) = project.nodes.get(&from_pin.node)
        && let Some(wp) = pin_world_pos(src_node, view, from_pin.dir, from_pin.slot)
        && let Some(mp) = pointer
    {
        let start = cam.world_to_screen(rect.min, wp);
        let (p0, p3) = match from_pin.dir {
            PortDir::Out => (start, mp),
            PortDir::In => (mp, start),
        };
        draw_wire(&painter, [p0, p3], cam.zoom, port_color(from_type), 2.6, false, true);
    }

    // 4. Marquee selection box
    if let (Some(start), Some(cur)) = (state.marquee_start, pointer) {
        let mrect = Rect::from_two_pos(start, cur);
        painter.rect_filled(mrect, 2.0, Color32::from_rgba_unmultiplied(120, 190, 255, 36));
        painter.rect_stroke(
            mrect,
            2.0,
            Stroke::new(1.2, Color32::from_rgb(130, 200, 255)),
            StrokeKind::Inside,
        );
    }

    // 5. Error tooltip
    if let Some(err) = tooltip_error {
        egui::Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            ui.make_persistent_id("node_error_tooltip"),
            egui::PopupAnchor::Pointer,
        )
        .show(|ui| {
            ui.colored_label(Color32::from_rgb(255, 115, 120), format!("Error: {err}"));
        });
    }

    // 6. Minimap (only when graph has > 5 nodes)
    if visible_ids.len() > 5 {
        draw_minimap(&painter, rect, project, view, &visible_ids, &cam, &state.selected_nodes);
    }

    // 7. Subtle shortcut footer
    painter.text(
        Pos2::new(rect.min.x + 12.0, rect.max.y - 10.0),
        Align2::LEFT_BOTTOM,
        "Click ✦ pattern pills to jump · Drag pins to wire · Right-click: Add / Disconnect · Scroll: Zoom · F: Fit",
        FontId::proportional(11.0),
        Color32::from_rgba_unmultiplied(165, 174, 204, 175),
    );

    // 8. Spawn popup
    if let Some(menu) = state.spawn_menu.clone() {
        let mut close = false;
        egui::Area::new(ui.make_persistent_id("canvas_spawn_menu"))
            .fixed_pos(menu.screen_pos)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .fill(Color32::from_rgb(24, 27, 38))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(80, 90, 125)))
                    .show(ui, |ui| {
                        ui.set_min_width(195.0);
                        if let Some((_, pt)) = menu.from_pin {
                            ui.label(
                                egui::RichText::new(format!("Connect {} to...", pt.label()))
                                    .strong()
                                    .color(port_color(pt)),
                            );
                        } else {
                            ui.label(egui::RichText::new("Add Node").strong());
                        }
                        ui.separator();

                        let mut last_group = "";
                        let mut any_shown = false;
                        for (group, label, ctor) in spawn_catalog() {
                            let sample = ctor();
                            // Filter irrelevant groups in focused views
                            if menu.from_pin.is_none() {
                                match view {
                                    EditorView::Pattern(_) if group != "Patterns" => continue,
                                    EditorView::Stage(_) if group != "Stage Flow" => continue,
                                    _ => {}
                                }
                            }
                            let matching_slot = menu.from_pin.and_then(|(from_pin, pt)| {
                                let want_dir = match from_pin.dir {
                                    PortDir::Out => PortDir::In,
                                    PortDir::In => PortDir::Out,
                                };
                                sample
                                    .ports()
                                    .iter()
                                    .find(|p| p.dir == want_dir && p.port_type == pt)
                                    .map(|p| (p.slot, want_dir))
                            });
                            if menu.from_pin.is_some() && matching_slot.is_none() {
                                continue;
                            }
                            any_shown = true;
                            if group != last_group {
                                if !last_group.is_empty() {
                                    ui.separator();
                                }
                                ui.label(
                                    egui::RichText::new(group)
                                        .small()
                                        .color(Color32::from_rgb(145, 155, 190)),
                                );
                                last_group = group;
                            }
                            if ui.button(label).clicked() {
                                action.push_undo = true;
                                let nid = project.add_node(menu.world_pos, sample);
                                if let (Some((from_pin, _)), Some((slot, dir))) =
                                    (menu.from_pin, matching_slot)
                                {
                                    project.connect(
                                        from_pin,
                                        PinRef {
                                            node: nid,
                                            slot,
                                            dir,
                                        },
                                    );
                                }
                                state.selected_nodes.clear();
                                state.selected_nodes.insert(nid);
                                action.mutated = true;
                                close = true;
                            }
                        }
                        if !any_shown {
                            ui.label("No compatible nodes");
                        }
                        ui.separator();
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
            });
        if close || ui.input(|i| i.key_pressed(Key::Escape)) {
            state.spawn_menu = None;
        }
    }

    // 9. Node right-click context menu
    if let Some((nid, pos)) = state.node_context_menu {
        let mut close = false;
        if let Some(node) = project.nodes.get(&nid) {
            let is_pattern = matches!(node.kind, NodeKind::Pattern(_));
            egui::Area::new(ui.make_persistent_id("node_context_menu"))
                .fixed_pos(pos)
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(Color32::from_rgb(24, 27, 38))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(80, 90, 125)))
                        .show(ui, |ui| {
                            ui.set_min_width(170.0);
                            if is_pattern && ui.button("Open Pattern Diagram").clicked() {
                                action.jump_to_pattern = Some(nid);
                                close = true;
                            }
                            if ui.button("Duplicate (Cmd/Ctrl+D)").clicked() {
                                action.duplicate_selected = true;
                                close = true;
                            }
                            if ui.button("Disconnect Wires").clicked() {
                                action.push_undo = true;
                                project.edges.retain(|e| e.from_node != nid && e.to_node != nid);
                                action.mutated = true;
                                close = true;
                            }
                            ui.separator();
                            if ui
                                .button(
                                    egui::RichText::new("Delete Node")
                                        .color(Color32::from_rgb(255, 110, 120)),
                                )
                                .clicked()
                            {
                                action.delete_selected = true;
                                close = true;
                            }
                        });
                });
        } else {
            close = true;
        }
        if close || ui.input(|i| i.key_pressed(Key::Escape)) {
            state.node_context_menu = None;
        }
    }

    action
}

fn draw_minimap(
    painter: &Painter,
    canvas: Rect,
    project: &DiagramProject,
    view: EditorView,
    visible_ids: &[NodeId],
    cam: &Camera,
    selected: &BTreeSet<NodeId>,
) {
    if canvas.width() < 340.0 || canvas.height() < 260.0 {
        return;
    }
    let map_size = Vec2::new(150.0, 96.0);
    let map_rect = Rect::from_min_size(
        Pos2::new(canvas.max.x - map_size.x - 12.0, canvas.max.y - map_size.y - 26.0),
        map_size,
    );
    painter.rect_filled(map_rect, 6.0, Color32::from_rgba_unmultiplied(12, 14, 22, 210));
    painter.rect_stroke(
        map_rect,
        6.0,
        Stroke::new(1.0, Color32::from_rgb(60, 68, 96)),
        StrokeKind::Inside,
    );

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &id in visible_ids {
        let n = &project.nodes[&id];
        min_x = min_x.min(n.pos[0]);
        min_y = min_y.min(n.pos[1]);
        max_x = max_x.max(n.pos[0] + NODE_WIDTH);
        max_y = max_y.max(n.pos[1] + node_height(n, view));
    }
    if !min_x.is_finite() {
        return;
    }
    let pad = 60.0;
    min_x -= pad;
    min_y -= pad;
    max_x += pad;
    max_y += pad;
    let scale = ((map_size.x - 10.0) / (max_x - min_x).max(1.0))
        .min((map_size.y - 10.0) / (max_y - min_y).max(1.0));
    let to_map = |wx: f32, wy: f32| {
        Pos2::new(
            map_rect.min.x + 5.0 + (wx - min_x) * scale,
            map_rect.min.y + 5.0 + (wy - min_y) * scale,
        )
    };

    for &id in visible_ids {
        let n = &project.nodes[&id];
        let r = Rect::from_min_max(
            to_map(n.pos[0], n.pos[1]),
            to_map(n.pos[0] + NODE_WIDTH, n.pos[1] + node_height(n, view)),
        );
        let col = if selected.contains(&id) {
            Color32::from_rgb(245, 224, 130)
        } else {
            header_color(n)
        };
        painter.rect_filled(r, 1.5, col);
    }

    let vp_min = cam.screen_to_world(canvas.min, canvas.min);
    let vp_max = cam.screen_to_world(canvas.min, canvas.max);
    let vp_rect = Rect::from_min_max(to_map(vp_min[0], vp_min[1]), to_map(vp_max[0], vp_max[1]))
        .intersect(map_rect);
    if vp_rect.width() > 2.0 && vp_rect.height() > 2.0 {
        painter.rect_stroke(
            vp_rect,
            1.0,
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(210, 225, 255, 190)),
            StrokeKind::Inside,
        );
    }
}

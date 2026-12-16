//! Interactive pan/zoom node-diagram canvas rendered directly with `egui::Painter`.

use crate::compile::CompileReport;
use crate::model::*;
use egui::{
    Color32, CornerRadius, FontId, Key, Painter, PointerButton, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2,
};
use std::collections::{BTreeMap, BTreeSet};

pub const NODE_WIDTH: f32 = 228.0;
const HEADER_HEIGHT: f32 = 26.0;
const PIN_ROW_HEIGHT: f32 = 22.0;
const SUMMARY_HEIGHT: f32 = 26.0;
const BOTTOM_PAD: f32 = 8.0;

#[derive(Clone, Debug)]
pub struct Camera {
    /// World point at the top-left of the canvas rect.
    pub pan: Vec2,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pan: Vec2::new(-20.0, -10.0),
            zoom: 0.85,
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
    /// If opened by dropping a wire on empty space, auto-connect to this pin.
    pub from_pin: Option<(PinRef, PortType)>,
}

#[derive(Default)]
pub struct CanvasState {
    pub cameras: BTreeMap<WorkspaceTab, Camera>,
    pub selected_nodes: BTreeSet<NodeId>,
    pub selected_edge: Option<EdgeId>,
    pub dragging_nodes: bool,
    pub drag_snapshot_taken: bool,
    pub dragging_wire: Option<(PinRef, PortType)>,
    pub marquee_start: Option<Pos2>,
    pub spawn_menu: Option<PendingSpawnMenu>,
    pub node_context_menu: Option<(NodeId, Pos2)>,
}

#[derive(Default)]
pub struct CanvasAction {
    pub mutated: bool,
    pub push_undo: bool,
    pub isolate_pattern: Option<NodeId>,
    pub delete_selected: bool,
    pub duplicate_selected: bool,
}

impl CanvasState {
    pub fn primary_selected(&self) -> Option<NodeId> {
        self.selected_nodes.iter().next().copied()
    }

    pub fn camera_mut(&mut self, tab: WorkspaceTab) -> &mut Camera {
        self.cameras.entry(tab).or_default()
    }

    pub fn fit_view(&mut self, tab: WorkspaceTab, project: &DiagramProject, canvas_size: Vec2) {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for n in project.nodes.values().filter(|n| tab.includes(&n.kind)) {
            let h = node_height(n);
            min_x = min_x.min(n.pos[0]);
            min_y = min_y.min(n.pos[1]);
            max_x = max_x.max(n.pos[0] + NODE_WIDTH);
            max_y = max_y.max(n.pos[1] + h);
        }
        if !min_x.is_finite() {
            return;
        }
        let pad = 60.0;
        let world_w = (max_x - min_x + pad * 2.0).max(200.0);
        let world_h = (max_y - min_y + pad * 2.0).max(200.0);
        let zoom = (canvas_size.x / world_w)
            .min(canvas_size.y / world_h)
            .clamp(0.3, 1.35);
        let center_x = (min_x + max_x) * 0.5;
        let center_y = (min_y + max_y) * 0.5;
        let cam = self.camera_mut(tab);
        cam.zoom = zoom;
        cam.pan = Vec2::new(
            center_x - canvas_size.x / (2.0 * zoom),
            center_y - canvas_size.y / (2.0 * zoom),
        );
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

fn header_color(node: &GraphNode) -> Color32 {
    match &node.kind {
        NodeKind::Game(_) => Color32::from_rgb(35, 112, 86),
        NodeKind::Player(_)
        | NodeKind::Weapon(_)
        | NodeKind::Ability(_)
        | NodeKind::Reaction(_)
        | NodeKind::Difficulty(_) => Color32::from_rgb(42, 92, 74),
        NodeKind::Pattern(_) => Color32::from_rgb(25, 108, 138),
        NodeKind::Volley(_) => Color32::from_rgb(32, 86, 120),
        NodeKind::Transform(_) => Color32::from_rgb(118, 48, 140),
        NodeKind::Glide(_) => Color32::from_rgb(44, 104, 118),
        NodeKind::Enemy(_) => Color32::from_rgb(148, 52, 84),
        NodeKind::Boss(_) => Color32::from_rgb(168, 86, 32),
        NodeKind::BossPhase(_) => Color32::from_rgb(145, 72, 34),
        NodeKind::Stage(_) | NodeKind::StageEnd => Color32::from_rgb(82, 66, 156),
        NodeKind::Wave(_)
        | NodeKind::Wait(_)
        | NodeKind::Clear
        | NodeKind::Dialogue(_)
        | NodeKind::Music(_) => Color32::from_rgb(64, 58, 128),
    }
}

pub fn node_height(node: &GraphNode) -> f32 {
    let ins = node
        .ports()
        .iter()
        .filter(|p| p.dir == PortDir::In)
        .count();
    let outs = node
        .ports()
        .iter()
        .filter(|p| p.dir == PortDir::Out)
        .count();
    let rows = ins.max(outs).max(1) as f32;
    HEADER_HEIGHT + SUMMARY_HEIGHT + rows * PIN_ROW_HEIGHT + BOTTOM_PAD
}

fn pin_world_pos(node: &GraphNode, dir: PortDir, slot: u8) -> Option<[f32; 2]> {
    let mut row = 0usize;
    for p in node.ports() {
        if p.dir == dir {
            if p.slot == slot {
                let x = match dir {
                    PortDir::In => node.pos[0],
                    PortDir::Out => node.pos[0] + NODE_WIDTH,
                };
                let y = node.pos[1]
                    + HEADER_HEIGHT
                    + SUMMARY_HEIGHT
                    + (row as f32 + 0.5) * PIN_ROW_HEIGHT;
                return Some([x, y]);
            }
            row += 1;
        }
    }
    None
}

fn cubic_bezier_points(p0: Pos2, p3: Pos2) -> [Pos2; 4] {
    let dx = ((p3.x - p0.x).abs() * 0.5).clamp(40.0, 220.0);
    let p1 = Pos2::new(p0.x + dx, p0.y);
    let p2 = Pos2::new(p3.x - dx, p3.y);
    [p0, p1, p2, p3]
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

fn dist_to_cubic(pts: [Pos2; 4], target: Pos2) -> f32 {
    let mut best = f32::INFINITY;
    let steps = 20;
    let mut prev = pts[0];
    for i in 1..=steps {
        let cur = eval_cubic(pts, i as f32 / steps as f32);
        let d = dist_to_segment(target, prev, cur);
        if d < best {
            best = d;
        }
        prev = cur;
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
    p0: Pos2,
    p3: Pos2,
    color: Color32,
    width: f32,
    selected: bool,
    active: bool,
) {
    let pts = cubic_bezier_points(p0, p3);
    if selected || active {
        let glow = if selected {
            Color32::from_rgba_unmultiplied(255, 255, 255, 100)
        } else {
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 110)
        };
        painter.add(Shape::CubicBezier(egui::epaint::CubicBezierShape::from_points_stroke(
            pts,
            false,
            Color32::TRANSPARENT,
            Stroke::new(width + 4.5, glow),
        )));
    }
    painter.add(Shape::CubicBezier(egui::epaint::CubicBezierShape::from_points_stroke(
        pts,
        false,
        Color32::TRANSPARENT,
        Stroke::new(width, color),
    )));

    // Subtle directional chevron at midpoint
    let mid = eval_cubic(pts, 0.5);
    let ahead = eval_cubic(pts, 0.54);
    let dir = (ahead - mid).normalized();
    if dir.length_sq() > 0.5 {
        let perp = Vec2::new(-dir.y, dir.x);
        let tip = mid + dir * (4.5 + width);
        let left = mid - dir * 3.5 + perp * 4.0;
        let right = mid - dir * 3.5 - perp * 4.0;
        painter.add(Shape::convex_polygon(vec![tip, left, right], color, Stroke::NONE));
    }
}

pub type SpawnEntry = (&'static str, &'static str, fn() -> NodeKind);

/// Catalog of spawnable nodes for context menus and quick-create popups.
pub fn spawn_catalog() -> Vec<SpawnEntry> {
    vec![
        ("Setup", "Game Setup", || NodeKind::Game(GameData::default())),
        ("Setup", "Player", || NodeKind::Player(PlayerData::default())),
        ("Setup", "Weapon Emitter", || NodeKind::Weapon(WeaponData::default())),
        ("Setup", "Ability", || NodeKind::Ability(AbilityData::default())),
        ("Setup", "Event Reaction", || NodeKind::Reaction(ReactionData::default())),
        ("Setup", "Difficulty Override", || NodeKind::Difficulty(DifficultyData::default())),
        ("Patterns", "Pattern Entry", || NodeKind::Pattern(PatternData::default())),
        ("Patterns", "Volley (Ring/Fan/...)", || NodeKind::Volley(VolleyData::default())),
        ("Patterns", "Bullet Split / Transform", || NodeKind::Transform(TransformData::default())),
        ("Patterns", "Boss Glide Move", || NodeKind::Glide(GlideData::default())),
        ("Actors", "Enemy Template", || NodeKind::Enemy(EnemyData::default())),
        ("Actors", "Boss Encounter", || NodeKind::Boss(BossData::default())),
        ("Actors", "Boss Phase / Spell", || NodeKind::BossPhase(BossPhaseData::default())),
        ("Stage Flow", "Stage Entry", || NodeKind::Stage(StageData::default())),
        ("Stage Flow", "Enemy Wave / Formation", || NodeKind::Wave(WaveData::default())),
        ("Stage Flow", "Wait Delay", || NodeKind::Wait(WaitData::default())),
        ("Stage Flow", "Wait Until Clear", || NodeKind::Clear),
        ("Stage Flow", "Dialogue Scene", || NodeKind::Dialogue(DialogueData::default())),
        ("Stage Flow", "Music Track", || NodeKind::Music(MusicData::default())),
        ("Stage Flow", "Stage Clear (End)", || NodeKind::StageEnd),
    ]
}

/// Render and interact with the full diagram canvas.
pub fn show_canvas(
    ui: &mut Ui,
    tab: WorkspaceTab,
    project: &mut DiagramProject,
    report: &CompileReport,
    active_nodes: &BTreeSet<NodeId>,
    state: &mut CanvasState,
) -> CanvasAction {
    let mut action = CanvasAction::default();
    let avail = ui.available_size();
    let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    // Background
    painter.rect_filled(rect, 0.0, Color32::from_rgb(16, 18, 26));

    // Read camera copy for drawing
    let cam = state.cameras.entry(tab).or_default().clone();

    // Adaptive grid
    let step = 32.0 * cam.zoom;
    if step >= 8.0 {
        let ox = (-cam.pan.x * cam.zoom).rem_euclid(step);
        let oy = (-cam.pan.y * cam.zoom).rem_euclid(step);
        let major_step = step * 4.0;
        let mox = (-cam.pan.x * cam.zoom).rem_euclid(major_step);
        let moy = (-cam.pan.y * cam.zoom).rem_euclid(major_step);

        let minor_col = Color32::from_rgba_unmultiplied(65, 72, 98, 45);
        let major_col = Color32::from_rgba_unmultiplied(85, 96, 130, 75);

        let mut x = rect.min.x + ox;
        while x < rect.max.x {
            painter.line_segment(
                [Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)],
                Stroke::new(1.0, minor_col),
            );
            x += step;
        }
        let mut y = rect.min.y + oy;
        while y < rect.max.y {
            painter.line_segment(
                [Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)],
                Stroke::new(1.0, minor_col),
            );
            y += step;
        }
        let mut mx = rect.min.x + mox;
        while mx < rect.max.x {
            painter.line_segment(
                [Pos2::new(mx, rect.min.y), Pos2::new(mx, rect.max.y)],
                Stroke::new(1.0, major_col),
            );
            mx += major_step;
        }
        let mut my = rect.min.y + moy;
        while my < rect.max.y {
            painter.line_segment(
                [Pos2::new(rect.min.x, my), Pos2::new(rect.max.x, my)],
                Stroke::new(1.0, major_col),
            );
            my += major_step;
        }
    }

    // Collect visible nodes
    let visible_ids: Vec<NodeId> = project
        .nodes
        .values()
        .filter(|n| tab.includes(&n.kind))
        .map(|n| n.id)
        .collect();
    let visible_set: BTreeSet<NodeId> = visible_ids.iter().copied().collect();

    // Pointer position & hover hit-tests
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let pointer_in_canvas = pointer.filter(|p| rect.contains(*p));
    let pin_hit_radius = (9.0 * cam.zoom).clamp(7.0, 14.0);

    // Hit-test pins first
    let mut hovered_pin: Option<(PinRef, PortType, Pos2)> = None;
    if let Some(mp) = pointer_in_canvas {
        'pin_scan: for &nid in visible_ids.iter().rev() {
            let node = &project.nodes[&nid];
            for port in node.ports() {
                if let Some(wp) = pin_world_pos(node, port.dir, port.slot) {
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
                [node.pos[0] + NODE_WIDTH, node.pos[1] + node_height(node)],
            );
            if Rect::from_min_max(tl, br).contains(mp) {
                hovered_node = Some(nid);
                break;
            }
        }
    }

    // Hit-test edges
    let mut hovered_edge: Option<EdgeId> = None;
    if hovered_pin.is_none()
        && hovered_node.is_none()
        && let Some(mp) = pointer_in_canvas
    {
        let mut best_d = 9.0f32;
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
            let (Some(p0w), Some(p3w)) = (
                pin_world_pos(src, PortDir::Out, edge.from_slot),
                pin_world_pos(dst, PortDir::In, edge.to_slot),
            ) else {
                continue;
            };
            let pts = cubic_bezier_points(
                cam.world_to_screen(rect.min, p0w),
                cam.world_to_screen(rect.min, p3w),
            );
            let d = dist_to_cubic(pts, mp);
            if d < best_d {
                best_d = d;
                hovered_edge = Some(edge.id);
            }
        }
    }

    // Handle zoom (cursor-centered)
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
            let cam_mut = state.camera_mut(tab);
            let before = cam_mut.screen_to_world(rect.min, mp);
            cam_mut.zoom = (cam_mut.zoom * factor).clamp(0.25, 2.25);
            let after = cam_mut.screen_to_world(rect.min, mp);
            cam_mut.pan.x += before[0] - after[0];
            cam_mut.pan.y += before[1] - after[1];
        }
    }

    // Panning (middle button, or Space + primary button)
    let space_held = ui.input(|i| i.key_down(Key::Space));
    let middle_drag = response.dragged_by(PointerButton::Middle)
        || (space_held && response.dragged_by(PointerButton::Primary));
    if middle_drag {
        let delta = response.drag_delta();
        let cam_mut = state.camera_mut(tab);
        cam_mut.pan -= delta / cam_mut.zoom;
    }

    // Close context menus on left click outside
    if response.clicked_by(PointerButton::Primary) {
        state.spawn_menu = None;
        state.node_context_menu = None;
    }

    // Right-click handling: disconnect wire, node menu, or spawn menu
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
                world_pos: state.camera_mut(tab).screen_to_world(rect.min, mp),
                from_pin: None,
            });
        }
    }

    // Primary drag start (wire, node move, or marquee box)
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

    // Dragging nodes
    if state.dragging_nodes && response.dragged_by(PointerButton::Primary) {
        let delta = response.drag_delta();
        if delta.length_sq() > 0.01 {
            if !state.drag_snapshot_taken {
                action.push_undo = true;
                state.drag_snapshot_taken = true;
            }
            let zoom = state.camera_mut(tab).zoom;
            let world_delta = delta / zoom;
            for &nid in &state.selected_nodes {
                if let Some(n) = project.nodes.get_mut(&nid) {
                    n.pos[0] += world_delta.x;
                    n.pos[1] += world_delta.y;
                }
            }
        }
    }

    // Drag stopped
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
                // Dropped on empty canvas -> Quick-Spawn compatible node!
                state.spawn_menu = Some(PendingSpawnMenu {
                    screen_pos: mp,
                    world_pos: state.camera_mut(tab).screen_to_world(rect.min, mp),
                    from_pin: Some((from_pin, from_type)),
                });
            }
        }
        if let Some(start) = state.marquee_start.take()
            && let Some(end) = pointer_in_canvas
        {
            let mrect = Rect::from_two_pos(start, end);
            let cam_now = state.camera_mut(tab).clone();
            for &nid in &visible_ids {
                let node = &project.nodes[&nid];
                let tl = cam_now.world_to_screen(rect.min, node.pos);
                let br = cam_now.world_to_screen(
                    rect.min,
                    [node.pos[0] + NODE_WIDTH, node.pos[1] + node_height(node)],
                );
                if mrect.intersects(Rect::from_min_max(tl, br)) {
                    state.selected_nodes.insert(nid);
                }
            }
        }
        state.dragging_nodes = false;
        state.drag_snapshot_taken = false;
    }

    // Click selection (node / edge / empty)
    if response.clicked_by(PointerButton::Primary) && !space_held {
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

    // Double-click a Pattern node -> isolate it in preview!
    if response.double_clicked_by(PointerButton::Primary)
        && let Some(nid) = hovered_node
        && matches!(project.nodes[&nid].kind, NodeKind::Pattern(_))
    {
        action.isolate_pattern = Some(nid);
    }

    // Keyboard shortcuts when no text box has focus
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
            state.fit_view(tab, project, rect.size());
        }
        if ui.input(|i| i.modifiers.command && i.key_pressed(Key::D))
            && !state.selected_nodes.is_empty()
        {
            action.duplicate_selected = true;
        }
    }

    let cam = state.cameras.entry(tab).or_default().clone();

    // 1. Draw existing edges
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
        let (Some(p0w), Some(p3w)) = (
            pin_world_pos(src, PortDir::Out, edge.from_slot),
            pin_world_pos(dst, PortDir::In, edge.to_slot),
        ) else {
            continue;
        };
        let ptype = src
            .kind
            .port(PortDir::Out, edge.from_slot)
            .map(|p| p.port_type)
            .unwrap_or(PortType::StageFlow);
        let selected = state.selected_edge == Some(edge.id);
        let hovered = hovered_edge == Some(edge.id);
        let active = active_nodes.contains(&edge.from_node) || active_nodes.contains(&edge.to_node);
        let col = if selected {
            Color32::WHITE
        } else if hovered {
            Color32::from_rgb(255, 240, 190)
        } else {
            port_color(ptype)
        };
        let width = ((if selected || hovered { 3.2 } else { 2.2 }) * cam.zoom).clamp(1.2, 5.0);
        draw_wire(
            &painter,
            cam.world_to_screen(rect.min, p0w),
            cam.world_to_screen(rect.min, p3w),
            col,
            width,
            selected,
            active,
        );
    }

    // 2. Draw nodes
    let mut tooltip_error: Option<String> = None;
    for &nid in &visible_ids {
        let node = &project.nodes[&nid];
        let h = node_height(node);
        let tl = cam.world_to_screen(rect.min, node.pos);
        let br = cam.world_to_screen(rect.min, [node.pos[0] + NODE_WIDTH, node.pos[1] + h]);
        let nrect = Rect::from_min_max(tl, br);
        if !nrect.intersects(rect.expand(40.0)) {
            continue;
        }

        let is_selected = state.selected_nodes.contains(&nid);
        let is_active = active_nodes.contains(&nid);
        let node_err = report.node_errors.get(&nid);
        let rounding = CornerRadius::same((7.0 * cam.zoom).clamp(3.0, 12.0) as u8);

        // Live execution pulse glow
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

        // Drop shadow
        painter.rect_filled(
            nrect.translate(Vec2::new(3.0, 4.0) * cam.zoom),
            rounding,
            Color32::from_rgba_unmultiplied(0, 0, 0, 95),
        );

        // Body
        painter.rect_filled(nrect, rounding, Color32::from_rgb(28, 31, 44));

        // Header bar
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
            Stroke::new((1.5 * cam.zoom).max(1.0), Color32::from_rgb(130, 145, 190))
        } else {
            Stroke::new(1.0, Color32::from_rgb(56, 62, 86))
        };
        painter.rect_stroke(nrect, rounding, border_stroke, StrokeKind::Inside);

        // Title & summary (skip tiny text when zoomed way out)
        if cam.zoom >= 0.42 {
            let title_font = FontId::proportional((12.5 * cam.zoom).clamp(7.0, 19.0));
            let title_pos = Pos2::new(
                header_rect.min.x + 8.0 * cam.zoom,
                header_rect.center().y,
            );
            let mut title = node.title();
            if title.len() > 26 {
                title.truncate(25);
                title.push('…');
            }
            painter.text(
                title_pos,
                egui::Align2::LEFT_CENTER,
                title,
                title_font,
                Color32::from_rgb(244, 246, 255),
            );

            // Pattern stats badge or Error badge on header right
            if let Some(err) = node_err {
                let badge = Pos2::new(header_rect.max.x - 11.0 * cam.zoom, header_rect.center().y);
                painter.circle_filled(badge, 7.5 * cam.zoom, Color32::from_rgb(235, 58, 72));
                painter.text(
                    badge,
                    egui::Align2::CENTER_CENTER,
                    "!",
                    FontId::proportional((11.0 * cam.zoom).max(7.0)),
                    Color32::WHITE,
                );
                if hovered_node == Some(nid) {
                    tooltip_error = Some(err.clone());
                }
            } else if let Some(stats) = report.pattern_stats.get(&nid) {
                let tag = format!("{}b/{:.1}s", stats.projectiles_per_loop, stats.period_ticks as f32 / 120.0);
                painter.text(
                    Pos2::new(header_rect.max.x - 7.0 * cam.zoom, header_rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    tag,
                    FontId::monospace((9.5 * cam.zoom).clamp(6.0, 14.0)),
                    Color32::from_rgb(190, 245, 255),
                );
            }

            // Summary line
            let sum_font = FontId::proportional((10.5 * cam.zoom).clamp(6.5, 16.0));
            let sum_y = header_rect.max.y + SUMMARY_HEIGHT * 0.5 * cam.zoom;
            let mut summary = node.summary();
            if summary.len() > 34 {
                summary.truncate(33);
                summary.push('…');
            }
            painter.text(
                Pos2::new(nrect.min.x + 8.0 * cam.zoom, sum_y),
                egui::Align2::LEFT_CENTER,
                summary,
                sum_font,
                Color32::from_rgb(168, 176, 206),
            );
        }

        // Pins
        let pin_font = FontId::proportional((10.5 * cam.zoom).clamp(6.5, 16.0));
        for port in node.ports() {
            let Some(wp) = pin_world_pos(node, port.dir, port.slot) else {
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
                Some(false) => Color32::from_rgba_unmultiplied(base_col.r(), base_col.g(), base_col.b(), 45),
                None => base_col,
            };
            let r = ((if is_hovered || compat == Some(true) { 6.2 } else { 4.6 }) * cam.zoom)
                .clamp(3.0, 9.5);
            painter.circle_filled(sp, r, col);
            painter.circle_stroke(sp, r, Stroke::new(1.2, Color32::from_rgb(16, 18, 26)));

            if cam.zoom >= 0.45 {
                let (align, tx) = match port.dir {
                    PortDir::In => (egui::Align2::LEFT_CENTER, sp.x + 9.0 * cam.zoom),
                    PortDir::Out => (egui::Align2::RIGHT_CENTER, sp.x - 9.0 * cam.zoom),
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

    // 3. Active wire being dragged
    if let Some((from_pin, from_type)) = state.dragging_wire
        && let Some(src_node) = project.nodes.get(&from_pin.node)
        && let Some(wp) = pin_world_pos(src_node, from_pin.dir, from_pin.slot)
        && let Some(mp) = pointer
    {
        let start = cam.world_to_screen(rect.min, wp);
        let (p0, p3) = match from_pin.dir {
            PortDir::Out => (start, mp),
            PortDir::In => (mp, start),
        };
        draw_wire(&painter, p0, p3, port_color(from_type), 2.6, false, true);
    }

    // 4. Marquee selection box
    if let (Some(start), Some(cur)) = (state.marquee_start, pointer) {
        let mrect = Rect::from_two_pos(start, cur);
        painter.rect_filled(
            mrect,
            2.0,
            Color32::from_rgba_unmultiplied(120, 190, 255, 36),
        );
        painter.rect_stroke(
            mrect,
            2.0,
            Stroke::new(1.2, Color32::from_rgb(130, 200, 255)),
            StrokeKind::Inside,
        );
    }

    // 5. Error hover tooltip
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

    // 6. Corner Minimap
    draw_minimap(&painter, rect, project, tab, &cam, &state.selected_nodes);

    // 7. Canvas legend / shortcut hint pill
    painter.text(
        Pos2::new(rect.min.x + 12.0, rect.max.y - 12.0),
        egui::Align2::LEFT_BOTTOM,
        "Right-click: Add node / Disconnect wire · Middle-drag or Space+drag: Pan · Scroll: Zoom · F: Fit · Double-click Pattern: Isolate",
        FontId::proportional(11.0),
        Color32::from_rgba_unmultiplied(165, 174, 204, 185),
    );

    // 8. Spawn context popup (Right-click empty canvas or wire dropped in space)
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
                        ui.set_min_width(200.0);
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
                            if is_pattern && ui.button("Isolate in Preview").clicked() {
                                action.isolate_pattern = Some(nid);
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
    tab: WorkspaceTab,
    cam: &Camera,
    selected: &BTreeSet<NodeId>,
) {
    if canvas.width() < 320.0 || canvas.height() < 240.0 {
        return;
    }
    let map_size = Vec2::new(164.0, 108.0);
    let map_rect = Rect::from_min_size(
        Pos2::new(canvas.max.x - map_size.x - 12.0, canvas.max.y - map_size.y - 26.0),
        map_size,
    );
    painter.rect_filled(
        map_rect,
        6.0,
        Color32::from_rgba_unmultiplied(12, 14, 22, 210),
    );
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
    for n in project.nodes.values().filter(|n| tab.includes(&n.kind)) {
        min_x = min_x.min(n.pos[0]);
        min_y = min_y.min(n.pos[1]);
        max_x = max_x.max(n.pos[0] + NODE_WIDTH);
        max_y = max_y.max(n.pos[1] + node_height(n));
    }
    if !min_x.is_finite() {
        return;
    }
    let pad = 80.0;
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

    for n in project.nodes.values().filter(|n| tab.includes(&n.kind)) {
        let r = Rect::from_min_max(
            to_map(n.pos[0], n.pos[1]),
            to_map(n.pos[0] + NODE_WIDTH, n.pos[1] + node_height(n)),
        );
        let col = if selected.contains(&n.id) {
            Color32::from_rgb(245, 224, 130)
        } else {
            header_color(n)
        };
        painter.rect_filled(r, 1.5, col);
    }

    // Current viewport box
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

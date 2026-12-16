//! Live playable, scrubbable 120 Hz simulation preview panel with interactive
//! playfield gizmos (drag Wave waypoints, Boss home, and Glide targets directly!).

use crate::assets_cache::AssetCache;
use crate::compile::{CompileReport, expand_wave_formation};
use crate::model::*;
use crate::sim::{LiveSim, PreviewMode};
use danmaku_app::danmaku_game::{Difficulty, InputFrame, Outcome};
use egui::{
    Align2, Color32, ComboBox, CornerRadius, FontId, Key, Painter, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};

/// Time between preview repaints during playback.
const PLAYBACK_FRAME: std::time::Duration = std::time::Duration::from_micros(16_667);

const PLAYFIELD_W: f32 = 720.0;
const PLAYFIELD_H: f32 = 960.0;

#[derive(Default)]
pub struct PreviewState {
    pub show_gizmos: bool,
    pub play_keyboard: bool,
    pub dragging_handle: Option<GizmoHandle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoHandle {
    WaveStart(NodeId),
    WaveTarget(NodeId),
    BossHome(NodeId),
    GlideTarget(NodeId),
}

#[derive(Default)]
pub struct PreviewAction {
    pub project_mutated: bool,
    pub push_undo: bool,
}

fn read_keyboard_input(ui: &Ui, enabled: bool) -> InputFrame {
    if !enabled || ui.ctx().egui_wants_keyboard_input() {
        return InputFrame::NONE;
    }
    let mut f = InputFrame::NONE;
    ui.input(|i| {
        if i.key_down(Key::ArrowLeft) || i.key_down(Key::A) {
            f |= InputFrame::LEFT;
        }
        if i.key_down(Key::ArrowRight) || i.key_down(Key::D) {
            f |= InputFrame::RIGHT;
        }
        if i.key_down(Key::ArrowUp) || i.key_down(Key::W) {
            f |= InputFrame::UP;
        }
        if i.key_down(Key::ArrowDown) || i.key_down(Key::S) {
            f |= InputFrame::DOWN;
        }
        if i.key_down(Key::Z) || i.key_down(Key::J) {
            f |= InputFrame::SHOOT;
        }
        if i.modifiers.shift {
            f |= InputFrame::FOCUS;
        }
        if i.key_pressed(Key::X) || i.key_pressed(Key::K) {
            f |= InputFrame::ACTION_1;
        }
        if i.key_pressed(Key::C) {
            f |= InputFrame::ACTION_2;
        }
        if i.key_pressed(Key::V) {
            f |= InputFrame::ACTION_3;
        }
        if i.key_pressed(Key::B) {
            f |= InputFrame::ACTION_4;
        }
    });
    f
}

#[allow(clippy::too_many_arguments)]
pub fn show_preview_panel(
    ui: &mut Ui,
    project: &mut DiagramProject,
    report: &CompileReport,
    sim: &mut LiveSim,
    pstate: &mut PreviewState,
    cache: &mut AssetCache,
    selected_node: Option<NodeId>,
    selected_pattern: Option<NodeId>,
) -> PreviewAction {
    let mut action = PreviewAction::default();

    // 1. Mode & Difficulty bar
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Live Preview").strong());
        if ui
            .selectable_label(sim.mode == PreviewMode::FullCampaign, "Full Stage")
            .clicked()
            && sim.mode != PreviewMode::FullCampaign
        {
            sim.mode = PreviewMode::FullCampaign;
            sim.rebuild(project, report, selected_pattern);
        }
        if ui
            .selectable_label(sim.mode == PreviewMode::SelectedPattern, "Pattern Lab")
            .clicked()
            && sim.mode != PreviewMode::SelectedPattern
        {
            sim.mode = PreviewMode::SelectedPattern;
            sim.rebuild(project, report, selected_pattern);
        }
        ComboBox::from_id_salt("preview_diff")
            .width(74.0)
            .selected_text(format!("{:?}", sim.difficulty))
            .show_ui(ui, |ui| {
                for d in Difficulty::ALL {
                    if ui.selectable_value(&mut sim.difficulty, d, format!("{d:?}")).changed() {
                        sim.rebuild(project, report, selected_pattern);
                    }
                }
            });
    });

    // 2. Transport controls
    ui.horizontal_wrapped(|ui| {
        if ui.button(if sim.playing { "⏸ Pause" } else { "▶ Play" }).clicked() {
            sim.playing = !sim.playing;
        }
        if ui.button("⟲ Restart").clicked() {
            sim.rebuild(project, report, selected_pattern);
        }
        if ui.button("+1t").on_hover_text("Step 1 tick (1/120s)").clicked() {
            sim.playing = false;
            sim.step_ticks(1, InputFrame::NONE);
        }
        if ui.button("+10t").on_hover_text("Step 10 ticks").clicked() {
            sim.playing = false;
            sim.step_ticks(10, InputFrame::NONE);
        }
        for (spd, lbl) in [(0.25f32, ".25×"), (0.5, ".5×"), (1.0, "1×"), (2.0, "2×")] {
            if ui.selectable_label((sim.speed - spd).abs() < 0.01, lbl).clicked() {
                sim.speed = spd;
            }
        }
    });

    ui.horizontal_wrapped(|ui| {
        if ui.checkbox(&mut sim.invincible, "Invincible").changed() {
            sim.rebuild(project, report, selected_pattern);
        }
        ui.checkbox(&mut pstate.show_gizmos, "Gizmos");
        ui.checkbox(&mut pstate.play_keyboard, "Pilot (WASD/Z/X/Shift)");
        ui.checkbox(&mut sim.auto_skip_dialogue, "Auto-Skip Dialogue");
    });

    // 3. Deterministic timeline scrubber
    let cur_tick = sim.run.as_ref().map_or(0, |r| r.tick.0);
    let mut scrub = cur_tick;
    ui.horizontal(|ui| {
        ui.label("Scrub:");
        let max_t = sim.scrub_max_ticks.max(cur_tick + 1);
        let slider = egui::Slider::new(&mut scrub, 0..=max_t)
            .suffix("t")
            .show_value(true);
        if ui.add(slider).changed() {
            sim.playing = false;
            sim.scrub_to(scrub, project, report, selected_pattern);
        }
    });

    // 4. Advance simulation if playing; a run that has ended stops repainting.
    let live = sim.run.as_ref().is_some_and(|r| r.outcome.is_none());
    if sim.playing && live {
        let dt = ui.input(|i| i.unstable_dt).min(0.05);
        sim.tick_accumulator += dt * 120.0 * sim.speed;
        let ticks = (sim.tick_accumulator.floor() as u32).min(12);
        sim.tick_accumulator -= ticks as f32;
        if ticks > 0 {
            let input = read_keyboard_input(ui, pstate.play_keyboard);
            sim.step_ticks(ticks, input);
        }
        // The sim keeps its own 120 Hz clock; 60 repaints a second look the
        // same and keep high-refresh displays from redrawing the whole UI
        // at 120 Hz.
        ui.ctx().request_repaint_after(PLAYBACK_FRAME);
    }

    // 5. Playfield viewport (exact 3:4 aspect ratio = 720x960)
    let avail = ui.available_size();
    let footer_h = 54.0;
    let max_h = (avail.y - footer_h).max(180.0);
    let max_w = avail.x.max(140.0);
    let scale = (max_w / PLAYFIELD_W).min(max_h / PLAYFIELD_H);
    let view_size = Vec2::new(PLAYFIELD_W * scale, PLAYFIELD_H * scale);

    let (outer_rect, response) = ui.allocate_exact_size(
        Vec2::new(max_w, view_size.y),
        Sense::click_and_drag(),
    );
    let pf_rect = Rect::from_center_size(outer_rect.center(), view_size);
    let painter = ui.painter_at(pf_rect);

    let to_screen = |wx: f32, wy: f32| -> Pos2 {
        Pos2::new(pf_rect.min.x + wx * scale, pf_rect.min.y + wy * scale)
    };
    let to_world = |sp: Pos2| -> (i16, i16) {
        let wx = ((sp.x - pf_rect.min.x) / scale).round() as i16;
        let wy = ((sp.y - pf_rect.min.y) / scale).round() as i16;
        (wx, wy)
    };

    // Click playfield during dialogue to advance a line!
    if response.clicked()
        && let Some(run) = &mut sim.run
        && run.dialogue.is_some()
    {
        run.tick(InputFrame::SHOOT);
    }

    // Background: custom scrolling stage PNG if available, otherwise procedural starfield
    let spell_active = sim
        .run
        .as_ref()
        .and_then(|r| r.boss.as_ref())
        .is_some_and(|b| b.current_phase().name.is_some());
    let bg_col = if spell_active {
        Color32::from_rgb(26, 14, 40)
    } else {
        Color32::from_rgb(12, 16, 30)
    };
    painter.rect_filled(pf_rect, 4.0, bg_col);

    let tick_u64 = sim.run.as_ref().map_or(0, |r| r.tick.0);
    let tick_f = tick_u64 as f32 / 120.0;
    let stage_slot = sim
        .run
        .as_ref()
        .map_or(1u16, |r| (r.stage_index + 1) as u16);

    let bg_drawn = if let Some(bg) = project.assets.background_for_stage(stage_slot).cloned()
        && let Some((tid, uv)) = cache.resolve_background(ui.ctx(), &bg)
    {
        let scroll = (tick_f * 0.045) % 1.0;
        let offset_y = scroll * pf_rect.height();
        let tint = if spell_active {
            Color32::from_rgb(195, 165, 225)
        } else {
            Color32::WHITE
        };
        let top_rect = pf_rect.translate(Vec2::new(0.0, offset_y - pf_rect.height()));
        let bot_rect = pf_rect.translate(Vec2::new(0.0, offset_y));
        painter.image(tid, top_rect, uv, tint);
        painter.image(tid, bot_rect, uv, tint);
        true
    } else {
        false
    };

    if !bg_drawn {
        for idx in 0..36 {
            let sx = ((idx * 173 + 53) % 720) as f32;
            let sy = ((idx * 241 + 97) as f32 + tick_f * (24.0 + (idx % 4) as f32 * 14.0)) % 960.0;
            let alpha = 40 + (idx % 5) as u8 * 25;
            painter.circle_filled(
                to_screen(sx, sy),
                (1.1 * scale).max(0.8),
                Color32::from_rgba_unmultiplied(190, 205, 255, alpha),
            );
        }
    }

    // Draw simulation entities (real PNG sprites when assigned, clean procedural shapes otherwise)
    if let Some(run) = &sim.run {
        let ctx = ui.ctx();
        let pickup_tex = project
            .assets
            .sprite("pickup")
            .and_then(|sp| cache.resolve_sprite(ctx, sp, tick_u64));
        for pos in &run.pickups.position {
            let [px, py] = pos.to_f32();
            let c = to_screen(px, py);
            if let Some((tid, uv)) = pickup_tex {
                let half = (9.0 * scale).max(4.0);
                painter.image(tid, Rect::from_center_size(c, Vec2::splat(half * 2.0)), uv, Color32::WHITE);
            } else {
                draw_diamond(&painter, c, (5.5 * scale).max(2.2), Color32::from_rgb(255, 218, 110));
            }
        }

        // Enemies
        for e in run.enemies.enemies.iter().filter(|e| e.active()) {
            let [ex, ey] = e.position.to_f32();
            let c = to_screen(ex, ey);
            let r = (e.kind.radius as f32 * scale).max(4.0);
            let key = format!("enemy.{}", e.kind.name);
            if let Some(sp) = project.assets.sprite(&key)
                && let Some((tid, uv)) = cache.resolve_sprite(ctx, sp, tick_u64)
            {
                let half = (r * 1.65).max(8.0);
                let tint = if e.hit_flash < 3 {
                    Color32::from_rgb(255, 210, 210)
                } else {
                    Color32::WHITE
                };
                painter.image(tid, Rect::from_center_size(c, Vec2::splat(half * 2.0)), uv, tint);
            } else {
                let col = if e.hit_flash < 3 {
                    Color32::WHITE
                } else if e.kind.id % 2 == 0 {
                    Color32::from_rgb(95, 220, 255)
                } else {
                    Color32::from_rgb(255, 115, 165)
                };
                painter.circle_filled(c, r, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 190));
                painter.circle_stroke(c, r * 1.15, Stroke::new(1.5, col));
            }
        }

        // Boss
        if let Some(boss) = &run.boss {
            let [bx, by] = boss.position.to_f32();
            let c = to_screen(bx, by);
            let r = (boss.def.radius.to_f32() * scale).max(8.0);
            let ring_col = Color32::from_rgba_unmultiplied(255, 215, 115, 130);
            painter.circle_stroke(c, r * 1.65, Stroke::new(2.0, ring_col));

            let key = format!("boss.{}", boss.def.name);
            if let Some(sp) = project.assets.sprite(&key)
                && let Some((tid, uv)) = cache.resolve_sprite(ctx, sp, tick_u64)
            {
                let half = (r * 1.55).max(14.0);
                painter.image(tid, Rect::from_center_size(c, Vec2::splat(half * 2.0)), uv, Color32::WHITE);
            } else {
                painter.circle_filled(c, r, Color32::from_rgb(255, 195, 95));
                painter.circle_filled(c, r * 0.45, Color32::WHITE);
            }

            // Top Boss HP bar & Spell Name
            let phase = boss.current_phase();
            let hp_frac = (boss.health as f32 / phase.health.max(1) as f32).clamp(0.0, 1.0);
            let bar_w = pf_rect.width() - 24.0;
            let bar_rect = Rect::from_min_size(
                Pos2::new(pf_rect.min.x + 12.0, pf_rect.min.y + 10.0),
                Vec2::new(bar_w, 7.0),
            );
            painter.rect_filled(bar_rect, 3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 35));
            let fill = Rect::from_min_size(bar_rect.min, Vec2::new(bar_w * hp_frac, 7.0));
            painter.rect_filled(
                fill,
                3.0,
                if phase.name.is_some() {
                    Color32::from_rgb(255, 115, 165)
                } else {
                    Color32::from_rgb(255, 212, 112)
                },
            );
            let label = match &phase.name {
                Some(spell) => format!("{} — {} ({:.1}s)", boss.def.name, spell, boss.time_left() as f32 / 120.0),
                None => format!("{} [Phase {}/{}] ({:.1}s)", boss.def.name, boss.phase + 1, boss.def.phases.len(), boss.time_left() as f32 / 120.0),
            };
            painter.text(
                Pos2::new(pf_rect.min.x + 12.0, pf_rect.min.y + 22.0),
                Align2::LEFT_TOP,
                label,
                FontId::proportional(11.0),
                Color32::from_rgb(255, 234, 180),
            );
        }

        // Player shots
        let shot_tex = project
            .assets
            .sprite("shot")
            .and_then(|sp| cache.resolve_sprite(ctx, sp, tick_u64));
        for i in 0..run.shots.len() {
            let [sx, sy] = run.shots.positions()[i].to_f32();
            let c = to_screen(sx, sy);
            if let Some((tid, uv)) = shot_tex {
                let half = (run.shots.radii()[i].to_f32() * scale * 2.2).max(4.0);
                painter.image(
                    tid,
                    Rect::from_center_size(c, Vec2::splat(half * 2.0)),
                    uv,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 190),
                );
            } else {
                painter.circle_filled(
                    c,
                    (run.shots.radii()[i].to_f32() * scale * 0.75).max(1.8),
                    Color32::from_rgba_unmultiplied(110, 235, 255, 165),
                );
            }
        }

        // Player ship + satellites + hitbox + graze radius
        if run.ending() != Some(Outcome::GameOver) {
            let [px, py] = run.player.position.to_f32();
            let c = to_screen(px, py);
            let graze_r = run.settings.graze_radius.to_f32() * scale;
            let hit_r = (run.settings.player.hitbox_radius.to_f32() * scale).max(2.0);
            if run.player.focused || pstate.show_gizmos {
                painter.circle_stroke(
                    c,
                    graze_r,
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 210, 255, 70)),
                );
            }
            let opt_tex = project
                .assets
                .sprite("option")
                .and_then(|sp| cache.resolve_sprite(ctx, sp, tick_u64));
            for offset in run.rules.gameplay.satellites(run.player.focused, run.score.items) {
                let [dx, dy] = offset.to_f32();
                let sc = to_screen(px + dx, py + dy);
                if let Some((tid, uv)) = opt_tex {
                    let half = (11.0 * scale).max(5.0);
                    painter.image(tid, Rect::from_center_size(sc, Vec2::splat(half * 2.0)), uv, Color32::WHITE);
                } else {
                    draw_diamond(&painter, sc, (6.0 * scale).max(2.5), Color32::from_rgb(100, 230, 255));
                }
            }
            let dir = (run.player.position.x - run.player.previous_position.x).raw();
            let player_slot = if run.player.focused && project.assets.sprite("player.focused").is_some() {
                "player.focused"
            } else if dir < 0 && project.assets.sprite("player.left").is_some() {
                "player.left"
            } else if dir > 0 && project.assets.sprite("player.right").is_some() {
                "player.right"
            } else {
                "player"
            };
            if let Some(sp) = project.assets.sprite(player_slot)
                && let Some((tid, uv)) = cache.resolve_sprite(ctx, sp, tick_u64)
            {
                let half = (f32::from(run.rules.gameplay.player.size.unwrap_or(64)) * 0.5 * scale).max(12.0);
                painter.image(tid, Rect::from_center_size(c, Vec2::splat(half * 2.0)), uv, Color32::WHITE);
            } else {
                draw_diamond(&painter, c, (12.0 * scale).max(5.0), Color32::from_rgb(228, 232, 255));
            }
            painter.circle_filled(c, hit_r, Color32::from_rgb(255, 88, 128));
            painter.circle_stroke(c, hit_r, Stroke::new(1.0, Color32::WHITE));
        }

        // Enemy bullets
        let bullet_texs = [
            project.assets.sprite("star").and_then(|sp| cache.resolve_sprite(ctx, sp, tick_u64)),
            project.assets.sprite("blue_orb").and_then(|sp| cache.resolve_sprite(ctx, sp, tick_u64)),
            project.assets.sprite("pearl").and_then(|sp| cache.resolve_sprite(ctx, sp, tick_u64)),
        ];
        let b = &run.bullets;
        let positions = b.positions();
        let radii = b.radii();
        let sprites = b.sprites();
        for i in 0..b.len() {
            let [bx, by] = positions[i].to_f32();
            let c = to_screen(bx, by);
            let r = (radii[i].to_f32() * scale * 1.15).max(2.2);
            let slot_idx = usize::from(sprites[i].0).min(2);
            if let Some((tid, uv)) = bullet_texs[slot_idx] {
                let half = (r * 1.55).max(3.5);
                painter.image(tid, Rect::from_center_size(c, Vec2::splat(half * 2.0)), uv, Color32::WHITE);
            } else {
                let (outer, core) = match sprites[i].0 {
                    0 => (Color32::from_rgb(255, 95, 165), Color32::from_rgb(255, 235, 245)),
                    1 => (Color32::from_rgb(75, 205, 255), Color32::from_rgb(235, 250, 255)),
                    _ => (Color32::from_rgb(255, 205, 90), Color32::WHITE),
                };
                painter.circle_filled(c, r, outer);
                if r >= 3.2 {
                    painter.circle_filled(c, r * 0.48, core);
                }
            }
        }

        // Dialogue overlay with real speaker/listener portraits!
        if let Some(dlg) = &run.dialogue {
            let box_rect = Rect::from_min_max(
                Pos2::new(pf_rect.min.x + 12.0, pf_rect.max.y - 84.0),
                Pos2::new(pf_rect.max.x - 12.0, pf_rect.max.y - 12.0),
            );
            let line = dlg.line();
            let p_size = (110.0 * scale * 1.4).clamp(64.0, 128.0);
            let draw_portrait = |cache: &mut AssetCache, speaker: &str, explicit: Option<&str>, right: bool, dim: bool| {
                let file = explicit
                    .filter(|s| !s.is_empty())
                    .or_else(|| project.assets.portrait_for(speaker));
                if let Some(f) = file
                    && let Some(tex) = cache.get_texture(ctx, f, false)
                {
                    let x = if right {
                        box_rect.max.x - p_size - 6.0
                    } else {
                        box_rect.min.x + 6.0
                    };
                    let prect = Rect::from_min_size(Pos2::new(x, box_rect.min.y - p_size + 10.0), Vec2::splat(p_size));
                    let tint = if dim {
                        Color32::from_rgba_unmultiplied(150, 150, 175, 195)
                    } else {
                        Color32::WHITE
                    };
                    painter.image(
                        tex.handle.id(),
                        prect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        tint,
                    );
                }
            };
            if let Some(other) = dlg.listener() {
                draw_portrait(cache, &other.speaker, other.portrait.as_deref(), other.right, true);
            }
            draw_portrait(cache, &line.speaker, line.portrait.as_deref(), line.right, false);

            painter.rect_filled(box_rect, 6.0, Color32::from_rgba_unmultiplied(16, 18, 32, 232));
            painter.rect_stroke(
                box_rect,
                6.0,
                Stroke::new(1.4, Color32::from_rgb(130, 145, 210)),
                StrokeKind::Inside,
            );
            painter.text(
                Pos2::new(box_rect.min.x + 10.0, box_rect.min.y + 8.0),
                Align2::LEFT_TOP,
                &line.speaker,
                FontId::proportional(12.5),
                if line.right {
                    Color32::from_rgb(255, 185, 115)
                } else {
                    Color32::from_rgb(115, 225, 255)
                },
            );
            painter.text(
                Pos2::new(box_rect.min.x + 10.0, box_rect.min.y + 27.0),
                Align2::LEFT_TOP,
                dlg.visible(),
                FontId::proportional(11.5),
                Color32::from_rgb(238, 240, 255),
            );
            painter.text(
                Pos2::new(box_rect.max.x - 8.0, box_rect.max.y - 6.0),
                Align2::RIGHT_BOTTOM,
                "Click or press Z",
                FontId::proportional(9.5),
                Color32::from_rgb(155, 165, 200),
            );
        }

        // Outcome banner
        if let Some(outcome) = run.ending() {
            let msg = match outcome {
                Outcome::StageClear => "STAGE CLEAR!",
                Outcome::GameOver => "GAME OVER",
            };
            painter.text(
                pf_rect.center(),
                Align2::CENTER_CENTER,
                msg,
                FontId::proportional(22.0),
                Color32::from_rgb(255, 228, 120),
            );
        }
    } else if let Some(err) = &sim.status_error {
        painter.text(
            pf_rect.center(),
            Align2::CENTER_CENTER,
            format!("Preview paused:\n{err}"),
            FontId::proportional(12.0),
            Color32::from_rgb(255, 130, 135),
        );
    }

    // 6. Interactive Playfield Gizmos for the selected Wave / Boss / Glide node!
    if pstate.show_gizmos
        && let Some(sel_id) = selected_node
    {
        let pointer = ui.input(|i| i.pointer.hover_pos());
        if response.drag_started()
            && let Some(mp) = pointer
            && let Some(node) = project.nodes.get(&sel_id)
        {
            pstate.dragging_handle = match &node.kind {
                NodeKind::Wave(w) => {
                    let s = to_screen(w.x as f32, w.y as f32);
                    let t = to_screen(w.to_x as f32, w.to_y as f32);
                    if mp.distance(t) < 16.0 {
                        Some(GizmoHandle::WaveTarget(sel_id))
                    } else if mp.distance(s) < 16.0 {
                        Some(GizmoHandle::WaveStart(sel_id))
                    } else {
                        None
                    }
                }
                NodeKind::Boss(b) => {
                    if mp.distance(to_screen(b.x as f32, b.y as f32)) < 20.0 {
                        Some(GizmoHandle::BossHome(sel_id))
                    } else {
                        None
                    }
                }
                NodeKind::Glide(g) => {
                    let gx = g.x.unwrap_or(360) as f32;
                    let gy = g.y.unwrap_or(200) as f32;
                    if mp.distance(to_screen(gx, gy)) < 18.0 {
                        Some(GizmoHandle::GlideTarget(sel_id))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if pstate.dragging_handle.is_some() {
                action.push_undo = true;
            }
        }
        if response.dragged()
            && let Some(handle) = pstate.dragging_handle
            && let Some(mp) = pointer
        {
            let (wx, wy) = to_world(mp);
            match handle {
                GizmoHandle::WaveStart(id) => {
                    if let Some(NodeKind::Wave(w)) = project.nodes.get_mut(&id).map(|n| &mut n.kind) {
                        w.x = wx.clamp(-100, 820);
                        w.y = wy.clamp(-100, 960);
                        action.project_mutated = true;
                    }
                }
                GizmoHandle::WaveTarget(id) => {
                    if let Some(NodeKind::Wave(w)) = project.nodes.get_mut(&id).map(|n| &mut n.kind) {
                        w.to_x = wx.clamp(0, 720);
                        w.to_y = wy.clamp(0, 960);
                        action.project_mutated = true;
                    }
                }
                GizmoHandle::BossHome(id) => {
                    if let Some(NodeKind::Boss(b)) = project.nodes.get_mut(&id).map(|n| &mut n.kind) {
                        b.x = wx.clamp(40, 680);
                        b.y = wy.clamp(40, 500);
                        action.project_mutated = true;
                    }
                }
                GizmoHandle::GlideTarget(id) => {
                    if let Some(NodeKind::Glide(g)) = project.nodes.get_mut(&id).map(|n| &mut n.kind) {
                        g.x = Some(wx.clamp(0, 720));
                        g.y = Some(wy.clamp(0, 960));
                        action.project_mutated = true;
                    }
                }
            }
        }
        if response.drag_stopped() {
            pstate.dragging_handle = None;
        }

        // Draw gizmo overlays
        if let Some(node) = project.nodes.get(&sel_id) {
            match &node.kind {
                NodeKind::Wave(w) => {
                    for (sx, sy, tx, ty, _) in expand_wave_formation(w) {
                        let a = to_screen(sx as f32, sy as f32);
                        let b = to_screen(tx as f32, ty as f32);
                        painter.line_segment([a, b], Stroke::new(1.5, Color32::from_rgb(255, 130, 175)));
                        painter.circle_filled(a, 4.5, Color32::from_rgb(100, 235, 180));
                        painter.circle_filled(b, 5.5, Color32::from_rgb(255, 110, 155));
                    }
                    // Primary draggable handles
                    let hs = to_screen(w.x as f32, w.y as f32);
                    let ht = to_screen(w.to_x as f32, w.to_y as f32);
                    painter.circle_stroke(hs, 8.0, Stroke::new(1.6, Color32::from_rgb(100, 235, 180)));
                    painter.circle_stroke(ht, 9.0, Stroke::new(1.8, Color32::from_rgb(255, 110, 155)));
                }
                NodeKind::Boss(b) => {
                    let c = to_screen(b.x as f32, b.y as f32);
                    painter.circle_stroke(c, (b.radius as f32 * scale).max(10.0), Stroke::new(2.0, Color32::from_rgb(255, 200, 90)));
                    painter.text(
                        Pos2::new(c.x, c.y - 16.0),
                        Align2::CENTER_BOTTOM,
                        format!("Boss Home ({},{})", b.x, b.y),
                        FontId::proportional(10.0),
                        Color32::from_rgb(255, 220, 130),
                    );
                }
                NodeKind::Glide(g) => {
                    let c = to_screen(g.x.unwrap_or(360) as f32, g.y.unwrap_or(200) as f32);
                    painter.circle_stroke(c, 9.0, Stroke::new(2.0, Color32::from_rgb(90, 230, 255)));
                    painter.line_segment([Pos2::new(c.x - 12.0, c.y), Pos2::new(c.x + 12.0, c.y)], Stroke::new(1.2, Color32::from_rgb(90, 230, 255)));
                    painter.line_segment([Pos2::new(c.x, c.y - 12.0), Pos2::new(c.x, c.y + 12.0)], Stroke::new(1.2, Color32::from_rgb(90, 230, 255)));
                }
                _ => {}
            }
        }
    }

    // Playfield frame border
    painter.rect_stroke(
        pf_rect,
        CornerRadius::same(4),
        Stroke::new(1.2, Color32::from_rgb(65, 76, 110)),
        StrokeKind::Inside,
    );

    // 7. Telemetry footer
    ui.add_space(4.0);
    if let Some(run) = &sim.run {
        let hash_full = format!("{}", run.state_hash());
        let short_hash: String = hash_full.chars().take(8).collect();
        ui.horizontal_wrapped(|ui| {
            ui.monospace(format!("t={} ({:.2}s)", run.tick.0, run.tick.0 as f32 / 120.0));
            ui.separator();
            ui.monospace(format!("Bullets: {} (peak {})", run.bullets.len(), sim.peak_bullets));
            ui.separator();
            ui.monospace(format!("Score: {} · Graze: {}", run.score.points, run.rules.grazes));
            ui.separator();
            ui.monospace(format!("BLAKE3: {short_hash}"));
        });
    }

    action
}

fn draw_diamond(painter: &Painter, c: Pos2, r: f32, color: Color32) {
    let pts = vec![
        Pos2::new(c.x, c.y - r),
        Pos2::new(c.x + r * 0.75, c.y),
        Pos2::new(c.x, c.y + r),
        Pos2::new(c.x - r * 0.75, c.y),
    ];
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

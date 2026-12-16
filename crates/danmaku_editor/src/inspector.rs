//! Context-sensitive property inspector for every node type, including an
//! interactive angle dial widget and one-click node chaining helpers.

use crate::compile::CompileReport;
use crate::model::*;
use egui::{Color32, ComboBox, DragValue, Pos2, RichText, Sense, Stroke, Ui, Vec2};

#[derive(Default)]
pub struct InspectorAction {
    pub mutated: bool,
    pub push_undo: bool,
    pub isolate_pattern: Option<NodeId>,
    pub jump_to_pattern: Option<NodeId>,
    pub export_pattern_json: Option<NodeId>,
    pub spawn_and_wire: Option<(PinRef, NodeKind, [f32; 2])>,
    pub select_node: Option<NodeId>,
}

fn ticks_label(ticks: u32) -> String {
    format!("{:.2}s", ticks as f32 / 120.0)
}

/// Interactive circular angle dial showing heading (and optional fan spread cone).
fn angle_dial(ui: &mut Ui, angle_deg: &mut i16, spread_deg: Option<u16>, aimed: bool) -> bool {
    let size = Vec2::splat(64.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let c = rect.center();
    let r = 27.0;

    painter.circle_filled(c, r, Color32::from_rgb(20, 23, 34));
    painter.circle_stroke(c, r, Stroke::new(1.2, Color32::from_rgb(76, 86, 120)));

    // Crosshair guides
    let guide = Color32::from_rgba_unmultiplied(90, 100, 135, 90);
    painter.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x + r, c.y)], Stroke::new(1.0, guide));
    painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], Stroke::new(1.0, guide));

    let mut changed = false;
    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let v = pos - c;
        if v.length_sq() > 4.0 {
            let deg = v.y.atan2(v.x).to_degrees().round() as i16;
            if deg != *angle_deg {
                *angle_deg = deg;
                changed = true;
            }
        }
    }

    // Spread cone preview for Fan
    let rad = (*angle_deg as f32).to_radians();
    if let Some(sp) = spread_deg {
        let half = (sp as f32 * 0.5).to_radians();
        for sign in [-1.0f32, 1.0] {
            let a = rad + sign * half;
            let p = Pos2::new(c.x + a.cos() * (r - 2.0), c.y + a.sin() * (r - 2.0));
            painter.line_segment(
                [c, p],
                Stroke::new(1.4, Color32::from_rgba_unmultiplied(78, 216, 245, 160)),
            );
        }
    }

    let tip = Pos2::new(c.x + rad.cos() * (r - 2.0), c.y + rad.sin() * (r - 2.0));
    let arrow_col = if aimed {
        Color32::from_rgb(255, 160, 100)
    } else {
        Color32::from_rgb(100, 235, 255)
    };
    painter.line_segment([c, tip], Stroke::new(2.2, arrow_col));
    painter.circle_filled(tip, 3.2, arrow_col);
    changed
}

fn sprite_picker(ui: &mut Ui, id_salt: &str, sprite: &mut u16) -> bool {
    let mut changed = false;
    let labels = [(0u16, "Star (Rose)"), (1, "Blue Orb (Cyan)"), (2, "Pearl (Gold)")];
    let current = labels
        .iter()
        .find(|(id, _)| *id == *sprite)
        .map_or("Star (Rose)", |(_, l)| *l);
    ComboBox::from_id_salt(id_salt)
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (val, text) in labels {
                if ui.selectable_value(sprite, val, text).changed() {
                    changed = true;
                }
            }
        });
    changed
}

pub fn show_inspector(
    ui: &mut Ui,
    project: &mut DiagramProject,
    report: &CompileReport,
    selected: Option<NodeId>,
) -> InspectorAction {
    let mut action = InspectorAction::default();

    let Some(nid) = selected else {
        ui.heading("Danmaku Inspector");
        ui.separator();
        ui.label("Select any node on the canvas to edit its properties.");
        ui.add_space(10.0);
        ui.group(|ui| {
            ui.label(RichText::new("Project Overview").strong());
            ui.label(format!("Nodes: {}", project.nodes.len()));
            ui.label(format!("Connections: {}", project.edges.len()));
            if report.is_ok() {
                ui.colored_label(Color32::from_rgb(100, 230, 150), "Validation: OK");
            } else {
                ui.colored_label(
                    Color32::from_rgb(255, 110, 120),
                    format!("Validation: {} issue(s)", report.total_errors()),
                );
            }
        });
        if !report.global_errors.is_empty() || !report.node_errors.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new("Diagnostics").strong().color(Color32::from_rgb(255, 120, 120)));
            for err in &report.global_errors {
                ui.colored_label(Color32::from_rgb(255, 140, 140), format!("• {err}"));
            }
            for (&err_nid, err) in &report.node_errors {
                let title = project
                    .nodes
                    .get(&err_nid)
                    .map(|n| n.title())
                    .unwrap_or_else(|| format!("Node #{err_nid}"));
                if ui
                    .button(RichText::new(format!("• {title}: {err}")).color(Color32::from_rgb(255, 140, 140)))
                    .clicked()
                {
                    action.select_node = Some(err_nid);
                }
            }
        }
        return action;
    };

    // Snapshot incoming wire info before mutably borrowing node
    let wired_pattern_slot0 = project.incoming(nid, 0).first().copied().and_then(|src| {
        match project.nodes.get(&src).map(|n| &n.kind) {
            Some(NodeKind::Pattern(p)) => Some((src, p.name.clone())),
            _ => None,
        }
    });
    let wired_enemy_slot1 = project.incoming(nid, 1).first().copied().and_then(|src| {
        match project.nodes.get(&src).map(|n| &n.kind) {
            Some(NodeKind::Enemy(e)) => Some((src, e.name.clone())),
            _ => None,
        }
    });
    let wired_pattern_slot1 = project.incoming(nid, 1).first().copied().and_then(|src| {
        match project.nodes.get(&src).map(|n| &n.kind) {
            Some(NodeKind::Pattern(p)) => Some((src, p.name.clone())),
            _ => None,
        }
    });
    let wired_pattern_slot2 = project.incoming(nid, 2).first().copied().and_then(|src| {
        match project.nodes.get(&src).map(|n| &n.kind) {
            Some(NodeKind::Pattern(p)) => Some((src, p.name.clone())),
            _ => None,
        }
    });
    let has_transform_child = !project.outgoing(nid, 1).is_empty();
    let has_next_flow = !project.outgoing(nid, 0).is_empty();
    let all_patterns: Vec<(NodeId, String)> = project
        .nodes
        .values()
        .filter_map(|n| match &n.kind {
            NodeKind::Pattern(p) => Some((n.id, p.name.clone())),
            _ => None,
        })
        .collect();
    let all_enemies: Vec<(Option<NodeId>, String)> = project
        .nodes
        .values()
        .filter_map(|n| match &n.kind {
            NodeKind::Enemy(e) => Some((Some(n.id), e.name.clone())),
            _ => None,
        })
        .chain([(None, "drone".into()), (None, "warden".into())])
        .collect();

    let mut rewire_pin: Option<(Option<NodeId>, u8, u8)> = None; // (new_src_node, src_slot, dst_slot)
    let Some(node) = project.nodes.get_mut(&nid) else {
        return action;
    };
    let node_pos = node.pos;
    let is_stage_step = matches!(
        node.kind,
        NodeKind::Wave(_)
            | NodeKind::Clear
            | NodeKind::Dialogue(_)
            | NodeKind::Music(_)
            | NodeKind::Boss(_)
            | NodeKind::StageEnd
    );

    ui.heading(node.title());
    if let Some(err) = report.node_errors.get(&nid) {
        ui.group(|ui| {
            ui.colored_label(Color32::from_rgb(255, 110, 120), format!("Error: {err}"));
        });
    }
    ui.separator();

    let mut changed = false;

    egui::ScrollArea::vertical().show(ui, |ui| {
        if is_stage_step {
            ui.horizontal(|ui| {
                ui.label("Wait Before:");
                changed |= ui.add(DragValue::new(&mut node.delay_before).range(0..=3600)).changed();
                ui.weak(ticks_label(node.delay_before));
            });
            ui.add_space(4.0);
        }
        match &mut node.kind {
            NodeKind::Game(g) => {
                egui::Grid::new("game_grid").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Title");
                    changed |= ui.text_edit_singleline(&mut g.title).changed();
                    ui.end_row();
                    ui.label("Subtitle");
                    changed |= ui.text_edit_singleline(&mut g.subtitle).changed();
                    ui.end_row();
                    ui.label("Hero Name");
                    changed |= ui.text_edit_singleline(&mut g.hero).changed();
                    ui.end_row();
                    ui.label("Theme Track");
                    changed |= ui.text_edit_singleline(&mut g.theme).changed();
                    ui.end_row();
                    ui.label("Shot Trail");
                    ComboBox::from_id_salt("attack_fx")
                        .selected_text(g.attack_fx.as_str())
                        .show_ui(ui, |ui| {
                            for k in AttackFxKind::ALL {
                                changed |= ui.selectable_value(&mut g.attack_fx, k, k.as_str()).changed();
                            }
                        });
                    ui.end_row();
                    ui.label("Bomb Effect");
                    ComboBox::from_id_salt("bomb_fx")
                        .selected_text(g.bomb_fx.as_str())
                        .show_ui(ui, |ui| {
                            for k in BombFxKind::ALL {
                                changed |= ui.selectable_value(&mut g.bomb_fx, k, k.as_str()).changed();
                            }
                        });
                    ui.end_row();
                    ui.label("FX Duration");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut g.fx_duration).range(1..=600)).changed();
                        ui.weak(ticks_label(g.fx_duration.into()));
                    });
                    ui.end_row();
                });
                ui.add_space(6.0);
                changed |= ui.checkbox(&mut g.ui_numbers, "Numeric lives/bombs").changed();
                changed |= ui.checkbox(&mut g.ui_items, "Show item counter").changed();
                changed |= ui.checkbox(&mut g.ui_bonus, "Show boss bonus status").changed();
            }

            NodeKind::Player(p) => {
                egui::Grid::new("player_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Lives");
                    changed |= ui.add(DragValue::new(&mut p.lives).range(1..=12)).changed();
                    ui.end_row();
                    ui.label("Bombs");
                    changed |= ui.add(DragValue::new(&mut p.bombs).range(0..=12)).changed();
                    ui.end_row();
                    ui.label("Speed");
                    changed |= ui.add(DragValue::new(&mut p.speed).range(40..=1200)).changed();
                    ui.end_row();
                    ui.label("Focus Speed");
                    changed |= ui.add(DragValue::new(&mut p.focus_speed).range(20..=800)).changed();
                    ui.end_row();
                    ui.label("Hitbox Radius");
                    changed |= ui.add(DragValue::new(&mut p.hitbox).range(1..=12)).changed();
                    ui.end_row();
                    ui.label("Graze Radius");
                    changed |= ui.add(DragValue::new(&mut p.graze_radius).range(6..=80)).changed();
                    ui.end_row();
                    ui.label("Spawn (X, Y)");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut p.spawn_x).range(12..=708)).changed();
                        changed |= ui.add(DragValue::new(&mut p.spawn_y).range(12..=948)).changed();
                    });
                    ui.end_row();
                    ui.label("Shot Interval");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut p.shot_interval).range(1..=60)).changed();
                        ui.weak(ticks_label(p.shot_interval.into()));
                    });
                    ui.end_row();
                    ui.label("Respawn Shield");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut p.protection).range(0..=600)).changed();
                        ui.weak(ticks_label(p.protection.into()));
                    });
                    ui.end_row();
                    ui.label("Bomb Shield");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut p.bomb_ticks).range(1..=600)).changed();
                        ui.weak(ticks_label(p.bomb_ticks.into()));
                    });
                    ui.end_row();
                    ui.label("Bomb Damage");
                    changed |= ui.add(DragValue::new(&mut p.bomb_damage).range(0..=500)).changed();
                    ui.end_row();
                    ui.label("Graze Points");
                    changed |= ui.add(DragValue::new(&mut p.graze_points).range(0..=10000)).changed();
                    ui.end_row();
                });
                ui.add_space(6.0);
                changed |= ui.checkbox(&mut p.auto_fire, "Auto-fire").changed();
                changed |= ui.checkbox(&mut p.auto_bomb, "Auto-bomb on hit").changed();
                changed |= ui.checkbox(&mut p.bomb_clear, "Bomb cancels bullets to items").changed();
            }

            NodeKind::Weapon(w) => {
                egui::Grid::new("weapon_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Offset (X, Y)");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut w.x).range(-120..=120)).changed();
                        changed |= ui.add(DragValue::new(&mut w.y).range(-120..=120)).changed();
                    });
                    ui.end_row();
                    ui.label("Angle (°)");
                    changed |= ui.add(DragValue::new(&mut w.angle).range(-180..=180)).changed();
                    ui.end_row();
                    ui.label("Focus X / Angle");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut w.focus_x).range(-120..=120)).changed();
                        changed |= ui.add(DragValue::new(&mut w.focus_angle).range(-180..=180)).changed();
                    });
                    ui.end_row();
                    ui.label("Speed");
                    changed |= ui.add(DragValue::new(&mut w.speed).range(200..=3000)).changed();
                    ui.end_row();
                    ui.label("Radius");
                    changed |= ui.add(DragValue::new(&mut w.radius).range(2..=24)).changed();
                    ui.end_row();
                    ui.label("Unlock at Items");
                    changed |= ui.add(DragValue::new(&mut w.items).range(0..=10000)).changed();
                    ui.end_row();
                });
                changed |= ui.checkbox(&mut w.option, "Render as floating satellite option").changed();
            }

            NodeKind::Ability(a) => {
                egui::Grid::new("ability_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Name");
                    changed |= ui.text_edit_singleline(&mut a.name).changed();
                    ui.end_row();
                    ui.label("Key");
                    ComboBox::from_id_salt("ability_key")
                        .selected_text(a.key.label())
                        .show_ui(ui, |ui| {
                            for k in AbilityKeyKind::ALL {
                                changed |= ui.selectable_value(&mut a.key, k, k.label()).changed();
                            }
                        });
                    ui.end_row();
                    ui.label("Duration");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut a.duration).range(10..=3600)).changed();
                        ui.weak(ticks_label(a.duration));
                    });
                    ui.end_row();
                    ui.label("Fire Rate (%)");
                    changed |= ui.add(DragValue::new(&mut a.fire_rate).range(50..=400)).changed();
                    ui.end_row();
                    ui.label("Max Charges");
                    changed |= ui.add(DragValue::new(&mut a.charges).range(1..=9)).changed();
                    ui.end_row();
                    ui.label("Recharge Grazes");
                    changed |= ui.add(DragValue::new(&mut a.recharge_grazes).range(0..=500)).changed();
                    ui.end_row();
                });
                changed |= ui.checkbox(&mut a.invincible, "Invincible while active").changed();
                changed |= ui.checkbox(&mut a.clear, "Clear bullets on activation").changed();
                changed |= ui.checkbox(&mut a.halo, "Halo visual effect").changed();
            }

            NodeKind::Reaction(r) => {
                egui::Grid::new("react_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Trigger Event");
                    ComboBox::from_id_salt("react_ev")
                        .selected_text(r.event.label())
                        .show_ui(ui, |ui| {
                            for ev in ReactionEventKind::ALL {
                                changed |= ui.selectable_value(&mut r.event, ev, ev.label()).changed();
                            }
                        });
                    ui.end_row();
                    ui.label("Every N Events");
                    changed |= ui.add(DragValue::new(&mut r.every).range(1..=1000)).changed();
                    ui.end_row();
                    ui.label("Bonus Points");
                    changed |= ui.add(DragValue::new(&mut r.points).range(0..=1_000_000)).changed();
                    ui.end_row();
                    ui.label("+Bombs");
                    changed |= ui.add(DragValue::new(&mut r.bombs).range(0..=5)).changed();
                    ui.end_row();
                    ui.label("+Lives");
                    changed |= ui.add(DragValue::new(&mut r.lives).range(0..=5)).changed();
                    ui.end_row();
                    ui.label("Shield Ticks");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut r.shield).range(0..=600)).changed();
                        ui.weak(ticks_label(r.shield.into()));
                    });
                    ui.end_row();
                });
                changed |= ui.checkbox(&mut r.cancel, "Cancel enemy bullets").changed();
            }

            NodeKind::Difficulty(d) => {
                egui::Grid::new("diff_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Level");
                    ComboBox::from_id_salt("diff_name")
                        .selected_text(d.name.label())
                        .show_ui(ui, |ui| {
                            for k in DifficultyKind::ALL {
                                changed |= ui.selectable_value(&mut d.name, k, k.label()).changed();
                            }
                        });
                    ui.end_row();
                    ui.label("Bullet Speed %");
                    changed |= ui.add(DragValue::new(&mut d.bullet_speed).range(10..=200)).changed();
                    ui.end_row();
                    ui.label("Density %");
                    changed |= ui.add(DragValue::new(&mut d.density).range(10..=200)).changed();
                    ui.end_row();
                    ui.label("Enemy HP %");
                    changed |= ui.add(DragValue::new(&mut d.enemy_health).range(10..=200)).changed();
                    ui.end_row();
                    ui.label("Boss HP %");
                    changed |= ui.add(DragValue::new(&mut d.boss_health).range(10..=200)).changed();
                    ui.end_row();
                });
                changed |= ui.checkbox(&mut d.is_default, "Default difficulty").changed();
            }

            NodeKind::Pattern(p) => {
                ui.horizontal(|ui| {
                    ui.label("Pattern Name:");
                    changed |= ui.text_edit_singleline(&mut p.name).changed();
                });
                if let Some(stats) = report.pattern_stats.get(&nid) {
                    ui.add_space(6.0);
                    ui.group(|ui| {
                        ui.label(RichText::new("Compiled Pattern Metrics").strong());
                        ui.label(format!("Projectiles / loop: {}", stats.projectiles_per_loop));
                        ui.label(format!(
                            "Loop Period: {} ticks ({:.2}s)",
                            stats.period_ticks,
                            stats.period_ticks as f32 / 120.0
                        ));
                        if stats.period_ticks > 0 {
                            let rate = stats.projectiles_per_loop as f32
                                / (stats.period_ticks as f32 / 120.0);
                            ui.label(format!("Average Density: {:.1} bullets/sec", rate));
                        }
                    });
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("▶ Isolate in Preview").clicked() {
                        action.isolate_pattern = Some(nid);
                    }
                    if ui.button("Export Pattern JSON").clicked() {
                        action.export_pattern_json = Some(nid);
                    }
                });
                if !has_next_flow && ui.button("+ Add First Volley").clicked() {
                    action.spawn_and_wire = Some((
                        PinRef { node: nid, slot: 0, dir: PortDir::Out },
                        NodeKind::Volley(VolleyData::default()),
                        [node_pos[0] + 280.0, node_pos[1]],
                    ));
                }
            }

            NodeKind::Volley(v) => {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label("Formation");
                        ComboBox::from_id_salt("volley_shape")
                            .selected_text(v.shape.label())
                            .show_ui(ui, |ui| {
                                for s in ShapeKind::ALL {
                                    changed |= ui.selectable_value(&mut v.shape, s, s.label()).changed();
                                }
                            });
                        ui.add_space(4.0);
                        if ui.checkbox(&mut v.aimed, "Aim at player").changed() {
                            if v.aimed && v.angle == 90 {
                                v.angle = 0;
                            } else if !v.aimed && v.angle == 0 {
                                v.angle = 90;
                            }
                            changed = true;
                        }
                    });
                    ui.add_space(12.0);
                    let sp = if v.shape == ShapeKind::Fan { Some(v.spread) } else { None };
                    changed |= angle_dial(ui, &mut v.angle, sp, v.aimed);
                });

                ui.add_space(6.0);
                egui::Grid::new("volley_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Count");
                    changed |= ui.add(DragValue::new(&mut v.count).range(1..=512)).changed();
                    ui.end_row();
                    ui.label("Speed");
                    changed |= ui.add(DragValue::new(&mut v.speed).range(10..=2000)).changed();
                    ui.end_row();
                    ui.label("Angle (°)");
                    changed |= ui.add(DragValue::new(&mut v.angle).range(-360..=360)).changed();
                    ui.end_row();
                    if v.shape == ShapeKind::Fan {
                        ui.label("Spread (°)");
                        changed |= ui.add(DragValue::new(&mut v.spread).range(1..=359)).changed();
                        ui.end_row();
                    }
                    if v.shape == ShapeKind::Line {
                        ui.label("Step (dx, dy)");
                        ui.horizontal(|ui| {
                            changed |= ui.add(DragValue::new(&mut v.dx).range(-200..=200)).changed();
                            changed |= ui.add(DragValue::new(&mut v.dy).range(-200..=200)).changed();
                        });
                        ui.end_row();
                    }
                    if matches!(v.shape, ShapeKind::Circle | ShapeKind::Square) {
                        ui.label("Shape Size");
                        changed |= ui.add(DragValue::new(&mut v.size).range(4..=512)).changed();
                        ui.end_row();
                    }
                    ui.label("Wait After");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut v.wait).range(0..=1200)).changed();
                        ui.weak(ticks_label(v.wait.into()));
                    });
                    ui.end_row();
                    ui.label("Repeat ×");
                    changed |= ui.add(DragValue::new(&mut v.repeat).range(1..=200)).changed();
                    ui.end_row();
                    ui.label("Turn / Repeat (°)");
                    changed |= ui.add(DragValue::new(&mut v.turn).range(-180..=180)).changed();
                    ui.end_row();
                    ui.label("Bullet Style");
                    changed |= sprite_picker(ui, "volley_sprite", &mut v.sprite);
                    ui.end_row();
                    ui.label("Hit Radius");
                    changed |= ui.add(DragValue::new(&mut v.radius).range(2..=32)).changed();
                    ui.end_row();
                });

                ui.add_space(4.0);
                ui.collapsing("Motion & Offsets", |ui| {
                    egui::Grid::new("volley_motion").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                        ui.label("Curve (°/s)");
                        changed |= ui.add(DragValue::new(&mut v.curve).range(-360..=360)).changed();
                        ui.end_row();
                        ui.label("Acceleration");
                        changed |= ui.add(DragValue::new(&mut v.acceleration).range(-600..=600)).changed();
                        ui.end_row();
                        ui.label("Gravity (X, Y)");
                        ui.horizontal(|ui| {
                            changed |= ui.add(DragValue::new(&mut v.gravity_x).range(-600..=600)).changed();
                            changed |= ui.add(DragValue::new(&mut v.gravity_y).range(-600..=600)).changed();
                        });
                        ui.end_row();
                        if v.shape != ShapeKind::Rain {
                            ui.label("Origin Offset");
                            ui.horizontal(|ui| {
                                changed |= ui.add(DragValue::new(&mut v.x).range(-500..=500)).changed();
                                changed |= ui.add(DragValue::new(&mut v.y).range(-500..=500)).changed();
                            });
                            ui.end_row();
                        }
                        ui.label("Speed Jitter");
                        changed |= ui.add(DragValue::new(&mut v.jitter).range(0..=400)).changed();
                        ui.end_row();
                        ui.label("Lifetime (0=∞)");
                        ui.horizontal(|ui| {
                            changed |= ui.add(DragValue::new(&mut v.lifetime).range(0..=3600)).changed();
                            if v.lifetime > 0 {
                                ui.weak(ticks_label(v.lifetime.into()));
                            }
                        });
                        ui.end_row();
                    });
                });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if !has_transform_child && ui.button("+ Attach Bullet Split").clicked() {
                        action.spawn_and_wire = Some((
                            PinRef { node: nid, slot: 1, dir: PortDir::Out },
                            NodeKind::Transform(TransformData::default()),
                            [node_pos[0] + 40.0, node_pos[1] + 135.0],
                        ));
                    }
                    if !has_next_flow && ui.button("+ Chain Volley").clicked() {
                        action.spawn_and_wire = Some((
                            PinRef { node: nid, slot: 0, dir: PortDir::Out },
                            NodeKind::Volley(VolleyData::default()),
                            [node_pos[0] + 280.0, node_pos[1]],
                        ));
                    }
                });
            }

            NodeKind::Transform(t) => {
                egui::Grid::new("tr_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("After Ticks");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut t.after).range(1..=1200)).changed();
                        ui.weak(ticks_label(t.after.into()));
                    });
                    ui.end_row();
                    ui.label("Split Count");
                    changed |= ui.add(DragValue::new(&mut t.split).range(1..=32)).changed();
                    ui.end_row();
                    ui.label("New Spread (°)");
                    changed |= ui.add(DragValue::new(&mut t.then_spread).range(0..=360)).changed();
                    ui.end_row();
                    ui.label("Turn Offset (°)");
                    changed |= ui.add(DragValue::new(&mut t.then_turn).range(-180..=180)).changed();
                    ui.end_row();
                    ui.label("New Speed");
                    ui.horizontal(|ui| {
                        let mut override_sp = t.then_speed.is_some();
                        if ui.checkbox(&mut override_sp, "").changed() {
                            t.then_speed = if override_sp { Some(180) } else { None };
                            changed = true;
                        }
                        if let Some(sp) = &mut t.then_speed {
                            changed |= ui.add(DragValue::new(sp).range(10..=2000)).changed();
                        } else {
                            ui.weak("keep current");
                        }
                    });
                    ui.end_row();
                    ui.label("New Style");
                    ui.horizontal(|ui| {
                        let mut override_s = t.then_sprite.is_some();
                        if ui.checkbox(&mut override_s, "").changed() {
                            t.then_sprite = if override_s { Some(2) } else { None };
                            changed = true;
                        }
                        if let Some(sp) = &mut t.then_sprite {
                            changed |= sprite_picker(ui, "tr_sprite", sp);
                        } else {
                            ui.weak("keep current");
                        }
                    });
                    ui.end_row();
                });
                changed |= ui.checkbox(&mut t.then_aimed, "Re-aim split bullets at player").changed();
            }

            NodeKind::Glide(g) => {
                egui::Grid::new("glide_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Target X");
                    ui.horizontal(|ui| {
                        let mut has_x = g.x.is_some();
                        if ui.checkbox(&mut has_x, "").changed() {
                            g.x = if has_x { Some(360) } else { None };
                            changed = true;
                        }
                        if let Some(x) = &mut g.x {
                            changed |= ui.add(DragValue::new(x).range(0..=720)).changed();
                        }
                    });
                    ui.end_row();
                    ui.label("Target Y");
                    ui.horizontal(|ui| {
                        let mut has_y = g.y.is_some();
                        if ui.checkbox(&mut has_y, "").changed() {
                            g.y = if has_y { Some(200) } else { None };
                            changed = true;
                        }
                        if let Some(y) = &mut g.y {
                            changed |= ui.add(DragValue::new(y).range(0..=960)).changed();
                        }
                    });
                    ui.end_row();
                    ui.label("Glide Time");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut g.time).range(1..=1200)).changed();
                        ui.weak(ticks_label(g.time.into()));
                    });
                    ui.end_row();
                    ui.label("Easing");
                    ComboBox::from_id_salt("glide_ease")
                        .selected_text(g.ease.label())
                        .show_ui(ui, |ui| {
                            for e in EaseKind::ALL {
                                changed |= ui.selectable_value(&mut g.ease, e, e.label()).changed();
                            }
                        });
                    ui.end_row();
                    ui.label("Wait After");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut g.wait).range(0..=1200)).changed();
                        ui.weak(ticks_label(g.wait.into()));
                    });
                    ui.end_row();
                });
                ui.weak("Tip: Drag the Glide marker on the playfield when Gizmos are on.");
            }

            NodeKind::Enemy(e) => {
                egui::Grid::new("enemy_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Name");
                    changed |= ui.text_edit_singleline(&mut e.name).changed();
                    ui.end_row();
                    ui.label("Health");
                    changed |= ui.add(DragValue::new(&mut e.health).range(1..=10000)).changed();
                    ui.end_row();
                    ui.label("Hit Radius");
                    changed |= ui.add(DragValue::new(&mut e.radius).range(4..=64)).changed();
                    ui.end_row();
                    ui.label("Score");
                    changed |= ui.add(DragValue::new(&mut e.score).range(0..=100000)).changed();
                    ui.end_row();
                    ui.label("Item Drops");
                    changed |= ui.add(DragValue::new(&mut e.drops).range(0..=64)).changed();
                    ui.end_row();
                    ui.label("Default Pattern");
                    ui.horizontal(|ui| {
                        let cur_pat = wired_pattern_slot0
                            .as_ref()
                            .map(|(_, n)| n.clone())
                            .unwrap_or_else(|| e.fallback_pattern.clone());
                        ComboBox::from_id_salt("enemy_pat_fb")
                            .width(120.0)
                            .selected_text(if cur_pat.is_empty() { "(none)" } else { &cur_pat })
                            .show_ui(ui, |ui| {
                                for (pid, pn) in &all_patterns {
                                    if ui.selectable_label(&cur_pat == pn, pn).clicked() {
                                        e.fallback_pattern = pn.clone();
                                        rewire_pin = Some((Some(*pid), 1, 0));
                                        changed = true;
                                    }
                                }
                            });
                        if let Some((pid, _)) = wired_pattern_slot0.as_ref().or_else(|| {
                            all_patterns.iter().find(|(_, n)| n == &e.fallback_pattern)
                        }) && ui.small_button("↗").on_hover_text("Edit Pattern").clicked()
                        {
                            action.jump_to_pattern = Some(*pid);
                        }
                    });
                    ui.end_row();
                });
            }

            NodeKind::Stage(s) => {
                egui::Grid::new("stage_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Stage Order");
                    changed |= ui.add(DragValue::new(&mut s.order).range(1..=99)).changed();
                    ui.end_row();
                    ui.label("Title");
                    changed |= ui.text_edit_singleline(&mut s.title).changed();
                    ui.end_row();
                    ui.label("Subtitle");
                    changed |= ui.text_edit_singleline(&mut s.subtitle).changed();
                    ui.end_row();
                });
            }

            NodeKind::Wave(w) => {
                egui::Grid::new("wave_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Enemy");
                    let cur_enemy = wired_enemy_slot1
                        .as_ref()
                        .map(|(_, n)| n.clone())
                        .unwrap_or_else(|| w.fallback_enemy.clone());
                    ComboBox::from_id_salt("wave_enemy_fb")
                        .selected_text(&cur_enemy)
                        .show_ui(ui, |ui| {
                            for (eid, en) in &all_enemies {
                                if ui.selectable_label(&cur_enemy == en, en).clicked() {
                                    w.fallback_enemy = en.clone();
                                    rewire_pin = Some((*eid, 0, 1));
                                    changed = true;
                                }
                            }
                        });
                    ui.end_row();

                    ui.label("Pattern Override");
                    ui.horizontal(|ui| {
                        let cur = wired_pattern_slot2
                            .as_ref()
                            .map(|(_, n)| n.clone())
                            .or_else(|| w.fallback_pattern.clone())
                            .unwrap_or_else(|| "(enemy default)".into());
                        ComboBox::from_id_salt("wave_pat_fb")
                            .width(120.0)
                            .selected_text(&cur)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(cur == "(enemy default)", "(enemy default)").clicked() {
                                    w.fallback_pattern = None;
                                    rewire_pin = Some((None, 1, 2));
                                    changed = true;
                                }
                                for (pid, pn) in &all_patterns {
                                    if ui.selectable_label(&cur == pn, pn).clicked() {
                                        w.fallback_pattern = Some(pn.clone());
                                        rewire_pin = Some((Some(*pid), 1, 2));
                                        changed = true;
                                    }
                                }
                            });
                        if let Some((pid, _)) = wired_pattern_slot2.as_ref().or_else(|| {
                            w.fallback_pattern
                                .as_deref()
                                .and_then(|pn| all_patterns.iter().find(|(_, n)| n == pn))
                        }) && ui.small_button("↗").on_hover_text("Edit Pattern").clicked()
                        {
                            action.jump_to_pattern = Some(*pid);
                        }
                    });
                    ui.end_row();

                    ui.label("Formation");
                    ComboBox::from_id_salt("wave_form")
                        .selected_text(w.formation.label())
                        .show_ui(ui, |ui| {
                            for f in FormationKind::ALL {
                                changed |= ui.selectable_value(&mut w.formation, f, f.label()).changed();
                            }
                        });
                    ui.end_row();

                    if w.formation != FormationKind::Single {
                        ui.label("Count");
                        changed |= ui.add(DragValue::new(&mut w.formation_count).range(1..=16)).changed();
                        ui.end_row();
                        ui.label("Stagger Gap");
                        ui.horizontal(|ui| {
                            changed |= ui.add(DragValue::new(&mut w.formation_every).range(0..=360)).changed();
                            ui.weak(ticks_label(w.formation_every.into()));
                        });
                        ui.end_row();
                    }

                    ui.label("Start (X, Y)");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut w.x).range(-120..=840)).changed();
                        changed |= ui.add(DragValue::new(&mut w.y).range(-120..=960)).changed();
                    });
                    ui.end_row();
                    ui.label("Target (X, Y)");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut w.to_x).range(-120..=840)).changed();
                        changed |= ui.add(DragValue::new(&mut w.to_y).range(-120..=960)).changed();
                    });
                    ui.end_row();
                    ui.label("Travel / Hold");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut w.travel).range(1..=600)).changed();
                        changed |= ui.add(DragValue::new(&mut w.hold).range(0..=1200)).changed();
                    });
                    ui.end_row();
                    ui.label("Exit Drift (vx, vy)");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut w.vx).range(-600..=600)).changed();
                        changed |= ui.add(DragValue::new(&mut w.vy).range(-600..=600)).changed();
                    });
                    ui.end_row();
                    ui.label("Fire Delay");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut w.fire_delay).range(0..=600)).changed();
                        ui.weak(ticks_label(w.fire_delay.into()));
                    });
                    ui.end_row();
                });
                ui.weak("Tip: Drag spawn/target handles right on the playfield preview!");
            }

            NodeKind::Wait(w) => {
                ui.horizontal(|ui| {
                    ui.label("Wait Ticks:");
                    changed |= ui.add(DragValue::new(&mut w.ticks).range(0..=36000)).changed();
                    ui.weak(ticks_label(w.ticks));
                });
            }

            NodeKind::Clear => {
                ui.label("Pauses the stage timeline until all active enemies are defeated or leave the playfield.");
            }

            NodeKind::Dialogue(d) => {
                let mut remove_idx = None;
                let mut swap_idx = None;
                for (i, line) in d.lines.iter_mut().enumerate() {
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Line {}", i + 1)).strong());
                            changed |= ui.selectable_value(&mut line.side, SideKind::Left, "Left").changed();
                            changed |= ui.selectable_value(&mut line.side, SideKind::Right, "Right").changed();
                            if i > 0 && ui.small_button("↑").clicked() {
                                swap_idx = Some((i - 1, i));
                            }
                            if ui.small_button("✕").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Speaker:");
                            changed |= ui.text_edit_singleline(&mut line.speaker).changed();
                        });
                        changed |= ui.text_edit_multiline(&mut line.text).changed();
                        ui.horizontal(|ui| {
                            ui.label("Portrait:");
                            changed |= ui.text_edit_singleline(&mut line.portrait).changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("Speed (cps):");
                            changed |= ui.add(DragValue::new(&mut line.speed).range(0..=120)).changed();
                        });
                    });
                    ui.add_space(4.0);
                }
                if let Some((a, b)) = swap_idx {
                    d.lines.swap(a, b);
                    changed = true;
                }
                if let Some(idx) = remove_idx {
                    d.lines.remove(idx);
                    changed = true;
                }
                if ui.button("+ Add Dialogue Line").clicked() {
                    let next_side = if d.lines.len() % 2 == 0 {
                        SideKind::Left
                    } else {
                        SideKind::Right
                    };
                    d.lines.push(DialogueLineData {
                        speaker: if next_side == SideKind::Left { "Pip".into() } else { "Lux".into() },
                        text: "New line...".into(),
                        side: next_side,
                        portrait: String::new(),
                        speed: 30,
                    });
                    changed = true;
                }
            }

            NodeKind::Music(m) => {
                let mut has_file = m.file.is_some();
                if ui.checkbox(&mut has_file, "Play audio track (unchecked = fade out)").changed() {
                    m.file = if has_file { Some("stage1.ogg".into()) } else { None };
                    changed = true;
                }
                if let Some(f) = &mut m.file {
                    ui.horizontal(|ui| {
                        ui.label("File (.ogg/.wav):");
                        changed |= ui.text_edit_singleline(f).changed();
                    });
                }
            }

            NodeKind::Boss(b) => {
                egui::Grid::new("boss_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Name");
                    changed |= ui.text_edit_singleline(&mut b.name).changed();
                    ui.end_row();
                    ui.label("Title");
                    changed |= ui.text_edit_singleline(&mut b.title).changed();
                    ui.end_row();
                    ui.label("Home (X, Y)");
                    ui.horizontal(|ui| {
                        changed |= ui.add(DragValue::new(&mut b.x).range(40..=680)).changed();
                        changed |= ui.add(DragValue::new(&mut b.y).range(40..=500)).changed();
                    });
                    ui.end_row();
                    ui.label("Hit Radius");
                    changed |= ui.add(DragValue::new(&mut b.radius).range(8..=80)).changed();
                    ui.end_row();
                });
                ui.add_space(6.0);
                if ui.button("+ Add Boss Phase").clicked() {
                    action.spawn_and_wire = Some((
                        PinRef { node: nid, slot: 1, dir: PortDir::Out },
                        NodeKind::BossPhase(BossPhaseData::default()),
                        [node_pos[0], node_pos[1] + 150.0],
                    ));
                }
            }

            NodeKind::BossPhase(ph) => {
                egui::Grid::new("phase_grid").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Spell Card Name");
                    let mut name_buf = ph.name.clone().unwrap_or_default();
                    if ui.text_edit_singleline(&mut name_buf).changed() {
                        ph.name = if name_buf.trim().is_empty() { None } else { Some(name_buf) };
                        changed = true;
                    }
                    ui.end_row();
                    ui.label("Pattern");
                    ui.horizontal(|ui| {
                        let cur_pat = wired_pattern_slot1
                            .as_ref()
                            .map(|(_, n)| n.clone())
                            .unwrap_or_else(|| ph.fallback_pattern.clone());
                        ComboBox::from_id_salt("phase_pat_fb")
                            .width(120.0)
                            .selected_text(if cur_pat.is_empty() { "(select pattern)" } else { &cur_pat })
                            .show_ui(ui, |ui| {
                                for (pid, pn) in &all_patterns {
                                    if ui.selectable_label(&cur_pat == pn, pn).clicked() {
                                        ph.fallback_pattern = pn.clone();
                                        rewire_pin = Some((Some(*pid), 1, 1));
                                        changed = true;
                                    }
                                }
                            });
                        if let Some((pid, _)) = wired_pattern_slot1.as_ref().or_else(|| {
                            all_patterns.iter().find(|(_, n)| n == &ph.fallback_pattern)
                        }) && ui.small_button("↗").on_hover_text("Edit Pattern").clicked()
                        {
                            action.jump_to_pattern = Some(*pid);
                        }
                    });
                    ui.end_row();
                    ui.label("Health");
                    changed |= ui.add(DragValue::new(&mut ph.health).range(10..=50000)).changed();
                    ui.end_row();
                    ui.label("Timeout (sec)");
                    changed |= ui.add(DragValue::new(&mut ph.seconds).range(5..=180)).changed();
                    ui.end_row();
                    ui.label("Capture Bonus");
                    changed |= ui.add(DragValue::new(&mut ph.bonus).range(0..=5_000_000)).changed();
                    ui.end_row();
                    ui.label("Movement");
                    ComboBox::from_id_salt("phase_move")
                        .selected_text(ph.movement.short_label())
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(matches!(ph.movement, BossMovementKind::Still), "Still").clicked() {
                                ph.movement = BossMovementKind::Still;
                                changed = true;
                            }
                            if ui.selectable_label(matches!(ph.movement, BossMovementKind::Sway { .. }), "Sway").clicked() {
                                ph.movement = BossMovementKind::Sway { amplitude: 90, period: 480 };
                                changed = true;
                            }
                            if ui.selectable_label(matches!(ph.movement, BossMovementKind::Wander { .. }), "Wander").clicked() {
                                ph.movement = BossMovementKind::Wander { interval: 180 };
                                changed = true;
                            }
                        });
                    ui.end_row();

                    match &mut ph.movement {
                        BossMovementKind::Still => {}
                        BossMovementKind::Sway { amplitude, period } => {
                            ui.label("Sway Amp / Period");
                            ui.horizontal(|ui| {
                                changed |= ui.add(DragValue::new(amplitude).range(10..=320)).changed();
                                changed |= ui.add(DragValue::new(period).range(30..=2400)).changed();
                            });
                            ui.end_row();
                        }
                        BossMovementKind::Wander { interval } => {
                            ui.label("Wander Interval");
                            ui.horizontal(|ui| {
                                changed |= ui.add(DragValue::new(interval).range(30..=1200)).changed();
                                ui.weak(ticks_label((*interval).into()));
                            });
                            ui.end_row();
                        }
                    }
                });
                ui.add_space(4.0);
                changed |= ui.checkbox(&mut ph.survival, "Survival spell (wait out timer)").changed();
                changed |= ui.checkbox(&mut ph.no_bomb, "No-bomb bonus rule").changed();
                if !has_next_flow && ui.button("+ Chain Next Phase").clicked() {
                    action.spawn_and_wire = Some((
                        PinRef { node: nid, slot: 0, dir: PortDir::Out },
                        NodeKind::BossPhase(BossPhaseData::default()),
                        [node_pos[0] + 280.0, node_pos[1]],
                    ));
                }
            }

            NodeKind::StageEnd => {
                ui.label("Marks the end of this stage timeline.");
            }
        }
    });

    if let Some((src_opt, src_slot, dst_slot)) = rewire_pin {
        project
            .edges
            .retain(|e| !(e.to_node == nid && e.to_slot == dst_slot));
        if let Some(src_id) = src_opt {
            project.connect_raw(src_id, src_slot, nid, dst_slot);
        }
    }

    if changed {
        action.mutated = true;
        action.push_undo = true;
    }
    action
}

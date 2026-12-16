//! Clean visual form for Game Setup, Player, Live Weapon Spread Visualizer,
//! Abilities, Reactions, Difficulties, and Enemy Cast — replacing node clutter.

use crate::model::*;
use egui::{Color32, ComboBox, DragValue, Pos2, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

#[derive(Default)]
pub struct SetupUiState {
    pub preview_focused: bool,
    pub spread_shots: u8,
    pub spread_deg: i16,
    pub focus_spread_deg: i16,
    pub spread_gap: i16,
    pub spread_speed: u16,
}

impl SetupUiState {
    pub fn initial() -> Self {
        Self {
            preview_focused: false,
            spread_shots: 5,
            spread_deg: 40,
            focus_spread_deg: 8,
            spread_gap: 8,
            spread_speed: 1500,
        }
    }
}

#[derive(Default)]
pub struct SetupAction {
    pub mutated: bool,
    pub jump_to_pattern: Option<NodeId>,
}

fn draw_weapon_spread_diagram(ui: &mut Ui, weapons: &[WeaponData], focused: bool) {
    let size = Vec2::new(220.0, 130.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 6.0, Color32::from_rgb(14, 17, 28));
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, Color32::from_rgb(56, 66, 98)),
        StrokeKind::Inside,
    );

    let origin = Pos2::new(rect.center().x, rect.max.y - 24.0);
    // Player ship diamond
    let ship_r = 9.0;
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(origin.x, origin.y - ship_r),
            Pos2::new(origin.x + ship_r * 0.75, origin.y),
            Pos2::new(origin.x, origin.y + ship_r),
            Pos2::new(origin.x - ship_r * 0.75, origin.y),
        ],
        Color32::from_rgb(225, 232, 255),
        Stroke::NONE,
    ));
    if focused {
        painter.circle_filled(origin, 3.0, Color32::from_rgb(255, 92, 132));
    }

    let beam_col = if focused {
        Color32::from_rgb(255, 196, 110)
    } else {
        Color32::from_rgb(95, 228, 255)
    };

    for w in weapons {
        if let Some(req) = w.focused_only
            && req != focused
        {
            continue;
        }
        let ox = if focused { w.focus_x } else { w.x } as f32 * 0.9;
        let oy = w.y as f32 * 0.6;
        let deg = if focused { w.focus_angle } else { w.angle } as f32;
        let start = Pos2::new(origin.x + ox, origin.y + oy);
        let rad = (deg - 90.0).to_radians();
        let end = Pos2::new(start.x + rad.cos() * 92.0, start.y + rad.sin() * 92.0);
        if w.option {
            painter.circle_filled(start, 3.8, Color32::from_rgb(100, 235, 255));
        }
        painter.line_segment(
            [start, end],
            Stroke::new(2.0, Color32::from_rgba_unmultiplied(beam_col.r(), beam_col.g(), beam_col.b(), 180)),
        );
        painter.circle_filled(end, 2.5, beam_col);
    }

    painter.text(
        Pos2::new(rect.min.x + 8.0, rect.min.y + 8.0),
        egui::Align2::LEFT_TOP,
        if focused { "Focused (Shift)" } else { "Unfocused" },
        egui::FontId::proportional(10.5),
        Color32::from_rgb(175, 186, 220),
    );
}

pub fn show_setup_dashboard(
    ui: &mut Ui,
    project: &mut DiagramProject,
    state: &mut SetupUiState,
) -> SetupAction {
    let mut action = SetupAction::default();
    let mut changed = false;

    // Ensure at least one Game and Player node exist for frictionless editing
    let game_id = project
        .nodes
        .values()
        .find(|n| matches!(n.kind, NodeKind::Game(_)))
        .map(|n| n.id);
    let player_id = project
        .nodes
        .values()
        .find(|n| matches!(n.kind, NodeKind::Player(_)))
        .map(|n| n.id);

    let pattern_list: Vec<(NodeId, String)> = project
        .nodes
        .values()
        .filter_map(|n| match &n.kind {
            NodeKind::Pattern(p) => Some((n.id, p.name.clone())),
            _ => None,
        })
        .collect();

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.add_space(6.0);
        ui.heading("Game Setup, Weapons & Enemy Cast");
        ui.weak("Everything here compiles cleanly alongside your Stage & Pattern diagrams—no green node clutter.");
        ui.add_space(10.0);

        ui.columns(2, |cols| {
            // ---------------- COLUMN 1: Game + Player + Weapons ----------------
            cols[0].group(|ui| {
                ui.label(RichText::new("Game Identity & Presentation").strong().size(14.0));
                ui.separator();
                if let Some(gid) = game_id {
                    if let Some(NodeKind::Game(g)) = project.nodes.get_mut(&gid).map(|n| &mut n.kind) {
                        egui::Grid::new("setup_game_g").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                            ui.label("Title");
                            changed |= ui.text_edit_singleline(&mut g.title).changed();
                            ui.end_row();
                            ui.label("Subtitle");
                            changed |= ui.text_edit_singleline(&mut g.subtitle).changed();
                            ui.end_row();
                            ui.label("Hero");
                            changed |= ui.text_edit_singleline(&mut g.hero).changed();
                            ui.end_row();
                            ui.label("Theme Music");
                            changed |= ui.text_edit_singleline(&mut g.theme).changed();
                            ui.end_row();
                            ui.label("Shot / Bomb FX");
                            ui.horizontal(|ui| {
                                ComboBox::from_id_salt("setup_atk_fx")
                                    .width(82.0)
                                    .selected_text(g.attack_fx.as_str())
                                    .show_ui(ui, |ui| {
                                        for k in AttackFxKind::ALL {
                                            changed |= ui.selectable_value(&mut g.attack_fx, k, k.as_str()).changed();
                                        }
                                    });
                                ComboBox::from_id_salt("setup_bmb_fx")
                                    .width(82.0)
                                    .selected_text(g.bomb_fx.as_str())
                                    .show_ui(ui, |ui| {
                                        for k in BombFxKind::ALL {
                                            changed |= ui.selectable_value(&mut g.bomb_fx, k, k.as_str()).changed();
                                        }
                                    });
                            });
                            ui.end_row();
                        });
                        ui.horizontal_wrapped(|ui| {
                            changed |= ui.checkbox(&mut g.ui_numbers, "Numeric HUD").changed();
                            changed |= ui.checkbox(&mut g.ui_items, "Items").changed();
                            changed |= ui.checkbox(&mut g.ui_bonus, "Boss Bonus").changed();
                        });
                    }
                } else if ui.button("+ Add Game Config").clicked() {
                    project.add_node([40.0, 40.0], NodeKind::Game(GameData::default()));
                    changed = true;
                }
            });

            cols[0].add_space(8.0);

            cols[0].group(|ui| {
                ui.label(RichText::new("Player Stats & Bomb").strong().size(14.0));
                ui.separator();
                if let Some(pid) = player_id {
                    if let Some(NodeKind::Player(p)) = project.nodes.get_mut(&pid).map(|n| &mut n.kind) {
                        egui::Grid::new("setup_player_g").num_columns(4).spacing([8.0, 5.0]).show(ui, |ui| {
                            ui.label("Lives");
                            changed |= ui.add(DragValue::new(&mut p.lives).range(1..=12)).changed();
                            ui.label("Bombs");
                            changed |= ui.add(DragValue::new(&mut p.bombs).range(0..=12)).changed();
                            ui.end_row();

                            ui.label("Speed");
                            changed |= ui.add(DragValue::new(&mut p.speed).range(40..=1200)).changed();
                            ui.label("Focus Spd");
                            changed |= ui.add(DragValue::new(&mut p.focus_speed).range(20..=800)).changed();
                            ui.end_row();

                            ui.label("Hitbox");
                            changed |= ui.add(DragValue::new(&mut p.hitbox).range(1..=12)).changed();
                            ui.label("Graze R");
                            changed |= ui.add(DragValue::new(&mut p.graze_radius).range(6..=80)).changed();
                            ui.end_row();

                            ui.label("Fire Rate");
                            changed |= ui.add(DragValue::new(&mut p.shot_interval).range(1..=60)).changed();
                            ui.label("Bomb Dmg");
                            changed |= ui.add(DragValue::new(&mut p.bomb_damage).range(0..=500)).changed();
                            ui.end_row();
                        });
                        ui.horizontal_wrapped(|ui| {
                            changed |= ui.checkbox(&mut p.auto_fire, "Auto-fire").changed();
                            changed |= ui.checkbox(&mut p.auto_bomb, "Auto-bomb").changed();
                            changed |= ui.checkbox(&mut p.bomb_clear, "Bomb clears bullets").changed();
                        });
                    }
                } else if ui.button("+ Add Player Config").clicked() {
                    project.add_node([300.0, 40.0], NodeKind::Player(PlayerData::default()));
                    changed = true;
                }
            });

            cols[0].add_space(8.0);

            cols[0].group(|ui| {
                let weapons: Vec<WeaponData> = project
                    .nodes
                    .values()
                    .filter_map(|n| match &n.kind {
                        NodeKind::Weapon(w) => Some(w.clone()),
                        _ => None,
                    })
                    .collect();

                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Weapons ({} emitters)", weapons.len())).strong().size(14.0));
                    ui.selectable_value(&mut state.preview_focused, false, "Normal");
                    ui.selectable_value(&mut state.preview_focused, true, "Focused");
                });
                ui.separator();
                ui.horizontal(|ui| {
                    draw_weapon_spread_diagram(ui, &weapons, state.preview_focused);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Quick Presets").small().weak());
                        if ui.button("3-Way Balanced").clicked() {
                            project.replace_weapons_with_spread(3, 24, 4, 12, 1500);
                            changed = true;
                        }
                        if ui.button("5-Way Wide Spread").clicked() {
                            project.replace_weapons_with_spread(5, 40, 6, 8, 1500);
                            changed = true;
                        }
                        if ui.button("3-Way Needle Beam").clicked() {
                            project.replace_weapons_with_spread(3, 4, 0, 6, 2100);
                            changed = true;
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label("Shots");
                            ui.add(DragValue::new(&mut state.spread_shots).range(1..=11));
                            ui.label("Spread°");
                            ui.add(DragValue::new(&mut state.spread_deg).range(0..=120));
                        });
                        ui.horizontal(|ui| {
                            ui.label("Focus°");
                            ui.add(DragValue::new(&mut state.focus_spread_deg).range(0..=60));
                            if ui.button("Apply").clicked() {
                                project.replace_weapons_with_spread(
                                    state.spread_shots,
                                    state.spread_deg,
                                    state.focus_spread_deg,
                                    state.spread_gap,
                                    state.spread_speed,
                                );
                                changed = true;
                            }
                        });
                    });
                });
            });

            // ---------------- COLUMN 2: Enemy Cast + Reactions + Abilities + Difficulties ----------------
            cols[1].group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Enemy Cast").strong().size(14.0));
                    if ui.small_button("+ Add Enemy").clicked() {
                        let count = project
                            .nodes
                            .values()
                            .filter(|n| matches!(n.kind, NodeKind::Enemy(_)))
                            .count();
                        let ed = EnemyData {
                            name: format!("enemy_{}", count + 1),
                            fallback_pattern: pattern_list
                                .first()
                                .map(|(_, p)| p.clone())
                                .unwrap_or_default(),
                            ..Default::default()
                        };
                        project.add_node([40.0, 400.0], NodeKind::Enemy(ed));
                        changed = true;
                    }
                });
                ui.separator();

                let enemy_ids: Vec<NodeId> = project
                    .nodes
                    .values()
                    .filter(|n| matches!(n.kind, NodeKind::Enemy(_)))
                    .map(|n| n.id)
                    .collect();

                let mut delete_enemy = None;
                let mut rewire_enemy: Option<(NodeId, NodeId)> = None;

                for eid in enemy_ids {
                    let wired_pat = project.incoming(eid, 0).first().copied().and_then(|pid| {
                        match project.nodes.get(&pid).map(|n| &n.kind) {
                            Some(NodeKind::Pattern(p)) => Some((pid, p.name.clone())),
                            _ => None,
                        }
                    });
                    if let Some(NodeKind::Enemy(e)) = project.nodes.get_mut(&eid).map(|n| &mut n.kind) {
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.label("Name:");
                                changed |= ui.add(egui::TextEdit::singleline(&mut e.name).desired_width(110.0)).changed();
                                ui.label("HP");
                                changed |= ui.add(DragValue::new(&mut e.health).range(1..=10000)).changed();
                                ui.label("R");
                                changed |= ui.add(DragValue::new(&mut e.radius).range(4..=64)).changed();
                                if ui.small_button("✕").clicked() {
                                    delete_enemy = Some(eid);
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Default Pattern:");
                                let cur_name = wired_pat
                                    .as_ref()
                                    .map(|(_, n)| n.clone())
                                    .unwrap_or_else(|| e.fallback_pattern.clone());
                                ComboBox::from_id_salt(("cast_pat", eid))
                                    .selected_text(if cur_name.is_empty() { "(none)" } else { &cur_name })
                                    .show_ui(ui, |ui| {
                                        for (pid, pname) in &pattern_list {
                                            if ui.selectable_label(&cur_name == pname, pname).clicked() {
                                                e.fallback_pattern = pname.clone();
                                                rewire_enemy = Some((eid, *pid));
                                                changed = true;
                                            }
                                        }
                                    });
                                let jump_pid = wired_pat.map(|(id, _)| id).or_else(|| {
                                    pattern_list
                                        .iter()
                                        .find(|(_, n)| n == &e.fallback_pattern)
                                        .map(|(id, _)| *id)
                                });
                                if let Some(pid) = jump_pid
                                    && ui.small_button("Edit Pattern ↗").clicked()
                                {
                                    action.jump_to_pattern = Some(pid);
                                }
                            });
                        });
                    }
                }
                if let Some((eid, pid)) = rewire_enemy {
                    project.connect_raw(pid, 1, eid, 0);
                }
                if let Some(eid) = delete_enemy {
                    project.remove_node(eid);
                    changed = true;
                }
            });

            cols[1].add_space(8.0);

            cols[1].group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Event Reactions").strong().size(14.0));
                    if ui.small_button("+ Add Reaction").clicked() {
                        let id = project.add_node([40.0, 40.0], NodeKind::Reaction(ReactionData::default()));
                        if let Some(g) = game_id {
                            project.connect_raw(g, 0, id, 0);
                        }
                        changed = true;
                    }
                });
                ui.separator();
                let react_ids: Vec<NodeId> = project
                    .nodes
                    .values()
                    .filter(|n| matches!(n.kind, NodeKind::Reaction(_)))
                    .map(|n| n.id)
                    .collect();
                let mut del_r = None;
                for rid in react_ids {
                    if let Some(NodeKind::Reaction(r)) = project.nodes.get_mut(&rid).map(|n| &mut n.kind) {
                        ui.horizontal_wrapped(|ui| {
                            ComboBox::from_id_salt(("react_ev_s", rid))
                                .width(72.0)
                                .selected_text(r.event.label())
                                .show_ui(ui, |ui| {
                                    for ev in ReactionEventKind::ALL {
                                        changed |= ui.selectable_value(&mut r.event, ev, ev.label()).changed();
                                    }
                                });
                            ui.label("×");
                            changed |= ui.add(DragValue::new(&mut r.every).range(1..=500)).changed();
                            ui.label("+B");
                            changed |= ui.add(DragValue::new(&mut r.bombs).range(0..=5)).changed();
                            ui.label("+L");
                            changed |= ui.add(DragValue::new(&mut r.lives).range(0..=5)).changed();
                            ui.label("Shld");
                            changed |= ui.add(DragValue::new(&mut r.shield).range(0..=600)).changed();
                            changed |= ui.checkbox(&mut r.cancel, "Cancel").changed();
                            if ui.small_button("✕").clicked() {
                                del_r = Some(rid);
                            }
                        });
                    }
                }
                if let Some(rid) = del_r {
                    project.remove_node(rid);
                    changed = true;
                }
            });

            cols[1].add_space(8.0);

            cols[1].group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Special Abilities").strong().size(14.0));
                    if ui.small_button("+ Add Ability").clicked() {
                        let id = project.add_node([40.0, 40.0], NodeKind::Ability(AbilityData::default()));
                        if let Some(g) = game_id {
                            project.connect_raw(g, 0, id, 0);
                        }
                        changed = true;
                    }
                });
                ui.separator();
                let ab_ids: Vec<NodeId> = project
                    .nodes
                    .values()
                    .filter(|n| matches!(n.kind, NodeKind::Ability(_)))
                    .map(|n| n.id)
                    .collect();
                let mut del_a = None;
                for aid in ab_ids {
                    if let Some(NodeKind::Ability(a)) = project.nodes.get_mut(&aid).map(|n| &mut n.kind) {
                        ui.horizontal_wrapped(|ui| {
                            changed |= ui.add(egui::TextEdit::singleline(&mut a.name).desired_width(95.0)).changed();
                            ComboBox::from_id_salt(("ab_k_s", aid))
                                .width(36.0)
                                .selected_text(a.key.label())
                                .show_ui(ui, |ui| {
                                    for k in AbilityKeyKind::ALL {
                                        changed |= ui.selectable_value(&mut a.key, k, k.label()).changed();
                                    }
                                });
                            ui.label("Chg");
                            changed |= ui.add(DragValue::new(&mut a.charges).range(1..=9)).changed();
                            ui.label("Fire%");
                            changed |= ui.add(DragValue::new(&mut a.fire_rate).range(50..=400)).changed();
                            changed |= ui.checkbox(&mut a.invincible, "Inv").changed();
                            if ui.small_button("✕").clicked() {
                                del_a = Some(aid);
                            }
                        });
                    }
                }
                if let Some(aid) = del_a {
                    project.remove_node(aid);
                    changed = true;
                }
            });
        });
    });

    action.mutated = changed;
    action
}

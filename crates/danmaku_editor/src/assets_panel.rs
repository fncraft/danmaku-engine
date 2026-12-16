//! Visual Assets & Art studio panel: Game Folder binding, Interactive Sprite &
//! Animation Sheet Slicer, Stage Backgrounds, and Dialogue Portraits.

use crate::assets_cache::AssetCache;
use crate::model::*;
use egui::{
    Align2, Color32, ComboBox, DragValue, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use std::collections::BTreeSet;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AssetsSubTab {
    #[default]
    Sprites,
    Backgrounds,
    Portraits,
}

pub struct AssetsUiState {
    pub sub_tab: AssetsSubTab,
    pub selected_slot: String,
    pub custom_slot_name: String,
    pub new_cast_speaker: String,
}

impl Default for AssetsUiState {
    fn default() -> Self {
        Self {
            sub_tab: AssetsSubTab::Sprites,
            selected_slot: "player".into(),
            custom_slot_name: String::new(),
            new_cast_speaker: String::new(),
        }
    }
}

#[derive(Default)]
pub struct AssetsAction {
    pub mutated: bool,
    pub set_project_dir: Option<PathBuf>,
}

fn png_combo(ui: &mut Ui, id_salt: impl egui::AsIdSalt, file: &mut String, pngs: &[String]) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt(id_salt)
        .width(190.0)
        .selected_text(if file.is_empty() { "(select PNG...)" } else { file.as_str() })
        .show_ui(ui, |ui| {
            if ui.selectable_label(file.is_empty(), "(none — use built-in)").clicked() {
                file.clear();
                changed = true;
            }
            for p in pngs {
                if ui.selectable_label(file == p, p).clicked() {
                    *file = p.clone();
                    changed = true;
                }
            }
        });
    changed
}

pub fn show_assets_panel(
    ui: &mut Ui,
    project: &mut DiagramProject,
    cache: &mut AssetCache,
    state: &mut AssetsUiState,
) -> AssetsAction {
    let mut action = AssetsAction::default();
    let mut changed = false;

    ui.add_space(4.0);

    // 1. Game Folder & `assets("art")` bar
    ui.group(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Game Folder:").strong());
            if let Some(dir) = &cache.project_dir {
                ui.monospace(dir.display().to_string());
            } else {
                ui.weak("(none — browse a game folder to preview PNGs)");
            }
            if ui.button("Browse Folder…").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                action.set_project_dir = Some(dir);
            }
            if ui.button("↻ Rescan").clicked() {
                cache.clear_textures();
            }
            ui.separator();
            ui.weak(format!(
                "{} PNG · {} audio",
                cache.discovered_pngs.len(),
                cache.discovered_audio.len()
            ));
        });

        ui.horizontal_wrapped(|ui| {
            let mut use_art_dir = project.assets.art_folder.is_some();
            if ui
                .checkbox(&mut use_art_dir, "Auto-discover folder (Lua `assets(...)`)")
                .changed()
            {
                project.assets.art_folder = if use_art_dir {
                    Some("art".into())
                } else {
                    None
                };
                changed = true;
            }
            if let Some(folder) = &mut project.assets.art_folder {
                changed |= ui
                    .add(egui::TextEdit::singleline(folder).desired_width(110.0))
                    .changed();
                ui.weak("e.g. art/player.png, art/enemies/<name>.png, art/stage1.png");
            }
        });
    });

    ui.add_space(6.0);

    // 2. Sub-tab selector
    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.sub_tab, AssetsSubTab::Sprites, "✦ Sprites & Sheet Slicer");
        ui.selectable_value(&mut state.sub_tab, AssetsSubTab::Backgrounds, "🖼 Backgrounds");
        ui.selectable_value(&mut state.sub_tab, AssetsSubTab::Portraits, "💬 Portraits & Cast");
    });
    ui.separator();

    match state.sub_tab {
        AssetsSubTab::Sprites => {
            changed |= show_sprites_slicer(ui, project, cache, state);
        }
        AssetsSubTab::Backgrounds => {
            changed |= show_backgrounds_tab(ui, project, cache);
        }
        AssetsSubTab::Portraits => {
            changed |= show_portraits_tab(ui, project, cache, state);
        }
    }

    action.mutated = changed;
    action
}

fn collect_all_sprite_slots(project: &DiagramProject) -> Vec<(&'static str, Vec<String>)> {
    let player_slots = vec![
        "player",
        "player.left",
        "player.right",
        "player.focused",
        "shot",
        "focus",
        "option",
        "pickup",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let fx_slots = vec![
        "star", "blue_orb", "pearl", "bomb", "impact", "defeat", "phase",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    let mut actor_set = BTreeSet::new();
    for node in project.nodes.values() {
        match &node.kind {
            NodeKind::Enemy(e) if !e.name.trim().is_empty() => {
                actor_set.insert(format!("enemy.{}", e.name));
            }
            NodeKind::Boss(b) if !b.name.trim().is_empty() => {
                actor_set.insert(format!("boss.{}", b.name));
            }
            _ => {}
        }
    }
    // Include any extra custom sprites already in the manifest
    let builtin: BTreeSet<&str> = [
        "player",
        "player.left",
        "player.right",
        "player.focused",
        "shot",
        "focus",
        "option",
        "pickup",
        "star",
        "blue_orb",
        "pearl",
        "bomb",
        "impact",
        "defeat",
        "phase",
    ]
    .into_iter()
    .collect();
    for sp in &project.assets.sprites {
        if !builtin.contains(sp.name.as_str()) {
            actor_set.insert(sp.name.clone());
        }
    }

    vec![
        ("Player & Items", player_slots),
        ("Bullets & FX", fx_slots),
        ("Enemies & Bosses", actor_set.into_iter().collect()),
    ]
}

fn show_sprites_slicer(
    ui: &mut Ui,
    project: &mut DiagramProject,
    cache: &mut AssetCache,
    state: &mut AssetsUiState,
) -> bool {
    let mut changed = false;
    let groups = collect_all_sprite_slots(project);
    let pngs = cache.discovered_pngs.clone();

    ui.columns(2, |cols| {
        // Left column: Slot Picker
        egui::ScrollArea::vertical()
            .id_salt("sprite_slot_list")
            .show(&mut cols[0], |ui| {
                for (group_name, slots) in &groups {
                    ui.label(
                        RichText::new(*group_name)
                            .small()
                            .strong()
                            .color(Color32::from_rgb(155, 195, 235)),
                    );
                    for slot in slots {
                        let assigned = project
                            .assets
                            .sprite(slot)
                            .filter(|s| !s.file.is_empty());
                        let label = if let Some(sp) = assigned {
                            let anim = if sp.frames > 1 {
                                format!(" ({}f)", sp.frames)
                            } else {
                                String::new()
                            };
                            RichText::new(format!("● {slot}  →  {}{anim}", sp.file))
                                .color(Color32::from_rgb(130, 240, 175))
                        } else {
                            RichText::new(format!("○ {slot}  (built-in)")).weak()
                        };
                        if ui
                            .selectable_label(state.selected_slot == *slot, label)
                            .clicked()
                        {
                            state.selected_slot = slot.clone();
                        }
                    }
                    ui.add_space(6.0);
                }
            });

        // Right column: Interactive Visual Sheet Slicer & Animated Preview
        egui::ScrollArea::vertical()
            .id_salt("sprite_slicer_editor")
            .show(&mut cols[1], |ui| {
                let slot = state.selected_slot.clone();
                ui.heading(format!("Slot: {slot}"));
                ui.separator();

                let existing_idx = project
                    .assets
                    .sprites
                    .iter()
                    .position(|s| s.name == slot);

                let mut working = existing_idx
                    .map(|i| project.assets.sprites[i].clone())
                    .unwrap_or_else(|| SpriteAsset {
                        name: slot.clone(),
                        ..Default::default()
                    });

                let mut edited = false;
                let mut clear_slot = false;

                ui.horizontal_wrapped(|ui| {
                    ui.label("PNG File:");
                    if png_combo(ui, ("sp_file", &slot), &mut working.file, &pngs) {
                        working.frame_rects.clear();
                        working.custom_rect = None;
                        edited = true;
                    }
                    if ui.text_edit_singleline(&mut working.file).changed() {
                        edited = true;
                    }
                    if !working.file.is_empty() && ui.button("Clear").clicked() {
                        clear_slot = true;
                    }
                });

                if !working.file.is_empty() {
                    ui.add_space(6.0);
                    let using_imported_rects = !working.frame_rects.is_empty();
                    if using_imported_rects {
                        ui.horizontal(|ui| {
                            ui.colored_label(
                                Color32::from_rgb(155, 225, 255),
                                format!(
                                    "Using {} explicit frame rect(s) from import.",
                                    working.frame_rects.len()
                                ),
                            );
                            if ui.small_button("Switch to Grid Slicer").clicked() {
                                working.frames = working.frame_rects.len().clamp(1, 64) as u8;
                                working.frame_rects.clear();
                                working.custom_rect = None;
                                edited = true;
                            }
                        });
                    }

                    egui::Grid::new("slicer_controls")
                        .num_columns(4)
                        .spacing([8.0, 5.0])
                        .show(ui, |ui| {
                            if !using_imported_rects {
                                ui.label("Frames");
                                edited |= ui
                                    .add(DragValue::new(&mut working.frames).range(1..=64))
                                    .changed();
                                ui.label("Ticks/Frame");
                                edited |= ui
                                    .add(DragValue::new(&mut working.ticks).range(1..=120))
                                    .changed();
                                ui.end_row();

                                ui.label("Sheet Rows");
                                edited |= ui
                                    .add(DragValue::new(&mut working.rows).range(1..=16))
                                    .changed();
                                ui.label("Row (1..N)");
                                let max_row = working.rows.max(1);
                                working.row = working.row.clamp(1, max_row);
                                edited |= ui
                                    .add(DragValue::new(&mut working.row).range(1..=max_row))
                                    .changed();
                                ui.end_row();
                            } else {
                                ui.label("Ticks/Frame");
                                edited |= ui
                                    .add(DragValue::new(&mut working.ticks).range(1..=120))
                                    .changed();
                                ui.label("");
                                ui.label("");
                                ui.end_row();
                            }

                            ui.label("Atlas Pixels");
                            edited |= ui
                                .add(DragValue::new(&mut working.pixels).range(8..=256))
                                .changed();
                            ui.label("Filter");
                            edited |= ui
                                .checkbox(&mut working.pixel_art, "Pixel Art (Nearest)")
                                .changed();
                            ui.end_row();
                        });

                    ui.add_space(8.0);

                    // Live Animated Preview + Full Sheet Grid Overlay!
                    let sim_tick = (ui.input(|i| i.time) * 120.0) as u64;
                    if working.frames > 1 || working.frame_rects.len() > 1 {
                        // Repaint when the next animation frame is due, not every vsync.
                        let ticks = u64::from(working.ticks.max(1));
                        let next = (sim_tick / ticks + 1) * ticks;
                        let wait = (next - sim_tick) as f64 / 120.0;
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_secs_f64(wait));
                    }

                    let preview_resolved = cache.resolve_sprite(ui.ctx(), &working, sim_tick);
                    let sheet_info = cache
                        .get_texture(ui.ctx(), &working.file, working.pixel_art)
                        .map(|t| (t.handle.id(), t.size));

                    if let (Some((tid, uv)), Some((sheet_tid, img_size))) =
                        (preview_resolved, sheet_info)
                    {
                        ui.horizontal(|ui| {
                            // Animated live box
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Live Animation").small().strong());
                                let (arect, _) =
                                    ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
                                let p = ui.painter_at(arect);
                                p.rect_filled(arect, 6.0, Color32::from_rgb(16, 20, 32));
                                p.image(tid, arect.shrink(8.0), uv, Color32::WHITE);
                                p.rect_stroke(
                                    arect,
                                    6.0,
                                    Stroke::new(1.0, Color32::from_rgb(75, 92, 130)),
                                    StrokeKind::Inside,
                                );
                                ui.weak(format!("{}×{} px sheet", img_size[0], img_size[1]));
                            });

                            ui.add_space(12.0);

                            // Full sheet with glowing cyan slice boxes
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Sheet Slice Overlay").small().strong());
                                let max_side = 220.0f32;
                                let aspect = img_size[0] as f32 / img_size[1].max(1) as f32;
                                let sz = if aspect >= 1.0 {
                                    Vec2::new(max_side, (max_side / aspect).max(48.0))
                                } else {
                                    Vec2::new((max_side * aspect).max(48.0), max_side)
                                };
                                let (srect, _) = ui.allocate_exact_size(sz, Sense::hover());
                                let p = ui.painter_at(srect);
                                p.rect_filled(srect, 4.0, Color32::from_rgb(12, 14, 22));
                                p.image(
                                    sheet_tid,
                                    srect,
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );

                                let count = if !working.frame_rects.is_empty() {
                                    working.frame_rects.len()
                                } else {
                                    usize::from(working.frames.max(1))
                                };
                                let cur_frame = if count > 1 {
                                    ((sim_tick / u64::from(working.ticks.max(1))) as usize) % count
                                } else {
                                    0
                                };
                                let sx = srect.width() / img_size[0].max(1) as f32;
                                let sy = srect.height() / img_size[1].max(1) as f32;
                                for f in 0..count {
                                    let [fx, fy, fw, fh] =
                                        AssetCache::frame_rect_px(&working, img_size, f);
                                    let fr = Rect::from_min_size(
                                        Pos2::new(srect.min.x + fx * sx, srect.min.y + fy * sy),
                                        Vec2::new(fw * sx, fh * sy),
                                    );
                                    let col = if f == cur_frame {
                                        Color32::from_rgb(95, 240, 255)
                                    } else {
                                        Color32::from_rgba_unmultiplied(255, 215, 110, 165)
                                    };
                                    p.rect_stroke(
                                        fr,
                                        1.0,
                                        Stroke::new(if f == cur_frame { 2.0 } else { 1.1 }, col),
                                        StrokeKind::Inside,
                                    );
                                }
                            });
                        });
                    } else {
                        ui.colored_label(
                            Color32::from_rgb(255, 175, 110),
                            "Could not load PNG (check Game Folder path above).",
                        );
                    }
                } else {
                    ui.weak("Pick a PNG file above to replace this slot's built-in shape.");
                }

                if clear_slot {
                    project.assets.sprites.retain(|s| s.name != slot);
                    changed = true;
                } else if edited {
                    if working.file.trim().is_empty() {
                        project.assets.sprites.retain(|s| s.name != slot);
                    } else if let Some(i) = existing_idx {
                        project.assets.sprites[i] = working;
                    } else {
                        project.assets.sprites.push(working);
                    }
                    changed = true;
                }
            });
    });

    changed
}

fn show_backgrounds_tab(
    ui: &mut Ui,
    project: &mut DiagramProject,
    cache: &mut AssetCache,
) -> bool {
    let mut changed = false;
    let pngs = cache.discovered_pngs.clone();

    let mut stage_slots: Vec<(u16, String)> = vec![(0, "Title Screen Cover (Stage 0)".into())];
    for (idx, sid) in project.stage_nodes_ordered().into_iter().enumerate() {
        let title = match &project.nodes[&sid].kind {
            NodeKind::Stage(s) => format!("Stage {}: {}", idx + 1, s.title),
            _ => format!("Stage {}", idx + 1),
        };
        stage_slots.push(((idx + 1) as u16, title));
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        for (stage_num, label) in stage_slots {
            let existing = project
                .assets
                .backgrounds
                .iter()
                .position(|b| b.stage == stage_num);
            let mut bg = existing
                .map(|i| project.assets.backgrounds[i].clone())
                .unwrap_or(BackgroundAsset {
                    stage: stage_num,
                    file: String::new(),
                    column: 1,
                    columns: 1,
                });
            let mut edited = false;

            ui.group(|ui| {
                ui.horizontal(|ui| {
                    // Thumbnail
                    let (trect, _) = ui.allocate_exact_size(Vec2::new(66.0, 88.0), Sense::hover());
                    let p = ui.painter_at(trect);
                    p.rect_filled(trect, 4.0, Color32::from_rgb(14, 17, 28));
                    if let Some((tid, uv)) = cache.resolve_background(ui.ctx(), &bg) {
                        p.image(tid, trect, uv, Color32::WHITE);
                    } else {
                        p.text(
                            trect.center(),
                            Align2::CENTER_CENTER,
                            "Sky",
                            FontId::proportional(11.0),
                            Color32::from_rgb(120, 130, 165),
                        );
                    }
                    p.rect_stroke(
                        trect,
                        4.0,
                        Stroke::new(1.0, Color32::from_rgb(65, 76, 108)),
                        StrokeKind::Inside,
                    );

                    ui.vertical(|ui| {
                        ui.label(RichText::new(&label).strong());
                        ui.horizontal(|ui| {
                            ui.label("PNG:");
                            edited |= png_combo(ui, ("bg_f", stage_num), &mut bg.file, &pngs);
                            edited |= ui.text_edit_singleline(&mut bg.file).changed();
                        });
                        if !bg.file.is_empty() {
                            ui.horizontal(|ui| {
                                ui.label("Sheet Columns:");
                                edited |= ui.add(DragValue::new(&mut bg.columns).range(1..=16)).changed();
                                let max_c = bg.columns.max(1);
                                bg.column = bg.column.clamp(1, max_c);
                                ui.label("Column:");
                                edited |= ui.add(DragValue::new(&mut bg.column).range(1..=max_c)).changed();
                            });
                        }
                    });
                });
            });
            ui.add_space(4.0);

            if edited {
                if bg.file.trim().is_empty() {
                    project.assets.backgrounds.retain(|b| b.stage != stage_num);
                } else if let Some(i) = existing {
                    project.assets.backgrounds[i] = bg;
                } else {
                    project.assets.backgrounds.push(bg);
                }
                changed = true;
            }
        }
    });

    changed
}

fn show_portraits_tab(
    ui: &mut Ui,
    project: &mut DiagramProject,
    cache: &mut AssetCache,
    state: &mut AssetsUiState,
) -> bool {
    let mut changed = false;
    let pngs = cache.discovered_pngs.clone();

    // Auto-collect speakers from all Dialogue nodes + existing Cast
    let mut speakers = BTreeSet::new();
    for c in &project.assets.cast {
        speakers.insert(c.name.clone());
    }
    for node in project.nodes.values() {
        if let NodeKind::Dialogue(d) = &node.kind {
            for line in &d.lines {
                if !line.speaker.trim().is_empty() {
                    speakers.insert(line.speaker.clone());
                }
            }
        }
    }

    ui.horizontal(|ui| {
        ui.label("Add Speaker:");
        ui.add(egui::TextEdit::singleline(&mut state.new_cast_speaker).desired_width(130.0));
        if ui.button("+ Add").clicked() && !state.new_cast_speaker.trim().is_empty() {
            let name = state.new_cast_speaker.trim().to_owned();
            if !project.assets.cast.iter().any(|c| c.name == name) {
                project.assets.cast.push(CastAsset {
                    name,
                    portrait: String::new(),
                });
                changed = true;
            }
            state.new_cast_speaker.clear();
        }
    });
    ui.add_space(6.0);

    egui::ScrollArea::vertical().show(ui, |ui| {
        for speaker in speakers {
            let existing = project.assets.cast.iter().position(|c| c.name == speaker);
            let mut portrait = existing
                .map(|i| project.assets.cast[i].portrait.clone())
                .unwrap_or_default();
            let mut edited = false;

            ui.group(|ui| {
                ui.horizontal(|ui| {
                    let (trect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                    let p = ui.painter_at(trect);
                    p.rect_filled(trect, 6.0, Color32::from_rgb(16, 19, 30));
                    if let Some(tex) = cache.get_texture(ui.ctx(), &portrait, false) {
                        p.image(
                            tex.handle.id(),
                            trect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        p.text(
                            trect.center(),
                            Align2::CENTER_CENTER,
                            speaker.chars().next().unwrap_or('?').to_string(),
                            FontId::proportional(20.0),
                            Color32::from_rgb(145, 160, 200),
                        );
                    }
                    p.rect_stroke(
                        trect,
                        6.0,
                        Stroke::new(1.0, Color32::from_rgb(70, 82, 115)),
                        StrokeKind::Inside,
                    );

                    ui.vertical(|ui| {
                        ui.label(RichText::new(&speaker).strong());
                        ui.horizontal(|ui| {
                            edited |= png_combo(ui, ("cast_p", &speaker), &mut portrait, &pngs);
                            edited |= ui.text_edit_singleline(&mut portrait).changed();
                        });
                        if !portrait.is_empty()
                            && ui
                                .small_button("Apply to all Dialogue lines for this speaker")
                                .clicked()
                        {
                            for node in project.nodes.values_mut() {
                                if let NodeKind::Dialogue(d) = &mut node.kind {
                                    for line in &mut d.lines {
                                        if line.speaker == speaker {
                                            line.portrait = portrait.clone();
                                        }
                                    }
                                }
                            }
                            changed = true;
                        }
                    });
                });
            });
            ui.add_space(4.0);

            if edited {
                if let Some(i) = existing {
                    project.assets.cast[i].portrait = portrait;
                } else {
                    project.assets.cast.push(CastAsset {
                        name: speaker,
                        portrait,
                    });
                }
                changed = true;
            }
        }
    });

    changed
}

//! Danmaku Studio — clean, focused `egui` visual diagram studio for `danmaku-engine`.

use anyhow::{Context, Result};
use danmaku_editor::assets_cache::AssetCache;
use danmaku_editor::assets_panel::{AssetsUiState, show_assets_panel};
use danmaku_editor::canvas::{CanvasState, show_canvas};
use danmaku_editor::compile::{
    CompileReport, compile_project_with_dir, export_pattern_json, import_campaign_json,
    import_pattern_json,
};
use danmaku_editor::inspector::show_inspector;
use danmaku_editor::model::*;
use danmaku_editor::preview_panel::{PreviewState, show_preview_panel};
use danmaku_editor::setup_panel::{SetupUiState, show_setup_dashboard};
use danmaku_editor::sim::{LiveSim, PreviewMode};
use egui::{Color32, Key, RichText, TextEdit};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
enum CodeViewTab {
    Lua,
    CampaignJson,
}

struct StudioApp {
    project: DiagramProject,
    report: CompileReport,
    sim: LiveSim,
    canvas: CanvasState,
    preview_state: PreviewState,
    setup_state: SetupUiState,
    assets_state: AssetsUiState,
    asset_cache: AssetCache,
    view: EditorView,
    undo_stack: Vec<DiagramProject>,
    redo_stack: Vec<DiagramProject>,
    current_path: Option<PathBuf>,
    dirty: bool,
    auto_reload: bool,
    show_code_drawer: bool,
    code_tab: CodeViewTab,
    toast: Option<(String, bool)>,
    needs_fit: bool,
}

impl StudioApp {
    fn new(project: DiagramProject, path: Option<PathBuf>, project_dir: Option<PathBuf>) -> Self {
        let report = compile_project_with_dir(&project, project_dir.as_deref());
        let initial_view = project
            .stage_nodes_ordered()
            .first()
            .copied()
            .map(EditorView::Stage)
            .or_else(|| {
                project
                    .pattern_nodes_ordered()
                    .first()
                    .copied()
                    .map(EditorView::Pattern)
            })
            .unwrap_or(EditorView::Setup);

        let mut asset_cache = AssetCache::default();
        asset_cache.set_project_dir(project_dir);

        let mut sim = LiveSim::default();
        sim.rebuild(&project, &report, None);
        let preview_state = PreviewState {
            show_gizmos: true,
            play_keyboard: true,
            ..Default::default()
        };
        Self {
            project,
            report,
            sim,
            canvas: CanvasState::default(),
            preview_state,
            setup_state: SetupUiState::initial(),
            assets_state: AssetsUiState::default(),
            asset_cache,
            view: initial_view,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            current_path: path,
            dirty: false,
            auto_reload: true,
            show_code_drawer: false,
            code_tab: CodeViewTab::Lua,
            toast: None,
            needs_fit: true,
        }
    }

    fn switch_view(&mut self, view: EditorView) {
        if self.view == view {
            return;
        }
        self.view = view;
        self.canvas.selected_nodes.clear();
        self.canvas.selected_edge = None;
        self.needs_fit = true;
        match view {
            EditorView::Pattern(pid) => {
                self.canvas.selected_nodes.insert(pid);
                self.sim.mode = PreviewMode::SelectedPattern;
                self.sim.rebuild(&self.project, &self.report, Some(pid));
            }
            EditorView::Stage(_) => {
                if self.sim.mode != PreviewMode::FullCampaign {
                    self.sim.mode = PreviewMode::FullCampaign;
                    self.sim.rebuild(&self.project, &self.report, None);
                }
            }
            EditorView::Setup | EditorView::Assets | EditorView::Overview => {}
        }
    }

    fn ensure_valid_view(&mut self) {
        let valid = match self.view {
            EditorView::Stage(id) => self.project.nodes.contains_key(&id),
            EditorView::Pattern(id) => self.project.nodes.contains_key(&id),
            EditorView::Setup | EditorView::Assets | EditorView::Overview => true,
        };
        if !valid {
            self.view = self
                .project
                .stage_nodes_ordered()
                .first()
                .copied()
                .map(EditorView::Stage)
                .or_else(|| {
                    self.project
                        .pattern_nodes_ordered()
                        .first()
                        .copied()
                        .map(EditorView::Pattern)
                })
                .unwrap_or(EditorView::Setup);
            self.needs_fit = true;
        }
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(self.project.clone());
        if self.undo_stack.len() > 80 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.project.clone());
            self.project = prev;
            self.ensure_valid_view();
            self.recompile(true);
            self.set_toast("Undid change", false);
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.project.clone());
            self.project = next;
            self.ensure_valid_view();
            self.recompile(true);
            self.set_toast("Redid change", false);
        }
    }

    fn active_pattern_id(&self) -> Option<NodeId> {
        if let EditorView::Pattern(pid) = self.view {
            return Some(pid);
        }
        let sel = self.canvas.primary_selected()?;
        match self.project.nodes.get(&sel)?.kind {
            NodeKind::Pattern(_) => Some(sel),
            NodeKind::Volley(_) | NodeKind::Glide(_) | NodeKind::Transform(_) => {
                let mut cur = sel;
                for _ in 0..64 {
                    if let Some(&prev) = self.project.incoming(cur, 0).first() {
                        if matches!(
                            self.project.nodes.get(&prev).map(|n| &n.kind),
                            Some(NodeKind::Pattern(_))
                        ) {
                            return Some(prev);
                        }
                        cur = prev;
                    } else {
                        break;
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn recompile(&mut self, mark_dirty: bool) {
        if mark_dirty {
            self.dirty = true;
        }
        self.report = compile_project_with_dir(&self.project, self.asset_cache.project_dir.as_deref());
        if self.auto_reload {
            let pat = self.active_pattern_id();
            self.sim.rebuild(&self.project, &self.report, pat);
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_err: bool) {
        self.toast = Some((msg.into(), is_err));
    }

    fn load_project(
        &mut self,
        project: DiagramProject,
        path: Option<PathBuf>,
        project_dir: Option<PathBuf>,
        label: &str,
    ) {
        self.push_undo();
        self.project = project;
        self.current_path = path;
        self.asset_cache.set_project_dir(project_dir);
        self.dirty = false;
        self.canvas.selected_nodes.clear();
        self.canvas.selected_edge = None;
        self.view = self
            .project
            .stage_nodes_ordered()
            .first()
            .copied()
            .map(EditorView::Stage)
            .or_else(|| {
                self.project
                    .pattern_nodes_ordered()
                    .first()
                    .copied()
                    .map(EditorView::Pattern)
            })
            .unwrap_or(EditorView::Setup);
        self.sim.mode = PreviewMode::FullCampaign;
        self.needs_fit = true;
        self.recompile(false);
        self.set_toast(label, false);
    }

    fn save_to(&mut self, path: PathBuf) {
        match serde_json::to_string_pretty(&self.project)
            .context("serializing diagram")
            .and_then(|s| {
                std::fs::write(&path, s).with_context(|| format!("writing {}", path.display()))
            }) {
            Ok(()) => {
                self.dirty = false;
                let msg = format!("Saved {}", path.display());
                self.current_path = Some(path);
                self.set_toast(msg, false);
            }
            Err(e) => self.set_toast(format!("Save failed: {e:#}"), true),
        }
    }

    fn open_any_file(&mut self, path: PathBuf) {
        let dir = path.parent().map(Path::to_path_buf);
        match load_file_as_project(&path) {
            Ok((proj, graph_path, label)) => self.load_project(proj, graph_path, dir, &label),
            Err(e) => self.set_toast(format!("Open failed: {e:#}"), true),
        }
    }
}

fn load_file_as_project(path: &Path) -> Result<(DiagramProject, Option<PathBuf>, String)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("imported")
        .to_owned();

    if ext == "lua" {
        let json = danmaku_app::script::export_file(path)?;
        let proj = import_campaign_json(&json)?;
        return Ok((proj, None, format!("Imported Lua: {}", path.display())));
    }

    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;

    if let Ok(proj) = serde_json::from_str::<DiagramProject>(&text)
        && !proj.nodes.is_empty()
    {
        return Ok((
            proj,
            Some(path.to_owned()),
            format!("Opened {}", path.display()),
        ));
    }

    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(arr) = val.as_array()
        && let Some(first) = arr.first().and_then(|v| v.as_object())
    {
        if first.contains_key("op") {
            let proj = import_campaign_json(&text)?;
            return Ok((
                proj,
                None,
                format!("Imported Campaign JSON: {}", path.display()),
            ));
        }
        if first.contains_key("shape") {
            let proj = import_pattern_json(&stem, &text)?;
            return Ok((
                proj,
                None,
                format!("Imported Pattern JSON: {}", path.display()),
            ));
        }
    }

    anyhow::bail!(
        "Unrecognized file format (expected .dmkgraph.json, campaign .json, pattern .json, or .lua)"
    )
}

impl eframe::App for StudioApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.ensure_valid_view();

        if !ui.ctx().egui_wants_keyboard_input() {
            let undo = ui.input(|i| {
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(Key::Z)
            });
            let redo = ui.input(|i| {
                i.modifiers.command
                    && ((i.modifiers.shift && i.key_pressed(Key::Z)) || i.key_pressed(Key::Y))
            });
            if undo {
                self.undo();
            } else if redo {
                self.redo();
            }
        }

        // 1. Top Menu & Action Bar
        egui::Panel::top("studio_top_bar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("DANMAKU STUDIO")
                        .strong()
                        .color(Color32::from_rgb(130, 225, 255)),
                );
                ui.separator();

                ui.menu_button("File", |ui| {
                    if ui.button("New: Full Game Starter").clicked() {
                        self.load_project(
                            DiagramProject::starter_demo(),
                            None,
                            None,
                            "Loaded Full Game Starter",
                        );
                        ui.close();
                    }
                    if ui.button("New: Pattern Sandbox").clicked() {
                        self.load_project(
                            DiagramProject::pattern_sandbox(),
                            None,
                            None,
                            "Loaded Pattern Sandbox",
                        );
                        ui.close();
                    }
                    if ui.button("New: Blank Game").clicked() {
                        let mut p = DiagramProject::empty();
                        p.add_node([40.0, 40.0], NodeKind::Game(GameData::default()));
                        p.add_node([300.0, 40.0], NodeKind::Player(PlayerData::default()));
                        let pat = p.add_node([40.0, 200.0], NodeKind::Pattern(PatternData { name: "spiral".into() }));
                        p.append_attack_preset(pat, AttackPreset::Spiral);
                        let st = p.add_node([40.0, 40.0], NodeKind::Stage(StageData::default()));
                        let end = p.add_node([340.0, 40.0], NodeKind::StageEnd);
                        p.connect_raw(st, 0, end, 0);
                        p.auto_layout();
                        self.load_project(p, None, None, "Created Blank Game");
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .button("Open / Import (.lua, .json, .dmkgraph.json)...")
                        .clicked()
                    {
                        ui.close();
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Danmaku Files", &["lua", "json"])
                            .pick_file()
                        {
                            self.open_any_file(path);
                        }
                    }
                    if ui.button("Save Diagram").clicked() {
                        ui.close();
                        if let Some(path) = self.current_path.clone() {
                            self.save_to(path);
                        } else if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("game.dmkgraph.json")
                            .add_filter("Danmaku Graph", &["json"])
                            .save_file()
                        {
                            self.save_to(path);
                        }
                    }
                    if ui.button("Save Diagram As...").clicked() {
                        ui.close();
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("game.dmkgraph.json")
                            .add_filter("Danmaku Graph", &["json"])
                            .save_file()
                        {
                            self.save_to(path);
                        }
                    }
                    ui.separator();
                    if ui.button("Export Idiomatic Lua (main.lua)...").clicked() {
                        ui.close();
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("main.lua")
                            .add_filter("Lua Script", &["lua"])
                            .save_file()
                        {
                            match std::fs::write(&path, &self.report.lua_source) {
                                Ok(()) => self.set_toast(
                                    format!("Exported Lua to {}", path.display()),
                                    false,
                                ),
                                Err(e) => self.set_toast(format!("Export failed: {e}"), true),
                            }
                        }
                    }
                    if ui.button("Export Campaign JSON...").clicked() {
                        ui.close();
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("campaign.json")
                            .add_filter("JSON", &["json"])
                            .save_file()
                        {
                            match std::fs::write(&path, &self.report.campaign_json) {
                                Ok(()) => self.set_toast(
                                    format!("Exported JSON to {}", path.display()),
                                    false,
                                ),
                                Err(e) => self.set_toast(format!("Export failed: {e}"), true),
                            }
                        }
                    }
                });

                if ui.button("Undo").on_hover_text("Cmd/Ctrl+Z").clicked() {
                    self.undo();
                }
                if ui.button("Redo").on_hover_text("Cmd/Ctrl+Shift+Z").clicked() {
                    self.redo();
                }
                if !matches!(self.view, EditorView::Setup | EditorView::Assets)
                    && ui.button("Tidy Layout").clicked()
                {
                    self.push_undo();
                    match self.view {
                        EditorView::Stage(sid) => {
                            let y = self.project.nodes.get(&sid).map_or(40.0, |n| n.pos[1]);
                            self.project.layout_stage(sid, y);
                        }
                        EditorView::Pattern(pid) => {
                            let y = self.project.nodes.get(&pid).map_or(40.0, |n| n.pos[1]);
                            self.project.layout_pattern(pid, y);
                        }
                        _ => self.project.auto_layout(),
                    }
                    self.needs_fit = true;
                    self.dirty = true;
                }

                ui.separator();
                ui.checkbox(&mut self.auto_reload, "Live Reload");
                ui.toggle_value(&mut self.show_code_drawer, "</> Code");
                if ui
                    .button("▶ Run in Engine")
                    .on_hover_text("Export temporary main.lua and launch in the full wgpu danmaku runner")
                    .clicked()
                {
                    if self.report.is_ok() {
                        match launch_in_engine(&self.report.lua_source) {
                            Ok(msg) => self.set_toast(msg, false),
                            Err(e) => self.set_toast(format!("Launch failed: {e:#}"), true),
                        }
                    } else {
                        self.set_toast("Fix validation errors before launching in engine", true);
                    }
                }

                ui.separator();
                if self.report.is_ok() {
                    ui.colored_label(Color32::from_rgb(100, 235, 155), "✓ Valid");
                } else if ui
                    .button(
                        RichText::new(format!("⚠ {} error(s)", self.report.total_errors()))
                            .color(Color32::from_rgb(255, 110, 120)),
                    )
                    .clicked()
                {
                    self.canvas.selected_nodes.clear();
                }

                if let Some((msg, is_err)) = &self.toast {
                    ui.separator();
                    let col = if *is_err {
                        Color32::from_rgb(255, 120, 125)
                    } else {
                        Color32::from_rgb(175, 220, 255)
                    };
                    ui.colored_label(col, msg);
                }
            });
        });

        // 2. Optional bottom Live Code Drawer
        if self.show_code_drawer {
            egui::Panel::bottom("code_drawer")
                .resizable(true)
                .default_size(200.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Live Generated Output").strong());
                        ui.selectable_value(&mut self.code_tab, CodeViewTab::Lua, "Lua (main.lua)");
                        ui.selectable_value(
                            &mut self.code_tab,
                            CodeViewTab::CampaignJson,
                            "Campaign JSON",
                        );
                        if ui.button("Copy").clicked() {
                            let text = match self.code_tab {
                                CodeViewTab::Lua => self.report.lua_source.clone(),
                                CodeViewTab::CampaignJson => self.report.campaign_json.clone(),
                            };
                            ui.ctx().copy_text(text);
                            self.set_toast("Copied generated code to clipboard", false);
                        }
                    });
                    ui.separator();
                    // Read-only view: borrow the text instead of copying it every frame.
                    let mut text: &str = match self.code_tab {
                        CodeViewTab::Lua => &self.report.lua_source,
                        CodeViewTab::CampaignJson => &self.report.campaign_json,
                    };
                    egui::ScrollArea::both().show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut text)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY)
                                .interactive(false),
                        );
                    });
                });
        }

        // 3. Far-Left Project Navigator (Stages, Patterns, Setup & Cast, Full Map)
        let mut requested_view: Option<EditorView> = None;
        let mut create_stage = false;
        let mut create_pattern = false;

        egui::Panel::left("project_navigator")
            .resizable(true)
            .default_size(190.0)
            .min_size(150.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(4.0);
                    if ui
                        .selectable_label(
                            self.view == EditorView::Setup,
                            RichText::new("⚙ Setup & Cast").strong(),
                        )
                        .clicked()
                    {
                        requested_view = Some(EditorView::Setup);
                    }
                    let art_count = self.project.assets.sprites.len()
                        + self.project.assets.backgrounds.len()
                        + self.project.assets.cast.len();
                    let art_label = if art_count > 0 {
                        format!("🎨 Assets & Art ({art_count})")
                    } else {
                        "🎨 Assets & Art".into()
                    };
                    if ui
                        .selectable_label(
                            self.view == EditorView::Assets,
                            RichText::new(art_label).strong(),
                        )
                        .clicked()
                    {
                        requested_view = Some(EditorView::Assets);
                    }
                    ui.add_space(8.0);

                    // Stages list
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("STAGES")
                                .small()
                                .strong()
                                .color(Color32::from_rgb(180, 170, 235)),
                        );
                        if ui.small_button("+").on_hover_text("Add new Stage").clicked() {
                            create_stage = true;
                        }
                    });
                    for sid in self.project.stage_nodes_ordered() {
                        if let NodeKind::Stage(s) = &self.project.nodes[&sid].kind {
                            let label = format!("{}. {}", s.order, s.title);
                            if ui
                                .selectable_label(self.view == EditorView::Stage(sid), label)
                                .clicked()
                            {
                                requested_view = Some(EditorView::Stage(sid));
                            }
                        }
                    }

                    ui.add_space(10.0);

                    // Patterns list
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("PATTERNS")
                                .small()
                                .strong()
                                .color(Color32::from_rgb(115, 225, 245)),
                        );
                        if ui.small_button("+").on_hover_text("Add new Pattern").clicked() {
                            create_pattern = true;
                        }
                    });
                    for pid in self.project.pattern_nodes_ordered() {
                        if let NodeKind::Pattern(p) = &self.project.nodes[&pid].kind {
                            let stats_str = self
                                .report
                                .pattern_stats
                                .get(&pid)
                                .map(|st| format!(" ({}b)", st.projectiles_per_loop))
                                .unwrap_or_default();
                            let has_err = self.report.node_errors.contains_key(&pid);
                            let mut text = RichText::new(format!("✦ {}{stats_str}", p.name));
                            if has_err {
                                text = text.color(Color32::from_rgb(255, 115, 120));
                            }
                            if ui
                                .selectable_label(self.view == EditorView::Pattern(pid), text)
                                .clicked()
                            {
                                requested_view = Some(EditorView::Pattern(pid));
                            }
                        }
                    }

                    ui.add_space(12.0);
                    ui.separator();
                    if ui
                        .selectable_label(
                            self.view == EditorView::Overview,
                            RichText::new("🌐 Full Map").weak(),
                        )
                        .clicked()
                    {
                        requested_view = Some(EditorView::Overview);
                    }
                });
            });

        if create_stage {
            self.push_undo();
            let next_ord = self.project.stage_nodes_ordered().len() as u16 + 1;
            let sid = self.project.add_node(
                [40.0, 40.0],
                NodeKind::Stage(StageData {
                    title: format!("Stage {next_ord}"),
                    subtitle: String::new(),
                    order: next_ord,
                }),
            );
            let end = self.project.add_node([340.0, 40.0], NodeKind::StageEnd);
            self.project.connect_raw(sid, 0, end, 0);
            self.project.auto_layout();
            self.recompile(true);
            self.switch_view(EditorView::Stage(sid));
        }
        if create_pattern {
            self.push_undo();
            let next_num = self.project.pattern_nodes_ordered().len() + 1;
            let pid = self.project.add_node(
                [40.0, 40.0],
                NodeKind::Pattern(PatternData {
                    name: format!("pattern_{next_num}"),
                }),
            );
            self.project.append_attack_preset(pid, AttackPreset::Spiral);
            self.recompile(true);
            self.switch_view(EditorView::Pattern(pid));
        }
        if let Some(v) = requested_view {
            self.switch_view(v);
        }

        // 4. Right Live Preview Panel
        let active_pat = self.active_pattern_id();
        let mut preview_action = None;
        egui::Panel::right("preview_panel")
            .resizable(true)
            .default_size(375.0)
            .min_size(295.0)
            .show(ui, |ui| {
                preview_action = Some(show_preview_panel(
                    ui,
                    &mut self.project,
                    &self.report,
                    &mut self.sim,
                    &mut self.preview_state,
                    &mut self.asset_cache,
                    self.canvas.primary_selected(),
                    active_pat,
                ));
            });

        if let Some(pact) = preview_action {
            if pact.push_undo {
                self.push_undo();
            }
            if pact.project_mutated {
                self.recompile(true);
            }
        }

        // 5. Contextual Node Inspector (shown whenever in a diagram view, hidden in Setup/Assets dashboards)
        if !matches!(self.view, EditorView::Setup | EditorView::Assets) {
            let primary_selected = self.canvas.primary_selected();
            let before_inspector = self.project.clone();
            let mut inspector_action = None;
            egui::Panel::left("inspector_panel")
                .resizable(true)
                .default_size(265.0)
                .min_size(220.0)
                .show(ui, |ui| {
                    inspector_action = Some(show_inspector(
                        ui,
                        &mut self.project,
                        &self.report,
                        primary_selected,
                    ));
                });

            if let Some(act) = inspector_action {
                if act.push_undo && before_inspector != self.project {
                    self.undo_stack.push(before_inspector);
                    if self.undo_stack.len() > 80 {
                        self.undo_stack.remove(0);
                    }
                    self.redo_stack.clear();
                }
                if let Some(nid) = act.select_node {
                    self.canvas.selected_nodes.clear();
                    self.canvas.selected_nodes.insert(nid);
                }
                if let Some(pid) = act.jump_to_pattern {
                    self.switch_view(EditorView::Pattern(pid));
                }
                if let Some((from_pin, kind, pos)) = act.spawn_and_wire {
                    self.push_undo();
                    let new_id = self.project.add_node(pos, kind);
                    let in_slot = self.project.nodes[&new_id]
                        .ports()
                        .iter()
                        .find(|p| p.dir == PortDir::In)
                        .map_or(0, |p| p.slot);
                    self.project.connect(
                        from_pin,
                        PinRef {
                            node: new_id,
                            slot: in_slot,
                            dir: PortDir::In,
                        },
                    );
                    self.canvas.selected_nodes.clear();
                    self.canvas.selected_nodes.insert(new_id);
                    self.recompile(true);
                }
                if let Some(pat_id) = act.isolate_pattern {
                    self.switch_view(EditorView::Pattern(pat_id));
                }
                if let Some(pat_id) = act.export_pattern_json {
                    match export_pattern_json(&self.project, pat_id) {
                        Ok(json) => {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name("pattern.json")
                                .add_filter("Pattern JSON", &["json"])
                                .save_file()
                            {
                                match std::fs::write(&path, json) {
                                    Ok(()) => self.set_toast(
                                        format!("Exported pattern to {}", path.display()),
                                        false,
                                    ),
                                    Err(e) => self.set_toast(format!("Export failed: {e}"), true),
                                }
                            }
                        }
                        Err(e) => self.set_toast(format!("Cannot export pattern: {e:#}"), true),
                    }
                }
                if act.mutated {
                    self.recompile(true);
                }
            }
        }

        // 6. Center Workspace: Setup Dashboard, Assets Studio, OR Focused Visual Diagram Canvas!
        if self.view == EditorView::Setup {
            let before_setup = self.project.clone();
            let mut setup_act = None;
            egui::CentralPanel::default().show(ui, |ui| {
                setup_act = Some(show_setup_dashboard(
                    ui,
                    &mut self.project,
                    &mut self.setup_state,
                ));
            });
            if let Some(act) = setup_act {
                if act.mutated {
                    if before_setup != self.project {
                        self.undo_stack.push(before_setup);
                        self.redo_stack.clear();
                    }
                    self.recompile(true);
                }
                if let Some(pid) = act.jump_to_pattern {
                    self.switch_view(EditorView::Pattern(pid));
                }
            }
        } else if self.view == EditorView::Assets {
            let before_assets = self.project.clone();
            let mut assets_act = None;
            egui::CentralPanel::default().show(ui, |ui| {
                assets_act = Some(show_assets_panel(
                    ui,
                    &mut self.project,
                    &mut self.asset_cache,
                    &mut self.assets_state,
                ));
            });
            if let Some(act) = assets_act {
                if let Some(dir) = act.set_project_dir {
                    self.asset_cache.set_project_dir(Some(dir));
                    self.recompile(false);
                }
                if act.mutated {
                    if before_assets != self.project {
                        self.undo_stack.push(before_assets);
                        self.redo_stack.clear();
                    }
                    self.recompile(true);
                }
            }
        } else {
            // Contextual 1-Click Quick-Add Strip above the diagram canvas!
            egui::Panel::top("canvas_quick_bar").show(ui, |ui| {
                ui.horizontal_wrapped(|ui| match self.view {
                    EditorView::Pattern(pid) => {
                        let pname = self
                            .project
                            .nodes
                            .get(&pid)
                            .map(|n| n.title())
                            .unwrap_or_default();
                        ui.label(RichText::new(pname).strong().color(Color32::from_rgb(115, 225, 245)));
                        ui.separator();
                        for preset in AttackPreset::ALL {
                            if ui.small_button(preset.label()).clicked() {
                                self.push_undo();
                                let nid = self.project.append_attack_preset(pid, preset);
                                self.canvas.selected_nodes.clear();
                                self.canvas.selected_nodes.insert(nid);
                                self.needs_fit = true;
                                self.recompile(true);
                            }
                        }
                    }
                    EditorView::Stage(sid) => {
                        let stitle = self
                            .project
                            .nodes
                            .get(&sid)
                            .map(|n| n.title())
                            .unwrap_or_default();
                        ui.label(RichText::new(stitle).strong().color(Color32::from_rgb(190, 178, 250)));
                        ui.separator();
                        type QuickStep = (&'static str, fn() -> NodeKind);
                        let quick_steps: [QuickStep; 5] = [
                            ("+ Enemy Wave", || NodeKind::Wave(WaveData::default())),
                            ("+ Dialogue", || NodeKind::Dialogue(DialogueData::default())),
                            ("+ Boss", || NodeKind::Boss(BossData::default())),
                            ("+ Wait Clear", || NodeKind::Clear),
                            ("+ Music", || NodeKind::Music(MusicData::default())),
                        ];
                        for (lbl, ctor) in quick_steps {
                            if ui.small_button(lbl).clicked() {
                                self.push_undo();
                                let nid = self.project.append_stage_step(sid, ctor());
                                self.canvas.selected_nodes.clear();
                                self.canvas.selected_nodes.insert(nid);
                                self.needs_fit = true;
                                self.recompile(true);
                            }
                        }
                    }
                    EditorView::Overview => {
                        ui.label(RichText::new("Full Campaign Map").strong());
                        ui.separator();
                        ui.checkbox(
                            &mut self.canvas.show_all_ref_wires,
                            "Show All Reference Wires",
                        );
                        ui.weak("(Hover or select any node to inspect its connections without clutter)");
                    }
                    EditorView::Setup | EditorView::Assets => {}
                });
            });

            let active_nodes = self.sim.active_nodes(&self.report);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    if self.needs_fit {
                        let size = ui.available_size();
                        if size.x > 64.0 && size.y > 64.0 {
                            self.canvas.fit_view(self.view, &self.project, size);
                            self.needs_fit = false;
                        }
                    }
                    let cact = show_canvas(
                        ui,
                        self.view,
                        &mut self.project,
                        &self.report,
                        &active_nodes,
                        &mut self.canvas,
                    );
                    if cact.push_undo {
                        self.push_undo();
                    }
                    if cact.delete_selected {
                        self.push_undo();
                        let to_del: Vec<NodeId> =
                            self.canvas.selected_nodes.iter().copied().collect();
                        for id in to_del {
                            self.project.remove_node(id);
                        }
                        self.canvas.selected_nodes.clear();
                        self.ensure_valid_view();
                        self.recompile(true);
                    } else if cact.duplicate_selected {
                        self.push_undo();
                        let ids: Vec<NodeId> =
                            self.canvas.selected_nodes.iter().copied().collect();
                        let created = self.project.duplicate_nodes(&ids);
                        self.canvas.selected_nodes = created.into_iter().collect();
                        self.recompile(true);
                    } else if cact.mutated {
                        self.recompile(true);
                    }
                    if let Some(pid) = cact.jump_to_pattern {
                        self.switch_view(EditorView::Pattern(pid));
                    } else if cact.jump_to_setup {
                        self.switch_view(EditorView::Setup);
                    }
                });
        }
    }
}

fn launch_in_engine(lua_source: &str) -> Result<String> {
    let dir = std::env::temp_dir().join("danmaku-studio-run");
    std::fs::create_dir_all(&dir)?;
    let script = dir.join("main.lua");
    std::fs::write(&script, lua_source)?;

    let sibling = std::env::current_exe().ok().and_then(|p| {
        p.parent()
            .map(|d| d.join(if cfg!(windows) { "danmaku.exe" } else { "danmaku" }))
    });
    if let Some(bin) = sibling.filter(|p| p.is_file()) {
        std::process::Command::new(&bin)
            .arg("--script")
            .arg(&script)
            .spawn()
            .with_context(|| format!("spawning {}", bin.display()))?;
        return Ok(format!("Launched in {}", bin.display()));
    }
    std::process::Command::new("cargo")
        .args(["run", "--bin", "danmaku", "--", "--script"])
        .arg(&script)
        .spawn()
        .context("spawning cargo run --bin danmaku")?;
    Ok("Launched via cargo run --bin danmaku".into())
}

fn main() -> Result<()> {
    let mut initial_project = DiagramProject::starter_demo();
    let mut initial_path = None;
    let mut initial_dir = None;

    if let Some(arg) = std::env::args().nth(1) {
        let p = PathBuf::from(arg);
        initial_dir = p.parent().map(Path::to_path_buf);
        let (proj, gp, _) = load_file_as_project(&p)?;
        initial_project = proj;
        initial_path = gp;
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Danmaku Studio — Visual Diagram Editor")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Danmaku Studio",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(StudioApp::new(
                initial_project,
                initial_path,
                initial_dir,
            )))
        }),
    )
    .map_err(|e| anyhow::anyhow!("eframe error: {e}"))
}

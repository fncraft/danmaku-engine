//! Danmaku Studio — clean, focused `egui` visual diagram studio for `danmaku-engine`.

use anyhow::{Context, Result};
use danmaku_editor::assets_cache::AssetCache;
use danmaku_editor::assets_panel::{AssetsUiState, show_assets_panel};
use danmaku_editor::canvas::{CanvasState, show_canvas};
use danmaku_editor::compile::{CompileReport, compile_project_with_dir, export_pattern_json};
use danmaku_editor::inspector::show_inspector;
use danmaku_editor::model::*;
use danmaku_editor::preview_panel::{PreviewState, show_preview_panel};
use danmaku_editor::project_io::{
    GameTemplate, LoadedProject, create_game_folder, open_game_folder, open_path, save_game_folder,
};
use danmaku_editor::setup_panel::{SetupUiState, show_setup_dashboard};
use danmaku_editor::sim::{LiveSim, PreviewMode};
use egui::{Color32, Key, RichText, TextEdit};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
enum CodeViewTab {
    Lua,
    CampaignJson,
}

struct NewFolderModal {
    parent_dir: PathBuf,
    folder_name: String,
    game_title: String,
    template: GameTemplate,
    with_art_dirs: bool,
    error: Option<String>,
}

impl NewFolderModal {
    fn open_default(current_dir: Option<&Path>) -> Self {
        let fallback = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let parent_dir = current_dir
            .and_then(|d| d.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| {
                let games = fallback.join("games");
                if games.is_dir() { games } else { fallback }
            });
        Self {
            parent_dir,
            folder_name: "my-danmaku".into(),
            game_title: "My Danmaku".into(),
            template: GameTemplate::FullStarter,
            with_art_dirs: true,
            error: None,
        }
    }
}

struct EngineProcess {
    child: std::process::Child,
    temp_script: Option<PathBuf>,
}

impl Drop for EngineProcess {
    fn drop(&mut self) {
        if let Some(p) = &self.temp_script {
            let _ = std::fs::remove_file(p);
        }
    }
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
    new_folder_modal: Option<NewFolderModal>,
    engine_process: Option<EngineProcess>,
    launch_error: Option<String>,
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
            new_folder_modal: None,
            engine_process: None,
            launch_error: None,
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

    fn apply_loaded(&mut self, loaded: LoadedProject) {
        self.load_project(
            loaded.project,
            loaded.graph_path,
            loaded.project_dir,
            &loaded.label,
        );
    }

    fn save_current(&mut self) {
        if let Some(dir) = self.asset_cache.project_dir.clone() {
            match save_game_folder(&dir, &self.project, &self.report) {
                Ok(graph_path) => {
                    self.dirty = false;
                    self.current_path = Some(graph_path);
                    self.set_toast(
                        format!("Saved game.dmkgraph.json + main.lua in {}", dir.display()),
                        false,
                    );
                }
                Err(e) => self.set_toast(format!("Save failed: {e:#}"), true),
            }
        } else if let Some(path) = self.current_path.clone() {
            self.save_to(path);
        } else if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.asset_cache.set_project_dir(Some(dir.clone()));
            match save_game_folder(&dir, &self.project, &self.report) {
                Ok(graph_path) => {
                    self.dirty = false;
                    self.current_path = Some(graph_path);
                    self.set_toast(format!("Saved game folder in {}", dir.display()), false);
                }
                Err(e) => self.set_toast(format!("Save failed: {e:#}"), true),
            }
        }
    }

    fn open_folder_dialog(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            match open_game_folder(&dir) {
                Ok(loaded) => self.apply_loaded(loaded),
                Err(e) => self.set_toast(format!("Open folder failed: {e:#}"), true),
            }
        }
    }

    fn open_any_file(&mut self, path: PathBuf) {
        match open_path(&path) {
            Ok(loaded) => self.apply_loaded(loaded),
            Err(e) => self.set_toast(format!("Open failed: {e:#}"), true),
        }
    }
    fn poll_engine_process(&mut self, ctx: &egui::Context) {
        let Some(proc) = &mut self.engine_process else {
            return;
        };
        match proc.child.try_wait() {
            Ok(Some(status)) => {
                let mut stderr_msg = String::new();
                if let Some(mut err) = proc.child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut err, &mut stderr_msg);
                }
                if let Some(p) = proc.temp_script.take() {
                    let _ = std::fs::remove_file(p);
                }
                self.engine_process = None;
                if !status.success() {
                    let detail = stderr_msg.trim();
                    let msg = if detail.is_empty() {
                        format!("Engine exited with {status}")
                    } else {
                        detail.to_owned()
                    };
                    self.launch_error = Some(msg.clone());
                    self.set_toast("Engine failed to start (see banner)", true);
                } else {
                    self.set_toast("Engine closed", false);
                }
            }
            Ok(None) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            Err(_) => {
                self.engine_process = None;
            }
        }
    }
}

impl eframe::App for StudioApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.ensure_valid_view();
        self.poll_engine_process(ui.ctx());

        if !ui.ctx().egui_wants_keyboard_input() {
            let save = ui.input(|i| i.modifiers.command && i.key_pressed(Key::S));
            let undo = ui.input(|i| {
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(Key::Z)
            });
            let redo = ui.input(|i| {
                i.modifiers.command
                    && ((i.modifiers.shift && i.key_pressed(Key::Z)) || i.key_pressed(Key::Y))
            });
            if save {
                self.save_current();
            } else if undo {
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
                    if ui.button("📁+ New Game Folder…").clicked() {
                        self.new_folder_modal = Some(NewFolderModal::open_default(
                            self.asset_cache.project_dir.as_deref(),
                        ));
                        ui.close();
                    }
                    if ui.button("📁 Open Game Folder…").clicked() {
                        ui.close();
                        self.open_folder_dialog();
                    }
                    if ui
                        .button("Open Single File (.lua, .json, .dmkgraph.json)…")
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
                    ui.separator();
                    if ui.button("New In-Memory: Full Game Starter").clicked() {
                        self.load_project(
                            DiagramProject::starter_demo(),
                            None,
                            None,
                            "Loaded Full Game Starter",
                        );
                        ui.close();
                    }
                    if ui.button("New In-Memory: Pattern Sandbox").clicked() {
                        self.load_project(
                            DiagramProject::pattern_sandbox(),
                            None,
                            None,
                            "Loaded Pattern Sandbox",
                        );
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("💾 Save Game Folder (Cmd/Ctrl+S)").clicked() {
                        ui.close();
                        self.save_current();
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

                if ui
                    .button("📁 Open Folder")
                    .on_hover_text("Open an existing game folder (loads game.dmkgraph.json, main.lua, or art/)")
                    .clicked()
                {
                    self.open_folder_dialog();
                }
                if ui
                    .button("📁+ New Folder")
                    .on_hover_text("Create a new game folder with game.dmkgraph.json, main.lua, and art/")
                    .clicked()
                {
                    self.new_folder_modal = Some(NewFolderModal::open_default(
                        self.asset_cache.project_dir.as_deref(),
                    ));
                }
                let save_lbl = if self.dirty { "💾 Save*" } else { "💾 Save" };
                if ui
                    .button(save_lbl)
                    .on_hover_text("Save game.dmkgraph.json + main.lua (Cmd/Ctrl+S)")
                    .clicked()
                {
                    self.save_current();
                }
                ui.separator();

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
                if let Some(proc) = &mut self.engine_process {
                    ui.colored_label(Color32::from_rgb(100, 235, 155), "● Engine Running");
                    if ui.button("■ Stop").clicked() {
                        let _ = proc.child.kill();
                    }
                } else if ui
                    .button("▶ Run in Engine")
                    .on_hover_text("Validate and launch in the full wgpu danmaku runner")
                    .clicked()
                {
                    self.launch_error = None;
                    if self.report.is_ok() {
                        match launch_in_engine(
                            &self.report.lua_source,
                            self.asset_cache.project_dir.as_deref(),
                            &self.project,
                            &self.report,
                        ) {
                            Ok((proc, msg)) => {
                                self.engine_process = Some(proc);
                                self.set_toast(msg, false);
                            }
                            Err(e) => {
                                let msg = format!("{e:#}");
                                self.launch_error = Some(msg);
                                self.set_toast("Engine launch failed (see banner)", true);
                            }
                        }
                    } else {
                        let first = self
                            .report
                            .global_errors
                            .first()
                            .or_else(|| self.report.node_errors.values().next())
                            .cloned()
                            .unwrap_or_else(|| "Fix diagram validation errors first".into());
                        self.launch_error = Some(format!("Cannot launch — diagram error: {first}"));
                        self.set_toast("Fix validation errors before launching", true);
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

        // 1b. Prominent Engine Launch Error Banner (never silently swallow failures!)
        if let Some(err) = self.launch_error.clone() {
            egui::Panel::top("launch_error_banner").show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        Color32::from_rgb(255, 110, 120),
                        RichText::new(format!("Engine Error: {err}")).strong(),
                    );
                    if ui.small_button("Dismiss").clicked() {
                        self.launch_error = None;
                    }
                });
            });
        }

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
                    if let Some(dir) = &self.asset_cache.project_dir {
                        let name = dir
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("game");
                        ui.label(
                            RichText::new(format!("📁 {name}"))
                                .small()
                                .strong()
                                .color(Color32::from_rgb(155, 225, 180)),
                        )
                        .on_hover_text(dir.display().to_string());
                        ui.separator();
                    }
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

        // 7. Create New Game Folder modal dialog
        let mut created_folder: Option<LoadedProject> = None;
        let mut close_modal = false;
        if let Some(modal) = &mut self.new_folder_modal {
            egui::Window::new("Create New Game Folder")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(430.0);
                    egui::Grid::new("new_folder_grid")
                        .num_columns(2)
                        .spacing([10.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Parent Folder");
                            ui.horizontal(|ui| {
                                ui.monospace(modal.parent_dir.display().to_string());
                                if ui.button("Browse…").clicked()
                                    && let Some(dir) = rfd::FileDialog::new()
                                        .set_directory(&modal.parent_dir)
                                        .pick_folder()
                                {
                                    modal.parent_dir = dir;
                                }
                            });
                            ui.end_row();

                            ui.label("Folder Name");
                            ui.text_edit_singleline(&mut modal.folder_name);
                            ui.end_row();

                            ui.label("Game Title");
                            ui.text_edit_singleline(&mut modal.game_title);
                            ui.end_row();

                            ui.label("Starter Template");
                            egui::ComboBox::from_id_salt("new_folder_tpl")
                                .width(270.0)
                                .selected_text(modal.template.label())
                                .show_ui(ui, |ui| {
                                    for tpl in GameTemplate::ALL {
                                        ui.selectable_value(&mut modal.template, tpl, tpl.label());
                                    }
                                });
                            ui.end_row();
                        });

                    ui.add_space(4.0);
                    ui.checkbox(
                        &mut modal.with_art_dirs,
                        "Create art/ subfolders (enemies/, bosses/, portraits/) and enable assets(\"art\")",
                    );
                    let preview_path = modal.parent_dir.join(modal.folder_name.trim());
                    ui.weak(format!("Will create: {}", preview_path.display()));

                    if let Some(err) = &modal.error {
                        ui.add_space(4.0);
                        ui.colored_label(Color32::from_rgb(255, 110, 120), err);
                    }

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Create & Open Folder").clicked() {
                            match create_game_folder(
                                &modal.parent_dir,
                                &modal.folder_name,
                                &modal.game_title,
                                modal.template,
                                modal.with_art_dirs,
                            ) {
                                Ok(loaded) => {
                                    created_folder = Some(loaded);
                                    close_modal = true;
                                }
                                Err(e) => modal.error = Some(format!("{e:#}")),
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            close_modal = true;
                        }
                    });
                });
        }
        if close_modal {
            self.new_folder_modal = None;
        }
        if let Some(loaded) = created_folder {
            self.apply_loaded(loaded);
        }
    }
}

fn workspace_root() -> Option<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
}

fn find_danmaku_binary() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) { "danmaku.exe" } else { "danmaku" };
    // 1. Sibling binary in the same target/{debug,release} folder as `danmaku-studio`
    if let Ok(exe) = std::env::current_exe()
        && let Some(sib) = exe.parent().map(|d| d.join(bin_name))
        && sib.is_file()
    {
        return Some(sib);
    }
    // 2. Workspace target/debug or target/release
    if let Some(root) = workspace_root() {
        for profile in ["debug", "release"] {
            let cand = root.join("target").join(profile).join(bin_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn launch_in_engine(
    lua_source: &str,
    project_dir: Option<&Path>,
    project: &DiagramProject,
    report: &CompileReport,
) -> Result<(EngineProcess, String)> {
    use std::process::{Command, Stdio};

    // Stage the runnable script:
    // - Inside a Studio-managed folder (`game.dmkgraph.json` exists): sync & run `main.lua`
    // - Inside an external game folder (e.g. `games/easy-mode`): write a hidden sibling
    //   `.danmaku-studio-run.lua` so all relative PNG/OGG assets resolve without clobbering `main.lua`
    // - No folder open: write to a temporary folder
    let (script, temp_script) = if let Some(dir) = project_dir {
        if dir.join("game.dmkgraph.json").is_file() {
            save_game_folder(dir, project, report)?;
            (dir.join("main.lua"), None)
        } else {
            let p = dir.join(".danmaku-studio-run.lua");
            std::fs::write(&p, lua_source)
                .with_context(|| format!("writing {}", p.display()))?;
            (p.clone(), Some(p))
        }
    } else {
        let dir = std::env::temp_dir().join("danmaku-studio-run");
        std::fs::create_dir_all(&dir)?;
        let p = dir.join("main.lua");
        std::fs::write(&p, lua_source)?;
        (p, None)
    };

    if let Some(bin) = find_danmaku_binary() {
        // Fast preflight validation so missing PNGs/audio or script errors surface immediately in Studio!
        let check = Command::new(&bin)
            .arg("--check-script")
            .arg(&script)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("checking script with {}", bin.display()))?;
        if !check.status.success() {
            if let Some(tmp) = &temp_script {
                let _ = std::fs::remove_file(tmp);
            }
            let err_text = String::from_utf8_lossy(&check.stderr).trim().to_owned();
            let out_text = String::from_utf8_lossy(&check.stdout).trim().to_owned();
            let detail = if !err_text.is_empty() { err_text } else { out_text };
            anyhow::bail!(
                "{}",
                if detail.is_empty() {
                    format!("{} exited with {}", bin.display(), check.status)
                } else {
                    detail
                }
            );
        }

        let child = Command::new(&bin)
            .arg("--script")
            .arg(&script)
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("spawning {}", bin.display()))?;
        return Ok((
            EngineProcess { child, temp_script },
            format!("Launched {} in {}", script.display(), bin.display()),
        ));
    }

    let mut cmd = Command::new("cargo");
    if let Some(root) = workspace_root() {
        cmd.current_dir(root);
    }
    let child = cmd
        .args(["run", "--bin", "danmaku", "--", "--script"])
        .arg(&script)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("spawning cargo run --bin danmaku")?;
    Ok((
        EngineProcess { child, temp_script },
        format!("Building & launching {} via cargo run", script.display()),
    ))
}

fn main() -> Result<()> {
    let mut initial_project = DiagramProject::starter_demo();
    let mut initial_path = None;
    let mut initial_dir = None;

    if let Some(arg) = std::env::args().nth(1) {
        let loaded = open_path(Path::new(&arg))?;
        initial_project = loaded.project;
        initial_path = loaded.graph_path;
        initial_dir = loaded.project_dir;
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

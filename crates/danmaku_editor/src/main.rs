//! Danmaku Studio — full-scope `egui` visual diagram editor for `danmaku-engine`.

use anyhow::{Context, Result};
use danmaku_editor::canvas::{CanvasState, show_canvas, spawn_catalog};
use danmaku_editor::compile::{
    CompileReport, compile_project, export_pattern_json, import_campaign_json, import_pattern_json,
};
use danmaku_editor::inspector::show_inspector;
use danmaku_editor::model::{DiagramProject, NodeId, NodeKind, PinRef, PortDir, WorkspaceTab};
use danmaku_editor::preview_panel::{PreviewState, show_preview_panel};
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
    tab: WorkspaceTab,
    undo_stack: Vec<DiagramProject>,
    redo_stack: Vec<DiagramProject>,
    current_path: Option<PathBuf>,
    dirty: bool,
    auto_reload: bool,
    show_code_drawer: bool,
    code_tab: CodeViewTab,
    toast: Option<(String, bool)>,
    first_frame_fitted: bool,
}

impl StudioApp {
    fn new(project: DiagramProject, path: Option<PathBuf>) -> Self {
        let report = compile_project(&project);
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
            tab: WorkspaceTab::All,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            current_path: path,
            dirty: false,
            auto_reload: true,
            show_code_drawer: false,
            code_tab: CodeViewTab::Lua,
            toast: None,
            first_frame_fitted: false,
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
            self.recompile(true);
            self.set_toast("Undid change", false);
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.project.clone());
            self.project = next;
            self.recompile(true);
            self.set_toast("Redid change", false);
        }
    }

    fn selected_pattern_id(&self) -> Option<NodeId> {
        let sel = self.canvas.primary_selected()?;
        match self.project.nodes.get(&sel)?.kind {
            NodeKind::Pattern(_) => Some(sel),
            NodeKind::Volley(_) | NodeKind::Glide(_) | NodeKind::Transform(_) => {
                // Walk upstream to find owning Pattern node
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
        self.report = compile_project(&self.project);
        if self.auto_reload {
            let pat = self.selected_pattern_id();
            self.sim.rebuild(&self.project, &self.report, pat);
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>, is_err: bool) {
        self.toast = Some((msg.into(), is_err));
    }

    fn load_project(&mut self, project: DiagramProject, path: Option<PathBuf>, label: &str) {
        self.push_undo();
        self.project = project;
        self.current_path = path;
        self.dirty = false;
        self.canvas.selected_nodes.clear();
        self.canvas.selected_edge = None;
        self.first_frame_fitted = false;
        self.recompile(false);
        self.set_toast(label, false);
    }

    fn save_to(&mut self, path: PathBuf) {
        match serde_json::to_string_pretty(&self.project)
            .context("serializing diagram")
            .and_then(|s| std::fs::write(&path, s).with_context(|| format!("writing {}", path.display())))
        {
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
        match load_file_as_project(&path) {
            Ok((proj, graph_path, label)) => self.load_project(proj, graph_path, &label),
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

    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;

    // Try native DiagramProject format first
    if let Ok(proj) = serde_json::from_str::<DiagramProject>(&text)
        && !proj.nodes.is_empty()
    {
        return Ok((proj, Some(path.to_owned()), format!("Opened {}", path.display())));
    }

    // Check if it's an array of campaign ops (`"op": ...`) vs standalone pattern volleys (`"shape": ...`)
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(arr) = val.as_array()
        && let Some(first) = arr.first().and_then(|v| v.as_object())
    {
        if first.contains_key("op") {
            let proj = import_campaign_json(&text)?;
            return Ok((proj, None, format!("Imported Campaign JSON: {}", path.display())));
        }
        if first.contains_key("shape") {
            let proj = import_pattern_json(&stem, &text)?;
            return Ok((proj, None, format!("Imported Pattern JSON: {}", path.display())));
        }
    }

    anyhow::bail!("Unrecognized file format (expected .dmkgraph.json, campaign .json, pattern .json, or .lua)")
}

impl eframe::App for StudioApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Global Undo / Redo shortcuts when not editing text
        if !ui.ctx().egui_wants_keyboard_input() {
            let undo = ui.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(Key::Z));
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

        // 1. Top menu & toolbar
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
                        self.load_project(DiagramProject::starter_demo(), None, "Loaded Full Game Starter");
                        ui.close();
                    }
                    if ui.button("New: Pattern Sandbox").clicked() {
                        self.load_project(DiagramProject::pattern_sandbox(), None, "Loaded Pattern Sandbox");
                        ui.close();
                    }
                    if ui.button("New: Blank Graph").clicked() {
                        self.load_project(DiagramProject::empty(), None, "Created Blank Graph");
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Open / Import (.dmkgraph.json, .json, .lua)...").clicked() {
                        ui.close();
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Danmaku Files", &["json", "lua"])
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
                                Ok(()) => self.set_toast(format!("Exported Lua to {}", path.display()), false),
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
                                Ok(()) => self.set_toast(format!("Exported JSON to {}", path.display()), false),
                                Err(e) => self.set_toast(format!("Export failed: {e}"), true),
                            }
                        }
                    }
                });

                ui.menu_button("+ Add Node", |ui| {
                    let mut last_group = "";
                    for (group, label, ctor) in spawn_catalog() {
                        if group != last_group {
                            if !last_group.is_empty() {
                                ui.separator();
                            }
                            ui.label(RichText::new(group).small().weak());
                            last_group = group;
                        }
                        if ui.button(label).clicked() {
                            self.push_undo();
                            let cam = self.canvas.camera_mut(self.tab).clone();
                            let pos = [cam.pan.x + 180.0, cam.pan.y + 140.0];
                            let nid = self.project.add_node(pos, ctor());
                            self.canvas.selected_nodes.clear();
                            self.canvas.selected_nodes.insert(nid);
                            self.recompile(true);
                            ui.close();
                        }
                    }
                });

                if ui.button("Undo").on_hover_text("Cmd/Ctrl+Z").clicked() {
                    self.undo();
                }
                if ui.button("Redo").on_hover_text("Cmd/Ctrl+Shift+Z").clicked() {
                    self.redo();
                }
                if ui.button("Auto-Layout").clicked() {
                    self.push_undo();
                    self.project.auto_layout();
                    self.first_frame_fitted = false;
                    self.dirty = true;
                }

                ui.separator();
                for tab in WorkspaceTab::ALL {
                    if ui.selectable_label(self.tab == tab, tab.label()).clicked() {
                        self.tab = tab;
                    }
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

                if self.report.is_ok() {
                    ui.colored_label(Color32::from_rgb(100, 235, 155), "✓ Valid");
                } else {
                    if ui
                        .button(
                            RichText::new(format!("⚠ {} error(s)", self.report.total_errors()))
                                .color(Color32::from_rgb(255, 110, 120)),
                        )
                        .clicked()
                    {
                        self.canvas.selected_nodes.clear();
                    }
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

        // 2. Optional bottom Live Code Drawer (Lua / Campaign JSON)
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
                    let mut text = match self.code_tab {
                        CodeViewTab::Lua => self.report.lua_source.clone(),
                        CodeViewTab::CampaignJson => self.report.campaign_json.clone(),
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

        // 3. Left Inspector Panel
        let primary_selected = self.canvas.primary_selected();
        let before_inspector = self.project.clone();
        let mut inspector_action = None;
        egui::Panel::left("inspector_panel")
            .resizable(true)
            .default_size(295.0)
            .min_size(240.0)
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
                self.sim.mode = PreviewMode::SelectedPattern;
                self.sim.rebuild(&self.project, &self.report, Some(pat_id));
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
                                Ok(()) => self.set_toast(format!("Exported pattern to {}", path.display()), false),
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

        // 4. Right Live Preview Panel
        let selected_pat = self.selected_pattern_id();
        let mut preview_action = None;
        egui::Panel::right("preview_panel")
            .resizable(true)
            .default_size(390.0)
            .min_size(300.0)
            .show(ui, |ui| {
                preview_action = Some(show_preview_panel(
                    ui,
                    &mut self.project,
                    &self.report,
                    &mut self.sim,
                    &mut self.preview_state,
                    self.canvas.primary_selected(),
                    selected_pat,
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

        // 5. Center Interactive Diagram Canvas
        let active_nodes = self.sim.active_nodes(&self.report);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                if !self.first_frame_fitted {
                    let size = ui.available_size();
                    if size.x > 64.0 && size.y > 64.0 {
                        self.canvas.fit_view(self.tab, &self.project, size);
                        self.first_frame_fitted = true;
                    }
                }
                let cact = show_canvas(
                    ui,
                    self.tab,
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
                    let to_del: Vec<NodeId> = self.canvas.selected_nodes.iter().copied().collect();
                    for id in to_del {
                        self.project.remove_node(id);
                    }
                    self.canvas.selected_nodes.clear();
                    self.recompile(true);
                } else if cact.duplicate_selected {
                    self.push_undo();
                    let ids: Vec<NodeId> = self.canvas.selected_nodes.iter().copied().collect();
                    let created = self.project.duplicate_nodes(&ids);
                    self.canvas.selected_nodes = created.into_iter().collect();
                    self.recompile(true);
                } else if cact.mutated {
                    self.recompile(true);
                }
                if let Some(pat_id) = cact.isolate_pattern {
                    self.sim.mode = PreviewMode::SelectedPattern;
                    self.sim.rebuild(&self.project, &self.report, Some(pat_id));
                    self.set_toast("Isolated pattern in Pattern Lab preview", false);
                }
            });
    }
}

fn launch_in_engine(lua_source: &str) -> Result<String> {
    let dir = std::env::temp_dir().join("danmaku-studio-run");
    std::fs::create_dir_all(&dir)?;
    let script = dir.join("main.lua");
    std::fs::write(&script, lua_source)?;

    // Prefer sibling `danmaku` binary in target/{debug,release}, otherwise fall back to `cargo run`.
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(if cfg!(windows) { "danmaku.exe" } else { "danmaku" })));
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

    if let Some(arg) = std::env::args().nth(1) {
        let p = PathBuf::from(arg);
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
            Ok(Box::new(StudioApp::new(initial_project, initial_path)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("eframe error: {e}"))
}

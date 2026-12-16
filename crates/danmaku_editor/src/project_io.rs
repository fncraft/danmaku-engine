//! Game folder management: open a folder (`.dmkgraph.json`, `main.lua`, JSON,
//! or art-only folder), create a new scaffolded game folder, and save both
//! `game.dmkgraph.json` and runnable `main.lua` in sync.

use crate::compile::{
    CompileReport, compile_project_with_dir, import_campaign_json, import_pattern_json,
};
use crate::model::*;
use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameTemplate {
    #[default]
    FullStarter,
    PatternSandbox,
    Blank,
}

impl GameTemplate {
    pub const ALL: [Self; 3] = [Self::FullStarter, Self::PatternSandbox, Self::Blank];

    pub fn label(self) -> &'static str {
        match self {
            Self::FullStarter => "Full Game Starter (Waves + Dialogue + 2-Phase Boss)",
            Self::PatternSandbox => "Pattern Sandbox (Single Emitter Bullet Lab)",
            Self::Blank => "Blank Game (Minimal Stage + Spiral)",
        }
    }

    pub fn build(self, title: &str) -> DiagramProject {
        let mut p = match self {
            Self::FullStarter => DiagramProject::starter_demo(),
            Self::PatternSandbox => DiagramProject::pattern_sandbox(),
            Self::Blank => {
                let mut p = DiagramProject::empty();
                let g = p.add_node([40.0, 40.0], NodeKind::Game(GameData::default()));
                let pl = p.add_node([300.0, 40.0], NodeKind::Player(PlayerData::default()));
                p.connect_raw(g, 0, pl, 0);
                let pat = p.add_node(
                    [40.0, 200.0],
                    NodeKind::Pattern(PatternData {
                        name: "spiral".into(),
                    }),
                );
                p.append_attack_preset(pat, AttackPreset::Spiral);
                let st = p.add_node([40.0, 40.0], NodeKind::Stage(StageData::default()));
                let end = p.add_node([340.0, 40.0], NodeKind::StageEnd);
                p.connect_raw(st, 0, end, 0);
                p.auto_layout();
                p
            }
        };
        if !title.trim().is_empty() {
            for node in p.nodes.values_mut() {
                if let NodeKind::Game(g) = &mut node.kind {
                    g.title = title.trim().to_owned();
                    break;
                }
            }
        }
        p
    }
}

pub struct LoadedProject {
    pub project: DiagramProject,
    pub graph_path: Option<PathBuf>,
    pub project_dir: Option<PathBuf>,
    pub label: String,
}

/// Open either a game folder OR a single `.dmkgraph.json` / `.lua` / `.json` file.
pub fn open_path(path: &Path) -> Result<LoadedProject> {
    if path.is_dir() {
        return open_game_folder(path);
    }
    open_single_file(path)
}

/// Open a game directory, automatically locating `game.dmkgraph.json`, `main.lua`,
/// `first.lua`, or a campaign JSON file (or initializing a fresh project in an art-only folder).
pub fn open_game_folder(dir: &Path) -> Result<LoadedProject> {
    ensure!(dir.is_dir(), "{} is not a directory", dir.display());

    // 1. Prefer saved Danmaku Studio graph file (`game.dmkgraph.json` or any `*.dmkgraph.json`)
    let default_graph = dir.join("game.dmkgraph.json");
    if default_graph.is_file() {
        return open_single_file(&default_graph);
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut graphs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.ends_with(".dmkgraph.json"))
            })
            .collect();
        graphs.sort();
        if let Some(first_graph) = graphs.first() {
            return open_single_file(first_graph);
        }
    }

    // 2. Otherwise import the folder's Lua or Campaign JSON entry point
    for candidate in ["main.lua", "first.lua", "campaign.json", "game.json", "first.json"] {
        let p = dir.join(candidate);
        if p.is_file() {
            let mut loaded = open_single_file(&p)?;
            loaded.project_dir = Some(dir.to_owned());
            loaded.graph_path = Some(default_graph);
            loaded.label = format!("Opened folder {} ({candidate})", dir.display());
            return Ok(loaded);
        }
    }

    // 3. Empty or art-only folder -> bind it as a fresh Game Folder ready to author!
    let folder_title = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("My Danmaku")
        .replace(['-', '_'], " ");
    let mut proj = GameTemplate::FullStarter.build(&folder_title);
    if dir.join("art").is_dir() {
        proj.assets.art_folder = Some("art".into());
    }
    Ok(LoadedProject {
        project: proj,
        graph_path: Some(default_graph),
        project_dir: Some(dir.to_owned()),
        label: format!("Bound folder {} (new project)", dir.display()),
    })
}

pub fn open_single_file(path: &Path) -> Result<LoadedProject> {
    let dir = path.parent().map(Path::to_path_buf);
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
        return Ok(LoadedProject {
            project: proj,
            graph_path: dir.as_ref().map(|d| d.join("game.dmkgraph.json")),
            project_dir: dir,
            label: format!("Imported Lua: {}", path.display()),
        });
    }

    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;

    if let Ok(proj) = serde_json::from_str::<DiagramProject>(&text)
        && !proj.nodes.is_empty()
    {
        return Ok(LoadedProject {
            project: proj,
            graph_path: Some(path.to_owned()),
            project_dir: dir,
            label: format!("Opened {}", path.display()),
        });
    }

    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(arr) = val.as_array()
        && let Some(first) = arr.first().and_then(|v| v.as_object())
    {
        if first.contains_key("op") {
            let proj = import_campaign_json(&text)?;
            return Ok(LoadedProject {
                project: proj,
                graph_path: dir.as_ref().map(|d| d.join("game.dmkgraph.json")),
                project_dir: dir,
                label: format!("Imported Campaign JSON: {}", path.display()),
            });
        }
        if first.contains_key("shape") {
            let proj = import_pattern_json(&stem, &text)?;
            return Ok(LoadedProject {
                project: proj,
                graph_path: None,
                project_dir: dir,
                label: format!("Imported Pattern JSON: {}", path.display()),
            });
        }
    }

    bail!("Unrecognized file format (expected game folder, .dmkgraph.json, .json, or .lua)")
}

/// Create a brand-new game folder with `game.dmkgraph.json`, runnable `main.lua`,
/// and optional `art/` convention subdirectories.
pub fn create_game_folder(
    parent_dir: &Path,
    folder_name: &str,
    game_title: &str,
    template: GameTemplate,
    with_art_dirs: bool,
) -> Result<LoadedProject> {
    let clean = folder_name.trim();
    ensure!(!clean.is_empty(), "Folder name cannot be empty");
    ensure!(
        !clean.contains('/') && !clean.contains('\\') && clean != "." && clean != "..",
        "Folder name must be a single directory name"
    );
    ensure!(
        parent_dir.is_dir(),
        "Parent folder does not exist: {}",
        parent_dir.display()
    );

    let target = parent_dir.join(clean);
    ensure!(
        !target.exists(),
        "Folder already exists: {}",
        target.display()
    );
    std::fs::create_dir_all(&target)
        .with_context(|| format!("creating {}", target.display()))?;

    let mut project = template.build(if game_title.trim().is_empty() {
        clean
    } else {
        game_title
    });

    if with_art_dirs {
        for sub in ["art", "art/enemies", "art/bosses", "art/portraits"] {
            std::fs::create_dir_all(target.join(sub))?;
        }
        project.assets.art_folder = Some("art".into());
    }

    let report = compile_project_with_dir(&project, Some(&target));
    let graph_path = save_game_folder(&target, &project, &report)?;

    Ok(LoadedProject {
        project,
        graph_path: Some(graph_path),
        project_dir: Some(target.clone()),
        label: format!("Created game folder {}", target.display()),
    })
}

/// Save both `game.dmkgraph.json` and runnable `main.lua` into `dir`.
pub fn save_game_folder(
    dir: &Path,
    project: &DiagramProject,
    report: &CompileReport,
) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let graph_path = dir.join("game.dmkgraph.json");
    let graph_json = serde_json::to_string_pretty(project).context("serializing diagram")?;
    std::fs::write(&graph_path, graph_json)
        .with_context(|| format!("writing {}", graph_path.display()))?;

    let lua_path = dir.join("main.lua");
    std::fs::write(&lua_path, &report.lua_source)
        .with_context(|| format!("writing {}", lua_path.display()))?;
    Ok(graph_path)
}

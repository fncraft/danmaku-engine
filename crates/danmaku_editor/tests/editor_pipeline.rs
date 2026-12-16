use danmaku_app::danmaku_game::{Difficulty, InputFrame, danmaku::Layer};
use danmaku_app::script::{Campaign, export_file, export_lua};
use danmaku_editor::compile::{
    BUILTIN_ENEMIES, base_pattern_library, compile_project, export_pattern_json,
    import_campaign_json, import_pattern_json,
};
use danmaku_editor::model::{AttackPreset, DiagramProject, NodeKind};
use danmaku_editor::project_io::{GameTemplate, create_game_folder, open_game_folder, save_game_folder};
use danmaku_editor::sim::{LiveSim, PreviewMode, start_campaign_run};
use std::path::Path;

#[test]
fn starter_demo_compiles_simulates_and_is_deterministic() {
    let project = DiagramProject::starter_demo();
    let report = compile_project(&project);
    assert!(
        report.is_ok(),
        "expected starter_demo to compile cleanly; node_errors={:?}, global={:?}",
        report.node_errors,
        report.global_errors
    );
    let campaign = report.campaign.as_ref().unwrap();
    assert_eq!(campaign.stages.len(), 1);
    assert!(report.pattern_stats.len() >= 2);
    for stats in report.pattern_stats.values() {
        assert!(stats.projectiles_per_loop > 0);
        assert!(stats.period_ticks > 0);
    }

    let run_once = || {
        let mut run = start_campaign_run(campaign, Difficulty::Normal, true);
        let mut peak = 0usize;
        for step in 0..1200 {
            let input = if run.dialogue.is_some() && step % 2 == 0 {
                InputFrame::SHOOT
            } else {
                InputFrame::NONE
            };
            run.tick(input);
            peak = peak.max(run.bullets.len());
        }
        (peak, run.state_hash())
    };

    let (peak1, hash1) = run_once();
    let (peak2, hash2) = run_once();
    assert!(peak1 > 0, "expected bullets to fire during starter demo");
    assert_eq!(peak1, peak2);
    assert_eq!(hash1, hash2, "runs must be bit-identical");
}

#[test]
fn exported_lua_validates_in_real_lua_54_vm() {
    for project in [DiagramProject::starter_demo(), DiagramProject::pattern_sandbox()] {
        let report = compile_project(&project);
        assert!(report.is_ok());
        let json = export_lua("main.lua", &report.lua_source)
            .unwrap_or_else(|e| panic!("exported Lua failed VM check:\n{}\n\nERR: {e:#}", report.lua_source));
        let campaign = Campaign::with_libraries(
            &json,
            base_pattern_library,
            BUILTIN_ENEMIES,
            Layer(1),
        )
        .expect("Lua-exported JSON must compile into a valid Campaign");
        assert!(!campaign.stages.is_empty());
    }
}

#[test]
fn standalone_pattern_export_validates_with_pattern_file() {
    let project = DiagramProject::starter_demo();
    let pat_id = project
        .nodes
        .values()
        .find(|n| matches!(n.kind, NodeKind::Pattern(_)))
        .expect("has pattern node")
        .id;
    let json = export_pattern_json(&project, pat_id).expect("exports pattern JSON");
    let mut lib = base_pattern_library(Difficulty::Normal);
    let pid = danmaku_app::pattern_file::add(&mut lib, "exported", Layer(1), &json)
        .expect("exported pattern JSON must validate");
    assert!(lib.get(pid).projectiles_per_loop() > 0);
}

#[test]
fn pattern_lab_and_scrubber_produce_live_bullets() {
    let project = DiagramProject::pattern_sandbox();
    let report = compile_project(&project);
    assert!(report.is_ok());

    let mut sim = LiveSim {
        mode: PreviewMode::SelectedPattern,
        ..Default::default()
    };
    sim.scrub_to(420, &project, &report, None);
    let run = sim.run.as_ref().expect("pattern lab run active");
    assert!(sim.peak_bullets > 0, "expected bullets in pattern lab");
    let h1 = run.state_hash();

    sim.scrub_to(420, &project, &report, None);
    let h2 = sim.run.as_ref().unwrap().state_hash();
    assert_eq!(h1, h2, "deterministic scrub to same tick");
}

#[test]
fn imports_existing_workspace_patterns_and_campaigns() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();

    for pat_name in ["spiral", "rain"] {
        let src = std::fs::read_to_string(workspace.join(format!("patterns/{pat_name}.json"))).unwrap();
        let proj = import_pattern_json(pat_name, &src).expect("import pattern");
        let rep = compile_project(&proj);
        assert!(
            rep.is_ok(),
            "imported {pat_name} failed: {:?} {:?}",
            rep.node_errors,
            rep.global_errors
        );
    }

    // Import scripts/first.json
    let first_json = std::fs::read_to_string(workspace.join("scripts/first.json")).unwrap();
    let first_proj = import_campaign_json(&first_json).expect("import first.json");
    let rep = compile_project(&first_proj);
    assert!(
        rep.is_ok(),
        "imported scripts/first.json failed: {:?} {:?}",
        rep.node_errors,
        rep.global_errors
    );
    // Verify Lua-looped 30-step pinwheel was folded cleanly into 1 Volley node!
    let volley_count = first_proj
        .nodes
        .values()
        .filter(|n| matches!(n.kind, NodeKind::Volley(_)))
        .count();
    assert!(
        volley_count <= 5,
        "expected loop-folded volleys in first.json, got {volley_count}"
    );

    // Import real Lua game (scripts/first.lua)
    let lua_json = export_file(&workspace.join("scripts/first.lua")).expect("export first.lua");
    let lua_proj = import_campaign_json(&lua_json).expect("import first.lua");
    let lua_rep = compile_project(&lua_proj);
    assert!(lua_rep.is_ok(), "imported first.lua failed: {:?}", lua_rep.node_errors);
}

#[test]
fn invalid_volley_maps_error_to_exact_node_id() {
    let mut project = DiagramProject::starter_demo();
    let bad_volley_id = project
        .nodes
        .values_mut()
        .find_map(|n| match &mut n.kind {
            NodeKind::Volley(v) => {
                v.count = 0; // invalid: count must be positive
                Some(n.id)
            }
            _ => None,
        })
        .expect("has volley");
    let report = compile_project(&project);
    assert!(!report.is_ok());
    assert!(
        report.node_errors.contains_key(&bad_volley_id),
        "expected error attributed to node {bad_volley_id}, got {:?}",
        report.node_errors
    );
}

#[test]
fn diagram_project_json_roundtrip() {
    let original = DiagramProject::starter_demo();
    let json = serde_json::to_string_pretty(&original).unwrap();
    let decoded: DiagramProject = serde_json::from_str(&json).unwrap();
    assert_eq!(original, decoded);
}

#[test]
fn easy_mode_imports_compactly_with_folded_rows_and_waits() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let easy_lua = workspace.join("games/easy-mode/main.lua");
    let json = export_file(&easy_lua).expect("export easy-mode/main.lua");
    let proj = import_campaign_json(&json).expect("import easy-mode");
    let rep = compile_project(&proj);
    assert!(
        rep.is_ok(),
        "imported easy-mode failed: {:?} {:?}",
        rep.node_errors,
        rep.global_errors
    );

    // Zero standalone Wait boxes (folded into inline `delay_before` badges!)
    let wait_nodes = proj
        .nodes
        .values()
        .filter(|n| matches!(n.kind, NodeKind::Wait(_)))
        .count();
    assert_eq!(wait_nodes, 0, "waits should fold onto stage cards");

    // Both stages should be compact storyboards (<= 13 cards including Boss phases)
    let stages = proj.stage_nodes_ordered();
    assert_eq!(stages.len(), 2);
    for sid in stages {
        let count = proj.nodes_in_stage(sid).len();
        assert!(
            count <= 13,
            "expected compact folded stage storyboard (<= 13 cards), got {count}"
        );
    }

    // Every pattern diagram should be tiny (<= 4 cards)
    for pid in proj.pattern_nodes_ordered() {
        let count = proj.nodes_in_pattern(pid).len();
        assert!(
            count <= 4,
            "expected compact pattern diagram (<= 4 cards), got {count}"
        );
    }

    // Verify Easy Mode's sprites, backgrounds, and dialogue portraits were preserved!
    assert!(proj.assets.backgrounds.len() >= 3, "expected title + 2 stage backgrounds");
    assert!(proj.assets.sprite("player").is_some(), "expected player sprite");
    assert!(proj.assets.sprite("boss.Mio").is_some(), "expected boss.Mio sprite");
    assert!(proj.assets.sprite("enemy.moth").is_some(), "expected enemy.moth sprite");
    assert!(!proj.assets.cast.is_empty(), "expected dialogue cast portraits");

    // Re-exported Lua must validate cleanly in the real Lua 5.4 VM (including animations & backgrounds!)
    let re_json = export_lua("main.lua", &rep.lua_source).expect("easy-mode Lua round-trip");
    let c = Campaign::with_libraries(&re_json, base_pattern_library, BUILTIN_ENEMIES, Layer(1))
        .expect("re-exported easy-mode compiles");
    assert_eq!(c.stages.len(), 2);
    assert!(c.backgrounds.len() >= 3);
    assert!(c.clips.contains_key("player"));
    assert!(c.clips.contains_key("boss.Mio"));
}

#[test]
fn attack_presets_and_weapon_spread_compile_cleanly() {
    let mut proj = DiagramProject::pattern_sandbox();
    proj.replace_weapons_with_spread(5, 44, 6, 8, 1600);
    let pat = proj.pattern_nodes_ordered()[0];
    for preset in AttackPreset::ALL {
        proj.append_attack_preset(pat, preset);
    }
    let rep = compile_project(&proj);
    assert!(
        rep.is_ok(),
        "presets + weapon spread failed: {:?} {:?}",
        rep.node_errors,
        rep.global_errors
    );
    export_lua("main.lua", &rep.lua_source).expect("presets export valid Lua");
}

#[test]
fn create_open_and_save_game_folder_end_to_end() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();

    // Opening `games/easy-mode` directly as a folder finds main.lua and preserves assets!
    let easy = open_game_folder(&workspace.join("games/easy-mode")).expect("open easy-mode folder");
    assert_eq!(easy.project_dir.as_deref(), Some(workspace.join("games/easy-mode").as_path()));
    assert!(easy.project.assets.sprite("player").is_some());

    // Creating a brand-new game folder scaffolds game.dmkgraph.json, main.lua, and art/ dirs
    let temp_root = std::env::temp_dir().join(format!(
        "danmaku-studio-folder-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_root);
    std::fs::create_dir_all(&temp_root).unwrap();

    let created = create_game_folder(
        &temp_root,
        "sky-harbor",
        "Sky Harbor",
        GameTemplate::FullStarter,
        true,
    )
    .expect("create game folder");
    let game_dir = created.project_dir.as_ref().unwrap();
    assert!(game_dir.join("game.dmkgraph.json").is_file());
    assert!(game_dir.join("main.lua").is_file());
    assert!(game_dir.join("art/enemies").is_dir());

    // Verify the generated main.lua inside the new folder compiles cleanly via real engine export_file!
    let compiled_json = export_file(&game_dir.join("main.lua")).expect("new folder main.lua compiles");
    let campaign = Campaign::with_libraries(
        &compiled_json,
        base_pattern_library,
        BUILTIN_ENEMIES,
        Layer(1),
    )
    .expect("new folder campaign valid");
    assert_eq!(campaign.title.as_deref(), Some("Sky Harbor"));

    // Re-opening the folder loads game.dmkgraph.json seamlessly and saving keeps both files in sync
    let reopened = open_game_folder(game_dir).expect("reopen created folder");
    assert_eq!(reopened.project, created.project);
    let rep = compile_project(&reopened.project);
    assert!(rep.is_ok());
    save_game_folder(game_dir, &reopened.project, &rep).expect("save folder");

    let _ = std::fs::remove_dir_all(&temp_root);
}

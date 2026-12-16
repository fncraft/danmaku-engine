#![cfg(not(target_arch = "wasm32"))]

use std::{fs, process::Command};

#[test]
fn scaffold_and_validate_lua_without_a_window() {
    let dir = std::env::temp_dir().join(format!("danmaku cli {}", std::process::id()));
    let invoke = |command: &str, path: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_danmaku"))
            .arg(command)
            .arg(path)
            .output()
            .unwrap()
    };
    assert!(invoke("new", &dir).status.success());
    assert!(!invoke("new", &dir).status.success());
    let file = dir.join("main.lua");
    for path in [&dir, &file] {
        let check = invoke("check", path);
        assert!(check.status.success(), "{:?}", check.stderr);
        assert!(String::from_utf8_lossy(&check.stdout).contains("Validated 1 stage"));
    }
    fs::write(&file, "bad syntax!").unwrap();
    assert!(!invoke("check", &dir).status.success());
    assert!(!invoke("build", &dir).status.success());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn simple_project_exports_art_and_accepts_replacement_sprites() {
    let dir = std::env::temp_dir().join(format!("danmaku garden {}", std::process::id()));
    let runner = || Command::new(env!("CARGO_BIN_EXE_danmaku"));
    let created = runner()
        .arg("new")
        .arg(&dir)
        .arg("--simple")
        .output()
        .unwrap();
    assert!(created.status.success(), "{:?}", created.stderr);
    // A user-supplied four-frame strip should be included by filename.
    fs::copy(dir.join("art/player.png"), dir.join("art/bomb.png")).unwrap();
    let json = dir.join("game.json");
    let exported = runner()
        .arg("check")
        .arg(&dir)
        .arg("--export")
        .arg(&json)
        .output()
        .unwrap();
    assert!(exported.status.success(), "{:?}", exported.stderr);
    let data = fs::read_to_string(&json).unwrap();
    for file in [
        "art/player.png",
        "art/bomb.png",
        "art/bosses/vesper.png",
        "art/stage4.ogg",
        "art/portraits/fern.png",
    ] {
        assert!(data.contains(file), "missing {file}");
    }
    let reload = runner()
        .arg("--check-script")
        .arg(&json)
        .args(["--stage", "4"])
        .output()
        .unwrap();
    assert!(reload.status.success(), "{:?}", reload.stderr);
    let entry = dir.join("main.lua");
    fs::write(
        &entry,
        r#"
        assets("art")
        player { sprite="art/pickup.png", left="art/player.png", focused_sprite=false,
                 loadout="needle", spawn_x=300, spawn_y=710, show_hitbox=true }
        enemy("bug", {sprite="art/enemies/mote.png"})
        level { title="Test", steps={
            {wave="bug", attack="stream"},
            {boss="Test", sprite={file="art/bosses/rill.png", frames=4, ticks=8}, attack="petals"}
        }}
    "#,
    )
    .unwrap();
    let check = runner().arg("check").arg(&dir).output().unwrap();
    assert!(check.status.success(), "{:?}", check.stderr);
    fs::write(
        entry,
        "player{sprite='missing.png'} stage('a',function() end)",
    )
    .unwrap();
    let missing = runner().arg("check").arg(&dir).output().unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("missing.png"));
    fs::remove_dir_all(dir).unwrap();
}

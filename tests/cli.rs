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

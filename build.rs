//! Bake an exported campaign and only its referenced assets into either target.
//! The default build keeps the example campaign and regular Starfall menu.
use serde_json::Value;
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    println!("cargo:rerun-if-env-changed=DANMAKU_GAME");
    println!("cargo:rerun-if-changed=build.rs");
    let custom = env::var_os("DANMAKU_GAME");
    let script = custom
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("scripts/first.json"));
    let file = script
        .canonicalize()
        .unwrap_or_else(|e| panic!("{}: {e}", script.display()));
    println!("cargo:rerun-if-env-changed=DANMAKU_ASSETS");
    let assets = env::var_os("DANMAKU_ASSETS").map(PathBuf::from);
    let root = assets.as_deref().unwrap_or_else(|| file.parent().unwrap());
    let rows: Vec<Value> = serde_json::from_slice(&fs::read(&file).unwrap())
        .expect("DANMAKU_GAME must point to exported JSON");
    let mut keys = BTreeSet::new();
    for row in &rows {
        let field = match row["op"].as_str() {
            Some("game") => "theme",
            Some("say") => "portrait",
            Some("music" | "sprite" | "background") => "file",
            _ => continue,
        };
        if let Some(key) = row[field].as_str() {
            keys.insert(key);
        }
    }
    let track = |path: &Path| {
        let path = path.to_str().expect("game paths must be UTF-8");
        assert!(!path.contains(['\n', '\r']));
        println!("cargo:rerun-if-changed={path}");
    };
    track(&file);
    let mut code = format!(
        "pub const CUSTOM: bool = {};\npub const SCRIPT: &str = include_str!({file:?});\npub fn asset(key: &str) -> Option<&'static [u8]> {{ match key {{\n",
        custom.is_some()
    );
    for name in keys {
        let path = root
            .join(name)
            .canonicalize()
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            path.starts_with(root) && path.is_file(),
            "invalid asset: {name}"
        );
        track(&path);
        code.push_str(&format!("{name:?} => Some(include_bytes!({path:?})),\n"));
    }
    code.push_str("_ => None, } }");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("embedded.rs"), code).unwrap();
}

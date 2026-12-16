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
    let root = assets
        .as_deref()
        .unwrap_or_else(|| file.parent().unwrap())
        .canonicalize()
        .expect("invalid asset directory");
    let rows: Vec<Value> = serde_json::from_slice(&fs::read(&file).unwrap())
        .expect("DANMAKU_GAME must point to exported JSON");
    let mut keys = BTreeSet::new();
    for row in &rows {
        let field = match row["op"].as_str() {
            Some("game") => "theme",
            Some("say" | "cast") => "portrait",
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
            path.starts_with(&root) && path.is_file(),
            "invalid asset: {name}"
        );
        track(&path);
        code.push_str(&format!("{name:?} => Some(include_bytes!({path:?})),\n"));
    }
    code.push_str("_ => None, } }");
    // Bundle the editable starter in the native authoring tool.
    let starter = Path::new("examples/moon-garden");
    fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
        println!("cargo:rerun-if-changed={}", dir.display());
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            let path = entry.path();
            if kind.is_dir() {
                collect(&path, files);
            } else if kind.is_file()
                && matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("lua" | "png" | "ogg")
                )
            {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    collect(starter, &mut files);
    files.sort();
    code.push_str(
        "#[cfg(not(target_arch = \"wasm32\"))] pub static STARTER: &[(&str, &[u8])] = &[\n",
    );
    for path in files {
        let key = path.strip_prefix(starter).unwrap();
        let file = path.canonicalize().unwrap();
        code.push_str(&format!("({key:?}, include_bytes!({file:?})),\n"));
    }
    code.push_str("];\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("embedded.rs"), code).unwrap();
}

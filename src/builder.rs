//! Native authoring commands. Only exported data and referenced assets go into WASM.
use crate::{RunConfig, story::Story};
use anyhow::{Context, Result, ensure};
use std::{env, fs, path::Path, process::Command};

pub fn entry(input: &str) -> Result<String> {
    let path = Path::new(input);
    let file = if path.is_dir() {
        path.join("main.lua")
    } else {
        path.to_owned()
    };
    ensure!(file.is_file(), "missing game entry {}", file.display());
    Ok(file.to_string_lossy().into_owned())
}

pub fn command() -> Option<Result<()>> {
    let mut args = env::args().skip(1);
    match args.next()?.as_str() {
        "--help" | "-h" | "help" => {
            println!(
                "danmaku new <folder> [--simple]
danmaku run <folder|main.lua> [--play] [--stage N] [--difficulty easy|normal|hard|lunatic]
danmaku check <folder|main.lua>
danmaku build <folder|main.lua> [--wasm]
danmaku demo

Run without arguments for a menu of these commands."
            );
            Some(Ok(()))
        }
        "build" => Some(build(args.collect())),
        _ => None,
    }
}

fn build(args: Vec<String>) -> Result<()> {
    let wasm = matches!(args.as_slice(), [_, flag] if flag == "--wasm");
    ensure!(
        args.len() == 1 || wasm,
        "usage: danmaku build <folder|main.lua> [--wasm]"
    );
    let script = entry(&args[0])?;
    let file = fs::canonicalize(&script)?;
    let root = file.parent().context("missing game directory")?;
    let name = root
        .file_name()
        .and_then(|s| s.to_str())
        .context("invalid game folder name")?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let target = repo.join("target");
    let out = target.join("games");
    fs::create_dir_all(&out)?;
    let json = out.join(format!(".campaign-{}.json", std::process::id()));
    Story::load(
        Some(script),
        &RunConfig::default(),
        Some(json.to_str().context("invalid export path")?),
        false,
    )?;
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo
        .current_dir(repo)
        .env("DANMAKU_GAME", &json)
        .env("DANMAKU_ASSETS", root)
        .args([
            "build",
            "--profile",
            "game",
            "--bin",
            "danmaku",
            "--target-dir",
        ])
        .arg(&target);
    let mut dir = target.clone();
    let suffix = if wasm {
        let triple = "wasm32-unknown-unknown";
        cargo.args(["--target", triple]);
        dir.push(triple);
        ".wasm"
    } else {
        env::consts::EXE_SUFFIX
    };
    let status = cargo.status();
    fs::remove_file(json)?;
    ensure!(
        status
            .context("starting Cargo in the engine checkout")?
            .success(),
        "game build failed"
    );
    let output = out.join(format!("{name}{suffix}"));
    // Publish a fresh inode so a running game keeps its original executable.
    let pending = out.join(format!(".build-{}", std::process::id()));
    fs::copy(dir.join("game").join(format!("danmaku{suffix}")), &pending)?;
    fs::rename(&pending, &output).with_context(|| format!("publishing {}", output.display()))?;
    println!("Built {}", output.display());
    Ok(())
}

//! Lua authoring on native hosts, portable command data and Rust-only playback.
//! See scripts for a complete campaign.
mod errors;
mod gameplay;
use crate::pattern_file::{Volley, add_steps};
use anyhow::{Context, Result, bail, ensure};
use danmaku_game::{
    EnemySpec, EnemyType, GameRules, Run, RunConfig,
    boss::{BossDef, BossPhase, Movement},
    danmaku::Layer,
    dialogue::{Dialogue, Line},
    pattern::PatternLibrary,
    stage::{StageDef, StageEvent},
};
use engine_core::{DurationTicks, Fixed, Vec2Fx};
pub use gameplay::{Event, Gameplay, PlayerOptions};
use gameplay::{Reaction, Weapon};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Execute only while authoring. Export this JSON alongside the referenced
/// assets for targets that do not link Lua. No file or device access here.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_lua(name: &str, source: &str) -> Result<String> {
    compile_lua(name, source, None)
}

/// Compile a local game. Only dotted module names below the entry point's
/// directory can be required. Module code uses the same restricted VM.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_file(entry: &std::path::Path) -> Result<String> {
    let entry = entry
        .canonicalize()
        .with_context(|| format!("cannot open {}", entry.display()))?;
    let root = entry.parent().context("missing game directory")?.to_owned();
    ensure!(
        entry.metadata()?.len() <= 1024 * 1024,
        "entry script exceeds 1 MiB"
    );
    let source = std::fs::read_to_string(&entry)?;
    let name = entry
        .file_name()
        .map_or_else(|| entry.to_string_lossy(), |n| n.to_string_lossy());
    compile_lua(&name, &source, Some(root))
}

/// The innermost line of author code on the Lua stack, such as "main.lua:12".
/// Author chunks are named "@path"; the API's own chunks are "=danmaku".
#[cfg(not(target_arch = "wasm32"))]
fn author_line(lua: &mlua::Lua) -> String {
    (0..)
        .map_while(|level| {
            lua.inspect_stack(level, |d| {
                let source = d.source().source?;
                let file = source.strip_prefix('@')?;
                let line = d.current_line()?;
                Some(format!("{file}:{line}"))
            })
        })
        .flatten()
        .next()
        .unwrap_or_else(|| "script".into())
}

/// Width and height of a PNG inside the game folder, if there is one.
#[cfg(not(target_arch = "wasm32"))]
fn png_size(root: &std::path::Path, file: &str) -> Option<(u32, u32)> {
    if !file.ends_with(".png") {
        return None;
    }
    let path = root.join(file).canonicalize().ok()?;
    if !path.starts_with(root) {
        return None;
    }
    let reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?))
        .read_info()
        .ok()?;
    let info = reader.info();
    Some((info.width, info.height))
}

#[cfg(not(target_arch = "wasm32"))]
fn compile_lua(name: &str, source: &str, root: Option<std::path::PathBuf>) -> Result<String> {
    use mlua::{
        ChunkMode, Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, VmState,
    };
    use std::cell::Cell;
    ensure!(source.len() <= 1024 * 1024, "script exceeds 1 MiB");
    let lua = Lua::new_with(
        StdLib::MATH | StdLib::STRING | StdLib::TABLE,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(16 * 1024 * 1024)?;
    let budget = Cell::new(2000);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(1000),
        move |lua, _| {
            if budget.get() == 0 {
                return Err(mlua::Error::runtime(format!(
                    "{}: the script ran too long. Check for a loop that never ends, such as `while true do`",
                    author_line(lua)
                )));
            }
            budget.set(budget.get() - 1);
            Ok(VmState::Continue)
        },
    )?;
    let where_ = lua.create_function(|lua, ()| Ok(author_line(lua)))?;
    let log = lua.create_function(|_, (at, text): (String, String)| {
        eprintln!("{at}: {text}");
        Ok(())
    })?;
    // Lets the API size sprites and find portraits by themselves. Only PNG
    // headers inside the game folder are read.
    let folder = root.clone();
    let image_size = lua.create_function(move |_, file: String| {
        let size = folder.as_deref().and_then(|root| png_size(root, &file));
        Ok((size.map(|s| s.0), size.map(|s| s.1)))
    })?;
    let (env, rows, finish): (Table, Table, Function) = lua
        .load(include_str!("api.lua"))
        .set_name("=danmaku")
        .call((where_.clone(), log, image_size))?;
    let globals: Vec<String> = env
        .pairs::<String, mlua::Value>()
        .filter_map(|pair| pair.ok().map(|(k, _)| k))
        .collect();
    let run = || -> mlua::Result<()> {
        if let Some(root) = root {
            let remaining = Cell::new(1024 * 1024 - source.len());
            let shared = env.clone();
            // Returns the module's chunk, or a message and whether that
            // message already names a line.
            let load = lua.create_function(
                move |lua, key: String| -> mlua::Result<(Option<Function>, Option<String>, bool)> {
                    let fail = |m: String| Ok((None, Some(m), false));
                    if key.len() > 200
                        || !key.split('.').all(|part| {
                            !part.is_empty()
                                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                        })
                    {
                        return fail(format!(
                            "\"{key}\" is not a module name. Use dots between folders and no extension, like require(\"stages.one\")"
                        ));
                    }
                    let path = key.replace('.', "/") + ".lua";
                    let Ok(target) = root.join(&path).canonicalize() else {
                        return fail(format!(
                            "cannot find module \"{key}\". It should be the file {path} in the game folder"
                        ));
                    };
                    if !target.starts_with(&root) || !target.is_file() {
                        return fail(format!("module \"{key}\" must be a Lua file inside the game folder"));
                    }
                    let size = target.metadata().map_or(u64::MAX, |m| m.len());
                    if size > remaining.get() as u64 {
                        return fail("the game's Lua files add up to more than 1 MiB".into());
                    }
                    let Ok(code) = std::fs::read_to_string(target) else {
                        return fail(format!("cannot read {path}"));
                    };
                    remaining.set(remaining.get().saturating_sub(code.len()));
                    match lua
                        .load(&code)
                        .set_name(format!("@{path}"))
                        .set_mode(ChunkMode::Text)
                        .set_environment(shared.clone())
                        .into_function()
                    {
                        Ok(f) => Ok((Some(f), None, false)),
                        Err(e) => Ok((None, Some(errors::lua_message(&e, &[])), true)),
                    }
                },
            )?;
            let require: Function = lua
                .load(
                    r#"
                local load_module, where_ = ...
                local loaded, busy = {}, {}
                return function(key)
                    if type(key) ~= "string" then
                        error(where_() .. ': require() needs a module name in quotes, like require("stages.one")', 0)
                    end
                    if loaded[key] ~= nil then return loaded[key] end
                    if busy[key] then
                        error(where_() .. ': modules require each other in a circle through "' .. key
                            .. '". Move what they share into a third module', 0)
                    end
                    local chunk, problem, located = load_module(key)
                    if not chunk then error(located and problem or where_() .. ": " .. problem, 0) end
                    busy[key] = true
                    local result = chunk()
                    busy[key] = nil
                    if result == nil then result = true end
                    loaded[key] = result
                    return result
                end
            "#,
                )
                .set_name("=danmaku")
                .call((load, where_))?;
            env.set("require", require)?;
        }
        lua.load(source)
            .set_name(format!("@{name}"))
            .set_mode(ChunkMode::Text)
            .set_environment(env.clone())
            .exec()
    };
    run()
        .and_then(|()| finish.call::<()>(()))
        .map_err(|e| anyhow::anyhow!(errors::lua_message(&e, &globals)))?;
    let data: Vec<serde_json::Value> = lua.from_value(mlua::Value::Table(rows))?;
    Ok(serde_json::to_string_pretty(&data)?)
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Command {
    Background {
        stage: u16,
        file: String,
        column: Option<u8>,
        columns: Option<u8>,
    },
    Clip {
        name: String,
        ticks: u16,
        count: u8,
    },
    Sprite {
        name: String,
        file: String,
        x: u16,
        y: u16,
        w: u16,
        h: u16,
        pixels: Option<u8>,
    },
    /// A side-panel portrait for a name that may never speak.
    Cast {
        name: String,
        portrait: String,
    },
    Game {
        hero: Option<String>,
        theme: Option<String>,
        title: String,
        subtitle: Option<String>,
    },
    Player(PlayerOptions),
    Weapon(Weapon),
    Reaction(Reaction),
    Enemy {
        name: String,
        health: u32,
        radius: u8,
        score: Option<u32>,
        drops: Option<u8>,
        pattern: Option<String>,
    },
    Pattern {
        name: String,
    },
    Shot(Volley),
    Stage {
        title: String,
        subtitle: Option<String>,
    },
    Wait {
        ticks: u32,
    },
    Music {
        file: Option<String>,
    },
    Say {
        speaker: String,
        text: String,
        portrait: Option<String>,
        side: Option<Side>,
        speed: Option<u16>,
    },
    Wave {
        kind: String,
        pattern: Option<String>,
        x: i16,
        y: i16,
        to_x: Option<i16>,
        to_y: Option<i16>,
        travel: Option<u16>,
        hold: Option<u16>,
        vx: Option<i16>,
        vy: Option<i16>,
        fire_delay: Option<u16>,
    },
    Clear,
    Boss {
        name: String,
        title: Option<String>,
        x: Option<i16>,
        y: Option<i16>,
        radius: Option<u8>,
    },
    Phase {
        name: Option<String>,
        health: u32,
        seconds: u16,
        pattern: String,
        bonus: Option<u32>,
        sway: Option<u16>,
        period: Option<u16>,
    },
    End,
}

/// Commands with the author line each came from. Errors name the line of
/// the command consumed last.
struct Cursor {
    items: std::iter::Peekable<std::vec::IntoIter<(Option<String>, Command)>>,
    at: Option<String>,
}

impl Cursor {
    fn next(&mut self) -> Option<Command> {
        let (at, command) = self.items.next()?;
        self.at = at;
        Some(command)
    }

    fn next_if(&mut self, f: impl FnOnce(&Command) -> bool) -> Option<Command> {
        let (at, command) = self.items.next_if(|(_, c)| f(c))?;
        self.at = at;
        Some(command)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Side {
    Left,
    Right,
}

/// Fully resolved campaign. The host supplies enemy templates and loads the
/// listed assets into its own atlas and soundtrack before swapping games.
pub struct Campaign {
    /// Stage zero is the title screen. Sheet columns are one-based.
    pub backgrounds: BTreeMap<u16, (String, u8, u8)>,
    pub clips: BTreeMap<String, (u16, u8)>,
    pub hero: Option<String>,
    pub theme: Option<String>,
    pub cast: BTreeMap<String, String>,
    pub sheets: BTreeMap<String, Vec<crate::atlas::SpriteRegion>>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub gameplay: Gameplay,
    pub library: PatternLibrary,
    pub stages: Vec<Arc<StageDef>>,
    pub portraits: BTreeSet<String>,
    pub music: BTreeSet<String>,
}

impl Campaign {
    /// Compile exported data with the host game's built-in patterns available.
    pub fn from_json(
        data: &str,
        library: PatternLibrary,
        enemies: &[&'static EnemyType],
        layer: Layer,
    ) -> Result<Self> {
        let rows: Vec<serde_json::Value> = serde_json::from_str(data)?;
        ensure!(rows.len() <= 16000, "too many commands");
        let parsed = rows
            .into_iter()
            .enumerate()
            .map(|(i, mut row)| {
                // Lua records where each command came from. JSON written by
                // hand may leave it out.
                let at = row
                    .as_object_mut()
                    .and_then(|o| o.remove("at"))
                    .and_then(|v| v.as_str().map(str::to_owned));
                let fields = row.as_object().cloned().unwrap_or_default();
                let command = serde_json::from_value::<Command>(row).map_err(|e| {
                    let place = at.clone().unwrap_or_else(|| format!("command {}", i + 1));
                    anyhow::anyhow!(
                        "{place}: {}",
                        errors::explain(&errors::call_name(&fields), &fields, &e)
                    )
                })?;
                Ok((at, command))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut commands = Cursor {
            items: parsed.into_iter().peekable(),
            at: None,
        };
        let built = Self::build(&mut commands, library, enemies, layer);
        match (built, commands.at) {
            (Err(e), Some(at)) => Err(e.context(at)),
            (result, _) => result,
        }
    }

    fn build(
        commands: &mut Cursor,
        library: PatternLibrary,
        enemies: &[&'static EnemyType],
        layer: Layer,
    ) -> Result<Self> {
        use Command::*;
        let mut out = Self {
            backgrounds: BTreeMap::new(),
            clips: BTreeMap::new(),
            hero: None,
            theme: None,
            cast: BTreeMap::new(),
            sheets: BTreeMap::new(),
            title: None,
            subtitle: None,
            gameplay: Gameplay::default(),
            library,
            stages: vec![],
            portraits: BTreeSet::new(),
            music: BTreeSet::new(),
        };
        let mut names = BTreeSet::new();
        let mut shots = 0;
        let mut templates = BTreeMap::new();
        let mut player_set = false;
        let mut next_id = enemies
            .iter()
            .map(|e| u32::from(e.id) + 1)
            .max()
            .unwrap_or(0);
        while let Some(cmd) = commands.next_if(|v| !matches!(v, Stage { .. })) {
            let name = match cmd {
                Background {
                    stage,
                    file,
                    column,
                    columns,
                } => {
                    let col = column.unwrap_or(1);
                    let cols = columns.unwrap_or(1);
                    ensure!(
                        file.ends_with(".png") && col > 0 && col <= cols,
                        "invalid background for stage {stage}"
                    );
                    ensure!(
                        out.backgrounds.insert(stage, (file, col, cols)).is_none(),
                        "duplicate background for stage {stage}"
                    );
                    continue;
                }
                Clip { name, ticks, count } => {
                    ensure!(
                        ticks > 0
                            && count >= 2
                            && out.clips.insert(name.clone(), (ticks, count)).is_none(),
                        "invalid or duplicate animation '{name}'"
                    );
                    continue;
                }
                Sprite {
                    name,
                    file,
                    x,
                    y,
                    w,
                    h,
                    pixels,
                } => {
                    let pixels = pixels.unwrap_or(48);
                    ensure!(
                        !name.is_empty()
                            && file.ends_with(".png")
                            && w > 0
                            && h > 0
                            && (1..=64).contains(&pixels),
                        "invalid sprite '{name}'"
                    );
                    out.sheets
                        .entry(file)
                        .or_default()
                        .push(crate::atlas::SpriteRegion {
                            name,
                            rect: [x, y, w, h],
                            pixels,
                        });
                    ensure!(
                        out.sheets.len() <= 4,
                        "sprites can come from at most four image files. Put several sprites side by side in one image"
                    );
                    continue;
                }
                Cast { name, portrait } => {
                    ensure!(
                        portrait.ends_with(".png"),
                        "expected a .png portrait: {portrait}"
                    );
                    out.portraits.insert(portrait.clone());
                    out.cast.entry(name).or_insert(portrait);
                    continue;
                }
                Game {
                    title,
                    subtitle,
                    hero,
                    theme,
                } => {
                    if let Some(file) = &theme {
                        out.music.insert(file.clone());
                    }
                    out.theme = theme;
                    out.hero = hero;
                    ensure!(
                        out.title.is_none() && !title.trim().is_empty(),
                        "expected one nonempty game title"
                    );
                    out.title = Some(title);
                    out.subtitle = subtitle;
                    continue;
                }
                Player(options) => {
                    ensure!(!player_set, "duplicate player definition");
                    options.validate()?;
                    player_set = true;
                    out.gameplay.player = options;
                    continue;
                }
                Weapon(w) => {
                    out.gameplay.add_weapon(w)?;
                    continue;
                }
                Reaction(r) => {
                    out.gameplay.add_reaction(r)?;
                    continue;
                }
                Enemy {
                    name,
                    health,
                    radius,
                    score,
                    drops,
                    pattern,
                } => {
                    ensure!(
                        health > 0 && radius > 0 && drops.unwrap_or(1) <= 64,
                        "invalid health, radius or drops for '{name}'"
                    );
                    ensure!(
                        !name.trim().is_empty() && !templates.contains_key(&name),
                        "empty or duplicate enemy '{name}'"
                    );
                    let kind = EnemyType {
                        id: next_id.try_into().context("too many enemy types")?,
                        name: name.clone(),
                        health,
                        radius: radius.into(),
                        score: score.unwrap_or(500).into(),
                        drops: drops.unwrap_or(1).into(),
                    };
                    templates.insert(name, (Arc::new(kind), pattern, commands.at.clone()));
                    next_id += 1;
                    continue;
                }
                Pattern { name } => name,
                _ => bail!("this belongs inside a stage(...) body"),
            };
            ensure!(names.insert(name.clone()), "duplicate pattern '{name}'");
            let mut steps = Vec::new();
            while let Some(Shot(step)) = commands.next_if(|v| matches!(v, Shot(_))) {
                steps.push(step);
            }
            let id = add_steps(&mut out.library, &name, layer, steps)
                .with_context(|| format!("pattern '{name}'"))?;
            shots += out.library.get(id).projectiles_per_loop();
            ensure!(shots <= 262144, "campaign exceeds projectile budget");
        }
        let resolve = |name: &str| {
            out.library.id(name).with_context(|| {
                let known = out.library.iter().map(|p| p.name.as_str());
                match errors::suggest(name, known) {
                    Some(best) => format!("no pattern called \"{name}\". Did you mean \"{best}\"?"),
                    None => format!(
                        "no pattern called \"{name}\". Define it with pattern(\"{name}\", function() ... end) before the stages"
                    ),
                }
            })
        };
        for (_, pattern, at) in templates.values() {
            if let Some(pattern) = pattern {
                commands.at.clone_from(at);
                resolve(pattern)?;
            }
        }
        while let Some(command) = commands.next() {
            let Stage { title, subtitle } = command else {
                bail!(
                    "this belongs inside a stage, or above the first stage if it sets up the game"
                )
            };
            let mut timeline = vec![(0, StageEvent::Title)];
            let mut delay = 0u32;
            loop {
                let cmd = commands
                    .next()
                    .with_context(|| format!("unfinished stage '{title}'"))?;
                let event = match cmd {
                    Wait { ticks } => {
                        delay = delay.checked_add(ticks).context("stage delay overflow")?;
                        continue;
                    }
                    Music { file } => {
                        if let Some(key) = &file {
                            out.music.insert(key.clone());
                        }
                        StageEvent::Music(file)
                    }
                    Say { .. } => {
                        let mut lines = vec![];
                        let mut next = Some(cmd);
                        while let Some(Say {
                            speaker,
                            text,
                            portrait,
                            side,
                            speed,
                        }) = next
                        {
                            if let Some(key) = &portrait {
                                out.cast
                                    .entry(speaker.clone())
                                    .or_insert_with(|| key.clone());
                                out.portraits.insert(key.clone());
                            }
                            ensure!(
                                text.len() <= 4096 && speaker.len() <= 256,
                                "split long dialogue into shorter lines"
                            );
                            let cps = u32::from(speed.unwrap_or(30));
                            ensure!(cps <= 120, "dialogue speed must be 0 to 120");
                            lines.push(Line {
                                speaker,
                                text,
                                portrait,
                                right: matches!(side, Some(Side::Right)),
                                ticks_per_char: (engine_core::TICK_RATE + cps / 2)
                                    .checked_div(cps)
                                    .unwrap_or(0),
                            });
                            next = commands.next_if(|v| matches!(v, Say { .. }));
                        }
                        StageEvent::Scene(Dialogue::from_lines(lines).context("empty dialogue")?)
                    }
                    Wave {
                        kind,
                        pattern,
                        x,
                        y,
                        to_x,
                        to_y,
                        travel,
                        hold,
                        vx,
                        vy,
                        fire_delay,
                    } => {
                        let (spec, default_pattern) = if let Some((template, default, _)) =
                            templates.get(&kind)
                        {
                            (
                                EnemySpec::from_template(template.clone(), x.into(), y.into()),
                                default.as_deref(),
                            )
                        } else {
                            let enemy = enemies
                                    .iter()
                                    .copied()
                                    .find(|e| e.name == kind)
                                    .with_context(|| {
                                        let known = templates
                                            .keys()
                                            .map(String::as_str)
                                            .chain(enemies.iter().map(|e| e.name));
                                        match errors::suggest(&kind, known) {
                                            Some(best) => format!(
                                                "no enemy called \"{kind}\". Did you mean \"{best}\"?"
                                            ),
                                            None => format!(
                                                "no enemy called \"{kind}\". Define it with enemy(\"{kind}\", {{ health = 10, radius = 12 }}) before the stages"
                                            ),
                                        }
                                    })?;
                            (EnemySpec::new(enemy, x.into(), y.into()), None)
                        };
                        let pattern = pattern
                            .as_deref()
                            .or(default_pattern)
                            .with_context(|| {
                                format!(
                                    "wave(\"{kind}\") needs a pattern. Add pattern = \"...\" here or in enemy(\"{kind}\", ...)"
                                )
                            })?;
                        let spec = spec
                            .move_to(
                                to_x.unwrap_or(x).into(),
                                to_y.unwrap_or(y).into(),
                                travel.unwrap_or(90).into(),
                            )
                            .wait(hold.unwrap_or(180).into())
                            .drift(vx.unwrap_or(0).into(), vy.unwrap_or(-120).into())
                            .fires(resolve(pattern)?, fire_delay.unwrap_or(60).into());
                        StageEvent::Spawn(Arc::from([spec]))
                    }
                    Clear => StageEvent::WaitUntilClear,
                    Boss {
                        name,
                        title,
                        x,
                        y,
                        radius,
                    } => {
                        let mut phases = vec![];
                        while let Some(Phase {
                            name,
                            health,
                            seconds,
                            pattern,
                            bonus,
                            sway,
                            period,
                        }) = commands.next_if(|v| matches!(v, Phase { .. }))
                        {
                            ensure!(
                                health > 0 && seconds > 0,
                                "phase health and seconds must be positive"
                            );
                            ensure!(
                                period != Some(0) && sway.unwrap_or(0) <= 4096,
                                "invalid sway or period"
                            );
                            phases.push(BossPhase {
                                name,
                                health,
                                timeout: DurationTicks::seconds(seconds.into()),
                                pattern: resolve(&pattern)?,
                                capture_bonus: bonus.unwrap_or(50000).into(),
                                movement: match sway {
                                    Some(a) => Movement::Sway {
                                        amplitude: a.into(),
                                        period: period.unwrap_or(480).into(),
                                    },
                                    None => Movement::Still,
                                },
                            });
                        }
                        ensure!(!phases.is_empty(), "boss '{name}' needs a phase");
                        ensure!(radius != Some(0), "boss radius must be positive");
                        StageEvent::Encounter(Arc::new(BossDef {
                            name,
                            title: title.unwrap_or_default(),
                            home: Vec2Fx::from_ints(
                                x.unwrap_or(360).into(),
                                y.unwrap_or(220).into(),
                            ),
                            radius: Fixed::from_int(radius.unwrap_or(32).into()),
                            phases,
                            repeat: false,
                        }))
                    }
                    End => StageEvent::End,
                    _ => bail!(
                        "stage \"{title}\" contains a setup call. Move game, player, enemy and pattern definitions above the first stage"
                    ),
                };
                let done = matches!(event, StageEvent::End);
                timeline.push((delay, event));
                delay = 0;
                if done {
                    break;
                }
            }
            out.stages.push(Arc::new(StageDef {
                title,
                subtitle: subtitle.unwrap_or_default(),
                timeline,
            }));
        }
        commands.at = None;
        ensure!(
            !out.stages.is_empty(),
            "the game has no stages yet. Add one with stage(\"Title\", function() ... end)"
        );
        ensure!(
            out.backgrounds
                .keys()
                .all(|&i| i as usize <= out.stages.len()),
            "background for unknown stage"
        );
        Ok(out)
    }

    pub fn start<R: GameRules>(&self, config: &RunConfig) -> Run<R> {
        let mut run = Run::with_stages(config, self.library.clone(), self.stages.clone());
        self.gameplay.player.apply(&mut run.world);
        run
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    fn compile(src: &str) -> Result<Campaign> {
        Campaign::from_json(
            &export_lua("test.lua", src)?,
            PatternLibrary::with_sprite_count(3),
            &[],
            Layer(1),
        )
    }

    #[test]
    fn restricted_and_bounded() {
        for src in [
            "os.execute('')",
            "io.open('file')",
            "require('module')",
            "load('')",
            "debug.getinfo(1)",
            "math.random()",
            "while true do end",
        ] {
            assert!(export_lua("bad.lua", src).is_err(), "{src}");
        }
        assert!(export_lua("binary", "\x1bLua").is_err());
    }

    #[test]
    fn rejects_content_errors() {
        for src in [
            "player{lives=0}",
            "player{speed=20} player{speed=40}",
            "weapon{speed=0}",
            "on('bomb',{every=0})",
            "on('unknown',{points=1})",
            "enemy('bug',{radius=7,health=0})",
            "enemy('bug',{radius=7,health=1,pattern='typo'})",
            "pattern('p',function() ring{count=3,every=-1} end)",
            "pattern('p',function() ring{count=3} wait(1) end) pattern('p',function() ring{} end)",
            "pattern('p',function() fan{sprite='blue'} end)",
            "player{lives=1.5,bombs=99}",
            "enemy('bug',{radius=7,health=0})",
            "pattern('p',function() ring{count=3,speeed=9} wait(1) end)",
            "pattern('p',function() ring{count=3,sprite=7} wait(1) end)",
            "stage('a',function() say('a','b',{side='up'}) end)",
            "stage('a',function() wave('missing',{x=0,y=0,pattern='p'}) end)",
            "stage('a',function() boss{name='a',phases={}} end)",
            "stage('a',function() boss{name='a',phases={{health=1,seconds=1,pattern='missing'}}} end)",
        ] {
            let code = format!("{src}\nstage('last',function() end)");
            assert!(compile(&code).is_err(), "{src}");
        }
    }

    fn error_of(src: &str) -> String {
        format!("{:#}", compile(src).err().expect(src))
    }

    #[test]
    fn errors_name_the_author_line_and_suggest_fixes() {
        let e = error_of(
            "pattern('p', function()\n  ring { count = 8, speeed = 9 }\nend)\nstage('s', function() end)",
        );
        assert_eq!(
            e,
            "test.lua:2: ring() has no option `speeed`. Did you mean `speed`?"
        );
        let e = error_of("pattern('p', function() rign {} end)");
        assert!(
            e.starts_with("test.lua:1:") && e.ends_with("Did you mean `ring`?"),
            "{e}"
        );
        let e = error_of("stage('s', function()\n  ring {}\nend)");
        assert!(e.starts_with("test.lua:2: ring() fires bullets"), "{e}");
        let e = error_of(
            "enemy('moth', {})\nstage('s', function()\n  wave('moht', { pattern = 'x' })\nend)",
        );
        assert!(
            e.starts_with("test.lua:3:") && e.contains("\"moth\""),
            "{e}"
        );
        let e = error_of("stage('s', function()\n  say('a', 'b', { side = 'up' })\nend)");
        assert!(
            e.starts_with("test.lua:2: say()") && e.contains("\"left\" or \"right\""),
            "{e}"
        );
        let e = error_of("stage('s', function() while true do end end)");
        assert!(e.starts_with("test.lua:1: the script ran too long"), "{e}");
    }

    #[test]
    fn shortcuts_fill_in_defaults() {
        let c = compile(
            r#"
            enemy("moth", { pattern = "spin" })
            pattern("spin", function() spiral { count = 6, speed = 100.4 } end)
            pattern("pop", function() ring {} fan { aimed = true } end)
            stage("s", function()
                say("Pip", "one")
                say("Lux", "two", { speed = 0 })
                say("Pip", "three")
                row("moth", { count = 3, every = 0.5 })
                wave("moth", { x = "left", pattern = "pop" })
                boss { name = "Lux", pattern = "spin" }
            end)
        "#,
        )
        .unwrap();
        let spin = c.library.get(c.library.id("spin").unwrap());
        assert_eq!(spin.projectiles_per_loop(), 6 * 30);
        assert_eq!(spin.period_ticks(), 12 * 30);
        let pop = c.library.get(c.library.id("pop").unwrap());
        assert_eq!(pop.projectiles_per_loop(), 13);
        assert_eq!(pop.period_ticks(), 120);
        let events = &c.stages[0].timeline;
        let StageEvent::Scene(scene) = &events[1].1 else {
            panic!()
        };
        assert!(!scene.line().right);
        let spawns: Vec<_> = events
            .iter()
            .filter(|(_, e)| matches!(e, StageEvent::Spawn(_)))
            .map(|(delay, _)| *delay)
            .collect();
        assert_eq!(spawns, [0, 60, 60, 0]);
        let Some((_, StageEvent::Encounter(boss))) = events
            .iter()
            .find(|(_, e)| matches!(e, StageEvent::Encounter(_)))
        else {
            panic!()
        };
        assert_eq!(boss.phases.len(), 1);
        assert_eq!(boss.phases[0].health, 400);
    }

    #[test]
    fn side_panels_get_portraits_without_dialogue() {
        let c = compile(
            r#"
            game { title = "T", hero = "Pip" }
            weapon { shots = 5, spread = 40, focus_spread = 6 }
            pattern("spin", function() spiral {} end)
            stage("s", function()
                boss { name = "Lux", pattern = "spin", portrait = "lux.png" }
                boss { name = "Shy", pattern = "spin", portrait = false }
            end)
        "#,
        )
        .unwrap();
        assert_eq!(c.cast.get("Lux").map(String::as_str), Some("lux.png"));
        assert!(c.portraits.contains("lux.png"));
        assert!(!c.cast.contains_key("Shy"));
        let e = error_of("weapon { shots = 0 }\nstage('s', function() end)");
        assert!(e.starts_with("test.lua:1: weapon(): `shots`"), "{e}");
    }

    #[test]
    fn timing_and_cues() {
        let c = compile(
            r#"
            pattern("rain", function()
                for i = 1,3 do rain{count=i} wait(0.05) end
            end)
            stage("one", function()
                music("a.wav")
                wait(0.5)
                say("Someone", "Hi", {speed=0,portrait="face.png",side="right"})
                music()
            end)
            stage("two", function() end)
        "#,
        )
        .unwrap();
        let p = c.library.get(c.library.id("rain").unwrap());
        assert_eq!(
            p.emission_ticks().collect::<Vec<_>>(),
            [0, 6, 6, 12, 12, 12]
        );
        assert_eq!(p.period_ticks(), 18);
        assert_eq!(c.stages.len(), 2);
        assert!(c.music.contains("a.wav"));
        let events = &c.stages[0].timeline;
        let (60, StageEvent::Scene(scene)) = &events[2] else {
            panic!()
        };
        assert_eq!(scene.visible(), "Hi");
        assert!(scene.line().right);
        assert!(matches!(events[3].1, StageEvent::Music(None)));
    }
}

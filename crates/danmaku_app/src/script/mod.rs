//! Lua authoring on native hosts, portable command data and Rust-only playback.
//! See examples/starfall/scripts for a complete campaign.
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
        .with_context(|| entry.display().to_string())?;
    let root = entry.parent().context("missing game directory")?.to_owned();
    ensure!(
        entry.metadata()?.len() <= 1024 * 1024,
        "entry script exceeds 1 MiB"
    );
    let source = std::fs::read_to_string(&entry)?;
    compile_lua(&entry.to_string_lossy(), &source, Some(root))
}

#[cfg(not(target_arch = "wasm32"))]
fn compile_lua(name: &str, source: &str, root: Option<std::path::PathBuf>) -> Result<String> {
    use mlua::{ChunkMode, HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, VmState};
    use std::cell::Cell;
    ensure!(source.len() <= 1024 * 1024, "script exceeds 1 MiB");
    let lua = Lua::new_with(StdLib::MATH, LuaOptions::default())?;
    lua.set_memory_limit(16 * 1024 * 1024)?;
    let budget = Cell::new(2000);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(1000),
        move |_, _| {
            if budget.get() == 0 {
                return Err(mlua::Error::runtime("script instruction limit exceeded"));
            }
            budget.set(budget.get() - 1);
            Ok(VmState::Continue)
        },
    )?;
    let (env, rows): (Table, Table) = lua
        .load(include_str!("api.lua"))
        .set_name("danmaku")
        .eval()?;
    if let Some(root) = root {
        let remaining = Cell::new(1024 * 1024 - source.len());
        let shared = env.clone();
        let load = lua.create_function(move |lua, key: String| {
            if key.len() > 200
                || !key.split('.').all(|part| {
                    !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                })
            {
                return Err(mlua::Error::runtime("expected a dotted Lua module name"));
            }
            let target = root
                .join(key.replace('.', "/") + ".lua")
                .canonicalize()
                .map_err(|e| mlua::Error::runtime(format!("module '{key}': {e}")))?;
            if !target.starts_with(&root)
                || !target.is_file()
                || target.extension().is_none_or(|ext| ext != "lua")
            {
                return Err(mlua::Error::runtime(
                    "module must be a Lua file inside the game",
                ));
            }
            if target.metadata()?.len() > remaining.get() as u64 {
                return Err(mlua::Error::runtime("combined script size exceeds 1 MiB"));
            }
            let code = std::fs::read_to_string(target)?;
            remaining.set(
                remaining
                    .get()
                    .checked_sub(code.len())
                    .ok_or_else(|| mlua::Error::runtime("script too large"))?,
            );
            lua.load(&code)
                .set_name(key)
                .set_mode(ChunkMode::Text)
                .set_environment(shared.clone())
                .into_function()
        })?;
        let require: mlua::Function = lua
            .load(
                r#"
            local load_module = ...
            local loaded, busy = {}, {}
            return function(key)
                if loaded[key] ~= nil then return loaded[key] end
                assert(not busy[key], "circular module dependency")
                busy[key] = true
                local result = load_module(key)()
                busy[key] = nil
                if result == nil then result = true end
                loaded[key] = result
                return result
            end
        "#,
            )
            .call(load)?;
        env.set("require", require)?;
    }
    lua.load(source)
        .set_name(name)
        .set_mode(ChunkMode::Text)
        .set_environment(env)
        .exec()?;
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
        use Command::*;
        let rows: Vec<serde_json::Value> = serde_json::from_str(data)?;
        ensure!(rows.len() <= 16000, "too many commands");
        let mut commands = rows
            .into_iter()
            .enumerate()
            .map(|(i, row)| {
                serde_json::from_value::<Command>(row).with_context(|| format!("command {}", i + 1))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .peekable();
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
                    ensure!(out.sheets.len() <= 4, "at most four sprite sheets");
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
                    templates.insert(name, (Arc::new(kind), pattern));
                    next_id += 1;
                    continue;
                }
                Pattern { name } => name,
                _ => bail!("expected a definition or a stage"),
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
            out.library
                .id(name)
                .with_context(|| format!("unknown pattern '{name}'"))
        };
        for (_, pattern) in templates.values() {
            if let Some(pattern) = pattern {
                resolve(pattern)?;
            }
        }
        while let Some(command) = commands.next() {
            let Stage { title, subtitle } = command else {
                bail!("put definitions before stages")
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
                        let (spec, default_pattern) =
                            if let Some((template, default)) = templates.get(&kind) {
                                (
                                    EnemySpec::from_template(template.clone(), x.into(), y.into()),
                                    default.as_deref(),
                                )
                            } else {
                                let enemy = enemies
                                    .iter()
                                    .copied()
                                    .find(|e| e.name == kind)
                                    .with_context(|| format!("unknown enemy '{kind}'"))?;
                                (EnemySpec::new(enemy, x.into(), y.into()), None)
                            };
                        let pattern = pattern
                            .as_deref()
                            .or(default_pattern)
                            .with_context(|| format!("enemy '{kind}' needs a pattern"))?;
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
                    _ => bail!("unexpected command in stage '{title}'"),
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
        ensure!(!out.stages.is_empty(), "script needs a stage");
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
            "pattern('p',function() ring{count=3} end)",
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

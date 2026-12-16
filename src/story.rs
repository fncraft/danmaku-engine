//! Asset and input policy for the Starfall host. Lua never opens files.
use crate::rules::{self, Game};
#[cfg(not(target_arch = "wasm32"))]
use anyhow::Context;
use anyhow::{Result, bail, ensure};
use danmaku_app::{
    Animation, Atlas, AtlasBuilder, Soundtrack,
    danmaku_game::{GameRules, RunConfig, danmaku::Layer},
    engine_audio::TrackId,
    engine_render::{Backdrop, Image},
    script::Campaign,
};
use std::collections::BTreeMap;

pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded.rs"));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn create(folder: &str, simple: bool) -> Result<()> {
    use std::{fs, path::Path};
    let root = Path::new(folder);
    fs::create_dir(root).with_context(|| format!("creating {folder} (choose a new directory)"))?;
    if simple {
        for &(name, bytes) in embedded::STARTER {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, bytes)?;
        }
        println!("Created {folder}/main.lua. Run it with: danmaku run {folder:?}");
        return Ok(());
    }
    fs::write(root.join("main.lua"), include_str!("../scripts/first.lua"))?;
    fs::write(root.join("setup.lua"), include_str!("../scripts/setup.lua"))?;
    for (name, bytes) in [
        ("pip.png", include_bytes!("../scripts/pip.png").as_slice()),
        ("lux.png", include_bytes!("../scripts/lux.png").as_slice()),
    ] {
        fs::write(root.join(name), bytes)?;
    }
    println!("Created {folder}/main.lua. Run it with: danmaku run {folder:?}");
    Ok(())
}

#[derive(Default)]
pub struct Sprites {
    clips: BTreeMap<u16, Animation>,
    pub player: Option<u16>,
    pub left: Option<u16>,
    pub right: Option<u16>,
    pub focused: Option<u16>,
    pub option: Option<u16>,
    effect_frames: BTreeMap<String, u16>,
    pub pickup: Option<u16>,
    pub focus: Option<u16>,
    pub shot: Option<u16>,
    pub bullets: [Option<u16>; 3],
    pub enemies: BTreeMap<String, u16>,
    pub bosses: BTreeMap<String, u16>,
}

impl Sprites {
    pub fn at(&self, index: u16, tick: u64) -> u16 {
        self.clips
            .get(&index)
            .and_then(|clip| clip.at(tick))
            .map_or(index, |f| f.index)
    }

    pub fn effect_frame(&self, name: &str, progress: f32) -> Option<u16> {
        let index = *self.effect_frames.get(name)?;
        Some(self.clips.get(&index).map_or(index, |clip| {
            let frame = (progress * clip.frames.len() as f32) as usize;
            clip.frames[frame.min(clip.frames.len() - 1)].index
        }))
    }

    fn new(atlas: &Atlas, campaign: &Campaign) -> Result<Self> {
        let mut clips = BTreeMap::new();
        for (name, &(ticks, count)) in &campaign.clips {
            let first = atlas.frame(name)?;
            let mut frames = vec![first];
            for i in 2..=count {
                frames.push(atlas.frame(&format!("{name}#{i}"))?);
            }
            clips.insert(
                first.index,
                Animation {
                    frames,
                    ticks_per_frame: ticks.into(),
                    looping: true,
                },
            );
        }
        let find = |name| atlas.frame(name).ok().map(|f| f.index);
        let named = |prefix| {
            atlas
                .names()
                .iter()
                .filter_map(|s| {
                    if s.contains('#') {
                        return None;
                    }
                    Some((s.strip_prefix(prefix)?.to_owned(), find(s)?))
                })
                .collect()
        };
        Ok(Self {
            clips,
            player: find("player"),
            left: find("player.left"),
            right: find("player.right"),
            focused: find("player.focused"),
            option: find("option"),
            effect_frames: ["bomb", "impact", "defeat", "phase"]
                .into_iter()
                .filter_map(|key| Some((key.to_owned(), find(key)?)))
                .collect(),
            pickup: find("pickup"),
            focus: find("focus"),
            shot: find("shot"),
            bullets: ["star", "blue_orb", "pearl"].map(find),
            enemies: named("enemy."),
            bosses: named("boss."),
        })
    }
}

pub struct Story {
    pub campaign: Campaign,
    pub paintings: BTreeMap<usize, Image>,
    pub backdrops: BTreeMap<usize, Backdrop>,
    pub sprites: Sprites,
    pub hero: Option<String>,
    pub cast: BTreeMap<String, String>,
    pub portrait_count: usize,
    pub title: String,
    pub subtitle: String,
    pub path: Option<String>,
    pub atlas: Atlas,
    pub upload: bool,
    pub device_attempted: bool,
    pub sound: Soundtrack,
    pub tracks: BTreeMap<String, TrackId>,
    pub error: Option<String>,
}

impl Story {
    pub fn load(
        path: Option<String>,
        config: &RunConfig,
        output: Option<&str>,
        recording: bool,
    ) -> Result<(Self, Game)> {
        let data = match path.as_deref() {
            None => embedded::SCRIPT.to_owned(),
            #[cfg(not(target_arch = "wasm32"))]
            Some(file) => {
                if file.ends_with(".lua") {
                    danmaku_app::script::export_file(file.as_ref())?
                } else {
                    std::fs::read_to_string(file).with_context(|| file.to_owned())?
                }
            }
            #[cfg(target_arch = "wasm32")]
            Some(_) => bail!("use --story for the embedded campaign"),
        };
        let campaign = Campaign::with_libraries(
            &data,
            rules::Starfall::library,
            &[&rules::DRONE, &rules::WARDEN],
            Layer(1),
        )?;
        let asset = |name: &str| -> Result<Vec<u8>> {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(script) = &path {
                let root = std::path::Path::new(script).canonicalize()?;
                let folder = root.parent().context("missing script directory")?;
                let target = folder
                    .join(name)
                    .canonicalize()
                    .with_context(|| name.to_owned())?;
                ensure!(
                    target.starts_with(folder) && target.is_file(),
                    "invalid asset path: {name}"
                );
                return Ok(std::fs::read(target)?);
            }
            embedded::asset(name)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| anyhow::anyhow!("unknown embedded asset: {name}"))
        };
        let mut paintings = BTreeMap::new();
        let mut images = BTreeMap::new();
        for (&stage, (file, col, cols)) in &campaign.backgrounds {
            if !images.contains_key(file) {
                let image = danmaku_app::decode_png(&asset(file)?)?;
                ensure!(
                    image.width <= 2048 && image.height <= 2048,
                    "{file}: maximum background size is 2048 x 2048"
                );
                images.insert(file, image);
            }
            let source = &images[file];
            let width = source.width / u32::from(*cols);
            ensure!(
                width > 0 && source.width.is_multiple_of((*cols).into()),
                "{file}: expected equal-width background columns"
            );
            let mut tile = Image::transparent(width, source.height);
            let start = width * u32::from(*col - 1);
            for row in 0..source.height {
                let offset = ((row * source.width + start) * 4) as usize;
                let dst = (row * width * 4) as usize;
                let n = (width * 4) as usize;
                tile.rgba[dst..dst + n].copy_from_slice(&source.rgba[offset..offset + n]);
            }
            paintings.insert(usize::from(stage), tile);
        }
        let mut builder = AtlasBuilder::default();
        for (file, regions) in &campaign.sheets {
            builder.add_regions(file, &asset(file)?, regions)?;
        }
        ensure!(campaign.portraits.len() <= 10, "at most ten portraits");
        for name in &campaign.portraits {
            ensure!(name.ends_with(".png"), "expected a .png portrait: {name}");
            let size = campaign.ui.portrait_size.map_or(192, u32::from);
            builder.add_portrait(name, &asset(name)?, size)?;
        }
        let atlas = builder.finish()?;
        let mut tracks = BTreeMap::new();
        let mut sound = Soundtrack::new(48000, false, recording)?;
        for name in &campaign.music {
            let id = if name.ends_with(".wav") {
                sound.add_wav(name, &asset(name)?)?
            } else if name.ends_with(".ogg") {
                sound.add_ogg(name, &asset(name)?)?
            } else {
                bail!("expected .wav or .ogg music: {name}")
            };
            tracks.insert(name.clone(), id);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(output) = output {
            use std::io::Write;
            let mut file = std::fs::File::create_new(output)
                .with_context(|| format!("creating {output} (choose a new filename)"))?;
            writeln!(file, "{data}")?;
        }
        #[cfg(target_arch = "wasm32")]
        ensure!(output.is_none(), "export requires native build");
        let mut game: Game = campaign.start(config);
        game.rules
            .configure(campaign.gameplay_for(config.difficulty).clone());
        Ok((
            Self {
                paintings,
                backdrops: BTreeMap::new(),
                sprites: Sprites::new(&atlas, &campaign)?,
                hero: campaign.hero.clone(),
                cast: campaign.cast.clone(),
                portrait_count: campaign.portraits.len(),
                title: campaign.title.clone().unwrap_or_else(|| "Starfall".into()),
                subtitle: campaign.subtitle.clone().unwrap_or_default(),
                campaign,
                path,
                atlas,
                upload: true,
                device_attempted: false,
                sound,
                tracks,
                error: None,
            },
            game,
        ))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use danmaku_app::{
        Ui,
        danmaku_game::{InputFrame, Outcome},
        engine_render::Shape,
    };

    fn sample() -> String {
        format!("{}/scripts/first.lua", env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn lua_matches_exported_campaign_through_clear() {
        let cfg = RunConfig {
            invincible: true,
            ..RunConfig::default()
        };
        let (art, mut a) = Story::load(Some(sample()), &cfg, None, false).unwrap();
        let (_, mut b) = Story::load(
            Some(sample().replace("first.lua", "first.json")),
            &cfg,
            None,
            false,
        )
        .unwrap();
        let mut saw = [false; 5];
        for i in 0..120 * 70 {
            let input = if a.dialogue.is_some() && i % 2 == 0 {
                InputFrame::NONE
            } else {
                InputFrame::SHOOT
            };
            a.tick(input);
            b.tick(input);
            if i % 120 == 0 {
                assert_eq!(a.state_hash(), b.state_hash());
            }
            if let Some(enemy) = a.enemies.enemies.first() {
                assert_eq!(enemy.kind.name, "lantern");
                assert_eq!(enemy.kind.health, 22);
                saw[0] = true;
            }
            saw[1] |= !a.bullets.is_empty();
            saw[2] |= a.boss.is_some();
            if let Some(scene) = &a.dialogue {
                let right = scene.line().right;
                if !saw[3 + usize::from(right)] {
                    let mut ui = Ui::default();
                    ui.dialogue_with_atlas(
                        Some(scene),
                        [0.0, 0.0, 540.0, 720.0],
                        2.0,
                        Some(&art.atlas),
                    );
                    let image = ui
                        .out
                        .iter()
                        .find(|s| s.shape & 65535 == Shape::Image as u32)
                        .unwrap();
                    assert_eq!(image.center[0] > 270.0, right);
                    saw[3 + usize::from(right)] = true;
                }
            }
            if a.outcome.is_some() {
                break;
            }
        }
        assert_eq!(a.outcome, Some(Outcome::StageClear));
        assert_eq!(a.state_hash(), b.state_hash());
        assert_eq!(saw, [true; 5]);
    }

    #[test]
    fn simple_template_plays_through_survival_and_rewards() {
        let path = format!(
            "{}/examples/moon-garden/main.lua",
            env!("CARGO_MANIFEST_DIR")
        );
        let cfg = RunConfig {
            difficulty: crate::Difficulty::Easy,
            invincible: true,
            ..Default::default()
        };
        let (art, mut game) = Story::load(Some(path), &cfg, None, false).unwrap();
        assert_eq!(game.stage_count(), 4);
        assert!(art.has_cover());
        assert_eq!(art.sprites.bosses.len(), 4);
        assert_eq!(art.sprites.enemies.len(), 3);
        assert_eq!(art.tracks.len(), 6);
        assert_eq!(art.portrait_count, 5);
        assert_eq!(art.paintings.len(), 5);
        assert!(art.sprites.focused.is_some() && art.sprites.option.is_some());
        assert_eq!(art.sprites.clips.len(), 9);
        assert_eq!(game.rules.gameplay.satellites(false, 0).count(), 2);
        assert_eq!(game.rules.gameplay.satellites(true, 80).count(), 4);
        assert_eq!(
            game.rules
                .gameplay
                .satellites(true, 0)
                .next()
                .unwrap()
                .to_f32(),
            [-22., 8.]
        );
        let mut encounters = 0;
        let mut survival = 0;
        let mut bombed = false;
        for tick in 0..120 * 500 {
            let mut input = InputFrame::NONE;
            if game.dialogue.is_some() && tick % 2 == 0 {
                input = InputFrame::SHOOT;
            }
            if game.events.boss_appeared {
                encounters += 1;
            }
            if let Some(boss) = &game.boss {
                let dx = (boss.position.x - game.player.position.x).to_f32();
                if dx.abs() > 2. {
                    input = if dx > 0. {
                        InputFrame::RIGHT
                    } else {
                        InputFrame::LEFT
                    };
                }
                if boss.state == danmaku_app::danmaku_game::boss::BossState::Combat {
                    if boss.current_phase().survival {
                        assert!(!boss.vulnerable());
                        survival += 1;
                    }
                    if boss.current_phase().no_bomb && !bombed {
                        input = crate::rules::BOMB;
                        bombed = true;
                    }
                }
            }
            // Isolate the intentional bomb from misses by the stationary test player.
            game.player.invulnerable = 2;
            game.tick(input);
            if game.outcome.is_some() {
                break;
            }
        }
        assert_eq!(game.outcome, Some(Outcome::StageClear));
        assert!(bombed);
        assert_eq!(encounters, 6);
        assert!(survival >= 27 * 120);
        assert_eq!(game.stats.clean_captures, game.stats.phases_captured - 1);
        assert!(game.stats.clean_captures >= 1);
        assert_eq!(game.bullets.dropped_spawns(), 0);
    }

    #[test]
    fn hud_dialogue_switches_portrait_emphasis_and_respects_visibility() {
        use danmaku_app::danmaku_game::dialogue::{Dialogue, Line};
        let (mut story, mut run) =
            Story::load(Some(sample()), &RunConfig::default(), None, false).unwrap();
        story.campaign.ui.sides = Some(false);
        story.campaign.ui.stage_title = false;
        const LINES: &[Line] = &[
            Line::new("Pip", "Hello")
                .with_portrait("pip.png", false)
                .with_speed(0),
            Line::new("Lux", "Hi")
                .with_portrait("lux.png", true)
                .with_speed(0),
            Line::new("", "Later").with_speed(0),
            Line::new("Unknown", "No picture here."),
        ];
        run.dialogue = Dialogue::new(LINES);
        let mut app = crate::Starfall::new();
        app.story = Some(story);
        app.game = Some(run);
        app.screen = crate::Screen::Playing;
        app.update_layout();
        let draw = |app: &mut crate::Starfall| {
            app.ui.clear();
            app.draw_hud();
            app.ui
                .out
                .iter()
                .filter(|s| s.shape & 65535 == Shape::Image as u32)
                .map(|s| (s.center[0], s.colour))
                .collect::<Vec<_>>()
        };
        let advance = |app: &mut crate::Starfall| {
            assert!(
                !app.game
                    .as_mut()
                    .unwrap()
                    .dialogue
                    .as_mut()
                    .unwrap()
                    .tick(true)
            );
        };
        let first = draw(&mut app);
        assert_eq!(first.len(), 2);
        assert!(first[0].0 < 270. && first[1].0 > 270.);
        assert_eq!(first[0].1, u32::MAX);
        assert_ne!(first[1].1, u32::MAX);
        advance(&mut app);
        let second = draw(&mut app);
        assert_eq!(second[0].1, first[1].1);
        assert_eq!(second[1].1, u32::MAX);
        app.story.as_mut().unwrap().campaign.ui.portraits = false;
        assert!(draw(&mut app).is_empty());
        app.story.as_mut().unwrap().campaign.ui.portraits = true;
        advance(&mut app);
        assert!(draw(&mut app).is_empty());
        advance(&mut app);
        assert!(draw(&mut app).is_empty());
    }

    #[test]
    fn compact_hud_keeps_the_playfield_and_restores_wide_menus() {
        let (mut story, run) =
            Story::load(Some(sample()), &RunConfig::default(), None, false).unwrap();
        assert!(!story.show_sides());
        story.hero = Some("Pip".into());
        assert!(story.show_sides());
        story.campaign.ui.sides = Some(false);
        story.campaign.ui.stage_title = false;
        assert!(!story.show_sides());
        let mut app = crate::Starfall::new();
        app.story = Some(story);
        app.game = Some(run);
        app.screen = crate::Screen::Playing;
        app.update_layout();
        assert_eq!(app.layout.canvas, [540., 720.]);
        assert_eq!(app.layout.playfield_rect, app.layout.full_rect());
        app.draw_hud();
        assert!(!app.ui.out.is_empty());
        app.ui.clear();
        app.story.as_mut().unwrap().campaign.ui.hud = false;
        app.draw_hud();
        assert!(app.ui.out.is_empty());
        app.home();
        app.update_layout();
        assert_eq!(app.layout.canvas, [1280., 720.]);
    }

    #[test]
    fn lua_sets_controls_weapons_and_rewards() {
        use danmaku_app::danmaku_game::{
            danmaku::{BulletTemplate, SpriteId},
            engine_core::{Angle, Fixed, Vec2Fx},
        };
        let (assets, mut run) =
            Story::load(Some(sample()), &RunConfig::default(), None, false).unwrap();
        assert_eq!(assets.title, "Night Shift");
        assert_eq!((run.lives, run.rules.bombs), (4, 2));
        assert_eq!(run.settings.player.speed, Fixed::from_int(3));
        assert_eq!(run.settings.player.shot_interval, 6);
        run.rules.fire(&mut run.world, InputFrame::SHOOT);
        run.shots.commit_spawns();
        assert_eq!(run.shots.len(), 3);
        let wide = run.shots.velocities()[2].x;
        run.shots.clear();
        run.rules
            .fire(&mut run.world, InputFrame::SHOOT | InputFrame::FOCUS);
        run.shots.commit_spawns();
        assert!(run.shots.velocities()[2].x < wide);

        let bullet = BulletTemplate::new(Fixed::from_int(3), Layer(1), SpriteId(1));
        for _ in 0..20 {
            run.bullets
                .queue(bullet.spawn(Vec2Fx::from_ints(10, 10), Angle::DOWN, Fixed::ONE));
        }
        run.bullets.commit_spawns();
        let ids = run.bullets.ids().to_vec();
        run.rules.grazes(&mut run.world, &ids[..19]);
        assert_eq!(run.rules.bombs, 2);
        run.rules.grazes(&mut run.world, &ids);
        assert_eq!(run.rules.bombs, 3);
        assert_eq!(run.score.points, 20 * 75 + 1000);
        run.rules.actions(&mut run.world, rules::BOMB);
        assert_eq!(run.player.invulnerable, 150);
        assert!(run.bullets.is_empty());
        run.rules.on_miss(&mut run.world);
        assert_eq!(run.player.invulnerable, 300);
        assert_eq!(run.rules.bombs, 2);
    }

    #[test]
    fn browser_export_is_current() {
        let json = danmaku_app::script::export_file(sample().as_ref()).unwrap();
        assert_eq!(json, include_str!("../scripts/first.json").trim());
    }

    #[test]
    fn bad_reload_keeps_live_run() {
        let mut app = crate::Starfall::new();
        let (story, run) = Story::load(Some(sample()), &RunConfig::default(), None, false).unwrap();
        app.story = Some(story);
        app.game = Some(run);
        app.game.as_mut().unwrap().tick(InputFrame::NONE);
        let before = app.game.as_ref().unwrap().state_hash();
        app.story.as_mut().unwrap().path = Some("missing.lua".into());
        app.start();
        assert_eq!(app.game.as_ref().unwrap().state_hash(), before);
        assert!(app.story.as_ref().unwrap().error.is_some());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn thirteenth_bell_plays_through_all_three_stages() {
    use danmaku_app::danmaku_game::{InputFrame as Key, Outcome};
    let path = format!(
        "{}/games/thirteenth-bell/main.lua",
        env!("CARGO_MANIFEST_DIR")
    );
    let (story, mut run) = Story::load(Some(path), &RunConfig::default(), None, false).unwrap();
    assert_eq!(
        (story.cast.len(), story.tracks.len(), run.stage_count()),
        (4, 3, 3)
    );
    use crate::{MenuInput, Screen, Starfall};
    assert_eq!(story.paintings.len(), 4);
    let mut app = Starfall::new();
    app.story = Some(story);
    app.home();
    assert!(app.has_cover());
    let mut quit = false;
    app.draw_screens();
    app.choose(2, MenuInput::Confirm, &mut quit);
    assert!(matches!(app.screen, Screen::Controls));
    app.draw_screens();
    app.choose(0, MenuInput::Back, &mut quit);
    app.choose(1, MenuInput::Confirm, &mut quit);
    assert!(matches!(app.screen, Screen::Chapters { .. }));
    app.draw_screens();
    app.choose(1, MenuInput::Confirm, &mut quit);
    assert_eq!(app.game.as_ref().unwrap().stage_index, 1);
    app.home();
    app.choose(0, MenuInput::Confirm, &mut quit);
    assert_eq!(app.game.as_ref().unwrap().stage_index, 0);
    assert!(!quit);
    let story = app.story.unwrap();
    let sprites = &story.sprites;
    assert_eq!(sprites.clips.len(), 7);
    let player = sprites.player.unwrap();
    assert_ne!(sprites.at(player, 0), sprites.at(player, 10));
    assert_eq!(sprites.at(player, 0), sprites.at(player, 40));
    assert!(
        sprites.player.is_some()
            && sprites.shot.is_some()
            && sprites.focus.is_some()
            && sprites.pickup.is_some()
    );
    assert!(sprites.bullets.iter().all(Option::is_some));
    let mut phases = std::collections::BTreeSet::new();
    let mut speakers = std::collections::BTreeSet::new();
    let mut ending = false;
    let mut bomb = false;
    for tick in 0..120 * 310 {
        let input = if let Some(scene) = &run.dialogue {
            let line = scene.line();
            if let Some(portrait) = &line.portrait {
                assert!(story.atlas.frame(portrait).is_ok());
                speakers.insert(line.speaker.clone());
            }
            ending |= line.text.contains("THE END");
            if tick % 2 == 0 { Key::SHOOT } else { Key::NONE }
        } else {
            for e in &run.enemies.enemies {
                assert!(sprites.enemies.contains_key(&e.kind.name));
            }
            let [x, y] = run.player.position.to_f32();
            let target = if let Some(boss) = &run.boss {
                assert!(sprites.bosses.contains_key(&boss.def.name));
                phases.insert(boss.current_phase().pattern.0);
                boss.position.to_f32()[0]
            } else {
                360.
            };
            let mut k = Key::SHOOT | Key::FOCUS;
            if target - x > 2. {
                k |= Key::RIGHT;
            }
            if x - target > 2. {
                k |= Key::LEFT;
            }
            let danger = run.player.invulnerable == 0
                && run.bullets.positions().iter().any(|p| {
                    let [bx, by] = p.to_f32();
                    (bx - x).abs() < 12. && (by - y).abs() < 15.
                });
            bomb = !bomb && danger;
            if bomb {
                k |= crate::rules::BOMB;
            }
            k
        };
        run.tick(input);
        if run.outcome.is_some() {
            break;
        }
    }
    assert_eq!(
        run.outcome,
        Some(Outcome::StageClear),
        "stage {}, {} misses, {} phases",
        run.stage_index + 1,
        run.stats.misses,
        phases.len()
    );
    assert_eq!((speakers.len(), phases.len()), (4, 7));
    assert!(ending);
    assert_eq!(run.bullets.dropped_spawns(), 0);
}

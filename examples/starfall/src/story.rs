//! Asset and input policy for the Starfall host. Lua never opens files.
use crate::rules::{self, Game};
#[cfg(not(target_arch = "wasm32"))]
use anyhow::Context;
use anyhow::{Result, bail, ensure};
use danmaku_app::{
    Atlas, AtlasBuilder, Soundtrack,
    danmaku_game::{GameRules, RunConfig, danmaku::Layer},
    engine_audio::TrackId,
    script::Campaign,
};
use std::collections::BTreeMap;

pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded.rs"));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn create(folder: &str) -> Result<()> {
    use std::{fs, path::Path};
    let root = Path::new(folder);
    fs::create_dir(root).with_context(|| format!("creating {folder} (choose a new directory)"))?;
    fs::write(root.join("main.lua"), include_str!("../scripts/first.lua"))?;
    fs::write(root.join("setup.lua"), include_str!("../scripts/setup.lua"))?;
    for (name, bytes) in [
        ("pip.png", include_bytes!("../scripts/pip.png").as_slice()),
        ("lux.png", include_bytes!("../scripts/lux.png").as_slice()),
    ] {
        fs::write(root.join(name), bytes)?;
    }
    println!("Created {folder}/main.lua. Run with cargo run -p starfall -- --game {folder:?}");
    Ok(())
}

pub struct Story {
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
        let campaign = Campaign::from_json(
            &data,
            rules::Starfall::library(config.difficulty),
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
        let mut builder = AtlasBuilder::default();
        ensure!(campaign.portraits.len() <= 10, "at most ten portraits");
        for name in &campaign.portraits {
            ensure!(name.ends_with(".png"), "expected a .png portrait: {name}");
            builder.add_portrait(name, &asset(name)?, 192)?;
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
        game.rules.configure(campaign.gameplay);
        Ok((
            Self {
                title: campaign.title.unwrap_or_else(|| "Starfall".into()),
                subtitle: campaign.subtitle.unwrap_or_default(),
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

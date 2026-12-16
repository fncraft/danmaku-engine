//! Native authoring tools. File I/O stays outside the simulation.
use crate::rules::{Game, Starfall};
use anyhow::{Context, Result};
use danmaku_app::danmaku_game::{
    Difficulty, GameRules, Mode, RunConfig, danmaku::Layer, pattern::PatternLibrary,
};
use danmaku_app::pattern_file;

pub const SLOT: &str = "nova.bloom";

pub struct Preview {
    pub path: String,
    pub campaign: bool,
    pub error: Option<String>,
    pub half_tick: bool,
}

impl Preview {
    pub fn load(&self, difficulty: Difficulty) -> Result<PatternLibrary> {
        let source = std::fs::read_to_string(&self.path).with_context(|| self.path.clone())?;
        let mut library = Starfall::library(difficulty);
        let id = pattern_file::add(&mut library, SLOT, Layer(1), &source)
            .with_context(|| self.path.clone())?;
        let pattern = library.get(id);
        println!(
            "{} projectiles in {} ticks ({:.2} seconds)",
            pattern.projectiles_per_loop(),
            pattern.period_ticks(),
            pattern.period_ticks() as f64 / 120.0
        );
        Ok(library)
    }

    pub fn start(&mut self, difficulty: Difficulty) -> Result<Game> {
        let library = self.load(difficulty)?;
        self.error = None;
        self.half_tick = false;
        Ok(Game::with_library(
            &RunConfig {
                difficulty,
                mode: if self.campaign {
                    Mode::Stage
                } else {
                    Mode::Pattern(SLOT)
                },
                ..RunConfig::default()
            },
            library,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmaku_app::danmaku_game::InputFrame;

    #[test]
    fn sample_files_run_and_reload() {
        for name in ["spiral", "rain"] {
            let mut preview = Preview {
                path: format!("{}/patterns/{name}.json", env!("CARGO_MANIFEST_DIR")),
                campaign: false,
                error: None,
                half_tick: false,
            };
            let play = |mut game: Game| {
                let mut peak = 0;
                for _ in 0..1200 {
                    game.tick(InputFrame::NONE);
                    peak = peak.max(game.bullets.len());
                }
                assert!(peak > 0);
                assert_eq!(game.bullets.dropped_spawns(), 0);
                game.state_hash()
            };
            assert_eq!(
                play(preview.start(Difficulty::Normal).unwrap()),
                play(preview.start(Difficulty::Normal).unwrap())
            );
            preview.campaign = true;
            let game = preview.start(Difficulty::Normal).unwrap();
            assert!(game.stage.is_some());
            let lib = game.library();
            let boss = Starfall::bosses()[0](lib, Difficulty::Normal);
            assert_eq!(boss.phases[0].pattern, lib.id(SLOT).unwrap());
        }
    }
}

#[test]
fn failed_reload_preserves_the_run_and_draws_feedback() {
    let mut app = crate::Starfall::new();
    app.preview = Some(Preview {
        path: format!("{}/patterns/spiral.json", env!("CARGO_MANIFEST_DIR")),
        campaign: false,
        error: None,
        half_tick: false,
    });
    app.start();
    app.game
        .as_mut()
        .unwrap()
        .tick(danmaku_app::danmaku_game::InputFrame::NONE);
    let before = app.game.as_ref().unwrap().state_hash();
    app.draw_hud();
    let normal = app.ui.out.len();
    app.ui.clear();
    app.preview.as_mut().unwrap().path = String::new();
    app.start();
    assert!(app.preview.as_ref().unwrap().error.is_some());
    assert_eq!(before, app.game.as_ref().unwrap().state_hash());
    app.draw_hud();
    assert!(app.ui.out.len() > normal);
}

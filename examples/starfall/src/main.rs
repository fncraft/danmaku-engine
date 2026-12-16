//! # Starfall
//!
//! A small but complete danmaku game on danmaku-engine: a title screen, a
//! stage of enemy waves, a two-phase boss, bombs, grazing, a pause menu and
//! game-over and clear screens. Everything is drawn with the renderer's
//! built-in shapes, so it needs no art files.
//!
//! ```bash
//! cargo run --release -p starfall
//! ```
//!
//! Arrow keys move, Shift focuses, Z shoots, X bombs, Esc pauses. The
//! engine's shell options work too (`--capture shot.ppm`, `--record
//! run.mp4`...).

mod rules;

use anyhow::Result;
use danmaku_app::danmaku_game::{Difficulty, Outcome, RunConfig};
use danmaku_app::engine_platform::KeyboardState;
use danmaku_app::engine_platform::winit::keyboard::KeyCode;
use danmaku_app::engine_render::{
    FLAG_FLASH, FrameDesc, Renderer, Shape, SpriteInstance, rgba,
};
use danmaku_app::ui::{group_digits, with_alpha};
use danmaku_app::{App, Bindings, FrameContext, Layout, MenuInput, ShellOptions, Ui};
use rules::{Game, sprites};

const INK: u32 = rgba(236, 232, 255, 255);
const DIM: u32 = rgba(150, 145, 190, 255);
const GOLD: u32 = rgba(255, 214, 120, 255);
const ROSE: u32 = rgba(255, 120, 160, 255);
const CYAN: u32 = rgba(110, 220, 255, 255);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Title { cursor: usize },
    Playing,
    Paused { cursor: usize },
    Over,
}

struct Starfall {
    screen: Screen,
    difficulty: Difficulty,
    game: Option<Game>,
    bindings: Bindings,
    layout: Layout,
    ui: Ui,
    sprites: Vec<SpriteInstance>,
    time: f32,
}

impl Starfall {
    fn new() -> Self {
        let size = rules::Game::new(&RunConfig::default()).settings.playfield.to_f32();
        Starfall {
            screen: Screen::Title { cursor: 1 },
            difficulty: Difficulty::Normal,
            game: None,
            bindings: Bindings::default(),
            layout: Layout::centred([1280.0, 720.0], size),
            ui: Ui::default(),
            sprites: Vec::new(),
            time: 0.0,
        }
    }

    fn start(&mut self) {
        let config = RunConfig {
            difficulty: self.difficulty,
            ..RunConfig::default()
        };
        self.game = Some(Game::new(&config));
        self.screen = Screen::Playing;
    }

    fn menus(&mut self, k: &KeyboardState, ctx_quit: &mut bool) {
        match self.screen {
            Screen::Title { mut cursor } => {
                let action = MenuInput::read(k, &mut cursor, 4);
                self.screen = Screen::Title { cursor };
                if action == MenuInput::Confirm {
                    self.difficulty = Difficulty::ALL[cursor];
                    self.start();
                } else if action == MenuInput::Back && !cfg!(target_arch = "wasm32") {
                    *ctx_quit = true;
                }
            }
            Screen::Playing => {
                if k.was_pressed(KeyCode::Escape) {
                    self.screen = Screen::Paused { cursor: 0 };
                }
            }
            Screen::Paused { mut cursor } => {
                let action = MenuInput::read(k, &mut cursor, 3);
                self.screen = Screen::Paused { cursor };
                match (action, cursor) {
                    (MenuInput::Back, _) if k.was_pressed(KeyCode::Escape) => {
                        self.screen = Screen::Playing
                    }
                    (MenuInput::Confirm, 0) => self.screen = Screen::Playing,
                    (MenuInput::Confirm, 1) => self.start(),
                    (MenuInput::Confirm, _) => self.screen = Screen::Title { cursor: 1 },
                    _ => {}
                }
            }
            Screen::Over => {
                if MenuInput::confirmed(k) {
                    self.screen = Screen::Title { cursor: self.difficulty.index() as usize };
                }
            }
        }
    }

    /// Playfield sprites, interpolated `alpha` of the way to the latest tick.
    fn build_sprites(&mut self, alpha: f32) {
        let out = &mut self.sprites;
        out.clear();
        let Some(game) = &self.game else {
            return;
        };
        let lerp = |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * alpha, a[1] + (b[1] - a[1]) * alpha];

        for i in 0..game.pickups.position.len() {
            let p = lerp(game.pickups.previous_position[i].to_f32(), game.pickups.position[i].to_f32());
            out.push(SpriteInstance::new(p, [5.0, 5.0], 0.0, Shape::Diamond, GOLD));
        }
        for e in game.enemies.enemies.iter().filter(|e| e.active()) {
            let p = lerp(e.previous_position.to_f32(), e.position.to_f32());
            let r = e.kind.radius as f32;
            let colour = if e.kind.id == 0 { CYAN } else { ROSE };
            let spin = e.age as f32 * 0.05;
            let flags = if e.hit_flash < 3 { FLAG_FLASH } else { 0 };
            out.push(SpriteInstance::new(p, [r, r], spin, Shape::Rosette, colour).with_flags(flags));
        }
        if let Some(boss) = &game.boss {
            let p = lerp(boss.previous_position.to_f32(), boss.position.to_f32());
            let r = boss.def.radius.to_f32() * 1.4;
            let spin = self.time * 0.8;
            out.push(SpriteInstance::new(p, [r * 1.6, r * 1.6], -spin, Shape::Ring, with_alpha(GOLD, 0.5)));
            out.push(SpriteInstance::new(p, [r, r], spin, Shape::Rosette, GOLD));
        }
        for i in 0..game.shots.len() {
            let p = game.shots.positions()[i].to_f32();
            let v = game.shots.velocities()[i].to_f32();
            out.push(SpriteInstance::new(p, [12.0, 4.0], v[1].atan2(v[0]), Shape::Shot, with_alpha(CYAN, 0.6)));
        }
        let player = &game.player;
        let p = lerp(player.previous_position.to_f32(), player.position.to_f32());
        let blink = player.invulnerable > 0 && (player.invulnerable / 6) % 2 == 0;
        if !blink && game.ending() != Some(Outcome::GameOver) {
            out.push(SpriteInstance::new(p, [14.0, 14.0], 0.0, Shape::Diamond, INK));
            if player.focused {
                out.push(SpriteInstance::new(p, [5.0, 5.0], 0.0, Shape::Hitbox, ROSE));
            }
        }
        // Enemy projectiles last, on top of everything.
        let b = &game.bullets;
        for i in 0..b.len() {
            let p = lerp(b.previous_positions()[i].to_f32(), b.positions()[i].to_f32());
            let v = b.velocities()[i].to_f32();
            let r = b.radii()[i].to_f32();
            let (shape, colour, scale) = match b.sprites()[i] {
                sprites::STAR => (Shape::Diamond, rgba(255, 170, 90, 255), 1.6),
                sprites::PEARL => (Shape::Pearl, rgba(200, 140, 255, 255), 1.6),
                _ => (Shape::Orb, rgba(120, 200, 255, 255), 1.4),
            };
            let half = r * scale;
            out.push(SpriteInstance::new(p, [half, half], v[1].atan2(v[0]), shape, colour));
        }
    }

    fn draw_hud(&mut self) {
        let Some(game) = &self.game else {
            return;
        };
        let ui = &mut self.ui;
        let [x, _, w, _] = self.layout.playfield_rect;
        ui.text(&group_digits(game.score.points), x + 8.0, 8.0, 3.0, INK);
        ui.text_right(&"♥".repeat(game.lives as usize), x + w - 8.0, 8.0, 3.0, ROSE);
        ui.text_right(&"★".repeat(game.rules.bombs as usize), x + w - 8.0, 34.0, 2.0, GOLD);
        ui.text(&format!("graze {}", game.rules.grazes), x + 8.0, 36.0, 1.5, DIM);
        if let Some(boss) = &game.boss {
            let phase = boss.current_phase();
            let fraction = boss.health as f32 / phase.health.max(1) as f32;
            ui.bar([x + 8.0, 60.0, w - 70.0, 6.0], fraction, rgba(40, 30, 60, 200), GOLD);
            let seconds = boss.time_left().div_ceil(120);
            ui.text_right(&seconds.to_string(), x + w - 8.0, 54.0, 3.0, INK);
            ui.text(boss.def.name, x + 8.0, 72.0, 2.0, GOLD);
            if let Some(name) = phase.name {
                ui.text_right(name, x + w - 8.0, 84.0, 2.0, ROSE);
            }
        }
        if game.events.stage_title || (game.tick.0 < 300 && game.stage_index == 0) {
            let cx = x + w * 0.5;
            ui.text_centered("STARFALL", cx, 300.0, 6.0, GOLD);
            ui.text_centered("an example stage", cx, 360.0, 2.0, DIM);
        }
    }

    fn draw_screens(&mut self) {
        let [x, y, w, h] = self.layout.playfield_rect;
        let cx = x + w * 0.5;
        let ui = &mut self.ui;
        match self.screen {
            Screen::Title { cursor } => {
                ui.text_centered("STARFALL", 640.0, 140.0, 10.0, GOLD);
                ui.text_centered("a danmaku-engine example", 640.0, 250.0, 2.0, DIM);
                let items: Vec<String> = ["Easy", "Normal", "Hard", "Lunatic"].map(String::from).into();
                ui.menu(&items, cursor, 580.0, 330.0, 3.0);
                ui.text_centered("arrows move · shift focus · Z shoot · X bomb · esc pause", 640.0, 640.0, 2.0, DIM);
            }
            Screen::Paused { cursor } => {
                ui.rect(x, y, w, h, rgba(6, 4, 14, 170));
                ui.text_centered("PAUSED", cx, 240.0, 5.0, INK);
                let items = ["Resume", "Retry", "Title"].map(String::from);
                ui.menu(&items, cursor, x + 190.0, 330.0, 3.0);
            }
            Screen::Over => {
                let Some(game) = &self.game else {
                    return;
                };
                ui.rect(x, y, w, h, rgba(6, 4, 14, 170));
                let (heading, colour) = match game.outcome {
                    Some(Outcome::StageClear) => ("CLEAR!", GOLD),
                    _ => ("GAME OVER", ROSE),
                };
                ui.text_centered(heading, cx, 240.0, 5.0, colour);
                ui.text_centered(&group_digits(game.score.points), cx, 320.0, 3.0, INK);
                let blink = with_alpha(INK, 0.6 + 0.4 * (self.time * 3.0).sin());
                ui.text_centered("press Z", cx, 420.0, 2.0, blink);
            }
            Screen::Playing => {}
        }
    }
}

impl App for Starfall {
    fn started(&mut self, _renderer: &mut Renderer) {}

    fn update(&mut self, ctx: &mut FrameContext) {
        self.time = ctx.time;
        let mut quit = false;
        self.menus(ctx.keyboard, &mut quit);
        if quit {
            ctx.quit();
        }
        if self.screen == Screen::Playing
            && let Some(game) = &mut self.game
        {
            for _ in 0..ctx.ticks {
                game.tick(self.bindings.take(ctx.keyboard));
                if game.outcome.is_some() {
                    self.screen = Screen::Over;
                    break;
                }
            }
        } else {
            ctx.keyboard.end_sample();
        }
    }

    fn draw(&mut self, ctx: &FrameContext) -> FrameDesc<'_> {
        let alpha = if self.screen == Screen::Playing { ctx.alpha } else { 1.0 };
        self.build_sprites(alpha);
        self.ui.clear();
        self.draw_hud();
        self.draw_screens();
        let in_game = self.game.is_some() && !matches!(self.screen, Screen::Title { .. });
        FrameDesc {
            canvas_size: self.layout.canvas,
            playfield_rect: if in_game { self.layout.playfield_rect } else { self.layout.full_rect() },
            playfield_size: if in_game { self.layout.playfield_size } else { self.layout.canvas },
            time: ctx.time,
            // The procedural sea turns to marbled ink during named attacks.
            background_shift: self
                .game
                .as_ref()
                .and_then(|g| g.boss.as_ref())
                .filter(|b| b.current_phase().name.is_some())
                .map_or(0.0, |_| 0.6),
            panel_colour: [0.02, 0.02, 0.05],
            backdrop: None,
            sprites: if in_game { &self.sprites } else { &[] },
            ui: &self.ui.out,
        }
    }

    fn focus_lost(&mut self, unattended: bool) {
        if self.screen == Screen::Playing && !unattended {
            self.screen = Screen::Paused { cursor: 0 };
        }
    }

    fn capture_clock(&self) -> Option<f64> {
        match (&self.game, self.screen) {
            (Some(g), Screen::Playing) => Some(danmaku_app::tick_seconds(g.tick.0)),
            _ => None,
        }
    }
}

fn main() {
    danmaku_app::init_logging();
    if let Err(e) = run() {
        // Natively this goes to stderr; in the browser, to the console.
        log_error(&e);
        #[cfg(not(target_arch = "wasm32"))]
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut shell = ShellOptions::default();
    shell.window.title = "Starfall".into();
    let mut start = false;
    danmaku_app::parse_command_line(&mut shell, |arg, _| {
        Ok(match arg {
            "--play" => {
                start = true;
                true
            }
            _ => false,
        })
    })?;
    let mut game = Starfall::new();
    if start {
        game.start();
    }
    danmaku_app::run(shell, game)
}

fn log_error(e: &anyhow::Error) {
    eprintln!("starfall: {e:#}");
}

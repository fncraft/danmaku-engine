//! Lua game runner and builder. Without arguments, a terminal shows a menu
//! of the commands; `danmaku demo` plays the Starfall demo.

#[cfg(not(target_arch = "wasm32"))]
mod builder;
mod effects;
mod menu;
mod preview;
mod rules;
mod story;
#[cfg(not(target_arch = "wasm32"))]
mod tui;
mod wings;

use anyhow::Result;
use danmaku_app::danmaku_game::{Difficulty, Outcome, RunConfig};
use danmaku_app::engine_platform::KeyboardState;
use danmaku_app::engine_platform::winit::keyboard::KeyCode;
use danmaku_app::engine_render::{FLAG_FLASH, FrameDesc, Renderer, Shape, SpriteInstance, rgba};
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
    Chapters { cursor: usize },
    Controls,
    Playing,
    Paused { cursor: usize },
    Over,
}

struct Starfall {
    screen: Screen,
    difficulty: Difficulty,
    game: Option<Game>,
    preview: Option<preview::Preview>,
    story: Option<story::Story>,
    recording: bool,
    title_start: u64,
    bindings: Bindings,
    layout: Layout,
    ui: Ui,
    sprites: Vec<SpriteInstance>,
    combat_fx: effects::CombatFx,
    time: f32,
}

impl Starfall {
    fn new() -> Self {
        let size = rules::Game::new(&RunConfig::default())
            .settings
            .playfield
            .to_f32();
        Starfall {
            screen: Screen::Title { cursor: 1 },
            difficulty: Difficulty::Normal,
            game: None,
            preview: None,
            story: None,
            recording: false,
            title_start: 0,
            bindings: Bindings::default(),
            layout: Layout::centred([1280.0, 720.0], size),
            ui: Ui::default(),
            sprites: Vec::new(),
            combat_fx: Default::default(),
            time: 0.0,
        }
    }

    fn start_from(&mut self, index: usize) {
        let story = self.story.as_ref().unwrap();
        let config = RunConfig {
            first_stage: index,
            difficulty: self.difficulty,
            ..RunConfig::default()
        };
        let mut game: Game = story.campaign.start(&config);
        game.rules
            .configure(story.campaign.gameplay_for(config.difficulty).clone());
        self.game = Some(game);
        self.combat_fx = Default::default();
        self.title_start = 0;
        self.screen = Screen::Playing;
    }

    fn home(&mut self) {
        self.screen = Screen::Title {
            cursor: if self.has_cover() {
                0
            } else {
                self.difficulty.index() as usize
            },
        };
    }

    fn start(&mut self) {
        self.reload_from(0);
    }

    fn reload_from(&mut self, first_stage: usize) {
        let config = RunConfig {
            first_stage,
            difficulty: self.difficulty,
            ..RunConfig::default()
        };
        if let Some(current) = &mut self.story {
            match story::Story::load(current.path.clone(), &config, None, self.recording) {
                Ok((story, game)) => {
                    self.story = Some(story);
                    self.game = Some(game);
                }
                Err(err) => {
                    log_error(&err);
                    current.error = Some(format!("{err:#}"));
                    return;
                }
            }
        } else if let Some(editor) = &mut self.preview {
            match editor.start(self.difficulty) {
                Ok(game) => self.game = Some(game),
                Err(err) => {
                    log_error(&err);
                    editor.error = Some(format!("{err:#}"));
                    return;
                }
            }
        } else {
            self.game = Some(Game::new(&config));
        }
        self.combat_fx = Default::default();
        self.title_start = 0;
        self.screen = Screen::Playing;
    }

    fn menus(&mut self, k: &mut KeyboardState, ctx_quit: &mut bool) {
        if (self.preview.is_some() || self.story.is_some()) && k.was_pressed(KeyCode::KeyR) {
            let current = self.story.is_some()
                && !self.screen.in_menu()
                && (k.is_down(KeyCode::ShiftLeft) || k.is_down(KeyCode::ShiftRight));
            let index = if current {
                self.game.as_ref().map_or(0, |g| g.stage_index)
            } else {
                0
            };
            k.end_sample();
            self.reload_from(index);
            return;
        }
        if self.has_cover() && self.screen.in_menu() {
            self.cover_input(k, ctx_quit);
            return;
        }
        match self.screen {
            Screen::Chapters { .. } | Screen::Controls => self.home(),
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
                    (MenuInput::Confirm, 1) if self.has_cover() => {
                        self.start_from(self.game.as_ref().unwrap().config.first_stage)
                    }
                    (MenuInput::Confirm, 1) => self.start(),
                    (MenuInput::Confirm, _) => self.home(),
                    _ => {}
                }
            }
            Screen::Over => {
                if MenuInput::confirmed(k) {
                    self.home();
                }
            }
        }
    }

    /// Playfield sprites, interpolated `alpha` of the way to the latest tick.
    fn build_sprites(&mut self, alpha: f32) {
        let fx = self.effects();
        let out = &mut self.sprites;
        out.clear();
        let Some(game) = &self.game else {
            return;
        };
        let art = self.story.as_ref().map(|s| &s.sprites);
        let image = |index, center, half| {
            let frame = art.map_or(index, |a| a.at(index, game.tick.0));
            SpriteInstance::image(center, [half; 2], frame, u32::MAX)
        };
        let lerp =
            |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * alpha, a[1] + (b[1] - a[1]) * alpha];

        for i in 0..game.pickups.position.len() {
            let p = lerp(
                game.pickups.previous_position[i].to_f32(),
                game.pickups.position[i].to_f32(),
            );
            out.push(match art.and_then(|a| a.pickup) {
                Some(index) => image(index, p, 8.0),
                None => SpriteInstance::new(p, [5.0; 2], 0.0, Shape::Diamond, GOLD),
            });
        }
        for e in game.enemies.enemies.iter().filter(|e| e.active()) {
            let p = lerp(e.previous_position.to_f32(), e.position.to_f32());
            let r = e.kind.radius as f32;
            let colour = if e.kind.id == 0 { CYAN } else { ROSE };
            let spin = e.age as f32 * 0.05;
            let flags = if e.hit_flash < 3 { FLAG_FLASH } else { 0 };
            let sprite = match art.and_then(|a| a.enemies.get(&e.kind.name)) {
                Some(&index) => image(index, p, r * 1.6),
                None => SpriteInstance::new(p, [r, r], spin, Shape::Rosette, colour),
            };
            out.push(sprite.with_flags(flags));
        }
        if let Some(boss) = &game.boss {
            let p = lerp(boss.previous_position.to_f32(), boss.position.to_f32());
            let r = boss.def.radius.to_f32() * 1.4;
            let spin = self.time * 0.8;
            out.push(SpriteInstance::new(
                p,
                [r * 1.6, r * 1.6],
                -spin,
                Shape::Ring,
                with_alpha(GOLD, 0.5),
            ));
            out.push(match art.and_then(|a| a.bosses.get(&boss.def.name)) {
                Some(&index) => image(index, p, r * 1.35),
                None => SpriteInstance::new(p, [r, r], spin, Shape::Rosette, GOLD),
            });
        }
        self.combat_fx.draw(out, game, alpha, fx, art);
        for i in 0..game.shots.len() {
            let p = game.shots.positions()[i].to_f32();
            let v = game.shots.velocities()[i].to_f32();
            let size = game.shots.radii()[i].to_f32();
            effects::trail(out, p, v, game.shots.ages()[i], size, fx);
            if let Some(index) = art.and_then(|a| a.shot) {
                let mut shot = image(index, p, size * 3.0);
                shot.rotation = v[0].atan2(-v[1]);
                shot.colour = rgba(255, 255, 255, 175);
                out.push(shot);
                continue;
            }
            out.push(SpriteInstance::new(
                p,
                [2.0 * size, size * 2.0 / 3.0],
                v[1].atan2(v[0]),
                Shape::Shot,
                with_alpha(CYAN, 0.6),
            ));
        }
        let player = &game.player;
        let p = lerp(player.previous_position.to_f32(), player.position.to_f32());
        let blink = player.invulnerable > 0 && (player.invulnerable / 6) % 2 == 0;
        if !blink && game.ending() != Some(Outcome::GameOver) {
            let options = &game.rules.gameplay.player;
            let direction = (player.position.x - player.previous_position.x)
                .raw()
                .signum() as f32;
            let frame = art.and_then(|a| {
                let moving = if direction < 0. {
                    a.left
                } else if direction > 0. {
                    a.right
                } else {
                    None
                };
                a.focused.filter(|_| player.focused).or(moving).or(a.player)
            });
            for offset in game
                .rules
                .gameplay
                .satellites(player.focused, game.score.items)
            {
                let [dx, dy] = offset.to_f32();
                let at = [p[0] + dx, p[1] + dy];
                out.push(match art.and_then(|a| a.option) {
                    Some(index) => image(index, at, 13.),
                    None => SpriteInstance::new(at, [9.; 2], self.time * 2., Shape::Diamond, CYAN),
                });
            }
            let mut body = match frame {
                Some(index) => image(index, p, f32::from(options.size.unwrap_or(64)) * 0.5),
                None => SpriteInstance::new(
                    p,
                    [f32::from(options.size.unwrap_or(28)) * 0.5; 2],
                    0.0,
                    Shape::Diamond,
                    INK,
                ),
            };
            body.rotation = direction * f32::from(options.tilt.unwrap_or(0)).to_radians();
            out.push(body);
            if player.focused || options.show_hitbox == Some(true) {
                let r = game.settings.player.hitbox_radius.to_f32();
                out.push(match art.and_then(|a| a.focus) {
                    Some(index) => image(index, p, r + 7.0),
                    None => SpriteInstance::new(p, [r + 1.0; 2], 0.0, Shape::Hitbox, ROSE),
                });
            }
        }
        // Enemy projectiles last, on top of everything.
        let b = &game.bullets;
        for i in 0..b.len() {
            let p = lerp(
                b.previous_positions()[i].to_f32(),
                b.positions()[i].to_f32(),
            );
            let v = b.velocities()[i].to_f32();
            let r = b.radii()[i].to_f32();
            if let Some(&Some(index)) = art.and_then(|a| a.bullets.get(b.sprites()[i].0 as usize)) {
                out.push(image(index, p, r * 1.65));
                continue;
            }
            let (shape, colour, scale) = match b.sprites()[i] {
                sprites::STAR => (Shape::Diamond, rgba(255, 170, 90, 255), 1.6),
                sprites::PEARL => (Shape::Pearl, rgba(200, 140, 255, 255), 1.6),
                _ => (Shape::Orb, rgba(120, 200, 255, 255), 1.4),
            };
            let half = r * scale;
            out.push(SpriteInstance::new(
                p,
                [half, half],
                v[1].atan2(v[0]),
                shape,
                colour,
            ));
        }
    }

    fn effects(&self) -> danmaku_app::script::Effects {
        self.story
            .as_ref()
            .map(|s| s.campaign.effects)
            .unwrap_or_default()
    }

    fn ui_options(&self) -> danmaku_app::script::UiOptions {
        self.story
            .as_ref()
            .map(|s| s.campaign.ui)
            .unwrap_or_default()
    }

    fn update_layout(&mut self) {
        // Menus always use the wide composition, including after a retry or reload.
        let compact = !self.screen.in_menu() && self.ui_options().sides == Some(false);
        let size = self.layout.playfield_size;
        let width = if compact {
            size[0] * 720.0 / size[1]
        } else {
            1280.0
        };
        self.layout = Layout::centred([width, 720.0], size);
    }

    fn draw_hud(&mut self) {
        let options = self.ui_options();
        let ink = options.ink.unwrap_or(INK);
        let gold = options.accent.unwrap_or(GOLD);
        let rose = options.highlight.unwrap_or(ROSE);
        let Some(game) = &self.game else {
            return;
        };
        let ui = &mut self.ui;
        let [x, y, w, h] = self.layout.playfield_rect;
        if options.hud {
            if options.score {
                ui.text(&group_digits(game.score.points), x + 8.0, 8.0, 3.0, ink);
            }
            if options.lives {
                let lives = if options.numbers {
                    format!("♥ {}", game.lives)
                } else {
                    "♥".repeat(game.lives as usize)
                };
                ui.text_right(&lives, x + w - 8., 8., 3., rose);
            }
            if options.bombs && game.rules.gameplay.bomb_enabled() {
                let bombs = if options.numbers {
                    format!("★ {}", game.rules.bombs)
                } else {
                    "★".repeat(game.rules.bombs as usize)
                };
                ui.text_right(&bombs, x + w - 8., 34., 2., gold);
            }
            if options.abilities && game.dialogue.is_none() {
                let abilities = game.rules.gameplay.abilities();
                for (i, (a, s)) in abilities.iter().zip(&game.rules.abilities).enumerate() {
                    let charges = if options.numbers {
                        format!("◆ {}", s.charges)
                    } else {
                        "◆".repeat(usize::from(s.charges))
                    };
                    let colour = if s.active > 0 {
                        rose
                    } else if s.charges == 0 {
                        options.ink.unwrap_or(DIM)
                    } else {
                        gold
                    };
                    let text = format!("{}  {}  {charges}", a.key().label(), a.name);
                    let row = y + h - 30. - 22. * i as f32;
                    ui.text_right(&text, x + w - 8., row, 1.5, colour);
                }
            }
            if options.items {
                ui.text_centered(
                    &format!("Items {}", game.score.items),
                    x + w * 0.5,
                    36.,
                    1.5,
                    ink,
                );
            }
            if options.graze {
                ui.text(
                    &format!("graze {}", game.rules.grazes),
                    x + 8.,
                    36.,
                    1.5,
                    options.ink.unwrap_or(DIM),
                );
            }
            if options.boss
                && let Some(boss) = &game.boss
            {
                let phase = boss.current_phase();
                let fraction = if phase.survival {
                    boss.time_left() as f32 / phase.timeout.0.max(1) as f32
                } else {
                    boss.health as f32 / phase.health.max(1) as f32
                };
                let width = w - if options.timer { 70. } else { 16. };
                ui.bar(
                    [x + 8., 60., width, 6.],
                    fraction,
                    rgba(40, 30, 60, 200),
                    gold,
                );
                if options.timer {
                    let seconds = boss.time_left().div_ceil(120);
                    ui.text_right(&seconds.to_string(), x + w - 8., 54., 3., ink);
                }
                ui.text(&boss.def.name, x + 8., 72., 2., gold);
                if phase.survival {
                    ui.text("SURVIVE", x + 8., 91., 1.5, rose);
                }
                if options.bonus {
                    let text = if boss.missed {
                        "Bonus lost".to_owned()
                    } else {
                        format!("Bonus {}", group_digits(phase.capture_bonus))
                    };
                    ui.text_right(&text, x + w - 8., 105., 1.5, gold);
                }
                if let Some(name) = &phase.name {
                    ui.text_right(name, x + w - 8., 84., 2., rose);
                }
            }
        }
        if let Some(editor) = &self.preview {
            ui.text("PATTERN LAB", 24.0, 40.0, 3.0, GOLD);
            ui.text("R  reload and restart", 24.0, 100.0, 2.0, INK);
            ui.text("Hold S  half speed", 24.0, 132.0, 2.0, INK);
            ui.text(
                &format!("Live    {}", game.bullets.len()),
                24.0,
                200.0,
                2.0,
                CYAN,
            );
            ui.text(
                &format!("Dropped {}", game.bullets.dropped_spawns()),
                24.0,
                232.0,
                2.0,
                ROSE,
            );
            ui.text(
                &format!("Misses  {}", game.stats.misses),
                24.0,
                264.0,
                2.0,
                INK,
            );
            if let Some(error) = &editor.error {
                ui.text("Reload failed", 24.0, 330.0, 2.0, ROSE);
                let lines = danmaku_app::ui::wrap(error, 1.5, x - 40.0);
                ui.text(&lines.join("\n"), 24.0, 364.0, 1.5, INK);
            }
        }
        if let Some(story) = &self.story {
            if story.show_sides() {
                story.draw_wings(ui, game, self.time);
            }
            if let Some(error) = &story.error {
                ui.text("Reload failed", 24.0, 40.0, 2.0, ROSE);
                let lines =
                    danmaku_app::ui::wrap(error, 1.5, if x > 0. { x - 40. } else { w - 48. });
                ui.text(&lines.join("\n"), 24.0, 76.0, 1.5, INK);
            } else if options.hints
                && game.dialogue.is_some()
                && !story.show_sides()
                && options.sides != Some(false)
            {
                ui.text("Z  reveal / next", 24., 640., 2., gold);
            }
        }
        if options.stage_title
            && let Some(stage) = &game.stage
            && game.tick.0.saturating_sub(self.title_start) < 300
        {
            let cx = x + w * 0.5;
            ui.text_centered(&stage.title, cx, 300.0, 6.0, gold);
            ui.text_centered(&stage.subtitle, cx, 360.0, 2.0, options.ink.unwrap_or(DIM));
        }
        if options.sides == Some(false)
            && let Some(scene) = &game.dialogue
            && let Some(story) = &self.story
        {
            let mut portraits = [None; 2];
            let line = scene.line();
            if options.portraits && !line.speaker.is_empty() {
                let active = usize::from(line.right);
                let frame = |key: &str| story.atlas.frame(key).ok();
                portraits[active] = line.portrait.as_deref().and_then(frame);
                portraits[1 - active] = match scene.listener() {
                    Some(listener) => listener.portrait.as_deref().and_then(frame),
                    None => {
                        let other = if line.right {
                            story.hero.as_ref()
                        } else {
                            game.boss.as_ref().map(|b| &b.def.name)
                        };
                        other
                            .filter(|name| **name != line.speaker)
                            .and_then(|name| story.cast.get(name))
                            .and_then(|key| frame(key))
                    }
                };
            }
            ui.hud_dialogue_with(
                scene,
                self.layout.playfield_rect,
                portraits,
                options.hints,
                options.portrait_layout,
                options.portrait_size.map(f32::from),
            );
            return;
        }
        ui.dialogue_with_atlas(
            game.dialogue.as_ref(),
            self.layout.playfield_rect,
            2.0,
            self.story
                .as_ref()
                .filter(|s| options.portraits && !s.show_sides())
                .map(|s| &s.atlas),
        );
    }

    fn draw_screens(&mut self) {
        let [x, y, w, h] = self.layout.playfield_rect;
        let cx = x + w * 0.5;
        let ui = &mut self.ui;
        if self.screen.in_menu()
            && let Some(story) = &self.story
            && story.has_cover()
        {
            story.cover(ui, self.screen, self.time, self.difficulty);
            return;
        }
        match self.screen {
            Screen::Chapters { .. } | Screen::Controls => {}
            Screen::Title { cursor } => {
                let (title, subtitle) = self
                    .story
                    .as_ref()
                    .map_or(("STARFALL", "a danmaku-engine example"), |s| {
                        (s.title.as_str(), s.subtitle.as_str())
                    });
                if let Some(story) = &self.story
                    && let Some(hero) = &story.hero
                {
                    story.card(ui, hero, [214.0, 530.0], 310.0, CYAN, true);
                    if let Some(rival) = story.cast.keys().rev().find(|k| *k != hero) {
                        story.card(ui, rival, [1066.0, 530.0], 310.0, ROSE, true);
                    }
                }
                let size = (190.0 / title.chars().count().max(1) as f32).min(10.0);
                ui.text_centered(title, 640.0, 140.0, size, GOLD);
                ui.text_centered(subtitle, 640.0, 250.0, 2.0, DIM);
                let items: Vec<String> = ["Easy", "Normal", "Hard", "Lunatic"]
                    .map(String::from)
                    .into();
                ui.menu(&items, cursor, 580.0, 330.0, 3.0);
                ui.text_centered(
                    "arrows move · shift focus · Z shoot · X bomb · esc pause",
                    640.0,
                    640.0,
                    2.0,
                    DIM,
                );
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

    #[cfg(target_arch = "wasm32")]
    fn key_event(&mut self) {
        if let Some(story) = &mut self.story
            && !story.tracks.is_empty()
            && !story.device_attempted
        {
            story.device_attempted = true;
            story.sound.open_device();
        }
    }

    fn prepare_assets(&mut self, renderer: &mut Renderer) {
        if let Some(story) = &mut self.story
            && story.upload
        {
            renderer.set_atlas(&story.atlas.image, &story.atlas.rects);
            renderer.clear_backdrops();
            for (stage, image) in std::mem::take(&mut story.paintings) {
                let handle = renderer.add_backdrop(&image);
                story.backdrops.insert(
                    stage,
                    if stage == 0 {
                        handle
                    } else {
                        handle.scrolling()
                    },
                );
            }
            story.upload = false;
        }
    }

    fn audio_rate(&self) -> Option<u32> {
        self.story.as_ref().map(|s| s.sound.sample_rate())
    }

    fn offline_audio(&mut self, frames: usize) -> Vec<i16> {
        self.story
            .as_mut()
            .map_or_else(|| vec![0; frames * 2], |s| s.sound.render_offline(frames))
    }

    fn update(&mut self, ctx: &mut FrameContext) {
        self.time = ctx.time;
        let mut quit = false;
        self.menus(ctx.keyboard, &mut quit);
        if quit {
            ctx.quit();
        }
        let fx = self.effects();
        if self.screen == Screen::Playing
            && let Some(game) = &mut self.game
        {
            for _ in 0..ctx.ticks {
                if let Some(editor) = &mut self.preview {
                    editor.half_tick = ctx.keyboard.is_down(KeyCode::KeyS) && !editor.half_tick;
                    if editor.half_tick {
                        continue;
                    }
                }
                game.tick(self.bindings.take(ctx.keyboard));
                self.combat_fx.tick(game, fx);
                if game.events.stage_title {
                    self.title_start = game.tick.0;
                }
                if game.outcome.is_some() {
                    self.screen = Screen::Over;
                    break;
                }
            }
        } else {
            ctx.keyboard.end_sample();
        }
        if let (Some(story), Some(game)) = (&mut self.story, &self.game) {
            let cue = if self.screen.in_menu() {
                story.campaign.theme.as_ref()
            } else {
                game.music.as_ref()
            };
            let track = cue.and_then(|key| story.tracks.get(key)).copied();
            #[cfg(not(target_arch = "wasm32"))]
            if track.is_some() && !ctx.recording && !story.device_attempted {
                story.device_attempted = true;
                story.sound.open_device();
            }
            story.sound.update(
                track,
                (!self.screen.in_menu()).then_some(game.tick.0),
                self.screen == Screen::Playing,
                matches!(self.screen, Screen::Paused { .. }),
            );
        }
    }

    fn draw(&mut self, ctx: &FrameContext) -> FrameDesc<'_> {
        let alpha = if self.screen == Screen::Playing {
            ctx.alpha
        } else {
            1.0
        };
        let alpha = match &self.preview {
            Some(editor)
                if self.screen == Screen::Playing && ctx.keyboard.is_down(KeyCode::KeyS) =>
            {
                (alpha + u8::from(editor.half_tick) as f32) * 0.5
            }
            _ => alpha,
        };
        self.update_layout();
        self.build_sprites(alpha);
        self.ui.clear();
        if !self.screen.in_menu() {
            self.draw_hud();
        }
        self.draw_screens();
        let in_game = self.game.is_some() && !self.screen.in_menu();
        let slot = if in_game {
            self.game.as_ref().unwrap().stage_index + 1
        } else {
            0
        };
        let backdrop = self
            .story
            .as_ref()
            .and_then(|s| s.backdrops.get(&slot))
            .copied();
        FrameDesc {
            canvas_size: self.layout.canvas,
            playfield_rect: if in_game {
                self.layout.playfield_rect
            } else {
                self.layout.full_rect()
            },
            playfield_size: if in_game {
                self.layout.playfield_size
            } else {
                self.layout.canvas
            },
            time: if in_game && backdrop.is_some() {
                self.game.as_ref().unwrap().tick.0 as f32 / 120.0
            } else {
                ctx.time
            },
            // The procedural sea turns to marbled ink during named attacks.
            background_shift: if !in_game {
                0.0
            } else {
                self.game
                    .as_ref()
                    .and_then(|g| g.boss.as_ref())
                    .filter(|b| b.current_phase().name.is_some())
                    .map_or(0.0, |_| if backdrop.is_some() { 0.2 } else { 0.6 })
            },
            panel_colour: [0.02, 0.02, 0.05],
            backdrop,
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
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(result) = builder::command() {
        return result;
    }
    // A packaged game always opens straight into itself.
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::args_os().len() == 1 && !story::embedded::CUSTOM && tui::launch()? {
        return Ok(());
    }
    let mut shell = ShellOptions::default();
    shell.window.title = "Starfall".into();
    let mut chapter = None;
    let mut selected = None;
    let mut start = false;
    let mut story = false;
    #[cfg(not(target_arch = "wasm32"))]
    let mut new_game = None;
    #[cfg(not(target_arch = "wasm32"))]
    let mut simple = false;
    let mut script = None;
    let mut output = None;
    let mut pattern = None;
    let mut check = false;
    danmaku_app::parse_command_line(&mut shell, |arg, value| {
        Ok(match arg {
            #[cfg(not(target_arch = "wasm32"))]
            "--simple" => {
                simple = true;
                true
            }
            #[cfg(not(target_arch = "wasm32"))]
            "new" | "--new" => {
                new_game = Some(value()?);
                true
            }
            #[cfg(not(target_arch = "wasm32"))]
            "run" | "check" | "--game" => {
                anyhow::ensure!(script.is_none(), "choose one game");
                script = Some(builder::entry(&value()?)?);
                check = arg == "check";
                true
            }
            "--story" | "--check-embedded" => {
                check = arg == "--check-embedded";
                story = true;
                true
            }
            "--script" | "--check-script" => {
                anyhow::ensure!(script.is_none(), "choose one script");
                script = Some(value()?);
                check = arg == "--check-script";
                true
            }
            "--export" => {
                output = Some(value()?);
                true
            }
            "--pattern" | "--check-pattern" => {
                anyhow::ensure!(pattern.is_none(), "choose one pattern file");
                pattern = Some(value()?);
                check = arg == "--check-pattern";
                true
            }
            "--stage" => {
                let n = value()?
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| anyhow::anyhow!("--stage needs a positive stage number"))?;
                chapter = Some(n);
                start = true;
                true
            }
            "--difficulty" => {
                let name = value()?;
                selected = Some(
                    Difficulty::from_name(&name.to_ascii_lowercase())
                        .ok_or_else(|| anyhow::anyhow!("expected easy, normal, hard or lunatic"))?,
                );
                true
            }
            "--play" => {
                start = true;
                true
            }
            // Starfall, as when no arguments are given outside a terminal.
            "demo" => true,
            _ => false,
        })
    })?;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = new_game {
        anyhow::ensure!(
            !story && script.is_none() && pattern.is_none() && output.is_none(),
            "use --new on its own"
        );
        anyhow::ensure!(chapter.is_none(), "use --stage with run");
        return story::create(&dir, simple);
    }
    #[cfg(not(target_arch = "wasm32"))]
    anyhow::ensure!(!simple, "use --simple with new <folder>");
    let packaged = story::embedded::CUSTOM && !story && script.is_none() && pattern.is_none();
    story |= packaged;
    anyhow::ensure!(
        chapter.is_none() || story || script.is_some(),
        "use --stage with a campaign"
    );
    let mut game = Starfall::new();
    anyhow::ensure!(!story || script.is_none(), "choose --story or --script");
    anyhow::ensure!(
        output.is_none() || script.is_some(),
        "--export needs --script"
    );
    game.recording = shell.record.is_some();
    game.difficulty = selected.unwrap_or_default();
    game.home();
    if story || script.is_some() {
        anyhow::ensure!(pattern.is_none(), "choose either a script or a pattern");
        let (assets, run) = story::Story::load(
            script,
            &RunConfig {
                first_stage: chapter.unwrap_or(1) - 1,
                difficulty: game.difficulty,
                ..Default::default()
            },
            output.as_deref(),
            game.recording,
        )?;
        anyhow::ensure!(
            chapter.is_none_or(|n| n <= run.stage_count()),
            "this game has {} stage(s)",
            run.stage_count()
        );
        if check || output.is_some() {
            println!(
                "Validated {} stage(s), {} portraits, {} tracks",
                run.stage_count(),
                assets.portrait_count,
                assets.tracks.len()
            );
            return Ok(());
        }
        shell.window.title = assets.title.clone();
        game.difficulty = selected.unwrap_or(assets.campaign.default_difficulty);
        game.story = Some(assets);
        if game.difficulty == run.config.difficulty {
            game.game = Some(run);
        } else {
            game.start_from(run.stage_index);
        }
        if start || (!packaged && !game.has_cover()) {
            game.screen = Screen::Playing;
        } else {
            game.home();
        }
    } else if let Some(path) = pattern {
        let mut editor = preview::Preview {
            path,
            campaign: start,
            error: None,
            half_tick: false,
        };
        if check {
            editor.load(game.difficulty)?;
            return Ok(());
        }
        game.game = Some(editor.start(game.difficulty)?);
        game.preview = Some(editor);
        game.screen = Screen::Playing;
    } else if start {
        game.start();
    }
    danmaku_app::run(shell, game)
}

fn log_error(e: &anyhow::Error) {
    eprintln!("danmaku: {e:#}");
}

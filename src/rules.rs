//! Starfall's simulation: its rules (a bomb, grazing for points) and its
//! content (patterns, two enemy kinds, one stage with a two-phase boss).

use danmaku_app::danmaku_game::boss::{BossDef, BossPhase, Movement};
use danmaku_app::danmaku_game::danmaku::{BulletId, BulletTemplate, Layer, SpriteId};
use danmaku_app::danmaku_game::engine_core::{
    Angle, DurationTicks, Fixed, StateHasher, TICK_RATE, Vec2Fx,
};
use danmaku_app::danmaku_game::pattern::{PatternLibrary, Shot};
use danmaku_app::danmaku_game::stage::{BossFn, StageDef, StageEvent, StageFn, WaveContext};
use danmaku_app::danmaku_game::{
    Difficulty, EnemySpec, EnemyType, GameRules, InputFrame, Run, RunConfig, Settings, World,
};
use danmaku_app::script::{Event, Gameplay};

/// One run of Starfall.
pub type Game = Run<Starfall>;

/// The bomb key.
pub const BOMB: InputFrame = InputFrame::ACTION_1;
/// Bombs at the start of each life.
pub const BOMBS_PER_LIFE: u32 = 3;
/// Points for each projectile that brushes past the player.
const GRAZE_POINTS: u64 = 50;

/// Projectile looks (the app maps them to shapes and colours).
pub mod sprites {
    use super::SpriteId;
    pub const STAR: SpriteId = SpriteId(0);
    pub const ORB: SpriteId = SpriteId(1);
    pub const PEARL: SpriteId = SpriteId(2);
    pub const SHOT: SpriteId = SpriteId(3);
}

pub static DRONE: EnemyType = EnemyType {
    id: 0,
    name: "drone",
    health: 20,
    radius: 14,
    score: 500,
    drops: 1,
};
pub static WARDEN: EnemyType = EnemyType {
    id: 1,
    name: "warden",
    health: 140,
    radius: 22,
    score: 4000,
    drops: 4,
};

#[derive(Clone, Debug)]
pub struct Starfall {
    pub gameplay: Gameplay,
    bombs_used: u32,
    pub bombs: u32,
    pub grazes: u32,
    /// A bomb went off this tick (for presentation).
    pub bombed: bool,
}

impl Starfall {
    pub fn configure(&mut self, gameplay: Gameplay) {
        self.gameplay = gameplay;
        self.bombs = self.bombs_per_life();
    }

    fn bombs_per_life(&self) -> u32 {
        self.gameplay
            .player
            .bombs
            .map(u32::from)
            .unwrap_or(BOMBS_PER_LIFE)
    }
}

impl GameRules for Starfall {
    fn settings() -> &'static Settings {
        &Settings::DEFAULT
    }

    fn library(difficulty: Difficulty) -> PatternLibrary {
        // Harder difficulties add projectiles.
        let more = difficulty.index() as u32;
        let mut lib = PatternLibrary::with_sprite_count(4);
        lib.add("drone.aim", move |p| {
            p.fan(
                3 + more,
                Angle::degrees(30),
                shot(sprites::ORB).speed(170).aimed(),
            );
            p.wait_seconds(3, 2);
        });
        lib.add("warden.spiral", move |p| {
            p.repeat(24, |p, i| {
                let angle = Angle::degrees(i as i64 * 17);
                p.ring(5 + more, shot(sprites::STAR).speed(130).angle(angle));
                p.wait_ticks(8);
            });
            p.wait_seconds(1, 1);
        });
        lib.add("nova.bloom", move |p| {
            p.parallel(|t| {
                t.track(|p| {
                    p.repeat(6, |p, i| {
                        let turn = if i % 2 == 0 { 40 } else { -40 };
                        p.ring(18 + 4 * more, shot(sprites::STAR).speed(120).curve(turn));
                        p.wait_seconds(1, 2);
                    });
                });
                t.track(|p| {
                    p.repeat(3, |p, _| {
                        p.fan(
                            5,
                            Angle::degrees(40),
                            shot(sprites::PEARL).speed(220).aimed(),
                        );
                        p.wait_seconds(1, 1);
                    });
                });
            });
        });
        lib.add("nova.starfall", move |p| {
            p.repeat(20, |p, _| {
                p.single(
                    shot(sprites::ORB)
                        .from_random_top()
                        .angle(Angle::DOWN)
                        .speed(90)
                        .accelerate(60),
                );
                p.wait_ticks(6 - more.min(3));
            });
            p.square(4 + more, 40, shot(sprites::PEARL).speed(80).curve(30));
        });
        lib
    }

    fn campaign() -> &'static [StageFn] {
        &[stage]
    }

    fn bosses() -> &'static [BossFn] {
        &[nova]
    }

    fn practice_target(lib: &PatternLibrary, pattern: &str, endless: bool) -> BossDef {
        let mut boss = nova(lib, Difficulty::Normal);
        boss.phases.truncate(1);
        boss.phases[0].pattern = lib.id(pattern).expect("a known pattern");
        boss.repeat = endless || pattern == crate::preview::SLOT;
        if pattern == crate::preview::SLOT {
            boss.phases[0].movement = Movement::Still;
        }
        boss
    }

    fn new(_config: &RunConfig) -> Self {
        Starfall {
            gameplay: Gameplay::default(),
            bombs_used: 0,
            bombs: BOMBS_PER_LIFE,
            grazes: 0,
            bombed: false,
        }
    }

    fn begin_tick(&mut self) {
        self.bombed = false;
    }

    /// The bomb clears the screen, turning every projectile into an item,
    /// and protects the player for a moment.
    fn actions(&mut self, world: &mut World, pressed: InputFrame) {
        if pressed.contains(BOMB) && self.bombs > 0 && world.ending().is_none() {
            self.bombs -= 1;
            self.bombed = true;
            self.bombs_used += 1;
            if self.gameplay.player.bomb_clear.unwrap_or(true) {
                world.cancel_bullets_into_items();
            }
            let ticks = self
                .gameplay
                .player
                .bomb_ticks
                .map(u32::from)
                .unwrap_or(TICK_RATE);
            world.player.invulnerable = world.player.invulnerable.max(ticks);
            self.gameplay
                .react(Event::Bomb, self.bombs_used, world, &mut self.bombs);
        }
    }

    /// Three straight shots, narrower while focused.
    fn fire(&mut self, world: &mut World, input: InputFrame) {
        if self.gameplay.fire(world, input, sprites::SHOT) {
            return;
        }
        let template = BulletTemplate::new(Fixed::from_int(6), Layer(0), sprites::SHOT);
        let speed = Fixed::from_ratio(1500, TICK_RATE as i32);
        let spread = if input.contains(InputFrame::FOCUS) {
            3
        } else {
            10
        };
        for k in [-1i64, 0, 1] {
            let at = world.player.position + Vec2Fx::from_ints(k as i32 * 10, -16);
            let angle = Angle::UP + Angle::degrees(k * spread);
            world.shots.queue(template.spawn(at, angle, speed));
        }
    }

    fn grazes(&mut self, world: &mut World, near: &[BulletId]) {
        // Each projectile counts once: mark it.
        const GRAZED: u8 = 1;
        for &id in near {
            let Some(i) = world.bullets.index_of(id) else {
                continue;
            };
            if world.bullets.marks()[i] & GRAZED == 0 {
                world.bullets.add_marks(i, GRAZED);
                self.grazes += 1;
                world.score.points += self
                    .gameplay
                    .player
                    .graze_points
                    .map(u64::from)
                    .unwrap_or(GRAZE_POINTS);
                self.gameplay
                    .react(Event::Graze, self.grazes, world, &mut self.bombs);
            }
        }
    }

    fn on_miss(&mut self, world: &mut World) {
        self.bombs = self.bombs_per_life();
        if world.ending().is_none() {
            self.gameplay
                .react(Event::Miss, world.stats.misses, world, &mut self.bombs);
        }
    }

    fn hash_into(&self, h: &mut StateHasher) {
        h.write_u32(self.bombs);
        h.write_u32(self.grazes);
        h.write_u32(self.bombs_used);
    }
}

/// An enemy projectile (everything shares one layer).
fn shot(sprite: SpriteId) -> Shot {
    Shot::new(Layer(1)).sprite(sprite).radius(6)
}

fn stage() -> StageDef {
    StageDef {
        title: "Starfall".into(),
        subtitle: "an example stage".into(),
        timeline: vec![
            (0, StageEvent::Title),
            (120, StageEvent::Wave(drones_left)),
            (360, StageEvent::Wave(drones_right)),
            (360, StageEvent::Wave(warden)),
            (0, StageEvent::WaitUntilClear),
            (120, StageEvent::Boss(nova)),
            (0, StageEvent::End),
        ],
    }
}

fn drones_left(w: &mut WaveContext) {
    let aim = w.pattern("drone.aim");
    for i in 0..5 {
        w.spawn(
            EnemySpec::new(&DRONE, -20, 120 + i * 40)
                .move_to(200 + i * 60, 200 + i * 20, 90)
                .wait(180)
                .drift(-120, -60)
                .fires(aim, 60)
                .delayed(i as u32 * 20),
        );
    }
}

fn drones_right(w: &mut WaveContext) {
    let aim = w.pattern("drone.aim");
    for i in 0..5 {
        w.spawn(
            EnemySpec::new(&DRONE, 740, 120 + i * 40)
                .move_to(520 - i * 60, 200 + i * 20, 90)
                .wait(180)
                .drift(120, -60)
                .fires(aim, 60)
                .delayed(i as u32 * 20),
        );
    }
}

fn warden(w: &mut WaveContext) {
    let spiral = w.pattern("warden.spiral");
    w.spawn(
        EnemySpec::new(&WARDEN, 360, -30)
            .move_to(360, 220, 120)
            .wait(600)
            .drift(0, -80)
            .fires(spiral, 30),
    );
}

fn nova(lib: &PatternLibrary, _: Difficulty) -> BossDef {
    let phase = |name, health, seconds, pattern: &str, movement| BossPhase {
        name,
        health,
        timeout: DurationTicks::seconds(seconds),
        pattern: lib.id(pattern).expect("pattern exists"),
        movement,
        capture_bonus: 50_000,
    };
    BossDef {
        name: "Nova".into(),
        title: "the falling star".into(),
        home: Vec2Fx::from_ints(360, 220),
        radius: Fixed::from_int(32),
        phases: vec![
            phase(
                None,
                900,
                30,
                "nova.bloom",
                Movement::Sway {
                    amplitude: 120,
                    period: 480,
                },
            ),
            phase(
                Some("Starfall".into()),
                1100,
                40,
                "nova.starfall",
                Movement::Wander { interval: 240 },
            ),
        ],
        repeat: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danmaku_app::danmaku_game::Outcome;

    #[test]
    fn a_shooting_player_reaches_the_boss_and_runs_are_deterministic() {
        let config = RunConfig {
            invincible: true,
            ..RunConfig::default()
        };
        let play = || {
            let mut game = Game::new(&config);
            let mut saw_boss = false;
            for t in 0..120 * 150 {
                // Sweep left and right under the enemies.
                let side = if (t / 240) % 2 == 0 {
                    InputFrame::LEFT
                } else {
                    InputFrame::RIGHT
                };
                game.tick(InputFrame::SHOOT | side);
                saw_boss |= game.boss.is_some();
                if game.outcome.is_some() {
                    break;
                }
            }
            (saw_boss, game.outcome, game.state_hash())
        };
        let (saw_boss, outcome, hash) = play();
        assert!(saw_boss);
        assert_eq!(outcome, Some(Outcome::StageClear));
        assert_eq!(play().2, hash);
    }

    #[test]
    fn bombs_clear_the_screen() {
        let mut game = Game::new(&RunConfig::default());
        while game.bullets.is_empty() {
            game.tick(InputFrame::NONE);
        }
        game.tick(BOMB);
        assert!(game.bullets.is_empty());
        assert_eq!(game.rules.bombs, BOMBS_PER_LIFE - 1);
    }
}

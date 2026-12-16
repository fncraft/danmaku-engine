//! Presentation-only effects, sampled once per simulation tick so fast
//! forward and dropped frames don't swallow short-lived combat events.
use crate::{
    CYAN, GOLD, INK, ROSE, Shape, SpriteInstance, rules::Game, story::Sprites, with_alpha,
};
use danmaku_app::danmaku_game::boss::{BossState, TELEGRAPH_TICKS};
use danmaku_app::script::{AbilityEffect, AttackEffect, BombEffect, Effects};
use std::f32::consts::TAU;

type Point = [f32; 2];

struct Burst {
    origin: Point,
    start: u64,
    duration: u16,
    kind: &'static str,
}

#[derive(Default)]
pub struct CombatFx {
    sparks: Vec<Burst>,
    bomb: Option<Burst>,
    phase: Option<Burst>,
}

impl CombatFx {
    pub fn tick(&mut self, game: &Game, fx: Effects) {
        let start = game.tick.0;
        let alive = |b: &Burst| start.saturating_sub(b.start) < u64::from(b.duration);
        self.sparks.retain(alive);
        self.bomb = self.bomb.take().filter(alive);
        self.phase = self.phase.take().filter(alive);
        if game.rules.bombed && fx.bomb != BombEffect::None {
            self.bomb = Some(Burst {
                origin: game.player.position.to_f32(),
                start,
                duration: fx.duration,
                kind: "bomb",
            });
        }
        if fx.phases
            && (game.events.boss_phase_ended.is_some() || game.events.boss_defeated)
            && let Some(boss) = &game.boss
        {
            self.phase = Some(Burst {
                origin: boss.position.to_f32(),
                start,
                duration: 72,
                kind: "phase",
            });
        }
        for (enabled, kind, points, duration) in [
            (fx.defeats, "defeat", &game.events.defeats, 42),
            (fx.impacts, "impact", &game.events.impacts, 15),
        ] {
            if enabled {
                for point in points.iter().take(96 - self.sparks.len()) {
                    self.sparks.push(Burst {
                        origin: point.to_f32(),
                        start,
                        duration,
                        kind,
                    });
                }
            }
        }
    }

    pub fn draw(
        &self,
        out: &mut Vec<SpriteInstance>,
        game: &Game,
        alpha: f32,
        fx: Effects,
        art: Option<&Sprites>,
    ) {
        let tick = game.tick.0;
        if fx.phases
            && let Some(boss) = &game.boss
            && boss.state == BossState::Telegraph
        {
            let t = (boss.state_ticks as f32 + alpha) / TELEGRAPH_TICKS as f32;
            let center = boss.position.to_f32();
            let radius = boss.def.radius.to_f32() * 2. + 140. * (1. - t).powi(2);
            let tint = if boss.current_phase().survival {
                ROSE
            } else {
                GOLD
            };
            for i in 0..24 {
                let angle = TAU * i as f32 / 24. + t;
                let size = if i % 3 == 0 { 10. } else { 5. };
                out.push(SpriteInstance::new(
                    radial(center, angle, radius),
                    [size, 3.],
                    angle,
                    Shape::Diamond,
                    with_alpha(tint, (t * 6.).min(1.)),
                ));
            }
        }
        let player = &game.player;
        let [px, py] = player.position.to_f32();
        let [qx, qy] = player.previous_position.to_f32();
        let centre = [qx + (px - qx) * alpha, qy + (py - qy) * alpha];
        let abilities = game.rules.gameplay.abilities();
        for (a, s) in abilities.iter().zip(&game.rules.abilities) {
            if s.active > 0 && a.effect() == AbilityEffect::Halo {
                let left = (s.active as f32 - alpha).max(0.) / a.duration().max(1) as f32;
                halo(
                    out,
                    centre,
                    tick as f32 + alpha,
                    left,
                    fx.attack_colour.unwrap_or(GOLD),
                );
            }
        }
        for b in self.bomb.iter().chain(&self.phase).chain(&self.sparks) {
            let t =
                (tick.saturating_sub(b.start) as f32 + alpha.min(0.999)) / f32::from(b.duration);
            if t >= 1. {
                continue;
            }
            let ease = 1. - (1. - t).powi(3);
            let (radius, count, colour) = match b.kind {
                "impact" => (24., 5, fx.attack_colour.unwrap_or(CYAN)),
                "defeat" => (78., 14, GOLD),
                "phase" => (290., 36, ROSE),
                _ => (540., 48, fx.bomb_colour.unwrap_or(CYAN)),
            };
            if let Some(frame) = art.and_then(|a| a.effect_frame(b.kind, t)) {
                let half = radius * (0.25 + 0.75 * ease);
                out.push(SpriteInstance::image(
                    b.origin,
                    [half; 2],
                    frame,
                    with_alpha(u32::MAX, (1. - t) * 2.),
                ));
                continue;
            }
            if b.kind == "bomb" {
                bomb(out, b.origin, t, fx.bomb, colour);
            } else {
                let r = radius * ease;
                out.push(SpriteInstance::new(
                    b.origin,
                    [r; 2],
                    0.,
                    Shape::Ring,
                    with_alpha(colour, 0.55 * (1. - t)),
                ));
                let seed = b.start as f32 * 0.37 + b.origin[0];
                for i in 0..count {
                    let a = seed + TAU * i as f32 / count as f32;
                    let p = radial(b.origin, a, r * (0.6 + 0.13 * (i % 5) as f32));
                    let size = (radius * 0.18).min(16.) * (1. - t);
                    out.push(SpriteInstance::new(
                        p,
                        [size, size * 0.3],
                        a,
                        Shape::Diamond,
                        with_alpha(if i % 2 == 0 { INK } else { colour }, 1. - t),
                    ));
                }
            }
        }
    }
}

/// A crown of light around the player while an ability lasts. `left`
/// runs from 1 down to 0 and fades the halo out at the end.
fn halo(out: &mut Vec<SpriteInstance>, centre: Point, time: f32, left: f32, colour: u32) {
    let fade = (left * 5.).min(1.);
    let radius = 44. + 4. * (time * 0.12).sin();
    out.push(SpriteInstance::new(
        centre,
        [radius; 2],
        0.,
        Shape::Ring,
        with_alpha(colour, 0.5 * fade),
    ));
    for i in 0..8 {
        let angle = TAU * i as f32 / 8. + time * 0.03;
        out.push(SpriteInstance::new(
            radial(centre, angle, radius),
            [7., 3.],
            angle,
            Shape::Diamond,
            with_alpha(INK, 0.85 * fade),
        ));
    }
}

fn radial([x, y]: Point, angle: f32, radius: f32) -> Point {
    [x + radius * angle.cos(), y + radius * angle.sin()]
}

fn bomb(out: &mut Vec<SpriteInstance>, origin: Point, t: f32, style: BombEffect, colour: u32) {
    let fade = (1. - t).sqrt();
    let spread = 1. - (1. - t).powi(2);
    // Offset waves create a travelling front without a full-screen flash.
    for lag in [0., 0.12, 0.24] {
        let u = (t - lag) / (1. - lag);
        if u <= 0. {
            continue;
        }
        let r = 1040. * u;
        out.push(SpriteInstance::new(
            origin,
            [r; 2],
            0.,
            Shape::Ring,
            with_alpha(colour, 0.23 * (1. - u)),
        ));
    }
    match style {
        BombEffect::Lotus => {
            for layer in [-1., 1.] {
                for i in 0..12 {
                    let a = TAU * i as f32 / 12. + layer * (t + 0.15);
                    let r = (190. + layer * 62.) * spread;
                    let p = radial(origin, a, r);
                    out.push(SpriteInstance::new(
                        p,
                        [r * 0.9, r * 0.2],
                        a,
                        Shape::Diamond,
                        with_alpha(colour, 0.32 * fade),
                    ));
                    out.push(SpriteInstance::new(
                        radial(origin, a, r * 1.82),
                        [12. * fade, 5. * fade],
                        a,
                        Shape::Diamond,
                        with_alpha(GOLD, fade),
                    ));
                }
            }
        }
        BombEffect::Nova => {
            for i in 0..54 {
                let a = i as f32 * TAU / 54.;
                let r = (260. + (i % 7) as f32 * 85.) * spread;
                let p = radial(origin, a, r);
                out.push(SpriteInstance::new(
                    p,
                    [55. * fade, 3.],
                    a,
                    Shape::Shot,
                    with_alpha(if i % 3 == 0 { GOLD } else { colour }, fade),
                ));
            }
        }
        BombEffect::Pillars => {
            for i in -5i32..=5 {
                let u = (t - i.abs() as f32 * 0.055).max(0.);
                let strength = (u * 6.).min(1.) * fade;
                let x = origin[0] + i as f32 * 99.;
                for (width, tint, opacity) in [(45., colour, 0.22), (6., INK, 0.6)] {
                    out.push(SpriteInstance::new(
                        [x, 480.],
                        [width * strength, 480.],
                        0.,
                        Shape::Rect,
                        with_alpha(tint, opacity * strength),
                    ));
                }
            }
        }
        BombEffect::None => {}
    }
}

pub fn trail(
    out: &mut Vec<SpriteInstance>,
    p: Point,
    velocity: Point,
    age: u32,
    radius: f32,
    fx: Effects,
) {
    if fx.attack == AttackEffect::None {
        return;
    }
    let [vx, vy] = velocity;
    let angle = vy.atan2(vx);
    let tint = fx.attack_colour.unwrap_or(CYAN);
    let n = age.min(6) as f32;
    if n == 0. {
        return;
    }
    let length = vx.hypot(vy) * n;
    let center = [p[0] - vx * n * 0.5, p[1] - vy * n * 0.5];
    out.push(SpriteInstance::new(
        center,
        [length * 0.5, radius * 0.5],
        angle,
        Shape::Shot,
        with_alpha(tint, 0.28),
    ));
    if fx.attack == AttackEffect::Ribbon {
        for i in 1..=age.min(6) {
            let t = i as f32;
            let drift = (t * 1.1 - age as f32 * 0.24).sin() * radius;
            let at = [
                p[0] - vx * t - drift * angle.sin(),
                p[1] - vy * t + drift * angle.cos(),
            ];
            let size = (7. - t) * 0.7;
            out.push(SpriteInstance::new(
                at,
                [size; 2],
                angle,
                Shape::Diamond,
                with_alpha(tint, 0.65 - t * 0.08),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        RunConfig,
        rules::{BOMB, sprites},
    };
    use danmaku_app::danmaku_game::{
        InputFrame,
        danmaku::{BulletTemplate, Layer},
        engine_core::{Angle, Fixed},
    };

    #[test]
    fn automatic_and_manual_bombs_draw_and_expire_without_mutating_the_run() {
        for auto in [false, true] {
            let mut game = Game::new(&RunConfig::default());
            game.rules.gameplay.player.auto_bomb = Some(auto);
            let at = game.player.position;
            if auto {
                let bullet = BulletTemplate::new(Fixed::from_int(6), Layer(1), sprites::ORB);
                game.bullets.queue(bullet.spawn(at, Angle::UP, Fixed::ZERO));
            }
            game.tick(if auto { InputFrame::NONE } else { BOMB });
            assert!(game.rules.bombed);
            let before = game.state_hash();
            for bomb in [
                BombEffect::None,
                BombEffect::Lotus,
                BombEffect::Nova,
                BombEffect::Pillars,
            ] {
                let fx = Effects {
                    bomb,
                    duration: 12,
                    ..Default::default()
                };
                let mut events = CombatFx::default();
                events.tick(&game, fx);
                let mut out = vec![];
                events.draw(&mut out, &game, 0.5, fx, None);
                assert_eq!(out.is_empty(), bomb == BombEffect::None);
                assert_eq!(before, game.state_hash());
            }
            let mut events = CombatFx::default();
            let fx = Effects {
                duration: 12,
                ..Default::default()
            };
            events.tick(&game, fx);
            for _ in 0..12 {
                game.tick(InputFrame::NONE);
                events.tick(&game, fx);
            }
            assert!(events.bomb.is_none());
        }
    }

    #[test]
    fn impact_budget_and_trails_are_bounded() {
        let mut game = Game::new(&RunConfig::default());
        let mut events = CombatFx::default();
        game.events.impacts = vec![game.player.position; 1000];
        events.tick(&game, Effects::default());
        assert_eq!(events.sparks.len(), 96);
        for (attack, n) in [
            (AttackEffect::None, 0),
            (AttackEffect::Comet, 1),
            (AttackEffect::Ribbon, 7),
        ] {
            let mut out = vec![];
            trail(
                &mut out,
                [20., 10.],
                [0., -5.],
                100,
                4.,
                Effects {
                    attack,
                    ..Default::default()
                },
            );
            assert_eq!(out.len(), n);
        }
    }
}

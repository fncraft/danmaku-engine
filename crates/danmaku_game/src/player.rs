//! The player character's movement and state.

use crate::input::InputFrame;
use crate::settings::Settings;
use engine_core::{Fixed, StateHasher, Vec2Fx};

/// 1/√2 in Q16.16, used to keep diagonal movement at the same speed.
const INV_SQRT2: Fixed = Fixed::from_raw(46341);

#[derive(Clone, Debug)]
pub struct Player {
    pub position: Vec2Fx,
    /// Position at the start of the current tick (swept collision, interpolation).
    pub previous_position: Vec2Fx,
    pub focused: bool,
    /// Ticks of remaining invulnerability.
    pub invulnerable: u32,
    /// Ticks until the next shot may be fired.
    pub shot_cooldown: u32,
}

impl Player {
    pub fn new(settings: &Settings) -> Self {
        let spawn = settings.player.spawn;
        Player {
            position: spawn,
            previous_position: spawn,
            focused: false,
            invulnerable: 0,
            shot_cooldown: 0,
        }
    }

    /// Back to the spawn point (after a miss).
    pub fn respawn(&mut self, settings: &Settings) {
        let spawn = settings.player.spawn;
        self.position = spawn;
        self.previous_position = spawn;
    }

    /// Move for one tick: 8 directions, slower while focused, diagonals
    /// normalised, clamped inside the playfield.
    pub fn update(&mut self, input: InputFrame, settings: &Settings) {
        self.previous_position = self.position;
        self.focused = input.contains(InputFrame::FOCUS);
        self.invulnerable = self.invulnerable.saturating_sub(1);
        self.shot_cooldown = self.shot_cooldown.saturating_sub(1);

        let axis = |neg: InputFrame, pos: InputFrame| -> i32 {
            input.contains(pos) as i32 - input.contains(neg) as i32
        };
        let dx = axis(InputFrame::LEFT, InputFrame::RIGHT);
        let dy = axis(InputFrame::UP, InputFrame::DOWN);
        if dx == 0 && dy == 0 {
            return;
        }

        let p = &settings.player;
        let mut speed = if self.focused {
            p.focused_speed
        } else {
            p.speed
        };
        if dx != 0 && dy != 0 {
            speed *= INV_SQRT2;
        }
        self.position += Vec2Fx::new(speed * dx, speed * dy);

        let size = settings.playfield;
        self.position.x = self.position.x.clamp(p.margin, size.x - p.margin);
        self.position.y = self.position.y.clamp(p.margin, size.y - p.margin);
    }

    pub fn hash_into(&self, h: &mut StateHasher) {
        for v in [
            self.position.x,
            self.position.y,
            self.previous_position.x,
            self.previous_position.y,
        ] {
            h.write_i32(v.raw());
        }
        h.write_u8(self.focused as u8);
        h.write_u32(self.invulnerable);
        h.write_u32(self.shot_cooldown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_core::TICK_RATE;

    const S: Settings = Settings::DEFAULT;

    #[test]
    fn moves_at_planned_speed() {
        let mut p = Player::new(&S);
        let start = p.position;
        for _ in 0..TICK_RATE {
            p.update(InputFrame::UP, &S);
        }
        // 340 units in one second (minus fixed-point flooring).
        let travelled = (start.y - p.position.y).to_f32();
        assert!((travelled - 340.0).abs() < 0.01, "{travelled}");
    }

    #[test]
    fn diagonal_is_not_faster() {
        let mut p = Player::new(&S);
        p.position = Vec2Fx::from_ints(360, 480);
        let start = p.position;
        for _ in 0..60 {
            p.update(InputFrame::UP | InputFrame::LEFT, &S);
        }
        let d = (p.position - start).length().to_f32();
        assert!((d - 170.0).abs() < 0.05, "{d}");
    }

    #[test]
    fn stays_inside_playfield() {
        let mut p = Player::new(&S);
        for _ in 0..1000 {
            p.update(InputFrame::DOWN | InputFrame::RIGHT, &S);
        }
        let m = S.player.margin;
        assert_eq!(p.position, S.playfield - Vec2Fx::new(m, m));
    }
}

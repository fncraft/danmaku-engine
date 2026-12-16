//! Score items: dropped by defeated enemies, by bullet cancels at the end
//! of a boss phase, and by whatever else the game's rules decide (grazes,
//! for example). Each item carries its own score value.
//!
//! Items pop upward, then home in on the player and are collected on
//! contact. A fixed capacity keeps steady-state simulation allocation-free.

use engine_core::{Fixed, StateHasher, Vec2Fx};

const CAPACITY: usize = 2048;
/// Ticks before an item starts homing.
const FLOAT_TICKS: u32 = 18;
const HOMING_SPEED: Fixed = Fixed::from_int(9);
const COLLECT_RADIUS: Fixed = Fixed::from_int(24);

#[derive(Clone, Debug, Default)]
pub struct PickupWorld {
    pub position: Vec<Vec2Fx>,
    pub previous_position: Vec<Vec2Fx>,
    velocity: Vec<Vec2Fx>,
    age: Vec<u32>,
    value: Vec<u32>,
}

impl PickupWorld {
    pub fn new() -> Self {
        PickupWorld {
            position: Vec::with_capacity(CAPACITY),
            previous_position: Vec::with_capacity(CAPACITY),
            velocity: Vec::with_capacity(CAPACITY),
            age: Vec::with_capacity(CAPACITY),
            value: Vec::with_capacity(CAPACITY),
        }
    }

    pub fn len(&self) -> usize {
        self.position.len()
    }

    pub fn is_empty(&self) -> bool {
        self.position.is_empty()
    }

    /// Drop an item worth `value` points. Silently ignored when full.
    pub fn spawn(&mut self, at: Vec2Fx, value: u32) {
        if self.position.len() >= CAPACITY {
            return;
        }
        self.position.push(at);
        self.previous_position.push(at);
        self.velocity
            .push(Vec2Fx::new(Fixed::ZERO, Fixed::from_int(-3)));
        self.age.push(0);
        self.value.push(value);
    }

    /// Move every item and collect those touching `player`. Returns the
    /// number collected and their total value.
    pub fn update(&mut self, player: Vec2Fx) -> (u32, u64) {
        self.previous_position.copy_from_slice(&self.position);
        let mut collected = 0;
        let mut total = 0;
        let mut i = 0;
        while i < self.position.len() {
            self.age[i] += 1;
            if self.age[i] < FLOAT_TICKS {
                // Pop upward, slowing down.
                self.velocity[i].y += Fixed::from_ratio(1, 6);
                self.position[i] += self.velocity[i];
            } else {
                let to_player = player - self.position[i];
                let distance = to_player.length();
                if distance > HOMING_SPEED {
                    self.position[i] += to_player.scale(HOMING_SPEED / distance);
                } else {
                    self.position[i] = player;
                }
            }
            if (player - self.position[i]).length() <= COLLECT_RADIUS {
                self.position.swap_remove(i);
                self.previous_position.swap_remove(i);
                self.velocity.swap_remove(i);
                self.age.swap_remove(i);
                total += self.value.swap_remove(i) as u64;
                collected += 1;
            } else {
                i += 1;
            }
        }
        (collected, total)
    }

    pub fn clear(&mut self) {
        self.position.clear();
        self.previous_position.clear();
        self.velocity.clear();
        self.age.clear();
        self.value.clear();
    }

    pub fn hash_into(&self, h: &mut StateHasher) {
        h.write_u64(self.position.len() as u64);
        for i in 0..self.position.len() {
            for v in [self.position[i], self.velocity[i]] {
                h.write_i32(v.x.raw());
                h.write_i32(v.y.raw());
            }
            h.write_u32(self.age[i]);
            h.write_u32(self.value[i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_reach_the_player() {
        let mut p = PickupWorld::new();
        p.spawn(Vec2Fx::from_ints(100, 100), 500);
        let player = Vec2Fx::from_ints(600, 900);
        let (mut collected, mut total) = (0, 0);
        for _ in 0..200 {
            let (c, v) = p.update(player);
            collected += c;
            total += v;
        }
        assert_eq!((collected, total), (1, 500));
        assert!(p.is_empty());
    }
}

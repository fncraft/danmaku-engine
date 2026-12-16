//! Formation helpers: rings and fans built from a shared template.
//!
//! A pattern emits a whole formation with one call; the projectiles then
//! follow cheap per-bullet motion rules.

use crate::layer::Layer;
use crate::world::{BulletSpawn, BulletWorld, SpriteId};
use engine_core::{Angle, Fixed, Vec2Fx};

/// Shared properties of every projectile in a formation. Speeds and
/// accelerations are per tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BulletTemplate {
    pub radius: Fixed,
    pub layer: Layer,
    pub sprite: SpriteId,
    /// Ticks until expiry; `0` = until it leaves the bounds.
    pub lifetime: u32,
    /// Velocity rotation per tick (curving shots).
    pub angular_velocity: Angle,
    /// Acceleration along each projectile's initial heading.
    pub acceleration: Fixed,
    /// Acceleration in a fixed direction for all projectiles (gravity).
    pub gravity: Vec2Fx,
    /// Change layer at this age.
    pub layer_change: Option<crate::LayerChange>,
    /// Split or change course at this age.
    pub transform: Option<crate::Transform>,
}

impl BulletTemplate {
    pub fn new(radius: Fixed, layer: Layer, sprite: SpriteId) -> Self {
        BulletTemplate {
            radius,
            layer,
            sprite,
            lifetime: 0,
            angular_velocity: Angle::ZERO,
            acceleration: Fixed::ZERO,
            gravity: Vec2Fx::ZERO,
            layer_change: None,
            transform: None,
        }
    }

    /// One projectile at `origin` heading along `angle`.
    pub fn spawn(&self, origin: Vec2Fx, angle: Angle, speed: Fixed) -> BulletSpawn {
        let mut acceleration = self.gravity;
        if self.acceleration != Fixed::ZERO {
            acceleration += Vec2Fx::from_angle(angle, self.acceleration);
        }
        BulletSpawn {
            position: origin,
            velocity: Vec2Fx::from_angle(angle, speed),
            acceleration,
            angular_velocity: self.angular_velocity,
            lifetime: self.lifetime,
            radius: self.radius,
            layer: self.layer,
            sprite: self.sprite,
            layer_change: self.layer_change,
            transform: self.transform,
        }
    }
}

/// `count` projectiles evenly spaced around a full circle, the first along
/// `angle`.
pub fn ring(
    world: &mut BulletWorld,
    origin: Vec2Fx,
    count: u32,
    angle: Angle,
    speed: Fixed,
    t: &BulletTemplate,
) {
    for k in 0..count as i64 {
        let a = angle + Angle::from_turns(k, count as i64);
        world.queue(t.spawn(origin, a, speed));
    }
}

/// `count` projectiles spread over `spread`, centred on `angle`. A single
/// projectile goes straight along `angle`.
pub fn fan(
    world: &mut BulletWorld,
    origin: Vec2Fx,
    count: u32,
    angle: Angle,
    spread: Angle,
    speed: Fixed,
    t: &BulletTemplate,
) {
    if count <= 1 {
        world.queue(t.spawn(origin, angle, speed));
        return;
    }
    let half = spread.0 as i64 / 2;
    let step = spread.0 as i64 / (count as i64 - 1);
    for k in 0..count as i64 {
        let offset = (k * step - half) as i32;
        world.queue(t.spawn(origin, angle + Angle(offset as u32), speed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> BulletTemplate {
        BulletTemplate::new(Fixed::from_int(4), Layer(0), SpriteId(0))
    }

    #[test]
    fn ring_is_evenly_spaced() {
        let mut w = BulletWorld::with_capacity(8);
        ring(
            &mut w,
            Vec2Fx::ZERO,
            4,
            Angle::ZERO,
            Fixed::from_int(2),
            &template(),
        );
        w.commit_spawns();
        let v = w.velocities();
        assert_eq!(v[0], Vec2Fx::from_ints(2, 0));
        assert_eq!(v[1], Vec2Fx::from_ints(0, 2));
        assert_eq!(v[2], Vec2Fx::from_ints(-2, 0));
        assert_eq!(v[3], Vec2Fx::from_ints(0, -2));
    }

    #[test]
    fn fan_is_symmetric_about_its_aim() {
        let mut w = BulletWorld::with_capacity(8);
        fan(
            &mut w,
            Vec2Fx::ZERO,
            3,
            Angle::DOWN,
            Angle::degrees(90),
            Fixed::from_int(1),
            &template(),
        );
        w.commit_spawns();
        let v = w.velocities();
        assert_eq!(v[1], Vec2Fx::from_ints(0, 1));
        assert_eq!(v[0].x, -v[2].x);
        assert_eq!(v[0].y, v[2].y);
    }
}

//! What a single projectile looks like and how it moves.

use danmaku::{Layer, SpriteId, Transform};
use engine_core::{Angle, Fixed, TICK_RATE, Vec2Fx};

const TICKS: i32 = TICK_RATE as i32;

/// Direction of a formation, resolved when it is emitted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    /// A fixed direction.
    Angle(Angle),
    /// Towards the player, plus an offset.
    AtPlayer(Angle),
    /// `base` plus a uniformly random offset within ±`spread`/2.
    Random { base: Angle, spread: Angle },
}

/// Where a formation is emitted from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// The emitter itself (enemy or boss).
    Emitter,
    /// The emitter plus a fixed offset.
    Offset(Vec2Fx),
    /// A fixed playfield position.
    Absolute(Vec2Fx),
    /// A random position along the top edge of the playfield.
    RandomTop,
}

/// What a projectile looks like and which layer it collides on, before any
/// motion is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShotStyle {
    pub layer: Layer,
    pub sprite: SpriteId,
    pub radius: Fixed,
}

impl ShotStyle {
    pub const fn new(layer: Layer, sprite: SpriteId, radius: i32) -> Self {
        ShotStyle {
            layer,
            sprite,
            radius: Fixed::from_int(radius),
        }
    }
}

/// A plain projectile on `layer`: sprite 0, radius 7.
impl From<Layer> for ShotStyle {
    fn from(layer: Layer) -> Self {
        ShotStyle::new(layer, SpriteId(0), 7)
    }
}

/// Builder-style description of one projectile. Speeds are authored in
/// units per second and accelerations in units per second², and converted
/// to exact per-tick fixed-point values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// Collision layer.
    pub layer: Layer,
    pub sprite: SpriteId,
    pub radius: Fixed,
    /// Units per tick.
    pub speed: Fixed,
    /// Extra random speed in `[0, speed_jitter)`, units per tick.
    pub speed_jitter: Fixed,
    /// Acceleration along the heading, units per tick².
    pub acceleration: Fixed,
    /// Velocity rotation per tick.
    pub curve: Angle,
    /// World-space acceleration, units per tick².
    pub gravity: Vec2Fx,
    /// Ticks until expiry, 0 = until it leaves the playfield.
    pub lifetime: u32,
    /// Move to another layer at this age in ticks.
    pub becomes: Option<(Layer, u32)>,
    /// Split or change course at an age.
    pub then: Option<Transform>,
    pub aim: Aim,
    pub origin: Origin,
}

impl Shot {
    /// A projectile with the given look and layer, moving straight down
    /// at 120 units/s. Games usually implement `From<TheirKind> for
    /// ShotStyle`, so patterns read `Shot::new(Kind::Red)`.
    pub fn new(style: impl Into<ShotStyle>) -> Self {
        let ShotStyle {
            layer,
            sprite,
            radius,
        } = style.into();
        Shot {
            layer,
            sprite,
            radius,
            speed: Fixed::from_ratio(120, TICKS),
            speed_jitter: Fixed::ZERO,
            acceleration: Fixed::ZERO,
            curve: Angle::ZERO,
            gravity: Vec2Fx::ZERO,
            lifetime: 0,
            becomes: None,
            then: None,
            aim: Aim::Angle(Angle::DOWN),
            origin: Origin::Emitter,
        }
    }

    pub fn sprite(mut self, sprite: SpriteId) -> Self {
        self.sprite = sprite;
        self
    }

    /// Collision radius in units.
    pub fn radius(mut self, units: i32) -> Self {
        self.radius = Fixed::from_int(units);
        self
    }

    /// Units per second.
    pub fn speed(mut self, units_per_second: i32) -> Self {
        self.speed = Fixed::from_ratio(units_per_second, TICKS);
        self
    }

    /// Random extra speed of up to this many units per second.
    pub fn speed_jitter(mut self, units_per_second: i32) -> Self {
        self.speed_jitter = Fixed::from_ratio(units_per_second, TICKS);
        self
    }

    /// Acceleration along the heading, units per second².
    pub fn accelerate(mut self, units_per_second_sq: i32) -> Self {
        self.acceleration = Fixed::from_ratio(units_per_second_sq, TICKS * TICKS);
        self
    }

    /// Curving trajectory: degrees per second (positive turns clockwise on
    /// screen).
    pub fn curve(mut self, degrees_per_second: i64) -> Self {
        self.curve = Angle::from_turns(degrees_per_second, 360 * TICKS as i64);
        self
    }

    /// World-space acceleration, units per second².
    pub fn gravity(mut self, x: i32, y: i32) -> Self {
        self.gravity = Vec2Fx::new(
            Fixed::from_ratio(x, TICKS * TICKS),
            Fixed::from_ratio(y, TICKS * TICKS),
        );
        self
    }

    /// Move to another layer (its collision layer; games usually make the
    /// look follow) once the projectile is `after_ticks` old.
    pub fn becomes(mut self, layer: impl Into<Layer>, after_ticks: u32) -> Self {
        self.becomes = Some((layer.into(), after_ticks.max(1)));
        self
    }

    /// Split, re-aim or change speed later in flight. See [`Transform`].
    pub fn then(mut self, transform: Transform) -> Self {
        self.then = Some(transform);
        self
    }

    pub fn lifetime_ticks(mut self, ticks: u32) -> Self {
        self.lifetime = ticks;
        self
    }

    /// Fixed direction.
    pub fn angle(mut self, angle: Angle) -> Self {
        self.aim = Aim::Angle(angle);
        self
    }

    /// Aim at the player.
    pub fn aimed(self) -> Self {
        self.aimed_offset(Angle::ZERO)
    }

    /// Aim at the player, rotated by `offset`.
    pub fn aimed_offset(mut self, offset: Angle) -> Self {
        self.aim = Aim::AtPlayer(offset);
        self
    }

    /// Random direction within ±`spread`/2 of `base`.
    pub fn random_angle(mut self, base: Angle, spread: Angle) -> Self {
        self.aim = Aim::Random { base, spread };
        self
    }

    /// Emit from the emitter plus an offset in units.
    pub fn from(mut self, offset: Vec2Fx) -> Self {
        self.origin = Origin::Offset(offset);
        self
    }

    /// Emit from a fixed playfield position.
    pub fn at(mut self, position: Vec2Fx) -> Self {
        self.origin = Origin::Absolute(position);
        self
    }

    /// Emit from a random point on the top edge.
    pub fn from_random_top(mut self) -> Self {
        self.origin = Origin::RandomTop;
        self
    }
}

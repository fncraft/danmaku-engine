//! Exact swept circle collision (PLAN.md §10).
//!
//! Both the projectile and the target move during a tick. We test whether
//! the closest approach of their *relative* motion over the tick comes within
//! the sum of their radii — so a projectile moving faster than its own
//! diameter per tick still cannot tunnel through the player.
//!
//! Everything is computed in widened integers with no division:
//!
//! ```text
//! r0 = b0 - p0                       relative start
//! v  = (b1 - b0) - (p1 - p0)         relative motion
//! t* = clamp(-(r0·v) / (v·v), 0, 1)  time of closest approach
//! hit ⇔ |r0 + t* v|² ≤ R²
//! ```
//!
//! For interior `t*`, `|r0 + t* v|² = |r0|² − (r0·v)² / (v·v)`, so we compare
//! `|r0|²(v·v) − (r0·v)² ≤ R²(v·v)` in `i128`.

use crate::BulletId;
use crate::layer::LayerMask;
use crate::world::BulletWorld;
use engine_core::{Fixed, Vec2Fx};

/// A moving circle over one tick: start position, end position, radius.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SweptCircle {
    pub start: Vec2Fx,
    pub end: Vec2Fx,
    pub radius: Fixed,
}

impl SweptCircle {
    /// A circle that did not move this tick.
    pub fn stationary(at: Vec2Fx, radius: Fixed) -> Self {
        SweptCircle {
            start: at,
            end: at,
            radius,
        }
    }
}

/// Did two circles touch at any moment during the tick?
pub fn swept_hit(b0: Vec2Fx, b1: Vec2Fx, p0: Vec2Fx, p1: Vec2Fx, radius_sum: Fixed) -> bool {
    let r0 = b0 - p0;
    let v = (b1 - b0) - (p1 - p0);
    let rr = radius_sum.raw() as i64;
    let r_sq = rr * rr; // Q32.32

    let vv = v.length_squared_raw();
    let r0_sq = r0.length_squared_raw();
    if vv == 0 {
        return r0_sq <= r_sq;
    }
    let neg_r0v = -r0.dot_raw(v);
    if neg_r0v <= 0 {
        // Closest at the start of the tick (moving apart).
        return r0_sq <= r_sq;
    }
    if neg_r0v >= vv {
        // Closest at the end of the tick.
        return (r0 + v).length_squared_raw() <= r_sq;
    }
    let lhs = r0_sq as i128 * vv as i128 - neg_r0v as i128 * neg_r0v as i128;
    lhs <= r_sq as i128 * vv as i128
}

impl BulletWorld {
    /// Call `on_hit` for every projectile on a layer in `mask` that touched
    /// `target` during the last tick, in deterministic dense order.
    ///
    /// Uses each projectile's previous and current positions, so call it
    /// after [`update`](Self::update) and before cleanup.
    pub fn for_each_hit(
        &self,
        target: SweptCircle,
        mask: LayerMask,
        mut on_hit: impl FnMut(BulletId),
    ) {
        let (prev, cur) = (self.previous_positions(), self.positions());
        let (radii, layers, ids) = (self.radii(), self.layers(), self.ids());
        // Broad phase: the target's swept bounding box. A projectile whose own
        // swept box (grown by both radii) misses it cannot touch the target,
        // so most projectiles are rejected with four integer comparisons
        // before the exact i128 test.
        let t_min_x = (target.start.x.min(target.end.x) - target.radius).raw();
        let t_max_x = (target.start.x.max(target.end.x) + target.radius).raw();
        let t_min_y = (target.start.y.min(target.end.y) - target.radius).raw();
        let t_max_y = (target.start.y.max(target.end.y) + target.radius).raw();
        for i in 0..ids.len() {
            let (a, b, r) = (prev[i], cur[i], radii[i].raw());
            // Non-short-circuiting `|` keeps this branch-free and cheap.
            let outside = (a.x.raw().min(b.x.raw()) - r > t_max_x)
                | (a.x.raw().max(b.x.raw()) + r < t_min_x)
                | (a.y.raw().min(b.y.raw()) - r > t_max_y)
                | (a.y.raw().max(b.y.raw()) + r < t_min_y);
            if outside {
                continue;
            }
            let r = radii[i];
            if mask.contains(layers[i])
                && swept_hit(a, b, target.start, target.end, r + target.radius)
            {
                on_hit(ids[i]);
            }
        }
    }

    /// The first projectile (in dense order) that touched `target`.
    pub fn first_hit(&self, target: SweptCircle, mask: LayerMask) -> Option<BulletId> {
        let mut found = None;
        self.for_each_hit(target, mask, |id| {
            found.get_or_insert(id);
        });
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BulletTemplate, Layer, SpriteId};
    use engine_core::{Angle, DeterministicRng};

    fn v(x: i32, y: i32) -> Vec2Fx {
        Vec2Fx::from_ints(x, y)
    }
    fn r(n: i32) -> Fixed {
        Fixed::from_int(n)
    }

    #[test]
    fn stationary_overlap() {
        assert!(swept_hit(v(0, 0), v(0, 0), v(3, 4), v(3, 4), r(5)));
        assert!(!swept_hit(
            v(0, 0),
            v(0, 0),
            v(3, 4),
            v(3, 4),
            Fixed::from_ratio(49, 10)
        ));
    }

    #[test]
    fn fast_projectile_cannot_tunnel() {
        // Moves 200 units in one tick straight through a 4-unit target.
        assert!(swept_hit(v(-100, 0), v(100, 0), v(0, 0), v(0, 0), r(5)));
        // Same path, passing 10 units away.
        assert!(!swept_hit(v(-100, 10), v(100, 10), v(0, 0), v(0, 0), r(5)));
    }

    #[test]
    fn both_moving() {
        // Crossing paths that meet at the midpoint of the tick.
        assert!(swept_hit(v(-10, 0), v(10, 0), v(0, -10), v(0, 10), r(1)));
        // Parallel motion at a constant distance.
        assert!(!swept_hit(v(0, 0), v(50, 0), v(0, 10), v(50, 10), r(9)));
        assert!(swept_hit(v(0, 0), v(50, 0), v(0, 10), v(50, 10), r(10)));
    }

    #[test]
    fn endpoint_cases() {
        // Approaching but stopping short.
        assert!(!swept_hit(v(-30, 0), v(-10, 0), v(0, 0), v(0, 0), r(5)));
        // Ending inside.
        assert!(swept_hit(v(-30, 0), v(-3, 0), v(0, 0), v(0, 0), r(5)));
        // Starting inside and leaving.
        assert!(swept_hit(v(2, 0), v(40, 0), v(0, 0), v(0, 0), r(5)));
    }

    /// Fuzz against dense sampling of the relative motion. Any sample that
    /// touches must be reported as a hit (no tunnelling); the exact test may
    /// additionally catch grazes between samples.
    #[test]
    fn fuzz_never_misses_a_sampled_contact() {
        let mut rng = DeterministicRng::new(1234, 0);
        let mut coord = || Fixed::from_int(rng.below(400) as i32 - 200);
        for _ in 0..5000 {
            let (b0, b1) = (Vec2Fx::new(coord(), coord()), Vec2Fx::new(coord(), coord()));
            let (p0, p1) = (Vec2Fx::new(coord(), coord()), Vec2Fx::new(coord(), coord()));
            let radius = r(12);
            let sampled = (0..=256).any(|k| {
                let t = Fixed::from_ratio(k, 256);
                let b = b0 + (b1 - b0).scale(t);
                let p = p0 + (p1 - p0).scale(t);
                (b - p).length_squared_raw() < (radius.raw() as i64 - 2).pow(2)
            });
            if sampled {
                assert!(
                    swept_hit(b0, b1, p0, p1, radius),
                    "{b0:?}->{b1:?} vs {p0:?}->{p1:?}"
                );
            }
        }
    }

    #[test]
    fn world_query_respects_layers() {
        let mut w = BulletWorld::with_capacity(8);
        let speed = r(100);
        for layer in 0..3 {
            let t = BulletTemplate::new(r(5), Layer(layer), SpriteId(0));
            w.queue(t.spawn(v(0, -50), Angle::DOWN, speed));
        }
        w.commit_spawns();
        w.update();
        let target = SweptCircle::stationary(v(0, 0), r(4));

        let mut hits = vec![];
        w.for_each_hit(target, LayerMask::of(Layer(0)).with(Layer(2)), |id| {
            hits.push(id)
        });
        assert_eq!(hits, vec![w.ids()[0], w.ids()[2]]);
        assert_eq!(
            w.first_hit(target, LayerMask::of(Layer(1))),
            Some(w.ids()[1])
        );
        assert_eq!(w.first_hit(target, LayerMask::NONE), None);
    }
}

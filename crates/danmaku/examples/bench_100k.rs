//! Micro-benchmark: one swept collision query and one integration step over
//! 100 000 projectiles spread across the playfield.
//!
//! ```text
//! cargo run --release -p danmaku --example bench_100k
//! ```

use danmaku::{BulletTemplate, BulletWorld, Layer, LayerMask, SpriteId, SweptCircle};
use engine_core::{DeterministicRng, Fixed, Vec2Fx};
use std::time::Instant;
fn main() {
    let mut w = BulletWorld::with_capacity(100_000);
    let mut rng = DeterministicRng::new(1, 1);
    let t = BulletTemplate::new(Fixed::from_int(4), Layer(0), SpriteId(0));
    for _ in 0..100_000 {
        let p = Vec2Fx::new(
            rng.range(Fixed::ZERO, Fixed::from_int(720)),
            rng.range(Fixed::ZERO, Fixed::from_int(960)),
        );
        w.queue(t.spawn(p, rng.angle(), Fixed::HALF));
    }
    w.commit_spawns();
    w.update();
    let target = SweptCircle::stationary(Vec2Fx::from_ints(360, 840), Fixed::from_int(28));
    let start = Instant::now();
    let mut n = 0;
    for _ in 0..1000 {
        w.for_each_hit(target, LayerMask::ALL, |_| n += 1);
    }
    println!(
        "for_each_hit: {:.1} µs per query, {} hits",
        start.elapsed().as_secs_f64() * 1e3,
        n / 1000
    );
    let start = Instant::now();
    for _ in 0..1000 {
        w.update();
    }
    println!("update: {:.1} µs", start.elapsed().as_secs_f64() * 1e3);
}

//! # danmaku
//!
//! A generic, deterministic projectile engine (PLAN.md §9–10).
//!
//! * [`BulletWorld`] stores projectiles as a structure of arrays with
//!   generational [`BulletId`]s, a deferred spawn queue and a fixed capacity
//!   so steady-state simulation never allocates.
//! * [`emit`] builds common formations (rings, fans) from a
//!   [`BulletTemplate`].
//! * [`collision`] implements exact swept circle tests in widened integer
//!   arithmetic, so fast projectiles can never tunnel through a target.
//!
//! Projectiles belong to a numbered [`Layer`]; the game decides what layers
//! mean (Istanbul's shores). This crate never names them.

pub mod collision;
pub use collision::SweptCircle;
pub mod emit;
mod id;
mod layer;
mod world;

pub use emit::BulletTemplate;
pub use id::BulletId;
pub use layer::{Layer, LayerMask};
pub use world::{Bounds, BulletSpawn, BulletWorld, LayerChange, Motion, SpriteId};

/// Stable handle to one projectile.
///
/// Dense storage moves projectiles around as others are removed; an id keeps
/// pointing at the same projectile until it dies, after which the generation
/// no longer matches and lookups fail instead of aliasing a newer bullet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BulletId {
    pub slot: u32,
    pub generation: u32,
}

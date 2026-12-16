/// Collision layer of a projectile (0–7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Layer(pub u8);

/// A set of layers, used to select which projectiles a query can hit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LayerMask(pub u8);

impl LayerMask {
    pub const NONE: LayerMask = LayerMask(0);
    pub const ALL: LayerMask = LayerMask(u8::MAX);

    #[inline]
    pub const fn of(layer: Layer) -> LayerMask {
        LayerMask(1 << layer.0)
    }

    #[inline]
    pub const fn with(self, layer: Layer) -> LayerMask {
        LayerMask(self.0 | (1 << layer.0))
    }

    #[inline]
    pub const fn contains(self, layer: Layer) -> bool {
        self.0 & (1 << layer.0) != 0
    }
}

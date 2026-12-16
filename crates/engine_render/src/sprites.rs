//! Instanced sprite data shared with `shaders/sprites.wgsl`.

use bytemuck::{Pod, Zeroable};

/// One quad on the playfield (PLAN.md §13, "Instanced projectiles").
/// 32 bytes, so 100 000 projectiles upload 3.2 MB per frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct SpriteInstance {
    /// Centre in playfield units.
    pub center: [f32; 2],
    /// Half extents in playfield units, before rotation.
    pub half_size: [f32; 2],
    /// Radians; positive rotates from +x toward +y (down).
    pub rotation: f32,
    /// One of [`Shape`] in the low 16 bits; for [`Shape::Image`], the atlas
    /// frame index in the high 16 bits (see [`SpriteInstance::image`]).
    pub shape: u32,
    /// sRGB colour packed as `0xAABBGGRR` (see [`rgba`]).
    pub colour: u32,
    /// Bitwise OR of `FLAG_*` constants.
    pub flags: u32,
}

/// Procedural shapes understood by the sprite shader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Shape {
    Orb = 0,
    Diamond = 1,
    /// Dark core inside a bright shell.
    Pearl = 2,
    Ring = 3,
    /// The player's visible collision marker.
    Hitbox = 4,
    /// Elongated soft capsule.
    Shot = 5,
    /// Eight-petalled ornament.
    Rosette = 6,
    /// Solid rectangle (interface gauges, text pixels).
    Rect = 7,
    /// A cat's head with ears.
    Cat = 8,
    /// A tulip-shaped tea glass.
    TeaGlass = 9,
    /// A seagull's wings.
    Seagull = 10,
    /// A shopping bag with handles.
    Bag = 11,
    /// A fish-shaped ornament (projectile).
    Fish = 12,
    /// A clock hand (player shot).
    ClockHand = 13,
    /// A frame of the sprite atlas, multiplied by the instance colour.
    Image = 14,
}

/// Draw as a translucent outline (projectiles that cannot currently hit).
pub const FLAG_INACTIVE: u32 = 1;
/// Strengthen an inactive outline (about to become dangerous).
pub const FLAG_EMPHASIS: u32 = 2;
/// Tint as suspended in time.
pub const FLAG_FROZEN: u32 = 4;
/// Flash white (just took damage).
pub const FLAG_FLASH: u32 = 8;
/// Image sprites only: show just the part of the frame within a clockwise
/// sweep from 12 o'clock. The instance's `rotation` then holds the swept
/// fraction (0..1) instead of an angle, and the quad is not rotated.
pub const FLAG_SWEEP: u32 = 16;

/// Pack an sRGB colour for [`SpriteInstance::colour`].
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    u32::from_le_bytes([r, g, b, a])
}

impl SpriteInstance {
    pub fn new(
        center: [f32; 2],
        half_size: [f32; 2],
        rotation: f32,
        shape: Shape,
        colour: u32,
    ) -> Self {
        SpriteInstance {
            center,
            half_size,
            rotation,
            shape: shape as u32,
            colour,
            flags: 0,
        }
    }

    /// One atlas frame (by index into the table given to
    /// [`Renderer::set_atlas`](crate::Renderer::set_atlas)), stretched over
    /// the quad and multiplied by `tint` (white leaves it unchanged; alpha
    /// fades it). Flags apply: inactive fades, frozen tarnishes, flash
    /// whitens.
    pub fn image(center: [f32; 2], half_size: [f32; 2], frame: u16, tint: u32) -> Self {
        SpriteInstance {
            center,
            half_size,
            rotation: 0.0,
            shape: Shape::Image as u32 | (frame as u32) << 16,
            colour: tint,
            flags: 0,
        }
    }

    pub fn with_rotation(mut self, rotation: f32) -> Self {
        self.rotation = rotation;
        self
    }

    pub fn with_flags(mut self, flags: u32) -> Self {
        self.flags = flags;
        self
    }

    pub(crate) const ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        0 => Float32x2,
        1 => Float32x2,
        2 => Float32,
        3 => Uint32,
        4 => Uint32,
        5 => Uint32,
    ];

    pub(crate) fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SpriteInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_is_32_bytes() {
        assert_eq!(std::mem::size_of::<SpriteInstance>(), 32);
    }

    #[test]
    fn image_packs_its_frame_above_the_shape() {
        let s = SpriteInstance::image([0.0; 2], [1.0; 2], 23, rgba(255, 255, 255, 255));
        assert_eq!(s.shape & 0xFFFF, Shape::Image as u32);
        assert_eq!(s.shape >> 16, 23);
    }
}

//! # engine_render
//!
//! The wgpu renderer. It draws whatever it is handed — a playfield size and a
//! list of sprite instances — and knows nothing about bullets, bosses or
//! Istanbul (PLAN.md §13).
//!
//! Frame composition (current subset of the planned pipeline):
//!
//! 1. Clear the whole surface to the side-panel colour.
//! 2. Fit the virtual canvas (e.g. 1280 × 720) into the window and restrict
//!    the viewport to the playfield's rectangle on it.
//! 3. Draw the background: the frame's backdrop image (registered with
//!    [`Renderer::add_backdrop`]) if it names one, otherwise the procedural
//!    sky.
//! 4. Draw every playfield sprite instance in one instanced draw call, in
//!    the order given (premultiplied alpha blending). Procedural shapes and
//!    frames of the sprite atlas ([`Renderer::set_atlas`]) mix freely.
//! 5. Switch to the whole canvas and draw the interface sprites (text from
//!    the built-in pixel font in [`text`], gauges, menus) on top.
//!
//! GPU resources are created up front or on resize; a normal frame only
//! writes uniforms, encodes commands and submits them.

mod capture;
mod gpu;
mod renderer;
mod sprites;
pub mod text;
mod texture;
mod viewport;

pub use capture::Capture;
pub use gpu::{GpuContext, RenderError};
pub use renderer::{Backdrop, FrameDesc, Renderer};
pub use sprites::{
    FLAG_EMPHASIS, FLAG_FLASH, FLAG_FROZEN, FLAG_INACTIVE, FLAG_SWEEP, Shape, SpriteInstance, rgba,
};
pub use texture::{Image, MAX_ATLAS_FRAMES};
pub use viewport::Viewport;

/// Re-exported so applications can create surfaces without depending on
/// wgpu directly.
pub use wgpu::SurfaceTarget;

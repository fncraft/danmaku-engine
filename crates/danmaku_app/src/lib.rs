//! # danmaku_app
//!
//! A ready-made application shell for danmaku games, natively and in the
//! browser (WebGL2 through wgpu, built with trunk). The simulation lives in
//! `danmaku_game`; this crate is everything around it:
//!
//! * [`shell`] — the window, GPU start-up, the fixed-step loop, focus
//!   handling, command-line options, screenshots and video recording. Your
//!   game implements [`App`] and calls [`run`].
//! * [`atlas`] — sprite atlases composed from `atlas.json` sheets, with
//!   named frames and tick-timed animations.
//! * [`ui`] — interface drawing on a composition canvas: text, gauges,
//!   images and menus.
//! * [`bindings`] — keyboard bindings to `InputFrame`s, and menu keys.
//! * [`music`] — a soundtrack locked to simulation ticks.
//! * [`store`] — settings and high scores that persist between sessions.
//! * [`recorder`] — `--record`: frame-perfect video through ffmpeg.
//!
//! The renderer draws two kinds of sprites: procedural shapes (orbs,
//! diamonds, pearls, rings, arrows... see `engine_render::Shape`), which
//! need no art at all, and frames of the atlas.
//!
//! ```no_run
//! use danmaku_app::{App, FrameContext, ShellOptions};
//! use engine_render::{FrameDesc, Renderer};
//!
//! struct Blank;
//!
//! impl App for Blank {
//!     fn started(&mut self, _renderer: &mut Renderer) {}
//!     fn update(&mut self, _ctx: &mut FrameContext) {}
//!     fn draw(&mut self, ctx: &FrameContext) -> FrameDesc<'_> {
//!         FrameDesc {
//!             canvas_size: [1280.0, 720.0],
//!             playfield_rect: [0.0, 0.0, 1280.0, 720.0],
//!             playfield_size: [1280.0, 720.0],
//!             time: ctx.time,
//!             background_shift: 0.0,
//!             panel_colour: [0.0, 0.0, 0.0],
//!             backdrop: None,
//!             sprites: &[],
//!             ui: &[],
//!         }
//!     }
//! }
//!
//! fn main() -> anyhow::Result<()> {
//!     danmaku_app::init_logging();
//!     danmaku_app::run(ShellOptions::default(), Blank)
//! }
//! ```
//!
//! See `examples/starfall` in the engine repository for a complete game.

pub mod atlas;
pub mod bindings;
pub mod music;
pub mod pattern_file;
pub mod script;
// Recording needs ffmpeg and a filesystem; the browser build never starts it.
#[cfg_attr(target_arch = "wasm32", allow(dead_code, clippy::drop_non_drop))]
pub mod recorder;
pub mod shell;
pub mod store;
pub mod ui;

pub use atlas::{Animation, Atlas, AtlasBuilder, Frame, decode_png};
pub use bindings::{Bindings, MenuInput};
pub use music::Soundtrack;
pub use shell::{
    App, FrameContext, ShellOptions, command_line, init_logging, parse_command_line, run,
    tick_seconds,
};
pub use store::Store;
pub use ui::{Layout, Ui, UiStyle};

// The crates a game built on the shell needs, so one dependency is enough.
pub use danmaku_game;
pub use engine_audio;
pub use engine_platform;
pub use engine_render;

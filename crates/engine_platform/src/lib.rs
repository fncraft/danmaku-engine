//! # engine_platform
//!
//! A thin layer over `winit`: window creation and keyboard state tracking.
//!
//! Input is *raw* here (physical key codes). Mapping keys to gameplay
//! actions is the application's job, and turning actions into a per-tick
//! `InputFrame` is the simulation boundary — the platform never talks to the
//! simulation directly.
//!
//! It also stores small per-user text files ([`load_text`], [`save_text`]):
//! in the platform data directory natively, in `localStorage` in the
//! browser.
//! Controllers (`gilrs`) and remappable bindings will land here later.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

pub use winit;
use winit::dpi::LogicalSize;
use winit::error::OsError;
use winit::event::{ElementState, KeyEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::Window;

/// Initial window parameters.
#[derive(Clone, Debug)]
pub struct WindowConfig {
    pub title: String,
    /// Logical (DPI-independent) inner size.
    pub size: (u32, u32),
}

impl Default for WindowConfig {
    fn default() -> Self {
        WindowConfig {
            title: "İSTANBUL ~ The City That Forgot the Dawn".into(),
            // 16:9 composition: portrait playfield plus side panels.
            size: (1280, 720),
        }
    }
}

/// Create the main window. Must be called from `ApplicationHandler::resumed`.
pub fn create_window(
    event_loop: &ActiveEventLoop,
    config: &WindowConfig,
) -> Result<Arc<Window>, OsError> {
    let attributes = Window::default_attributes().with_title(config.title.clone());
    #[cfg(not(target_arch = "wasm32"))]
    let attributes = attributes
        .with_inner_size(LogicalSize::new(config.size.0, config.size.1))
        .with_min_inner_size(LogicalSize::new(360, 480));
    // In the browser the window is a canvas appended to the page; its size
    // comes from the page's CSS, so no size is requested here.
    #[cfg(target_arch = "wasm32")]
    let attributes = {
        use winit::platform::web::WindowAttributesExtWebSys;
        let _ = LogicalSize::new(config.size.0, config.size.1);
        attributes.with_append(true)
    };
    event_loop.create_window(attributes).map(Arc::new)
}

/// The per-user directory for an application's saved data, created if
/// missing. `None` if no suitable location exists.
///
/// * macOS: `~/Library/Application Support/<app>`
/// * Windows: `%APPDATA%\<app>`
/// * elsewhere: `$XDG_DATA_HOME/<app>` or `~/.local/share/<app>`
pub fn data_dir(app: &str) -> Option<PathBuf> {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library").join("Application Support"))
    } else if cfg!(windows) {
        env("APPDATA")
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local").join("share")))
    }?;
    let dir = base.join(app);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Read a small text file saved with [`save_text`], if there is one.
pub fn load_text(app: &str, name: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        local_storage()?.get_item(&format!("{app}/{name}")).ok()?
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::read_to_string(data_dir(app)?.join(name)).ok()
    }
}

/// Save a small text file for this user. Returns false if it could not be
/// stored (no data directory, storage disabled, quota...).
pub fn save_text(app: &str, name: &str, text: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        local_storage().is_some_and(|s| s.set_item(&format!("{app}/{name}"), text).is_ok())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        data_dir(app).is_some_and(|d| std::fs::write(d.join(name), text).is_ok())
    }
}

#[cfg(target_arch = "wasm32")]
fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// Tracks which keys are held, plus presses that happened since the last
/// sample so that a tap shorter than one simulation tick is never lost.
#[derive(Default, Debug)]
pub struct KeyboardState {
    held: HashSet<KeyCode>,
    pressed_since_sample: HashSet<KeyCode>,
}

impl KeyboardState {
    /// Feed a winit keyboard event. Auto-repeat events are ignored.
    pub fn handle_event(&mut self, event: &KeyEvent) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        match event.state {
            ElementState::Pressed if !event.repeat => {
                self.held.insert(code);
                self.pressed_since_sample.insert(code);
            }
            ElementState::Pressed => {}
            ElementState::Released => {
                self.held.remove(&code);
            }
        }
    }

    /// Is the key currently held (or was it tapped since the last sample)?
    pub fn is_down(&self, code: KeyCode) -> bool {
        self.held.contains(&code) || self.pressed_since_sample.contains(&code)
    }

    /// Was the key pressed since the last call to [`end_sample`](Self::end_sample)?
    pub fn was_pressed(&self, code: KeyCode) -> bool {
        self.pressed_since_sample.contains(&code)
    }

    /// Mark the current state as consumed by one simulation tick.
    pub fn end_sample(&mut self) {
        self.pressed_since_sample.clear();
    }

    /// Forget everything, e.g. when the window loses focus.
    pub fn clear(&mut self) {
        self.held.clear();
        self.pressed_since_sample.clear();
    }
}

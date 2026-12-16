//! The application shell: opens the window, sets up the GPU (natively
//! before the first frame, in the browser asynchronously), keeps the
//! keyboard state, converts wall-clock time into whole simulation ticks,
//! and hands each frame to the game ([`App`]). It also takes screenshots
//! (`--capture`) and records videos (`--record`, see
//! [`recorder`](crate::recorder)).
//!
//! Each drawn frame:
//!
//! 1. [`App::update`] gets the number of 120 Hz ticks that are due and the
//!    keyboard; the game samples input and advances its simulation (or
//!    runs its menus);
//! 2. [`App::draw`] returns the frame to render (playfield sprites,
//!    interface, backdrop);
//! 3. the shell renders it and, when asked, saves or records it.

use crate::recorder::{self, Recorder};
use anyhow::{Context, Result, bail};
use engine_core::{FixedStepClock, TICK_RATE};
use engine_platform::winit::application::ApplicationHandler;
use engine_platform::winit::event::WindowEvent;
use engine_platform::winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use engine_platform::winit::window::{Window, WindowId};
use engine_platform::{KeyboardState, WindowConfig};
use engine_render::{FrameDesc, GpuContext, RenderError, Renderer};
use std::path::PathBuf;
use std::sync::Arc;
// `web_time` is `std::time` natively and the browser's clock on the web.
use web_time::{Duration, Instant};

/// Catch-up limit after a stall: at most ~67 ms of simulation per frame.
pub const MAX_TICKS_PER_FRAME: u32 = 8;

/// How the shell runs, mostly from the command line.
#[derive(Clone, Debug)]
pub struct ShellOptions {
    pub window: WindowConfig,
    /// Wait for the display's refresh (`--no-vsync` turns it off).
    pub vsync: bool,
    /// Save a screenshot (PPM) here and quit (`--capture`).
    pub capture: Option<PathBuf>,
    /// When to take it, in seconds (`--capture-after`): of game time if the
    /// game reports a [`capture_clock`](App::capture_clock), else since
    /// launch.
    pub capture_after: f64,
    /// Record a video here (`--record`).
    pub record: Option<PathBuf>,
    /// Stop recording and quit after this many seconds (`--record-seconds`).
    pub record_seconds: Option<f64>,
    /// Catch-up limit after a stall.
    pub max_ticks_per_frame: u32,
}

impl Default for ShellOptions {
    fn default() -> Self {
        ShellOptions {
            window: WindowConfig::default(),
            vsync: true,
            capture: None,
            capture_after: 5.0,
            record: None,
            record_seconds: None,
            max_ticks_per_frame: MAX_TICKS_PER_FRAME,
        }
    }
}

impl ShellOptions {
    /// Take one command-line argument if it is a shell option; `value`
    /// reads the argument's value. Returns false for arguments the game
    /// should handle itself.
    ///
    /// Shell options: `--no-vsync`, `--capture <file.ppm>`,
    /// `--capture-after <seconds>`, `--record <file.mp4>`,
    /// `--record-seconds <seconds>`.
    pub fn accept(&mut self, arg: &str, mut value: impl FnMut() -> Result<String>) -> Result<bool> {
        match arg {
            "--no-vsync" => self.vsync = false,
            "--capture" => self.capture = Some(value()?.into()),
            "--record" => self.record = Some(value()?.into()),
            "--capture-after" => {
                self.capture_after = value()?
                    .parse()
                    .context("--capture-after must be a number")?
            }
            "--record-seconds" => {
                self.record_seconds = Some(
                    value()?
                        .parse()
                        .context("--record-seconds must be a number")?,
                )
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Nobody is at the keyboard: a screenshot run or a timed recording.
    pub fn unattended(&self) -> bool {
        self.capture.is_some() || self.record_seconds.is_some()
    }
}

/// The command-line arguments. In the browser they come from the page
/// URL's query string instead: `?--stage=2&--invincible` is
/// `--stage 2 --invincible`.
pub fn command_line() -> Vec<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let search = web_sys::window()
            .and_then(|w| w.location().search().ok())
            .unwrap_or_default();
        search
            .trim_start_matches('?')
            .split('&')
            .filter(|p| !p.is_empty())
            .flat_map(|pair| match pair.split_once('=') {
                Some((key, value)) => vec![key.to_string(), value.to_string()],
                None => vec![pair.to_string()],
            })
            .collect()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::args().skip(1).collect()
    }
}

/// Parse the command line: shell options are taken by [`ShellOptions`],
/// everything else is offered to `game(arg, value)`, which returns false
/// for arguments it does not know either.
pub fn parse_command_line(
    shell: &mut ShellOptions,
    mut game: impl FnMut(&str, &mut dyn FnMut() -> Result<String>) -> Result<bool>,
) -> Result<()> {
    let mut args = command_line().into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} needs a value"));
        if shell.accept(&arg, &mut value)? {
            continue;
        }
        if !game(&arg, &mut value)? {
            bail!("unknown argument: {arg}");
        }
    }
    Ok(())
}

/// Logs to stderr natively (`RUST_LOG` filters) and to the browser
/// console on the web, where panics are reported there too.
pub fn init_logging() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = env_logger::Builder::from_env(
            env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn"),
        )
        .try_init();
    }
    #[cfg(target_arch = "wasm32")]
    {
        console_error_panic_hook::set_once();
        let _ = console_log::init_with_level(log::Level::Info);
    }
}

/// What a game gets for each drawn frame.
pub struct FrameContext<'a> {
    /// Simulation ticks due this frame (0 to the catch-up limit).
    pub ticks: u32,
    /// Fraction of a tick elapsed beyond `ticks`, for interpolation.
    pub alpha: f32,
    /// Presentation time in seconds: since launch, or the recording clock.
    pub time: f32,
    /// Keyboard state. Taps stay visible until `end_sample` (see
    /// [`Bindings::take`](crate::Bindings::take)); call it once per tick
    /// sampled, and once per frame in menus.
    pub keyboard: &'a mut KeyboardState,
    /// Frames drawn per second, over the last second.
    pub fps: f32,
    /// A video is being recorded (time runs on its fixed clock).
    pub recording: bool,
    /// Nobody is at the keyboard (see [`ShellOptions::unattended`]).
    pub unattended: bool,
    quit: &'a mut bool,
}

impl FrameContext<'_> {
    /// Close the application after this frame.
    pub fn quit(&mut self) {
        *self.quit = true;
    }
}

/// A game, as the shell sees it.
pub trait App: 'static {
    /// The renderer exists: upload the atlas and backdrops.
    fn started(&mut self, renderer: &mut Renderer);

    /// Upload pending asset changes after update, before drawing.
    fn prepare_assets(&mut self, _renderer: &mut Renderer) {}

    /// Advance by `ctx.ticks` ticks (or run menus).
    fn update(&mut self, ctx: &mut FrameContext);

    /// The frame to draw. `ctx` is the same as for this frame's update.
    fn draw(&mut self, ctx: &FrameContext) -> FrameDesc<'_>;

    /// The window lost focus (the keyboard has been cleared). Pause, unless
    /// `unattended`.
    fn focus_lost(&mut self, _unattended: bool) {}

    /// A key was pressed or released (the browser allows sound only after
    /// one: open the audio device here).
    fn key_event(&mut self) {}

    /// Game time in seconds, if a run is on screen: screenshots wait for
    /// this to reach `--capture-after`, so they are reproducible.
    fn capture_clock(&self) -> Option<f64> {
        None
    }

    /// Sample rate of [`offline_audio`](Self::offline_audio), when the game
    /// has sound to record.
    fn audio_rate(&self) -> Option<u32> {
        None
    }

    /// The next `frames` of sound for a recording (interleaved stereo
    /// PCM16).
    fn offline_audio(&mut self, frames: usize) -> Vec<i16> {
        vec![0; frames * 2]
    }
}

/// A window waiting for its GPU set-up to finish.
type PendingGpu = (
    Arc<Window>,
    std::rc::Rc<std::cell::RefCell<Option<Result<GpuContext, RenderError>>>>,
);

/// Live state that only exists once the window does.
struct Running {
    window: Arc<Window>,
    renderer: Renderer,
}

/// Rolling frame counter for the fps readout.
struct FrameRate {
    since: Instant,
    frames: u32,
    fps: f32,
}

struct Shell<A: App> {
    app: A,
    options: ShellOptions,
    running: Option<Running>,
    clock: FixedStepClock,
    keyboard: KeyboardState,
    last_frame: Option<Instant>,
    /// The window and the GPU set-up in flight (browser only).
    pending_gpu: Option<PendingGpu>,
    /// Wakes the event loop when the GPU set-up finishes (browser only).
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    wake: Option<EventLoopProxy<()>>,
    /// Video recording; while set, time runs on a fixed clock.
    recorder: Option<Recorder>,
    /// Frames drawn since recording started (the recording clock).
    record_frame: u64,
    started: Instant,
    rate: FrameRate,
    /// When the last redraw was requested, for pacing (see
    /// [`frame_interval`](Shell::frame_interval)).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    last_request: Option<Instant>,
    /// The window is fully hidden (minimised, covered, another space).
    occluded: bool,
    error: Option<anyhow::Error>,
    quit: bool,
}

/// Run `app` until its window closes. Natively this blocks; in the browser
/// it hands the app to the page's event loop and returns at once.
pub fn run<A: App>(options: ShellOptions, app: A) -> Result<()> {
    let event_loop = EventLoop::new()?;
    let recorder = match &options.record {
        #[cfg(not(target_arch = "wasm32"))]
        Some(path) => Some(Recorder::new(path.clone(), app.audio_rate())?),
        #[cfg(target_arch = "wasm32")]
        Some(_) => bail!("recording is not available in the browser"),
        None => None,
    };
    let mut shell = Shell {
        clock: FixedStepClock::new(options.max_ticks_per_frame),
        app,
        options,
        running: None,
        keyboard: KeyboardState::default(),
        last_frame: None,
        pending_gpu: None,
        wake: None,
        recorder,
        record_frame: 0,
        started: Instant::now(),
        rate: FrameRate {
            since: Instant::now(),
            frames: 0,
            fps: 0.0,
        },
        last_request: None,
        occluded: false,
        error: None,
        quit: false,
    };

    #[cfg(target_arch = "wasm32")]
    {
        use engine_platform::winit::platform::web::EventLoopExtWebSys;
        event_loop.set_control_flow(ControlFlow::Wait);
        shell.wake = Some(event_loop.create_proxy());
        event_loop.spawn_app(shell);
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // `about_to_wait` paces redraws; `Poll` would spin a core.
        event_loop.set_control_flow(ControlFlow::Wait);
        let run = event_loop.run_app(&mut shell);
        // Finish the video even if the loop ended badly.
        if let Some(recorder) = shell.recorder.take()
            && let Err(e) = recorder.finish()
        {
            shell.error.get_or_insert(e);
        }
        run?;
        match shell.error.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

impl<A: App> Shell<A> {
    /// Presentation time in seconds: wall-clock, or the recording clock.
    fn now(&self) -> f32 {
        if self.recorder.is_some() {
            (self.record_frame as f64 / recorder::FPS as f64) as f32
        } else {
            self.started.elapsed().as_secs_f32()
        }
    }

    /// Shortest time between redraws, or `None` to draw as fast as possible
    /// (`--no-vsync`). Natively, winit delivers a requested redraw as soon
    /// as the event loop is idle, and a Metal surface does not always block
    /// until the display refreshes (a hidden window never does), so without
    /// pacing the shell would draw tens of thousands of frames a second.
    /// Slightly shorter than the refresh period so that vsync, not this
    /// timer, sets the pace when presenting does block.
    #[cfg(not(target_arch = "wasm32"))]
    fn frame_interval(&self) -> Option<Duration> {
        if !self.options.vsync {
            return None;
        }
        let millihertz = self
            .running
            .as_ref()
            .and_then(|r| r.window.current_monitor())
            .and_then(|m| m.refresh_rate_millihertz())
            .filter(|&mhz| mhz >= 30_000)
            .unwrap_or(60_000);
        Some(Duration::from_secs_f64(0.95 * 1000.0 / f64::from(millihertz)))
    }

    /// Open the window and start setting up the GPU. Natively this
    /// finishes before returning; in the browser it completes asynchronously
    /// and [`poll_gpu`](Self::poll_gpu) picks up the result.
    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let window = engine_platform::create_window(event_loop, &self.options.window)?;
        let size = window.inner_size();
        let setup = GpuContext::new(window.clone(), size.width, size.height, self.options.vsync);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let gpu = pollster::block_on(setup)?;
            self.finish_init(window, gpu);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
            self.pending_gpu = Some((window, slot.clone()));
            // The page's event loop sleeps until something happens, and a
            // finished future is not an event: wake it explicitly.
            let wake = self.wake.clone();
            wasm_bindgen_futures::spawn_local(async move {
                *slot.borrow_mut() = Some(setup.await);
                if let Some(wake) = wake {
                    let _ = wake.send_event(());
                }
            });
        }
        Ok(())
    }

    /// In the browser, finish start-up once the GPU is ready.
    fn poll_gpu(&mut self) -> Result<()> {
        let Some((_, slot)) = &self.pending_gpu else {
            return Ok(());
        };
        let Some(result) = slot.borrow_mut().take() else {
            return Ok(());
        };
        let (window, _) = self.pending_gpu.take().expect("checked above");
        self.finish_init(window, result?);
        Ok(())
    }

    fn finish_init(&mut self, window: Arc<Window>, gpu: GpuContext) {
        let mut renderer = Renderer::new(gpu);
        // The window may have been resized while the GPU was being set up.
        let size = window.inner_size();
        renderer.resize(size.width, size.height);
        self.app.started(&mut renderer);
        // Bring the window forward and take keyboard focus unless running unattended
        // (e.g. headless screenshot/video capture). This ensures launching `danmaku`
        // from Danmaku Studio brings the game window in front of the editor on macOS.
        if !self.options.unattended() {
            window.focus_window();
        }
        self.running = Some(Running { window, renderer });
    }

    fn redraw(&mut self) {
        if self.running.is_none() {
            return;
        }
        // While recording, draw at most one frame per 1/FPS of real time so
        // play stays at normal speed on high-refresh displays.
        if self.recorder.is_some() {
            let due = self.record_frame as f64 / recorder::FPS as f64;
            if self.started.elapsed().as_secs_f64() < due {
                return;
            }
            self.record_frame += 1;
        }

        let now = Instant::now();
        let elapsed = if self.recorder.is_some() {
            // Exactly one video frame of game time per frame drawn.
            Duration::from_secs_f64(1.0 / recorder::FPS as f64)
        } else {
            self.last_frame.map_or(Duration::ZERO, |t| now - t)
        };
        self.last_frame = Some(now);
        let ticks = self.clock.advance(elapsed);

        self.rate.frames += 1;
        let secs = self.rate.since.elapsed().as_secs_f32();
        if secs >= 1.0 {
            self.rate = FrameRate {
                since: Instant::now(),
                frames: 0,
                fps: self.rate.frames as f32 / secs,
            };
            log::debug!("{:.1} fps", self.rate.fps);
        }

        let time = self.now();
        let mut quit = false;
        let mut ctx = FrameContext {
            ticks,
            alpha: self.clock.alpha(),
            time,
            keyboard: &mut self.keyboard,
            fps: self.rate.fps,
            recording: self.recorder.is_some(),
            unattended: self.options.unattended(),
            quit: &mut quit,
        };
        self.app.update(&mut ctx);

        // Screenshots are timed in game time while a run is on screen
        // (reproducible), otherwise in seconds since launch.
        let capture_due = self.app.capture_clock().unwrap_or(time as f64) >= self.options.capture_after;
        let screenshot = self.options.capture.is_some() && capture_due;
        let running = self.running.as_mut().expect("checked above");
        if screenshot || self.recorder.is_some() {
            running.renderer.request_capture();
        }
        self.app.prepare_assets(&mut running.renderer);
        running.renderer.render(&self.app.draw(&ctx));
        if quit {
            self.quit = true;
        }

        let Some(capture) = running.renderer.take_capture() else {
            return;
        };
        if let Some(recorder) = &mut self.recorder {
            let sound = recorder
                .audio_frames_per_frame()
                .map_or_else(Vec::new, |n| self.app.offline_audio(n));
            if let Err(e) = recorder.push(&capture, &sound) {
                self.error = Some(e);
                self.quit = true;
            }
            if let Some(limit) = self.options.record_seconds
                && recorder.seconds() >= limit
            {
                self.quit = true;
            }
        }
        if let (true, Some(path)) = (screenshot, &self.options.capture) {
            match capture.write_ppm(path) {
                Ok(()) => log::info!(
                    "saved {}x{} capture to {}",
                    capture.width,
                    capture.height,
                    path.display()
                ),
                Err(e) => self.error = Some(anyhow::Error::new(e).context("writing capture")),
            }
            self.quit = true;
        }
    }
}

impl<A: App> ApplicationHandler for Shell<A> {
    /// Sent when background work (the browser's GPU set-up) finishes.
    fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: ()) {
        self.about_to_wait(event_loop);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() || self.pending_gpu.is_some() {
            return;
        }
        if let Err(e) = self.init(event_loop) {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(running) = &mut self.running {
                    running.renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::Occluded(hidden) => {
                // Nobody can see a hidden window: stop drawing it, unless a
                // screenshot or video needs the frames.
                self.occluded = hidden && !self.options.unattended() && self.recorder.is_none();
                if !self.occluded {
                    // Do not count the hidden time as a stall to catch up.
                    self.last_frame = None;
                    if let Some(running) = &self.running {
                        running.window.request_redraw();
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.keyboard.clear();
                self.app.focus_lost(self.options.unattended());
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.app.key_event();
                self.keyboard.handle_event(&event);
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(e) = self.poll_gpu() {
            log::error!("could not start the GPU: {e:#}");
            self.error = Some(e);
            self.quit = true;
        }
        if self.quit {
            event_loop.exit();
            return;
        }
        let Some(running) = &self.running else {
            return;
        };
        #[cfg(target_arch = "wasm32")]
        {
            // The browser already ties redraws to the display.
            running.window.request_redraw();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.occluded {
                // Sleep until the window is shown again (`Occluded(false)`).
                event_loop.set_control_flow(ControlFlow::Wait);
                return;
            }
            let now = Instant::now();
            let due = match (self.frame_interval(), self.last_request) {
                (Some(interval), Some(last)) => last + interval,
                _ => now,
            };
            if now >= due {
                self.last_request = Some(now);
                running.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(due));
            }
        }
    }
}

/// Seconds of game time at `tick`, for [`App::capture_clock`].
pub fn tick_seconds(tick: u64) -> f64 {
    tick as f64 / TICK_RATE as f64
}

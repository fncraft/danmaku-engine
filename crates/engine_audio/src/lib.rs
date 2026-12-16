//! # engine_audio
//!
//! Music playback for the game (PLAN.md §16). It plays whatever looping
//! tracks it is handed and knows nothing about stages or bosses.
//!
//! [`Music`] drives two mixers with the same commands:
//!
//! * the **device** mixer, built on `kira`, which the player hears; and
//! * an optional [`OfflineMixer`], rendered on demand in exact frame
//!   counts, for writing a recording's soundtrack.
//!
//! Tracks (16-bit WAV or Ogg Vorbis, see [`Pcm`]) loop over their whole buffer, first frame included, with no
//! trimming. Changing tracks crossfades briefly; pausing and resuming fade
//! the bus over a few milliseconds. Positions are in sample frames of the
//! track, so the caller can keep the music locked to simulation ticks and
//! [`seek`](Music::seek) when it drifts. If no audio device can be opened,
//! playback is silent and positions come from the offline mixer (if any).

mod offline;
mod wav;

pub use offline::OfflineMixer;
pub use wav::{DecodeError, Pcm};

use kira::sound::PlaybackState;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle, StaticSoundSettings};
use kira::sound::{PlaybackPosition, Region};
use kira::{AudioManager, AudioManagerSettings, DefaultBackend, Frame, Tween};
use std::sync::Arc;
use std::time::Duration;

/// A track added with [`Music::add_track`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TrackId(usize);

/// Length of a track change crossfade (12 ticks at 120 Hz).
pub const CROSSFADE: Duration = Duration::from_millis(100);
/// Length of the fade when pausing or resuming.
pub const PAUSE_FADE: Duration = Duration::from_millis(60);

fn tween(duration: Duration) -> Tween {
    Tween {
        duration,
        ..Default::default()
    }
}

struct Device {
    manager: AudioManager<DefaultBackend>,
    /// Everything still sounding; the current track is last.
    handles: Vec<StaticSoundHandle>,
}

pub struct Music {
    tracks: Vec<(Pcm, StaticSoundData)>,
    device: Option<Device>,
    offline: Option<OfflineMixer>,
    current: Option<TrackId>,
    paused: bool,
}

impl Music {
    /// Open the default output device. On failure, logs a warning and
    /// carries on silently.
    pub fn open() -> Self {
        let mut music = Music::silent();
        music.open_device();
        music
    }

    fn try_open_device() -> Option<Device> {
        match AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()) {
            Ok(manager) => Some(Device {
                manager,
                handles: Vec::new(),
            }),
            Err(e) => {
                log::warn!("no audio output ({e}); music is muted");
                None
            }
        }
    }

    /// Open the output device now if it isn't open yet (browsers only allow
    /// audio after a user gesture, so the web build opens it on the first
    /// key press). Whatever was playing is forgotten, so the next
    /// [`play`](Self::play) starts it audibly.
    pub fn open_device(&mut self) {
        if self.device.is_some() {
            return;
        }
        self.device = Self::try_open_device();
        if self.device.is_some() {
            self.current = None;
        }
    }

    /// Whether an output device is open.
    pub fn has_device(&self) -> bool {
        self.device.is_some()
    }

    /// No output device: commands are tracked (and rendered offline, if
    /// enabled) but nothing is heard.
    pub fn silent() -> Self {
        Music {
            tracks: Vec::new(),
            device: None,
            offline: None,
            current: None,
            paused: false,
        }
    }

    /// Also mix everything offline at `sample_rate`, for
    /// [`render_offline`](Self::render_offline).
    pub fn enable_offline(&mut self, sample_rate: u32) {
        let mut mixer = OfflineMixer::new(sample_rate);
        for (pcm, _) in &self.tracks {
            mixer.add_track(pcm.clone());
        }
        self.offline = Some(mixer);
    }

    pub fn add_track(&mut self, pcm: Pcm) -> TrackId {
        let frames: Arc<[Frame]> = pcm
            .frames
            .iter()
            .map(|&[left, right]| Frame { left, right })
            .collect();
        let data = StaticSoundData {
            sample_rate: pcm.sample_rate,
            frames,
            settings: StaticSoundSettings::new(),
            slice: None,
        };
        if let Some(offline) = &mut self.offline {
            offline.add_track(pcm.clone());
        }
        self.tracks.push((pcm, data));
        TrackId(self.tracks.len() - 1)
    }

    pub fn track(&self, id: TrackId) -> &Pcm {
        &self.tracks[id.0].0
    }

    /// The track now playing (or paused), if any.
    pub fn current(&self) -> Option<TrackId> {
        self.current
    }

    /// Crossfade to `id`, starting `from` frames in.
    pub fn play(&mut self, id: TrackId, from: u64) {
        let len = self.tracks[id.0].0.len().max(1);
        let from = from % len;
        if let Some(device) = &mut self.device {
            for h in &mut device.handles {
                h.stop(tween(CROSSFADE));
            }
            device
                .handles
                .retain(|h| h.state() != PlaybackState::Stopped);
            let mut data = self.tracks[id.0].1.clone();
            data.settings = StaticSoundSettings {
                start_position: PlaybackPosition::Samples(from as usize),
                loop_region: Some(Region::from(..)),
                fade_in_tween: Some(tween(CROSSFADE)),
                ..StaticSoundSettings::new()
            };
            match device.manager.play(data) {
                Ok(mut handle) => {
                    if self.paused {
                        handle.pause(Tween::default());
                    }
                    device.handles.push(handle);
                }
                Err(e) => log::warn!("cannot play music: {e}"),
            }
        }
        if let Some(offline) = &mut self.offline {
            offline.play(id.0, from, CROSSFADE);
        }
        self.current = Some(id);
    }

    /// Fade everything out over `fade`.
    pub fn stop(&mut self, fade: Duration) {
        if let Some(device) = &mut self.device {
            for h in &mut device.handles {
                h.stop(tween(fade));
            }
        }
        if let Some(offline) = &mut self.offline {
            offline.stop(fade);
        }
        self.current = None;
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn pause(&mut self) {
        if self.paused {
            return;
        }
        self.paused = true;
        if let Some(device) = &mut self.device {
            for h in &mut device.handles {
                h.pause(tween(PAUSE_FADE));
            }
        }
        if let Some(offline) = &mut self.offline {
            offline.set_paused(true);
        }
    }

    pub fn resume(&mut self) {
        if !self.paused {
            return;
        }
        self.paused = false;
        if let Some(device) = &mut self.device {
            for h in &mut device.handles {
                h.resume(tween(PAUSE_FADE));
            }
        }
        if let Some(offline) = &mut self.offline {
            offline.set_paused(false);
        }
    }

    /// Current position in the current track, in frames.
    pub fn position(&self) -> Option<u64> {
        let id = self.current?;
        if let Some(offline) = &self.offline {
            return offline.position();
        }
        let handle = self.device.as_ref()?.handles.last()?;
        let rate = self.tracks[id.0].0.sample_rate as f64;
        Some((handle.position() * rate) as u64)
    }

    /// Jump the current track to `frame`.
    pub fn seek(&mut self, frame: u64) {
        let Some(id) = self.current else {
            return;
        };
        let (pcm, _) = &self.tracks[id.0];
        let frame = frame % pcm.len().max(1);
        if let Some(handle) = self.device.as_mut().and_then(|d| d.handles.last_mut()) {
            handle.seek_to(frame as f64 / pcm.sample_rate as f64);
        }
        if let Some(offline) = &mut self.offline {
            offline.seek(frame);
        }
    }

    /// Render the next `frames` frames of the offline mix as interleaved
    /// stereo PCM16. Empty if offline mixing is not enabled.
    pub fn render_offline(&mut self, frames: usize) -> Vec<i16> {
        self.offline
            .as_mut()
            .map_or_else(Vec::new, |m| m.render(frames))
    }
}

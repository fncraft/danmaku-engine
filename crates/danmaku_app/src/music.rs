//! Music that stays in step with the simulation.
//!
//! A [`Soundtrack`] owns the game's tracks and, once per drawn frame, is
//! told which track should be playing and which simulation tick is on
//! screen. While the simulation runs, the track position should equal
//! `(tick − anchor) × frames_per_tick` modulo the loop, where `anchor` is
//! the tick on which the track started. If the audio drifts more than
//! [`MAX_DRIFT_FRAMES`] from that (after a stall, say), it is seeked back.
//! A pause menu pauses the music with the game; while the simulation is
//! held for other reasons (a conversation), the music plays on and the
//! anchor is re-derived from the audio position when play resumes.
//!
//! Tracks loop over their whole buffer. For the lock to hold exactly, use
//! a sample rate that is a whole number of frames per tick (48 kHz is 400
//! frames per 120 Hz tick) and loops that are a whole number of ticks long.

use anyhow::{Context, Result, ensure};
use engine_audio::{Music, Pcm, TrackId};
use engine_core::TICK_RATE;
use std::time::Duration;

/// Seek back when the music is further than this from where the
/// simulation says it should be (100 ms at 48 kHz).
pub const MAX_DRIFT_FRAMES: u64 = 4800;
/// Fade when the music stops.
const STOP_FADE: Duration = Duration::from_millis(1200);

pub struct Soundtrack {
    music: Music,
    sample_rate: u32,
    /// Tick at which the current track was at frame 0 (may be negative
    /// after re-anchoring), when the track follows the simulation.
    anchor: Option<i64>,
    /// The simulation was not running last update, so re-derive the anchor
    /// before checking drift.
    reanchor: bool,
}

impl Soundtrack {
    /// An empty soundtrack. `device` opens the audio output (in the
    /// browser, open it later with [`open_device`](Self::open_device), on a
    /// user gesture); `offline` also mixes the music for recordings.
    pub fn new(sample_rate: u32, device: bool, offline: bool) -> Result<Self> {
        ensure!(
            sample_rate.is_multiple_of(TICK_RATE),
            "music sample rate {sample_rate} is not a whole number of frames per tick"
        );
        let mut music = if device {
            Music::open()
        } else {
            Music::silent()
        };
        if offline {
            music.enable_offline(sample_rate);
        }
        Ok(Soundtrack {
            music,
            sample_rate,
            anchor: None,
            reanchor: false,
        })
    }

    /// Add a track from decoded audio at the soundtrack's sample rate.
    pub fn add(&mut self, label: &str, pcm: Pcm) -> Result<TrackId> {
        ensure!(
            pcm.sample_rate == self.sample_rate,
            "{label}: sample rate {} instead of {}",
            pcm.sample_rate,
            self.sample_rate
        );
        ensure!(!pcm.is_empty(), "{label} is empty");
        Ok(self.music.add_track(pcm))
    }

    /// Add an Ogg Vorbis track.
    pub fn add_ogg(&mut self, label: &str, bytes: &[u8]) -> Result<TrackId> {
        let pcm = Pcm::from_ogg(bytes).with_context(|| format!("decoding {label}"))?;
        self.add(label, pcm)
    }

    /// Add a 16-bit PCM WAV track.
    pub fn add_wav(&mut self, label: &str, bytes: &[u8]) -> Result<TrackId> {
        let pcm = Pcm::from_wav(bytes).with_context(|| format!("decoding {label}"))?;
        self.add(label, pcm)
    }

    /// Sample frames per simulation tick.
    pub fn frames_per_tick(&self) -> u64 {
        (self.sample_rate / TICK_RATE) as u64
    }

    /// The underlying player.
    pub fn music(&self) -> &Music {
        &self.music
    }

    /// Call once per drawn frame.
    ///
    /// * `track` — what should be playing (`None` fades out);
    /// * `tick` — the simulation tick, when a run is on screen (the track
    ///   then follows it; `None` just loops it, as for a title screen);
    /// * `running` — the simulation is advancing this frame;
    /// * `paused` — the game is paused (the music pauses with it).
    pub fn update(&mut self, track: Option<TrackId>, tick: Option<u64>, running: bool, paused: bool) {
        let Some(track) = track else {
            if self.music.current().is_some() {
                self.music.stop(STOP_FADE);
            }
            self.anchor = None;
            return;
        };

        if self.music.current() != Some(track) {
            self.music.play(track, 0);
            self.anchor = tick.map(|t| t as i64);
            self.reanchor = false;
        }

        if paused {
            self.music.pause();
            return;
        }
        self.music.resume();

        let (Some(tick), Some(anchor)) = (tick, self.anchor) else {
            return;
        };
        if !running {
            self.reanchor = true;
            return;
        }
        let Some(actual) = self.music.position() else {
            return;
        };
        let fpt = self.frames_per_tick();
        let len = self.music.track(track).len().max(1);
        if self.reanchor {
            // Keep playing from wherever the music got to.
            self.anchor = Some(tick as i64 - (actual / fpt) as i64);
            self.reanchor = false;
            return;
        }
        let expected = ((tick as i64 - anchor) * fpt as i64).rem_euclid(len as i64) as u64;
        let diff = expected.abs_diff(actual);
        if diff.min(len - diff) > MAX_DRIFT_FRAMES {
            log::debug!("music drifted {} frames; seeking", diff.min(len - diff));
            self.music.seek(expected);
        }
    }

    /// Open the audio device if it isn't yet (the browser build does this
    /// on the first key press). The current track restarts on the next
    /// update.
    pub fn open_device(&mut self) {
        self.music.open_device();
        if self.music.current().is_none() {
            self.anchor = None;
        }
    }

    /// Output sample rate.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The next `frames` of the offline mix (interleaved stereo PCM16).
    pub fn render_offline(&mut self, frames: usize) -> Vec<i16> {
        self.music.render_offline(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A silent soundtrack with two 1-second tracks.
    fn soundtrack() -> (Soundtrack, TrackId, TrackId) {
        let mut s = Soundtrack::new(48_000, false, true).unwrap();
        let pcm = || Pcm {
            sample_rate: 48_000,
            frames: Arc::from(vec![[0.0f32; 2]; 48_000]),
        };
        let a = s.add("a", pcm()).unwrap();
        let b = s.add("b", pcm()).unwrap();
        (s, a, b)
    }

    #[test]
    fn follows_the_track_and_stays_locked_to_ticks() {
        let (mut s, a, b) = soundtrack();
        assert_eq!(s.frames_per_tick(), 400);
        s.update(Some(a), Some(0), true, false);
        assert_eq!(s.music.current(), Some(a));
        for tick in 1..=60 {
            s.render_offline(400);
            s.update(Some(a), Some(tick), true, false);
        }
        assert_eq!(s.music.position(), Some(60 * 400));

        // Another track starts from its beginning, on the current tick.
        s.update(Some(b), Some(60), true, false);
        assert_eq!(s.music.current(), Some(b));
        for tick in 61..=90 {
            s.render_offline(400);
            s.update(Some(b), Some(tick), true, false);
        }
        assert_eq!(s.music.position(), Some(30 * 400));

        // A stall: the simulation jumps ahead and the music is seeked to
        // match, wrapping round the 1 s loop.
        s.update(Some(b), Some(400), true, false);
        assert_eq!(s.music.position(), Some((340 * 400) % 48_000));

        // Paused, then stopped.
        s.update(Some(b), Some(200), false, true);
        assert!(s.music.paused());
        s.update(None, Some(200), false, false);
        assert_eq!(s.music.current(), None);
    }

    #[test]
    fn a_held_simulation_lets_the_music_run_and_reanchors() {
        let (mut s, a, _) = soundtrack();
        s.update(Some(a), Some(1000), true, false);
        for _ in 0..30 {
            s.render_offline(800);
            s.update(Some(a), Some(1000), false, false);
        }
        let pos = s.music.position().unwrap();
        assert_eq!(pos, 24_000);
        s.update(Some(a), Some(1000), true, false);
        s.render_offline(400);
        s.update(Some(a), Some(1001), true, false);
        assert_eq!(s.music.position(), Some(pos + 400));
    }

    #[test]
    fn rejects_mismatched_sample_rates() {
        assert!(Soundtrack::new(44_100, false, false).is_err());
        let mut s = Soundtrack::new(48_000, false, false).unwrap();
        let pcm = Pcm {
            sample_rate: 44_100,
            frames: Arc::from(vec![[0.0f32; 2]; 10]),
        };
        assert!(s.add("x", pcm).is_err());
    }
}

//! A deterministic software mixer that mirrors the device mixer's commands
//! and renders exact frame counts on demand (for recordings).

use crate::Pcm;
use std::time::Duration;

struct Voice {
    track: usize,
    /// Position in track frames (fractional when resampling).
    position: f64,
    gain: f32,
    target: f32,
    /// Gain change per output frame towards `target`.
    step: f32,
    /// Remove once faded to silence.
    stopping: bool,
}

pub struct OfflineMixer {
    sample_rate: u32,
    tracks: Vec<Pcm>,
    /// Sounding voices; the current track is last (unless stopping).
    voices: Vec<Voice>,
    paused: bool,
}

impl OfflineMixer {
    pub fn new(sample_rate: u32) -> Self {
        OfflineMixer {
            sample_rate,
            tracks: Vec::new(),
            voices: Vec::new(),
            paused: false,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub(crate) fn add_track(&mut self, pcm: Pcm) {
        self.tracks.push(pcm);
    }

    fn fade_step(&self, fade: Duration) -> f32 {
        let frames = (fade.as_secs_f64() * self.sample_rate as f64).max(1.0);
        (1.0 / frames) as f32
    }

    pub(crate) fn play(&mut self, track: usize, from: u64, fade: Duration) {
        self.stop(fade);
        let step = self.fade_step(fade);
        self.voices.push(Voice {
            track,
            position: from as f64,
            gain: 0.0,
            target: 1.0,
            step,
            stopping: false,
        });
    }

    pub(crate) fn stop(&mut self, fade: Duration) {
        let step = self.fade_step(fade);
        for v in &mut self.voices {
            v.target = 0.0;
            v.step = step;
            v.stopping = true;
        }
    }

    pub(crate) fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    fn current(&self) -> Option<&Voice> {
        self.voices.last().filter(|v| !v.stopping)
    }

    pub(crate) fn position(&self) -> Option<u64> {
        self.current().map(|v| v.position as u64)
    }

    pub(crate) fn seek(&mut self, frame: u64) {
        if let Some(v) = self.voices.last_mut().filter(|v| !v.stopping) {
            v.position = frame as f64;
        }
    }

    /// The next `frames` output frames, interleaved stereo PCM16.
    pub fn render(&mut self, frames: usize) -> Vec<i16> {
        let mut out = vec![0i16; frames * 2];
        if self.paused {
            return out;
        }
        let mut mix = vec![[0f32; 2]; frames];
        for v in &mut self.voices {
            let pcm = &self.tracks[v.track];
            let len = pcm.frames.len();
            if len == 0 {
                continue;
            }
            let advance = pcm.sample_rate as f64 / self.sample_rate as f64;
            for m in &mut mix {
                let i = v.position as usize % len;
                let [l, r] = pcm.frames[i];
                m[0] += l * v.gain;
                m[1] += r * v.gain;
                v.gain = if v.gain < v.target {
                    (v.gain + v.step).min(v.target)
                } else {
                    (v.gain - v.step).max(v.target)
                };
                // Loop the whole buffer.
                v.position = (v.position + advance) % len as f64;
            }
        }
        self.voices.retain(|v| !(v.stopping && v.gain <= 0.0));
        for (o, m) in out.as_chunks_mut::<2>().0.iter_mut().zip(&mix) {
            *o = m.map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Music, Pcm, wav::wav_bytes};

    fn ramp(len: i16) -> Pcm {
        let frames: Vec<[i16; 2]> = (0..len).map(|i| [i * 100, -i * 100]).collect();
        Pcm::from_wav(&wav_bytes(48_000, &frames)).unwrap()
    }

    #[test]
    fn loops_the_whole_buffer_and_tracks_position() {
        let mut music = Music::silent();
        music.enable_offline(48_000);
        let t = music.add_track(ramp(10));
        music.play(t, 0);
        music.render_offline(25);
        assert_eq!(music.position(), Some(5));
        music.seek(13);
        assert_eq!(music.position(), Some(3));
    }

    #[test]
    fn fades_in_then_reaches_full_level() {
        let mut m = OfflineMixer::new(48_000);
        m.add_track(Pcm {
            sample_rate: 48_000,
            frames: vec![[0.5, 0.5]; 100].into(),
        });
        m.play(0, 0, Duration::from_secs_f64(10.0 / 48_000.0));
        let out = m.render(20);
        assert_eq!(out[0], 0, "starts silent");
        assert_eq!(out[38], (0.5 * 32767.0) as i16, "full after the fade");
    }

    #[test]
    fn pausing_freezes_position_and_silences() {
        let mut music = Music::silent();
        music.enable_offline(48_000);
        let t = music.add_track(ramp(100));
        music.play(t, 0);
        music.render_offline(10);
        music.pause();
        let out = music.render_offline(10);
        assert!(out.iter().all(|&s| s == 0));
        assert_eq!(music.position(), Some(10));
        music.resume();
        music.render_offline(5);
        assert_eq!(music.position(), Some(15));
    }

    #[test]
    fn changing_tracks_crossfades_out_the_old_one() {
        let mut m = OfflineMixer::new(48_000);
        for _ in 0..2 {
            m.add_track(Pcm {
                sample_rate: 48_000,
                frames: vec![[0.25, 0.25]; 64].into(),
            });
        }
        let fade = Duration::from_secs_f64(8.0 / 48_000.0);
        m.play(0, 0, fade);
        m.render(16);
        m.play(1, 0, fade);
        assert_eq!(m.voices.len(), 2);
        m.render(16);
        assert_eq!(m.voices.len(), 1, "old voice removed once silent");
        assert_eq!(m.position(), Some(16));
    }
}

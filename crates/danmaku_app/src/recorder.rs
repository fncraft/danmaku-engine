//! `--record <file>`: encode the game to a video file with ffmpeg.
//!
//! Every presented frame is read back from the GPU and piped as raw RGB
//! into an `ffmpeg` child process (found on `PATH`). While recording, the
//! game runs on a fixed clock of exactly 1 / [`FPS`] seconds per frame, so
//! the video is frame-perfect: if encoding can't keep up, the game slows
//! down rather than dropping or duplicating frames. On fast machines the
//! loop is paced to real time so the game still plays normally.
//!
//! The output is H.264 (yuv420p, widely playable) capped at 1080 lines;
//! the container follows the file extension (`.mp4`, `.mov`, `.mkv`).
//!
//! With music, each video frame comes with exactly 1 / FPS s of the
//! offline mix. The picture is encoded to a hidden temporary `.mkv` and the
//! sound to a hidden temporary `.wav` beside the output; when recording
//! ends, ffmpeg muxes them into the requested file (AAC audio) and the
//! temporaries are removed.

use anyhow::{Context, Result, bail, ensure};
use engine_render::Capture;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

/// Video frame rate; each recorded frame advances the game by 1 / FPS s.
pub const FPS: u32 = 60;
/// Output height limit; larger (Retina) frames are scaled down.
const MAX_HEIGHT: u32 = 1080;

pub struct Recorder {
    path: PathBuf,
    /// Present when recording sound.
    audio: Option<AudioTrack>,
    /// Started on the first frame, once its size is known.
    encoder: Option<Encoder>,
    frames: u64,
    skipped: u64,
}

/// The soundtrack, streamed to a temporary WAV file.
struct AudioTrack {
    path: PathBuf,
    video_path: PathBuf,
    sample_rate: u32,
    file: BufWriter<File>,
    frames: u64,
}

struct Encoder {
    child: Child,
    stdin: ChildStdin,
    size: (u32, u32),
}

impl Recorder {
    /// Check that ffmpeg can be run; encoding starts with the first frame.
    /// With `audio_rate`, every frame also carries stereo PCM16 sound at
    /// that sample rate.
    pub fn new(path: PathBuf, audio_rate: Option<u32>) -> Result<Self> {
        let probe = Command::new("ffmpeg")
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match probe {
            Ok(status) if status.success() => {}
            Ok(status) => bail!("`ffmpeg -version` failed ({status})"),
            Err(e) => {
                bail!("--record needs ffmpeg on PATH ({e}); install it with `brew install ffmpeg`")
            }
        }
        let audio = audio_rate
            .map(|rate| AudioTrack::create(&path, rate))
            .transpose()?;
        Ok(Recorder {
            path,
            audio,
            encoder: None,
            frames: 0,
            skipped: 0,
        })
    }

    /// Seconds of video recorded so far.
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / FPS as f64
    }

    /// Audio frames that go with each video frame.
    pub fn audio_frames_per_frame(&self) -> Option<usize> {
        self.audio.as_ref().map(|a| (a.sample_rate / FPS) as usize)
    }

    /// Append one frame and, when recording sound, its slice of audio
    /// (interleaved stereo, [`audio_frames_per_frame`] frames). The first
    /// frame fixes the video size; frames of another size (the window was
    /// resized) are skipped, with their sound, and a warning.
    ///
    /// [`audio_frames_per_frame`]: Self::audio_frames_per_frame
    pub fn push(&mut self, frame: &Capture, sound: &[i16]) -> Result<()> {
        let size = (frame.width, frame.height);
        if self.encoder.is_none() {
            let target = self.audio.as_ref().map_or(&self.path, |a| &a.video_path);
            self.encoder = Some(Encoder::spawn(target, size)?);
        }
        let encoder = self.encoder.as_mut().expect("just started");
        if size != encoder.size {
            if self.skipped == 0 {
                log::warn!(
                    "window resized while recording ({}x{} → {}x{}); skipping frames until it returns",
                    encoder.size.0,
                    encoder.size.1,
                    size.0,
                    size.1
                );
            }
            self.skipped += 1;
            return Ok(());
        }
        encoder
            .stdin
            .write_all(&frame.rgb)
            .context("ffmpeg stopped accepting frames (see its output above)")?;
        if let Some(audio) = &mut self.audio {
            audio.write(sound)?;
        }
        self.frames += 1;
        Ok(())
    }

    /// Close the stream and wait for ffmpeg to finish the file.
    pub fn finish(mut self) -> Result<()> {
        let Some(Encoder { child, stdin, .. }) = self.encoder.take() else {
            log::warn!(
                "no frames were recorded; {} not written",
                self.path.display()
            );
            return Ok(());
        };
        drop(stdin); // end of input
        let output = child.wait_with_output().context("waiting for ffmpeg")?;
        if !output.status.success() {
            bail!(
                "ffmpeg failed ({}):\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
        }
        if let Some(audio) = self.audio.take() {
            audio.mux_into(&self.path)?;
        }
        log::info!(
            "saved {:.1} s of video ({} frames) to {}",
            self.seconds(),
            self.frames,
            self.path.display()
        );
        if self.skipped > 0 {
            log::warn!("{} frames of a different size were skipped", self.skipped);
        }
        Ok(())
    }
}

impl Encoder {
    fn spawn(path: &Path, (width, height): (u32, u32)) -> Result<Self> {
        // Even dimensions for yuv420p; Retina-sized frames come down to
        // MAX_HEIGHT with Lanczos, which keeps the pixel art sharp.
        let scale = format!("scale=-2:'min(ih,{MAX_HEIGHT})':flags=lanczos,setsar=1");
        let mut child = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24"])
            .args(["-s", &format!("{width}x{height}")])
            .args(["-framerate", &FPS.to_string()])
            .args(["-i", "-"])
            .args(["-vf", &scale])
            .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"])
            .args(["-pix_fmt", "yuv420p"])
            .args(faststart(path))
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("starting ffmpeg")?;
        let stdin = child.stdin.take().context("ffmpeg has no stdin")?;
        log::info!(
            "recording {width}x{height} at {FPS} fps to {}",
            path.display()
        );
        Ok(Encoder {
            child,
            stdin,
            size: (width, height),
        })
    }
}

/// `-movflags +faststart` for QuickTime-family containers (playable while
/// downloading); other muxers don't take it.
fn faststart(path: &Path) -> &'static [&'static str] {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ["mp4", "mov", "m4v"].contains(&ext.to_ascii_lowercase().as_str()) {
        &["-movflags", "+faststart"]
    } else {
        &[]
    }
}

/// A hidden sibling of `path`: `dir/.stem.suffix`.
fn temporary(path: &Path, suffix: &str) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("recording");
    path.with_file_name(format!(".{stem}.{suffix}"))
}

impl AudioTrack {
    fn create(output: &Path, sample_rate: u32) -> Result<Self> {
        ensure!(
            sample_rate.is_multiple_of(FPS),
            "audio rate {sample_rate} is not a whole number of samples per frame"
        );
        let path = temporary(output, "audio.wav");
        let mut file = BufWriter::new(
            File::create(&path).with_context(|| format!("creating {}", path.display()))?,
        );
        // Sizes are patched in when the recording ends.
        write_wav_header(&mut file, sample_rate, 0)?;
        Ok(AudioTrack {
            path,
            video_path: temporary(output, "video.mkv"),
            sample_rate,
            file,
            frames: 0,
        })
    }

    fn write(&mut self, sound: &[i16]) -> Result<()> {
        ensure!(
            sound.len() == (self.sample_rate / FPS) as usize * 2,
            "expected {} audio frames per video frame, got {}",
            self.sample_rate / FPS,
            sound.len() / 2
        );
        let bytes: Vec<u8> = sound.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.file.write_all(&bytes)?;
        self.frames += (sound.len() / 2) as u64;
        Ok(())
    }

    /// Finish the WAV, mux it with the video into `output`, and remove both
    /// temporaries.
    fn mux_into(mut self, output: &Path) -> Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        write_wav_header(&mut self.file, self.sample_rate, self.frames)?;
        self.file.flush()?;
        drop(self.file);
        let result = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .arg("-i")
            .arg(&self.video_path)
            .arg("-i")
            .arg(&self.path)
            .args(["-map", "0:v", "-map", "1:a", "-c:v", "copy"])
            .args(["-c:a", "aac", "-b:a", "192k", "-shortest"])
            .args(faststart(output))
            .arg(output)
            .output()
            .context("starting ffmpeg to add the soundtrack")?;
        if !result.status.success() {
            bail!(
                "adding the soundtrack failed ({}); the parts are kept at {} and {}:\n{}",
                result.status,
                self.video_path.display(),
                self.path.display(),
                String::from_utf8_lossy(&result.stderr)
            );
        }
        for temp in [&self.video_path, &self.path] {
            if let Err(e) = std::fs::remove_file(temp) {
                log::warn!("could not remove {}: {e}", temp.display());
            }
        }
        Ok(())
    }
}

/// A 44-byte header for stereo PCM16.
fn write_wav_header(out: &mut impl Write, sample_rate: u32, frames: u64) -> Result<()> {
    let data = u32::try_from(frames * 4).context("recording too long for WAV")?;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + data).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?; // PCM
    out.write_all(&2u16.to_le_bytes())?; // stereo
    out.write_all(&sample_rate.to_le_bytes())?;
    out.write_all(&(sample_rate * 4).to_le_bytes())?;
    out.write_all(&4u16.to_le_bytes())?;
    out.write_all(&16u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&data.to_le_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_round_trips_through_the_decoder() {
        let mut bytes = Vec::new();
        write_wav_header(&mut bytes, 48_000, 2).unwrap();
        for s in [100i16, -100, 200, -200] {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let pcm = engine_audio::Pcm::from_wav(&bytes).unwrap();
        assert_eq!(pcm.sample_rate, 48_000);
        assert_eq!(pcm.len(), 2);
    }

    #[test]
    fn temporaries_are_hidden_siblings() {
        let p = Path::new("/tmp/clips/run.mp4");
        assert_eq!(
            temporary(p, "audio.wav"),
            Path::new("/tmp/clips/.run.audio.wav")
        );
        assert_eq!(faststart(p), ["-movflags", "+faststart"]);
        assert!(faststart(Path::new("a.mkv")).is_empty());
    }
}

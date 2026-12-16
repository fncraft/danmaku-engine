//! Decoding: a minimal RIFF/WAVE reader for 16-bit PCM, and Ogg Vorbis via
//! `lewton`. Both yield stereo frames (mono is duplicated).

use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DecodeError {
    #[error("not a RIFF/WAVE file")]
    NotWave,
    #[error("truncated {0} chunk")]
    Truncated(&'static str),
    #[error("missing {0} chunk")]
    Missing(&'static str),
    #[error("unsupported format: {0}")]
    Unsupported(String),
    #[error("Ogg Vorbis: {0}")]
    Vorbis(String),
}

/// Decoded audio: stereo frames as `[left, right]` in `-1.0..=1.0`.
#[derive(Clone, Debug)]
pub struct Pcm {
    pub sample_rate: u32,
    pub frames: Arc<[[f32; 2]]>,
}

impl Pcm {
    pub fn len(&self) -> u64 {
        self.frames.len() as u64
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Decode an Ogg Vorbis file, mono or stereo. The stream's final
    /// granule position trims the end, so the length is sample-exact.
    pub fn from_ogg(bytes: &[u8]) -> Result<Self, DecodeError> {
        let vorbis = |e: lewton::VorbisError| DecodeError::Vorbis(e.to_string());
        let mut reader = lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes))
            .map_err(vorbis)?;
        let channels = reader.ident_hdr.audio_channels as usize;
        if !(1..=2).contains(&channels) {
            return Err(DecodeError::Unsupported(format!(
                "{channels} channels (need mono or stereo)"
            )));
        }
        let mut frames = Vec::new();
        while let Some(samples) = reader.read_dec_packet_itl().map_err(vorbis)? {
            for f in samples.chunks_exact(channels) {
                let l = f[0] as f32 / 32768.0;
                let r = if channels == 2 {
                    f[1] as f32 / 32768.0
                } else {
                    l
                };
                frames.push([l, r]);
            }
        }
        // The final granule position is the exact number of samples. lewton
        // trims the last packet to it only in some page layouts, so trim
        // here as well.
        if let Some(total) = reader.get_last_absgp() {
            frames.truncate(total as usize);
        }
        Ok(Pcm {
            sample_rate: reader.ident_hdr.audio_sample_rate,
            frames: frames.into(),
        })
    }

    /// Decode a 16-bit PCM WAV file (mono is duplicated to both channels).
    pub fn from_wav(bytes: &[u8]) -> Result<Self, DecodeError> {
        if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(DecodeError::NotWave);
        }
        let mut format = None;
        let mut data = None;
        let mut at = 12;
        while at + 8 <= bytes.len() {
            let id = &bytes[at..at + 4];
            let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
            let body = at + 8;
            let end = body.checked_add(size).filter(|&e| e <= bytes.len());
            match id {
                b"fmt " => {
                    let end = end.ok_or(DecodeError::Truncated("fmt"))?;
                    if size < 16 {
                        return Err(DecodeError::Truncated("fmt"));
                    }
                    format = Some(&bytes[body..end]);
                }
                b"data" => data = Some(&bytes[body..end.ok_or(DecodeError::Truncated("data"))?]),
                _ => {}
            }
            // Chunks are padded to an even length.
            at = body + size + (size & 1);
        }
        let fmt = format.ok_or(DecodeError::Missing("fmt"))?;
        let data = data.ok_or(DecodeError::Missing("data"))?;
        let u16_at = |i: usize| u16::from_le_bytes([fmt[i], fmt[i + 1]]);
        let (tag, channels, bits) = (u16_at(0), u16_at(2), u16_at(14));
        let sample_rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
        if tag != 1 || bits != 16 || !(1..=2).contains(&channels) {
            return Err(DecodeError::Unsupported(format!(
                "format tag {tag}, {channels} channels, {bits} bits (need 16-bit PCM, mono or stereo)"
            )));
        }
        let sample = |i: usize| i16::from_le_bytes([data[2 * i], data[2 * i + 1]]) as f32 / 32768.0;
        let channels = channels as usize;
        let frames: Arc<[[f32; 2]]> = (0..data.len() / (2 * channels))
            .map(|f| {
                let l = sample(f * channels);
                let r = if channels == 2 { sample(f * 2 + 1) } else { l };
                [l, r]
            })
            .collect();
        Ok(Pcm {
            sample_rate,
            frames,
        })
    }
}

#[cfg(test)]
pub(crate) fn wav_bytes(sample_rate: u32, frames: &[[i16; 2]]) -> Vec<u8> {
    let data_len = (frames.len() * 4) as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for [l, r] in frames {
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_stereo_pcm16() {
        let bytes = wav_bytes(48_000, &[[0, 16384], [-32768, 32767]]);
        let pcm = Pcm::from_wav(&bytes).unwrap();
        assert_eq!(pcm.sample_rate, 48_000);
        assert_eq!(pcm.len(), 2);
        assert_eq!(pcm.frames[0], [0.0, 0.5]);
        assert_eq!(pcm.frames[1][0], -1.0);
    }

    #[test]
    fn rejects_bytes_that_are_not_ogg() {
        assert!(matches!(
            Pcm::from_ogg(b"RIFF....WAVE"),
            Err(DecodeError::Vorbis(_))
        ));
    }

    #[test]
    fn rejects_other_formats() {
        assert_eq!(Pcm::from_wav(b"nope").unwrap_err(), DecodeError::NotWave);
        let mut bytes = wav_bytes(48_000, &[[0, 0]]);
        bytes[34] = 24; // bits per sample
        assert!(matches!(
            Pcm::from_wav(&bytes),
            Err(DecodeError::Unsupported(_))
        ));
    }
}

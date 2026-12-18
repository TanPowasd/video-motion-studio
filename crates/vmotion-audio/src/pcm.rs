//! Audio decoding (`symphonia`), WAV writer, and deterministic synth track generator.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use thiserror::Error;

/// Errors returned by `vmotion-audio`.
#[derive(Debug, Error)]
pub enum AudioError {
    /// Underlying filesystem I/O error.
    #[error("audio I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Container or codec decoding error.
    #[error("audio decode error: {0}")]
    Decode(String),
    /// Audio file contains no supported audio tracks.
    #[error("no decodable audio stream found")]
    NoAudioTrack,
    /// Invalid audio parameter.
    #[error("invalid audio parameter: {0}")]
    InvalidParam(&'static str),
}

/// Decoded interleaved floating-point PCM audio track in `[-1.0, 1.0]`.
#[derive(Debug, Clone)]
pub struct AudioTrack {
    /// Sample rate in Hz (e.g. `48_000`).
    pub sample_rate: u32,
    /// Channel count (`1` mono, `2` stereo).
    pub channels: u16,
    /// Interleaved PCM samples (`frame_count * channels`).
    pub samples: Vec<f32>,
}

impl AudioTrack {
    /// Total number of audio sample frames (per channel).
    #[inline]
    pub fn num_frames(&self) -> usize {
        if self.channels == 0 {
            return 0;
        }
        self.samples.len() / usize::from(self.channels)
    }

    /// Track duration in seconds.
    #[inline]
    pub fn duration_seconds(&self) -> f64 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        self.num_frames() as f64 / f64::from(self.sample_rate)
    }

    /// Mix down to mono `f32` samples for FFT / waveform analysis.
    pub fn to_mono(&self) -> Vec<f32> {
        let ch = usize::from(self.channels.max(1));
        if ch == 1 {
            return self.samples.clone();
        }
        let inv = 1.0 / (ch as f32);
        let frames = self.num_frames();
        let mut mono = Vec::with_capacity(frames);
        for f in 0..frames {
            let mut sum = 0.0f32;
            let base = f * ch;
            for c in 0..ch {
                sum += self.samples[base + c];
            }
            mono.push(sum * inv);
        }
        mono
    }

    /// Decode an audio file (WAV / FLAC / MP3 / OGG) into interleaved f32 PCM.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, AudioError> {
        let path = path.as_ref();
        let file = File::open(path)?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let mut format = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|e| AudioError::Decode(e.to_string()))?;

        let (track_id, audio_params) = format
            .tracks()
            .iter()
            .find_map(|t| match t.codec_params.as_ref() {
                Some(CodecParameters::Audio(ap)) => Some((t.id, ap.clone())),
                _ => None,
            })
            .ok_or(AudioError::NoAudioTrack)?;

        let sample_rate = audio_params.sample_rate.unwrap_or(48_000);
        let mut channels = audio_params
            .channels
            .as_ref()
            .map(|c| c.count() as u16)
            .unwrap_or(2);

        let mut decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&audio_params, &AudioDecoderOptions::default())
            .map_err(|e| AudioError::Decode(e.to_string()))?;

        let mut samples = Vec::new();
        let mut chunk = Vec::<f32>::new();

        while let Some(packet) = format
            .next_packet()
            .map_err(|e| AudioError::Decode(e.to_string()))?
        {
            if packet.track_id != track_id {
                continue;
            }
            let decoded = match decoder.decode(&packet) {
                Ok(d) => d,
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(SymphoniaError::ResetRequired) => {
                    decoder.reset();
                    continue;
                }
                Err(e) => return Err(AudioError::Decode(e.to_string())),
            };
            channels = decoded.spec().channels().count() as u16;
            chunk.clear();
            decoded.copy_to_vec_interleaved::<f32>(&mut chunk);
            samples.extend_from_slice(&chunk);
        }

        Ok(Self {
            sample_rate,
            channels,
            samples,
        })
    }

    /// Write this track to a 16-bit PCM RIFF WAV file for muxing into hardware-encoded MP4s.
    pub fn write_wav_16bit(&self, path: impl AsRef<Path>) -> Result<(), AudioError> {
        if self.sample_rate == 0 || self.channels == 0 {
            return Err(AudioError::InvalidParam(
                "sample_rate and channels must be non-zero",
            ));
        }
        let mut w = BufWriter::new(File::create(path)?);
        let data_bytes = (self.samples.len() * 2) as u32;
        let riff_size = 36u32.saturating_add(data_bytes);
        let byte_rate = self.sample_rate * u32::from(self.channels) * 2;
        let block_align = self.channels * 2;

        w.write_all(b"RIFF")?;
        w.write_all(&riff_size.to_le_bytes())?;
        w.write_all(b"WAVE")?;
        w.write_all(b"fmt ")?;
        w.write_all(&16u32.to_le_bytes())?;
        w.write_all(&1u16.to_le_bytes())?; // PCM
        w.write_all(&self.channels.to_le_bytes())?;
        w.write_all(&self.sample_rate.to_le_bytes())?;
        w.write_all(&byte_rate.to_le_bytes())?;
        w.write_all(&block_align.to_le_bytes())?;
        w.write_all(&16u16.to_le_bytes())?; // bits per sample
        w.write_all(b"data")?;
        w.write_all(&data_bytes.to_le_bytes())?;

        for &s in &self.samples {
            let clamped = s.clamp(-1.0, 1.0);
            let q = (clamped * 32767.0).round() as i16;
            w.write_all(&q.to_le_bytes())?;
        }
        w.flush()?;
        Ok(())
    }

    /// Synthesize a deterministic, beat-synced electronic/cyberpunk benchmark soundtrack
    /// with sub-bass kicks, snare/hi-hat transients, minor arpeggios, and dramatic energy drops.
    pub fn synthesize_cyber_pv(duration_seconds: f64, bpm: f64, sample_rate: u32) -> Self {
        let total_frames = (duration_seconds.max(0.1) * f64::from(sample_rate)).ceil() as usize;
        let mut samples = Vec::with_capacity(total_frames * 2);
        let beat_dur = 60.0 / bpm.max(40.0);
        let sixteenth_dur = beat_dur * 0.25;

        // D-minor cyber arpeggio frequencies (Hz)
        const ARP_NOTES: [f64; 8] = [
            293.66, 349.23, 440.00, 523.25, 587.33, 523.25, 440.00, 329.63,
        ];
        const BASS_ROOTS: [f64; 4] = [73.42, 58.27, 65.41, 82.41]; // D2, Bb1, C2, E2

        for i in 0..total_frames {
            let t = i as f64 / f64::from(sample_rate);
            let beat_pos = t / beat_dur;
            let beat_frac = beat_pos.fract();
            let beat_idx = beat_pos.floor() as usize;
            let bar_idx = beat_idx / 4;

            // Section intensity curve: builds into crimson drop around 60% of duration
            let norm = t / duration_seconds.max(1e-3);
            let drop_energy = if (0.58..0.92).contains(&norm) {
                1.0
            } else if norm < 0.15 {
                0.45 + 0.4 * (norm / 0.15)
            } else if norm >= 0.92 {
                ((1.0 - norm) / 0.08).clamp(0.0, 1.0)
            } else {
                0.85
            };

            // 1. Punchy pitch-swept kick on every quarter beat
            let kick_t = beat_frac * beat_dur;
            let kick_freq = 44.0 + 130.0 * (-kick_t * 28.0).exp();
            let kick_env = (-kick_t * 10.5).exp();
            let kick = (2.0 * std::f64::consts::PI * kick_freq * kick_t).sin() * kick_env * 0.55;

            // 2. Crisp off-beat hi-hat / snare noise bursts (deterministic hash noise)
            let sixteenth_pos = t / sixteenth_dur;
            let sixteenth_idx = sixteenth_pos.floor() as usize;
            let sixteenth_t = sixteenth_pos.fract() * sixteenth_dur;
            let hash_noise = {
                let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                x ^= x >> 30;
                x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                ((x >> 40) as f64 / ((1u64 << 24) as f64)) * 2.0 - 1.0
            };
            let hat_accent = if sixteenth_idx % 4 == 2 { 0.24 } else { 0.09 };
            let hat = hash_noise * (-sixteenth_t * 55.0).exp() * hat_accent;
            let snare = if beat_idx % 4 == 1 || beat_idx % 4 == 3 {
                hash_noise * (-kick_t * 18.0).exp() * 0.26
            } else {
                0.0
            };

            // 3. Rolling sawtooth bass with sidechain ducking on kick
            let sidechain = 1.0 - 0.72 * (-kick_t * 12.0).exp();
            let bass_hz = BASS_ROOTS[bar_idx % BASS_ROOTS.len()];
            let bass_phase = (t * bass_hz).fract();
            let bass = ((bass_phase * 2.0 - 1.0) * 0.45
                + (2.0 * std::f64::consts::PI * bass_hz * t).sin() * 0.55)
                * sidechain
                * 0.26;

            // 4. Shimmering stereo cyber arpeggio
            let arp_hz = ARP_NOTES[sixteenth_idx % ARP_NOTES.len()]
                * if norm >= 0.58 { 2.0 } else { 1.0 };
            let arp_env = (-sixteenth_t * 14.0).exp();
            let arp_l = (2.0 * std::f64::consts::PI * arp_hz * t).sin() * arp_env * 0.19;
            let arp_r =
                (2.0 * std::f64::consts::PI * (arp_hz * 1.003) * t).sin() * arp_env * 0.19;

            // 5. Lush dark synth pad
            let pad_hz = BASS_ROOTS[bar_idx % BASS_ROOTS.len()] * 4.0;
            let pad = ((2.0 * std::f64::consts::PI * pad_hz * t).sin()
                + 0.5 * (2.0 * std::f64::consts::PI * pad_hz * 1.5 * t).sin())
                * 0.09
                * sidechain;

            // Soft limiter (`tanh`) keeps peaks crisp and prevents clipping
            let l = ((kick + bass + snare + hat + arp_l + pad) * drop_energy).tanh() as f32;
            let r = ((kick + bass + snare + hat * 0.9 + arp_r + pad) * drop_energy).tanh() as f32;
            samples.push(l);
            samples.push(r);
        }

        Self {
            sample_rate,
            channels: 2,
            samples,
        }
    }
}

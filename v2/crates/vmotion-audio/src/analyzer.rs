//! 2048-point Hann-windowed FFT analyzer producing GPU-ready 128-band spectrum + 512-sample waveform.

use crate::pcm::AudioTrack;
use rustfft::{FftPlanner, num_complex::Complex};
use std::f32::consts::TAU;
use vmotion_core::{
    AUDIO_SPECTRUM_BINS, AUDIO_WAVEFORM_SAMPLES, AudioGpuFrame, BeatClock, Rational,
};

const FFT_SIZE: usize = 2048;

/// Pre-analyzed per-video-frame audio timeline enabling O(1) random seeking and zero-copy GPU upload.
#[derive(Debug, Clone)]
pub struct AudioTimeline {
    /// Precomputed GPU audio frames indexed by video frame number.
    frames: Vec<AudioGpuFrame>,
    /// Fallback silent frame for out-of-range queries.
    silent: AudioGpuFrame,
    /// Frame rate used when converting frame indices back into beat-cut timestamps.
    fps: Rational,
}

/// Detected musical beat/onset hit peak for automatic beat-cut editing ("卡点剪辑").
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatPeak {
    /// Video frame index of the hit.
    pub frame: u64,
    /// Exact timestamp in seconds.
    pub seconds: f64,
    /// Normalized impact strength `[0, 1]`.
    pub strength: f32,
}

impl AudioTimeline {
    /// Analyze an entire `AudioTrack` into per-video-frame `AudioGpuFrame` entries.
    pub fn analyze(
        track: &AudioTrack,
        fps: Rational,
        total_video_frames: u64,
        beat_clock: Option<BeatClock>,
    ) -> Self {
        let mono = track.to_mono();
        let sample_rate = f32::from(track.sample_rate.max(1) as u16)
            .max(track.sample_rate as f32);

        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);

        // Precompute Hann window
        let window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (TAU * i as f32 / (FFT_SIZE - 1) as f32).cos()))
            .collect();
        let window_sum: f32 = window.iter().sum();

        // Precompute log-spaced frequency bin edges from 24 Hz to min(18 kHz, Nyquist)
        let f_min = 24.0f32;
        let f_max = (sample_rate * 0.48).min(18_000.0).max(f_min * 2.0);
        let ratio = (f_max / f_min).powf(1.0 / AUDIO_SPECTRUM_BINS as f32);
        let hz_per_bin = sample_rate / FFT_SIZE as f32;
        let max_fft_bin = FFT_SIZE / 2;

        let mut bin_ranges = [(0usize, 1usize); AUDIO_SPECTRUM_BINS];
        for (b, range) in bin_ranges.iter_mut().enumerate() {
            let lo_hz = f_min * ratio.powi(b as i32);
            let hi_hz = lo_hz * ratio;
            let lo = ((lo_hz / hz_per_bin).floor() as usize).clamp(1, max_fft_bin - 1);
            let hi = ((hi_hz / hz_per_bin).ceil() as usize).clamp(lo + 1, max_fft_bin);
            *range = (lo, hi);
        }

        let mut scratch = vec![Complex::new(0.0f32, 0.0f32); FFT_SIZE];
        let mut prev_spectrum = [0.0f32; AUDIO_SPECTRUM_BINS];
        let mut smooth_spectrum = [0.0f32; AUDIO_SPECTRUM_BINS];
        let mut frames = Vec::with_capacity(total_video_frames as usize);

        for frame_idx in 0..total_video_frames {
            let seconds = fps.frame_to_seconds(frame_idx);
            let center_sample = (seconds * f64::from(track.sample_rate)).round() as isize;
            let start_sample = center_sample - (FFT_SIZE as isize / 2);

            // Fill FFT buffer + compute RMS / peak
            let mut sum_sq = 0.0f32;
            let mut peak = 0.0f32;
            for (k, slot) in scratch.iter_mut().enumerate() {
                let s_idx = start_sample + k as isize;
                let sample = if s_idx >= 0 && (s_idx as usize) < mono.len() {
                    mono[s_idx as usize]
                } else {
                    0.0
                };
                sum_sq += sample * sample;
                peak = peak.max(sample.abs());
                *slot = Complex::new(sample * window[k], 0.0);
            }
            let rms = (sum_sq / FFT_SIZE as f32).sqrt();

            // Extract centered 512-sample time-domain waveform for crisp oscilloscope rendering
            let mut waveform = [0.0f32; AUDIO_WAVEFORM_SAMPLES];
            let wf_start = center_sample - (AUDIO_WAVEFORM_SAMPLES as isize / 2);
            for (k, out) in waveform.iter_mut().enumerate() {
                let s_idx = wf_start + k as isize;
                *out = if s_idx >= 0 && (s_idx as usize) < mono.len() {
                    mono[s_idx as usize]
                } else {
                    0.0
                };
            }

            fft.process(&mut scratch);

            // Aggregate into 128 log-spaced bins with perceptual dB compression + attack/release smoothing
            let mut raw_spectrum = [0.0f32; AUDIO_SPECTRUM_BINS];
            let mut flux = 0.0f32;
            for (b, &(lo, hi)) in bin_ranges.iter().enumerate() {
                let mut mag_peak = 0.0f32;
                for c in &scratch[lo..hi] {
                    let mag = (c.re * c.re + c.im * c.im).sqrt() * 2.0 / window_sum;
                    mag_peak = mag_peak.max(mag);
                }
                // Map [-68 dB, -2 dB] -> [0, 1]
                let db = 20.0 * (mag_peak + 1e-6).log10();
                let norm = ((db + 68.0) / 66.0).clamp(0.0, 1.0);
                raw_spectrum[b] = norm;

                let diff = (norm - prev_spectrum[b]).max(0.0);
                flux += diff;

                // Fast attack (0.72), smooth decay (0.28)
                let alpha = if norm > smooth_spectrum[b] { 0.72 } else { 0.28 };
                smooth_spectrum[b] = smooth_spectrum[b] * (1.0 - alpha) + norm * alpha;
            }
            prev_spectrum = raw_spectrum;

            let onset = (flux / 16.0).clamp(0.0, 1.0);

            // 7 perceptual frequency bands across the 128 log bins
            let avg_band = |a: usize, b: usize| -> f32 {
                let slice = &smooth_spectrum[a..b];
                slice.iter().sum::<f32>() / slice.len().max(1) as f32
            };
            let sub_bass = avg_band(0, 14);
            let bass = avg_band(14, 30);
            let low_mid = avg_band(30, 48);
            let mid = avg_band(48, 70);
            let high_mid = avg_band(70, 92);
            let presence = avg_band(92, 110);
            let brilliance = avg_band(110, 128);

            let (beat_pulse, beat_phase, beat_index, bpm_f32) = match beat_clock {
                Some(bc) => (
                    bc.pulse(seconds, 5.5),
                    bc.phase(seconds) as f32,
                    bc.beat_index(seconds) as f32,
                    bc.bpm as f32,
                ),
                None => (onset, 0.0, 0.0, 0.0),
            };

            frames.push(AudioGpuFrame {
                summary: [rms, peak, onset, beat_pulse],
                bands_lo: [sub_bass, bass, low_mid, mid],
                bands_hi: [high_mid, presence, brilliance, beat_phase],
                timing: [beat_index, bpm_f32, seconds as f32, 0.0],
                spectrum: smooth_spectrum,
                waveform,
            });
        }

        Self {
            frames,
            silent: AudioGpuFrame::default(),
            fps,
        }
    }

    /// Create an empty/silent audio timeline (useful for visual-only renders).
    pub fn silent() -> Self {
        Self {
            frames: Vec::new(),
            silent: AudioGpuFrame::default(),
            fps: Rational::FPS_60,
        }
    }

    /// Detect prominent musical beat-drop / onset peaks for automatic beat-synced editing ("卡点剪辑").
    pub fn detect_beat_peaks(&self, min_gap_sec: f64, threshold: f32) -> Vec<BeatPeak> {
        let min_gap = min_gap_sec.max(0.15);
        let thresh = threshold.clamp(0.05, 0.95);
        let mut peaks = Vec::new();
        let mut last_peak_sec = -min_gap;

        for i in 1..self.frames.len().saturating_sub(1) {
            let score = |idx: usize| {
                let f = &self.frames[idx];
                f.summary[2] * 0.55 + f.bands_lo[1] * 0.30 + f.summary[3] * 0.15
            };
            let cur = score(i);
            let prev = score(i - 1);
            let next = score(i + 1);
            if cur >= thresh && cur >= prev && cur > next {
                let sec = self.fps.frame_to_seconds(i as u64);
                if sec - last_peak_sec >= min_gap {
                    peaks.push(BeatPeak {
                        frame: i as u64,
                        seconds: sec,
                        strength: cur.clamp(0.0, 1.0),
                    });
                    last_peak_sec = sec;
                }
            }
        }
        peaks
    }

    /// O(1) lookup of the precomputed GPU audio frame.
    #[inline]
    pub fn frame_at(&self, frame: u64) -> &AudioGpuFrame {
        self.frames
            .get(frame as usize)
            .or_else(|| self.frames.last())
            .unwrap_or(&self.silent)
    }

    /// Number of analyzed video frames.
    #[inline]
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Whether the timeline has zero analyzed frames.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}

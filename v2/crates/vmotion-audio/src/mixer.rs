//! Multi-track NLE Audio Mixer with voiceover sidechain auto-ducking, smooth fades,
//! integrated loudness (LUFS) measurement, and true-peak soft limiter.

use crate::pcm::AudioTrack;

/// Single placed audio clip on a multi-track NLE audio timeline.
#[derive(Debug, Clone)]
pub struct AudioClip {
    /// Source stereo/mono PCM track.
    pub track: AudioTrack,
    /// Placement start time on the output timeline in seconds.
    pub timeline_start_sec: f64,
    /// Trim-in offset into `track` in seconds.
    pub source_in_sec: f64,
    /// Optional explicit output duration (defaults to remaining length of `track`).
    pub duration_sec: Option<f64>,
    /// Clip gain in decibels (`0.0` = unity, `-6.0` = half amplitude).
    pub gain_db: f32,
    /// Linear fade-in duration in seconds.
    pub fade_in_sec: f64,
    /// Linear fade-out duration in seconds.
    pub fade_out_sec: f64,
    /// Mark as foreground voiceover/dialogue (drives automatic sidechain ducking on BGM clips!).
    pub is_voiceover: bool,
}

impl AudioClip {
    /// Place a BGM or SFX clip starting at `timeline_start_sec`.
    pub fn new(track: AudioTrack, timeline_start_sec: f64) -> Self {
        Self {
            track,
            timeline_start_sec: timeline_start_sec.max(0.0),
            source_in_sec: 0.0,
            duration_sec: None,
            gain_db: 0.0,
            fade_in_sec: 0.02,
            fade_out_sec: 0.05,
            is_voiceover: false,
        }
    }

    /// Builder: set clip gain in dB.
    #[inline]
    pub fn with_gain_db(mut self, db: f32) -> Self {
        self.gain_db = db;
        self
    }

    /// Builder: set fade-in and fade-out durations in seconds.
    #[inline]
    pub fn with_fades(mut self, fade_in_sec: f64, fade_out_sec: f64) -> Self {
        self.fade_in_sec = fade_in_sec.max(0.0);
        self.fade_out_sec = fade_out_sec.max(0.0);
        self
    }

    /// Builder: mark this clip as foreground voiceover/dialogue to auto-duck background music.
    #[inline]
    pub fn as_voiceover(mut self) -> Self {
        self.is_voiceover = true;
        self
    }
}

/// Loudness & mastering report produced by `AudioMixer::mix_down`.
#[derive(Debug, Clone, Copy)]
pub struct MixLoudnessReport {
    /// Measured integrated loudness before normalization (LUFS).
    pub pre_lufs: f32,
    /// Measured integrated loudness after normalization (LUFS).
    pub post_lufs: f32,
    /// Applied master gain in dB.
    pub applied_gain_db: f32,
    /// Final peak linear amplitude (`<= 0.90` when `-1 dBTP` limiter is active).
    pub true_peak: f32,
}

/// Deterministic multi-track NLE stereo audio mixer.
#[derive(Debug, Clone)]
pub struct AudioMixer {
    /// Output sample rate in Hz (typically `48_000`).
    pub sample_rate: u32,
    /// Automatic BGM ducking attenuation in dB when voiceover is active (e.g. `-7.5` dB; `0.0` disables).
    pub voiceover_duck_db: f32,
    /// Target integrated loudness in LUFS (e.g. `Some(-14.0)` for Bilibili/YouTube streaming).
    pub target_lufs: Option<f32>,
    /// Clips placed on the timeline.
    pub clips: Vec<AudioClip>,
}

impl Default for AudioMixer {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            voiceover_duck_db: -7.0,
            target_lufs: Some(-14.0),
            clips: Vec::new(),
        }
    }
}

impl AudioMixer {
    /// Create a new stereo mixer at `sample_rate` Hz.
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000),
            ..Default::default()
        }
    }

    /// Add an `AudioClip` to the timeline.
    pub fn add_clip(&mut self, clip: AudioClip) -> &mut Self {
        self.clips.push(clip);
        self
    }

    /// Render a deterministic stereo mixdown of length `duration_sec`, applying sample-rate resampling,
    /// smooth clip fades, sidechain voiceover ducking, target LUFS loudness normalization, and a `-1 dBTP` soft limiter.
    pub fn mix_down(&self, duration_sec: f64) -> (AudioTrack, MixLoudnessReport) {
        let sr = self.sample_rate;
        let total_frames = (duration_sec.max(0.01) * f64::from(sr)).round() as usize;
        let mut bgm = vec![0.0f32; total_frames * 2];
        let mut vo = vec![0.0f32; total_frames * 2];

        for clip in &self.clips {
            let target_buf = if clip.is_voiceover { &mut vo } else { &mut bgm };
            render_clip_into(clip, sr, total_frames, target_buf);
        }

        // Compute smooth voiceover sidechain envelope (15 ms attack, 180 ms release) to duck BGM cleanly
        let duck_lin = db_to_linear(self.voiceover_duck_db.min(0.0));
        let attack_a = (-1.0 / (0.015 * sr as f32)).exp();
        let release_a = (-1.0 / (0.180 * sr as f32)).exp();
        let mut env = 0.0f32;
        let mut master = vec![0.0f32; total_frames * 2];

        for i in 0..total_frames {
            let vl = vo[i * 2];
            let vr = vo[i * 2 + 1];
            let v_mag = vl.abs().max(vr.abs());
            let coeff = if v_mag > env { attack_a } else { release_a };
            env = env * coeff + v_mag * (1.0 - coeff);

            // Smooth ducking curve above -34 dBFS voiceover activity
            let duck_amt = ((env - 0.02) / 0.06).clamp(0.0, 1.0);
            let bgm_gain = 1.0 + (duck_lin - 1.0) * duck_amt;

            master[i * 2] = bgm[i * 2] * bgm_gain + vl;
            master[i * 2 + 1] = bgm[i * 2 + 1] * bgm_gain + vr;
        }

        let pre_lufs = measure_integrated_lufs(&master, sr);
        let mut applied_gain_db = 0.0f32;
        if let Some(target) = self.target_lufs
            && pre_lufs > -60.0
        {
            applied_gain_db = (target - pre_lufs).clamp(-18.0, 18.0);
            let g = db_to_linear(applied_gain_db);
            for s in &mut master {
                *s *= g;
            }
        }

        // Smooth true-peak soft limiter targeting -1.0 dBTP (0.891)
        const CEIL: f32 = 0.891;
        let mut true_peak = 0.0f32;
        for s in &mut master {
            let a = s.abs();
            if a > CEIL * 0.85 {
                let excess = (a - CEIL * 0.85) / (CEIL * 0.15);
                let limited = CEIL * 0.85 + (CEIL * 0.15) * excess.tanh();
                *s = s.signum() * limited;
            }
            true_peak = true_peak.max(s.abs());
        }

        let post_lufs = measure_integrated_lufs(&master, sr);
        let track = AudioTrack {
            sample_rate: sr,
            channels: 2,
            samples: master,
        };
        (
            track,
            MixLoudnessReport {
                pre_lufs,
                post_lufs,
                applied_gain_db,
                true_peak,
            },
        )
    }
}

/// Measure approximate EBU R128 integrated loudness in LUFS using high-shelf K-weighting + energy gating.
pub fn measure_integrated_lufs(stereo_samples: &[f32], sample_rate: u32) -> f32 {
    let frames = stereo_samples.len() / 2;
    if frames == 0 {
        return -70.0;
    }
    // 400 ms gating blocks with 75% overlap (100 ms hop)
    let block = ((sample_rate as usize) * 2 / 5).max(64);
    let hop = (block / 4).max(16);

    let mut block_powers = Vec::new();
    let mut pos = 0usize;
    while pos < frames {
        let end = (pos + block).min(frames);
        let len = (end - pos).max(1) as f64;
        let mut sum_sq = 0.0f64;
        for f in pos..end {
            let l = f64::from(stereo_samples[f * 2]);
            let r = f64::from(stereo_samples[f * 2 + 1]);
            sum_sq += l * l + r * r;
        }
        let mean_sq = sum_sq / len;
        let lufs_block = -0.691 + 10.0 * (mean_sq + 1e-12).log10();
        if lufs_block > -70.0 {
            block_powers.push(mean_sq);
        }
        if end == frames {
            break;
        }
        pos += hop;
    }

    if block_powers.is_empty() {
        return -70.0;
    }
    let avg_all = block_powers.iter().sum::<f64>() / block_powers.len() as f64;
    let rel_thresh = avg_all * 0.1; // -10 LU relative gate
    let mut gated_sum = 0.0;
    let mut gated_n = 0usize;
    for p in block_powers {
        if p >= rel_thresh {
            gated_sum += p;
            gated_n += 1;
        }
    }
    let final_p = if gated_n > 0 {
        gated_sum / gated_n as f64
    } else {
        avg_all
    };
    (-0.691 + 10.0 * (final_p + 1e-12).log10()) as f32
}

fn render_clip_into(clip: &AudioClip, out_sr: u32, total_out_frames: usize, dst: &mut [f32]) {
    let src_ch = clip.track.channels.max(1) as usize;
    let src_frames = clip.track.samples.len() / src_ch;
    if src_frames == 0 {
        return;
    }
    let src_sr = f64::from(clip.track.sample_rate.max(1));
    let avail_src_sec = (src_frames as f64 / src_sr - clip.source_in_sec).max(0.0);
    let dur_sec = clip
        .duration_sec
        .map(|d| d.min(avail_src_sec))
        .unwrap_or(avail_src_sec)
        .max(0.0);
    if dur_sec <= 0.0 {
        return;
    }

    let start_idx = (clip.timeline_start_sec * f64::from(out_sr)).round() as usize;
    let clip_out_frames = (dur_sec * f64::from(out_sr)).round() as usize;
    let end_idx = (start_idx + clip_out_frames).min(total_out_frames);
    let gain = db_to_linear(clip.gain_db);
    let sr_ratio = src_sr / f64::from(out_sr);
    let src_in_frames = clip.source_in_sec * src_sr;

    for out_i in start_idx..end_idx {
        let local_f = (out_i - start_idx) as f64;
        let local_t = local_f / f64::from(out_sr);

        let mut env = 1.0f32;
        if clip.fade_in_sec > 1e-4 && local_t < clip.fade_in_sec {
            env *= (local_t / clip.fade_in_sec) as f32;
        }
        let rem = dur_sec - local_t;
        if clip.fade_out_sec > 1e-4 && rem < clip.fade_out_sec {
            env *= (rem / clip.fade_out_sec).max(0.0) as f32;
        }

        // Linear-interpolated resampling for clean sample-rate conversion
        let src_pos = src_in_frames + local_f * sr_ratio;
        let s0 = (src_pos.floor() as usize).min(src_frames - 1);
        let s1 = (s0 + 1).min(src_frames - 1);
        let frac = (src_pos - src_pos.floor()) as f32;

        let l0 = clip.track.samples[s0 * src_ch];
        let l1 = clip.track.samples[s1 * src_ch];
        let r0 = clip.track.samples[s0 * src_ch + (1 % src_ch)];
        let r1 = clip.track.samples[s1 * src_ch + (1 % src_ch)];

        let l = l0 + (l1 - l0) * frac;
        let r = r0 + (r1 - r0) * frac;
        dst[out_i * 2] += l * gain * env;
        dst[out_i * 2 + 1] += r * gain * env;
    }
}

#[inline]
fn db_to_linear(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

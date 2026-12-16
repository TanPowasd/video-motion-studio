//! Lock-free real-time audio player (`RealtimeAudioPlayer`) and `AudioMasterClock` backed by `cpal`.
//!
//! Features:
//! - Lock-free atomic `sample_cursor`, `playing`, `looping`, `muted`, and `volume` for zero-jitter Studio playback.
//! - Automatic sample-rate & channel resampling to match the active OS audio output device.
//! - Click-free 5ms micro-fade ramp on `seek()`, `play()`, and loop wraparound.
//! - Automatic graceful fallback to a monotonic wall clock when no audio output device exists (e.g. headless CI).

use crate::pcm::AudioTrack;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, Stream, StreamConfig};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

/// Duration of the click-free micro-fade applied on seek, play start, and loop wraparound (milliseconds).
pub const MICRO_FADE_MS: u32 = 5;

/// Resample an interleaved `AudioTrack` to `(target_sample_rate, target_channels)` using deterministic
/// linear interpolation and clean stereo/multi-channel mapping.
pub fn resample_audio_track(
    track: &AudioTrack,
    target_sample_rate: u32,
    target_channels: u16,
) -> AudioTrack {
    let dst_rate = target_sample_rate.max(1);
    let dst_ch = target_channels.max(1);
    let src_rate = track.sample_rate;
    let src_ch = track.channels;
    let src_frames = track.num_frames();

    if src_frames == 0 || src_rate == 0 || src_ch == 0 {
        return AudioTrack {
            sample_rate: dst_rate,
            channels: dst_ch,
            samples: Vec::new(),
        };
    }

    if src_rate == dst_rate && src_ch == dst_ch {
        return track.clone();
    }

    let dst_frames = if src_rate == dst_rate {
        src_frames
    } else {
        ((src_frames as f64) * f64::from(dst_rate) / f64::from(src_rate))
            .round()
            .max(1.0) as usize
    };

    let src_ch_usize = usize::from(src_ch);
    let dst_ch_usize = usize::from(dst_ch);
    let mut out = vec![0.0f32; dst_frames * dst_ch_usize];
    let ratio = f64::from(src_rate) / f64::from(dst_rate);
    let max_src_idx = src_frames.saturating_sub(1);

    for df in 0..dst_frames {
        let src_pos = df as f64 * ratio;
        let i0 = (src_pos.floor() as usize).min(max_src_idx);
        let i1 = (i0 + 1).min(max_src_idx);
        let frac = (src_pos - i0 as f64).clamp(0.0, 1.0) as f32;
        let base0 = i0 * src_ch_usize;
        let base1 = i1 * src_ch_usize;
        let dst_base = df * dst_ch_usize;

        let sample_src = |ch: usize| -> f32 {
            let s0 = track.samples[base0 + ch];
            let s1 = track.samples[base1 + ch];
            s0 + (s1 - s0) * frac
        };

        if dst_ch_usize == 1 {
            // Mix down all source channels evenly to mono
            let mut sum = 0.0f32;
            for c in 0..src_ch_usize {
                sum += sample_src(c);
            }
            out[dst_base] = sum / (src_ch_usize as f32);
        } else if src_ch_usize == 1 {
            // Duplicate mono onto front L/R channels (leave surround channels silent)
            let mono = sample_src(0);
            out[dst_base] = mono;
            out[dst_base + 1] = mono;
        } else {
            // Copy matching channels cleanly (e.g. stereo -> stereo or stereo -> front L/R on 5.1/7.1)
            let copy_ch = src_ch_usize.min(dst_ch_usize);
            for c in 0..copy_ch {
                out[dst_base + c] = sample_src(c);
            }
        }
    }

    AudioTrack {
        sample_rate: dst_rate,
        channels: dst_ch,
        samples: out,
    }
}

struct SharedAudioState {
    sample_rate: u32,
    channels: u16,
    total_frames: u64,
    fade_len: u32,

    sample_cursor: AtomicU64,
    seek_generation: AtomicU64,
    playing: AtomicBool,
    looping: AtomicBool,
    muted: AtomicBool,
    volume_bits: AtomicU32,
    fade_remaining: AtomicU32,
    hardware_active: AtomicBool,

    // Monotonic wall-clock fallback anchor (active only when `hardware_active == false`)
    wall_origin: Instant,
    wall_anchor_ns: AtomicU64,
    wall_anchor_frame: AtomicU64,
}

impl SharedAudioState {
    fn new(sample_rate: u32, channels: u16, total_frames: u64, hardware_active: bool) -> Self {
        let sr = sample_rate.max(1);
        let fade_len = ((u64::from(sr) * u64::from(MICRO_FADE_MS)) / 1000).max(1) as u32;
        Self {
            sample_rate: sr,
            channels: channels.max(1),
            total_frames,
            fade_len,
            sample_cursor: AtomicU64::new(0),
            seek_generation: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            looping: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            fade_remaining: AtomicU32::new(fade_len),
            hardware_active: AtomicBool::new(hardware_active),
            wall_origin: Instant::now(),
            wall_anchor_ns: AtomicU64::new(0),
            wall_anchor_frame: AtomicU64::new(0),
        }
    }

    #[inline]
    fn elapsed_origin_ns(&self) -> u64 {
        self.wall_origin.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64
    }

    fn current_frame_at_ns(&self, now_ns: u64) -> u64 {
        if self.hardware_active.load(Ordering::Acquire) || !self.playing.load(Ordering::Acquire) {
            return self
                .sample_cursor
                .load(Ordering::Acquire)
                .min(self.total_frames);
        }
        if self.total_frames == 0 {
            return 0;
        }
        let anchor_ns = self.wall_anchor_ns.load(Ordering::Acquire);
        let anchor_frame = self.wall_anchor_frame.load(Ordering::Acquire);
        let delta_ns = now_ns.saturating_sub(anchor_ns);
        let delta_frames =
            ((delta_ns as f64) * 1e-9 * f64::from(self.sample_rate)).floor() as u64;
        let raw = anchor_frame.saturating_add(delta_frames);
        if self.looping.load(Ordering::Acquire) {
            raw % self.total_frames
        } else if raw >= self.total_frames {
            self.sample_cursor
                .store(self.total_frames, Ordering::Release);
            self.playing.store(false, Ordering::Release);
            self.total_frames
        } else {
            self.sample_cursor.store(raw, Ordering::Release);
            raw
        }
    }
}

/// Lock-free, cloneable Audio-Master clock handle for synchronizing GPU frame rendering with
/// real-time `cpal` audio playback (or monotonic wall-clock fallback).
#[derive(Clone)]
pub struct AudioMasterClock {
    state: Arc<SharedAudioState>,
}

impl AudioMasterClock {
    /// Current playback head position in seconds.
    #[inline]
    pub fn current_seconds(&self) -> f64 {
        let frame = self.state.current_frame_at_ns(self.state.elapsed_origin_ns());
        frame as f64 / f64::from(self.state.sample_rate)
    }

    /// Current playback head position in device sample frames.
    #[inline]
    pub fn current_sample_frame(&self) -> u64 {
        self.state.current_frame_at_ns(self.state.elapsed_origin_ns())
    }

    /// Evaluate the monotonic fallback clock at an explicit nanosecond offset (deterministic testing).
    pub fn seconds_at_monotonic_ns(&self, now_ns: u64) -> f64 {
        let frame = self.state.current_frame_at_ns(now_ns);
        frame as f64 / f64::from(self.state.sample_rate)
    }

    /// Total duration of the loaded audio track in seconds.
    #[inline]
    pub fn duration_seconds(&self) -> f64 {
        self.state.total_frames as f64 / f64::from(self.state.sample_rate)
    }

    /// Active playback sample rate in Hz.
    #[inline]
    pub fn sample_rate(&self) -> u32 {
        self.state.sample_rate
    }

    /// Active playback channel count.
    #[inline]
    pub fn channels(&self) -> u16 {
        self.state.channels
    }

    /// Length of the click-free 5ms micro-fade ramp in sample frames.
    #[inline]
    pub fn fade_len_frames(&self) -> u32 {
        self.state.fade_len
    }

    /// Whether playback is currently running.
    #[inline]
    pub fn is_playing(&self) -> bool {
        if !self.state.hardware_active.load(Ordering::Acquire) {
            let _ = self.state.current_frame_at_ns(self.state.elapsed_origin_ns());
        }
        self.state.playing.load(Ordering::Acquire)
    }

    /// Whether looping is enabled.
    #[inline]
    pub fn is_looping(&self) -> bool {
        self.state.looping.load(Ordering::Acquire)
    }

    /// Whether output is muted.
    #[inline]
    pub fn is_muted(&self) -> bool {
        self.state.muted.load(Ordering::Acquire)
    }

    /// Current linear output volume (`0.0..=2.0`).
    #[inline]
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.state.volume_bits.load(Ordering::Acquire))
    }

    /// Returns `true` when backed by a live `cpal` audio output device; `false` when using
    /// the monotonic wall-clock fallback.
    #[inline]
    pub fn using_hardware_device(&self) -> bool {
        self.state.hardware_active.load(Ordering::Acquire)
    }

    /// Start or resume playback (triggers a click-free 5ms fade-in).
    pub fn play(&self) {
        self.set_playing_at_ns(true, self.state.elapsed_origin_ns());
    }

    /// Pause playback at the current position.
    pub fn pause(&self) {
        self.set_playing_at_ns(false, self.state.elapsed_origin_ns());
    }

    /// Toggle play/pause state.
    pub fn set_playing(&self, playing: bool) {
        self.set_playing_at_ns(playing, self.state.elapsed_origin_ns());
    }

    fn set_playing_at_ns(&self, playing: bool, now_ns: u64) {
        let cur = self.state.current_frame_at_ns(now_ns);
        if playing {
            // If sitting at exact end-of-track, rewind to 0 on Play press
            let start = if self.state.total_frames > 0 && cur >= self.state.total_frames {
                0
            } else {
                cur
            };
            self.state.sample_cursor.store(start, Ordering::Release);
            self.state.wall_anchor_frame.store(start, Ordering::Release);
            self.state.wall_anchor_ns.store(now_ns, Ordering::Release);
            self.state
                .fade_remaining
                .store(self.state.fade_len, Ordering::Release);
            self.state.playing.store(true, Ordering::Release);
        } else {
            self.state.sample_cursor.store(cur, Ordering::Release);
            self.state.wall_anchor_frame.store(cur, Ordering::Release);
            self.state.wall_anchor_ns.store(now_ns, Ordering::Release);
            self.state.playing.store(false, Ordering::Release);
        }
    }

    /// Enable or disable seamless looping.
    pub fn set_looping(&self, looping: bool) {
        self.state.looping.store(looping, Ordering::Release);
    }

    /// Set linear output volume (clamped to `0.0..=2.0`).
    pub fn set_volume(&self, volume: f32) {
        let clamped = if volume.is_finite() {
            volume.clamp(0.0, 2.0)
        } else {
            1.0
        };
        self.state
            .volume_bits
            .store(clamped.to_bits(), Ordering::Release);
    }

    /// Mute or unmute audio output while preserving clock progression.
    pub fn set_muted(&self, muted: bool) {
        self.state.muted.store(muted, Ordering::Release);
        if !muted {
            self.state
                .fade_remaining
                .store(self.state.fade_len, Ordering::Release);
        }
    }

    /// Seek to an arbitrary timestamp in seconds with a 5ms click-free micro-fade.
    pub fn seek(&self, seconds: f64) {
        self.seek_at_ns(seconds, self.state.elapsed_origin_ns());
    }

    /// Seek at an explicit monotonic nanosecond timestamp (for deterministic fallback clock tests).
    pub fn seek_at_ns(&self, seconds: f64, now_ns: u64) {
        let target_sec = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
        let target_frame = ((target_sec * f64::from(self.state.sample_rate)).round() as u64)
            .min(self.state.total_frames);
        self.state.seek_generation.fetch_add(1, Ordering::AcqRel);
        self.state
            .sample_cursor
            .store(target_frame, Ordering::Release);
        self.state
            .wall_anchor_frame
            .store(target_frame, Ordering::Release);
        self.state.wall_anchor_ns.store(now_ns, Ordering::Release);
        self.state
            .fade_remaining
            .store(self.state.fade_len, Ordering::Release);
    }
}

/// Lock-free PCM audio mixer callback core shared by the live `cpal` output stream and unit tests.
///
/// Renders interleaved `f32` frames into `out`, advancing `clock`'s atomic `sample_cursor`, applying
/// volume/mute, loop wraparound, and the click-free 5ms micro-fade ramp.
pub fn render_pcm_frames(clock: &AudioMasterClock, pcm: &[f32], out: &mut [f32]) {
    let st = &clock.state;
    let ch = usize::from(st.channels);
    if ch == 0 || out.is_empty() {
        return;
    }
    let frames = out.len() / ch;
    if !st.playing.load(Ordering::Acquire) || st.total_frames == 0 || pcm.is_empty() {
        out.fill(0.0);
        return;
    }

    let seek_gen_start = st.seek_generation.load(Ordering::Acquire);
    let mut cursor = st.sample_cursor.load(Ordering::Acquire);
    let looping = st.looping.load(Ordering::Acquire);
    let muted = st.muted.load(Ordering::Acquire);
    let volume = if muted {
        0.0
    } else {
        f32::from_bits(st.volume_bits.load(Ordering::Acquire))
    };
    let fade_total = st.fade_len.max(1);
    let mut fade_rem = st.fade_remaining.load(Ordering::Acquire);
    let total_frames = st.total_frames;

    for f in 0..frames {
        if cursor >= total_frames {
            if looping {
                cursor = 0;
                fade_rem = fade_total;
            } else {
                // End of track reached without loop: silence remaining samples & pause
                out[f * ch..].fill(0.0);
                if st.seek_generation.load(Ordering::Acquire) == seek_gen_start {
                    st.sample_cursor.store(total_frames, Ordering::Release);
                    st.fade_remaining.store(0, Ordering::Release);
                    st.playing.store(false, Ordering::Release);
                }
                return;
            }
        }

        let fade_gain = if fade_rem > 0 {
            let done = fade_total.saturating_sub(fade_rem);
            fade_rem -= 1;
            // Smooth raised-cosine / linear ramp starting cleanly at 0.0 -> 1.0 over 5ms
            done as f32 / fade_total as f32
        } else {
            1.0
        };

        let gain = volume * fade_gain;
        let src_base = (cursor as usize) * ch;
        let dst_base = f * ch;
        if src_base + ch <= pcm.len() {
            for c in 0..ch {
                out[dst_base + c] = (pcm[src_base + c] * gain).clamp(-1.0, 1.0);
            }
        } else {
            for c in 0..ch {
                out[dst_base + c] = 0.0;
            }
        }
        cursor += 1;
    }

    // Only publish updated cursor if no concurrent seek occurred during this callback slice
    if st.seek_generation.load(Ordering::Acquire) == seek_gen_start {
        st.sample_cursor.store(cursor, Ordering::Release);
        st.fade_remaining.store(fade_rem, Ordering::Release);
    }
}

fn build_typed_stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    clock: AudioMasterClock,
    pcm: Arc<Vec<f32>>,
) -> Result<Stream, cpal::Error>
where
    T: Sample + FromSample<f32> + cpal::SizedSample,
{
    let mut scratch = Vec::<f32>::new();
    let err_clock = clock.clone();
    device.build_output_stream(
        *config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            if scratch.len() != data.len() {
                scratch.resize(data.len(), 0.0);
            }
            render_pcm_frames(&clock, &pcm, &mut scratch);
            for (dst, &src) in data.iter_mut().zip(scratch.iter()) {
                *dst = T::from_sample(src);
            }
        },
        move |_err| {
            // On audio device disconnect/error, fall back smoothly to monotonic wall clock
            err_clock
                .state
                .hardware_active
                .store(false, Ordering::Release);
        },
        None,
    )
}

/// Real-time `cpal` audio player driving Vmotion Studio's Audio-Master playback clock.
///
/// Automatically resamples any `AudioTrack` to match the OS default output device, applies a
/// 5ms click-free micro-fade on seek/play/loop, and falls back gracefully to a monotonic wall
/// clock when running on headless machines with no audio output device.
pub struct RealtimeAudioPlayer {
    clock: AudioMasterClock,
    _stream: Option<Stream>,
    _pcm: Arc<Vec<f32>>,
}

impl RealtimeAudioPlayer {
    /// Initialize a real-time player for `track`, opening the system default `cpal` output device
    /// when available and transparently falling back to a monotonic wall clock if unavailable.
    ///
    /// Playback starts paused at `0.0s`; call [`Self::play`] to begin playback.
    pub fn new(track: AudioTrack) -> Self {
        if let Some(hw) = Self::try_open_hardware(&track) {
            return hw;
        }
        Self::new_headless(track)
    }

    /// Initialize a player explicitly in monotonic wall-clock fallback mode without opening any
    /// OS audio device (deterministic for unit tests and headless CI environments).
    pub fn new_headless(track: AudioTrack) -> Self {
        let rate = track.sample_rate.max(1);
        let ch = track.channels.max(1);
        let resampled = resample_audio_track(&track, rate, ch);
        let total_frames = resampled.num_frames() as u64;
        let state = Arc::new(SharedAudioState::new(rate, ch, total_frames, false));
        Self {
            clock: AudioMasterClock { state },
            _stream: None,
            _pcm: Arc::new(resampled.samples),
        }
    }

    fn try_open_hardware(track: &AudioTrack) -> Option<Self> {
        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let sample_format = supported.sample_format();
        let stream_cfg: StreamConfig = supported.into();
        let device_rate = stream_cfg.sample_rate.max(1);
        let device_channels = stream_cfg.channels.max(1);

        let resampled = resample_audio_track(track, device_rate, device_channels);
        let total_frames = resampled.num_frames() as u64;
        let pcm = Arc::new(resampled.samples);
        let state = Arc::new(SharedAudioState::new(
            device_rate,
            device_channels,
            total_frames,
            true,
        ));
        let clock = AudioMasterClock { state };

        let stream = match sample_format {
            SampleFormat::F32 => {
                build_typed_stream::<f32>(&device, &stream_cfg, clock.clone(), pcm.clone()).ok()?
            }
            SampleFormat::I16 => {
                build_typed_stream::<i16>(&device, &stream_cfg, clock.clone(), pcm.clone()).ok()?
            }
            SampleFormat::U16 => {
                build_typed_stream::<u16>(&device, &stream_cfg, clock.clone(), pcm.clone()).ok()?
            }
            SampleFormat::I32 => {
                build_typed_stream::<i32>(&device, &stream_cfg, clock.clone(), pcm.clone()).ok()?
            }
            SampleFormat::F64 => {
                build_typed_stream::<f64>(&device, &stream_cfg, clock.clone(), pcm.clone()).ok()?
            }
            _ => return None,
        };

        if stream.play().is_err() {
            return None;
        }

        Some(Self {
            clock,
            _stream: Some(stream),
            _pcm: pcm,
        })
    }

    /// Clone a lightweight, thread-safe `AudioMasterClock` handle for the GPU render loop.
    #[inline]
    pub fn clock(&self) -> AudioMasterClock {
        self.clock.clone()
    }

    /// Start or resume playback.
    #[inline]
    pub fn play(&self) {
        self.clock.play();
    }

    /// Pause playback at the current timestamp.
    #[inline]
    pub fn pause(&self) {
        self.clock.pause();
    }

    /// Set playing state (`true` = play, `false` = pause).
    #[inline]
    pub fn set_playing(&self, playing: bool) {
        self.clock.set_playing(playing);
    }

    /// Whether playback is currently active.
    #[inline]
    pub fn is_playing(&self) -> bool {
        self.clock.is_playing()
    }

    /// Enable or disable seamless looping.
    #[inline]
    pub fn set_looping(&self, looping: bool) {
        self.clock.set_looping(looping);
    }

    /// Whether looping is enabled.
    #[inline]
    pub fn is_looping(&self) -> bool {
        self.clock.is_looping()
    }

    /// Seek immediately to `seconds` with a click-free 5ms micro-fade ramp.
    #[inline]
    pub fn seek(&self, seconds: f64) {
        self.clock.seek(seconds);
    }

    /// Set output volume (`0.0..=2.0`).
    #[inline]
    pub fn set_volume(&self, volume: f32) {
        self.clock.set_volume(volume);
    }

    /// Current linear output volume.
    #[inline]
    pub fn volume(&self) -> f32 {
        self.clock.volume()
    }

    /// Mute or unmute audio output.
    #[inline]
    pub fn set_muted(&self, muted: bool) {
        self.clock.set_muted(muted);
    }

    /// Whether audio output is muted.
    #[inline]
    pub fn is_muted(&self) -> bool {
        self.clock.is_muted()
    }

    /// Current Audio-Master clock time in seconds.
    #[inline]
    pub fn current_seconds(&self) -> f64 {
        self.clock.current_seconds()
    }

    /// Loaded track duration in seconds.
    #[inline]
    pub fn duration_seconds(&self) -> f64 {
        self.clock.duration_seconds()
    }

    /// Whether a hardware `cpal` audio device is actively driving playback.
    #[inline]
    pub fn using_hardware_device(&self) -> bool {
        self.clock.using_hardware_device()
    }

    /// Active playback sample rate in Hz.
    #[inline]
    pub fn device_sample_rate(&self) -> u32 {
        self.clock.sample_rate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_sample_rate_and_channels_accurately() {
        // 1.0s mono 440Hz sine @ 44.1kHz -> stereo @ 48kHz
        let src_rate = 44_100u32;
        let mut samples = Vec::with_capacity(src_rate as usize);
        for i in 0..src_rate as usize {
            let t = i as f32 / src_rate as f32;
            samples.push((std::f32::consts::TAU * 440.0 * t).sin() * 0.8);
        }
        let mono_44k = AudioTrack {
            sample_rate: src_rate,
            channels: 1,
            samples,
        };

        let stereo_48k = resample_audio_track(&mono_44k, 48_000, 2);
        assert_eq!(stereo_48k.sample_rate, 48_000);
        assert_eq!(stereo_48k.channels, 2);
        assert_eq!(stereo_48k.num_frames(), 48_000);
        assert!((stereo_48k.duration_seconds() - 1.0).abs() < 1e-4);

        // Verify L == R and matches analytical 440Hz sine at t = 0.25s (frame 12_000)
        let f = 12_000usize;
        let expected = (std::f32::consts::TAU * 440.0 * 0.25).sin() * 0.8;
        let l = stereo_48k.samples[f * 2];
        let r = stereo_48k.samples[f * 2 + 1];
        assert!((l - r).abs() < 1e-6);
        assert!(
            (l - expected).abs() < 0.02,
            "resampled sine mismatch: got {l}, expected {expected}"
        );
    }

    #[test]
    fn audio_master_clock_seek_micro_fade_loop_and_volume_work_lock_free() {
        // Constant 0.8 DC stereo signal @ 48kHz for 0.1s (4800 frames)
        let sr = 48_000u32;
        let frames = 4_800usize;
        let track = AudioTrack {
            sample_rate: sr,
            channels: 2,
            samples: vec![0.8f32; frames * 2],
        };
        let pcm = track.samples.clone();
        let state = Arc::new(SharedAudioState::new(sr, 2, frames as u64, true));
        let clock = AudioMasterClock { state };

        // 5ms fade at 48kHz = 240 frames
        assert_eq!(clock.fade_len_frames(), 240);

        // Paused outputs silence
        let mut buf = vec![1.0f32; 512 * 2];
        render_pcm_frames(&clock, &pcm, &mut buf);
        assert!(buf.iter().all(|&s| s == 0.0));

        // Play + seek to 0.02s (frame 960): first sample must start at 0.0 (click-free!) and reach full 0.8 after 5ms
        clock.play();
        clock.seek(0.02);
        assert!((clock.current_seconds() - 0.02).abs() < 1e-6);

        render_pcm_frames(&clock, &pcm, &mut buf);
        assert!(buf[0].abs() < 1e-5, "seek must start with 0.0 micro-fade, got {}", buf[0]);
        // At frame 120 (halfway through 240-frame 5ms fade), amplitude ~ 0.4
        let mid = buf[120 * 2];
        assert!((mid - 0.4).abs() < 0.02, "mid-fade expected ~0.4, got {mid}");
        // At frame 300 (past 240-frame fade), amplitude == 0.8
        let full = buf[300 * 2];
        assert!((full - 0.8).abs() < 1e-5, "post-fade expected 0.8, got {full}");
        assert_eq!(clock.current_sample_frame(), 960 + 512);

        // Volume & mute checks
        clock.set_volume(0.5);
        render_pcm_frames(&clock, &pcm, &mut buf);
        assert!((buf[0] - 0.4).abs() < 1e-5);
        clock.set_muted(true);
        render_pcm_frames(&clock, &pcm, &mut buf);
        assert!(buf.iter().all(|&s| s == 0.0));
        clock.set_muted(false);
        clock.set_volume(1.0);

        // Loop wraparound check: seek near end (4700) and render 512 frames -> wraps cleanly to 412 with micro-fade
        clock.set_looping(true);
        clock.seek(4700.0 / f64::from(sr));
        render_pcm_frames(&clock, &pcm, &mut buf);
        assert!(clock.is_playing());
        assert_eq!(clock.current_sample_frame(), 412);
        // Frame 100 is the exact wrap point (cursor wrapped from 4800 -> 0), so micro-fade restarts at 0.0!
        assert!(
            buf[100 * 2].abs() < 1e-5,
            "loop wrap must trigger click-free fade, got {}",
            buf[100 * 2]
        );

        // Non-looping end-of-track pauses cleanly and pads tail with silence
        clock.set_looping(false);
        clock.seek(4700.0 / f64::from(sr));
        render_pcm_frames(&clock, &pcm, &mut buf);
        assert!(!clock.is_playing());
        assert_eq!(clock.current_sample_frame(), 4800);
        assert!(buf[100 * 2..].iter().all(|&s| s == 0.0));
    }

    #[test]
    fn headless_monotonic_fallback_clock_tracks_play_seek_and_loop() {
        let track = AudioTrack::synthesize_cyber_pv(2.0, 128.0, 48_000);
        let player = RealtimeAudioPlayer::new_headless(track);
        let clock = player.clock();
        assert!(!player.using_hardware_device());
        assert!((player.duration_seconds() - 2.0).abs() < 0.01);

        // Advance deterministically via explicit monotonic ns timestamps
        clock.set_playing_at_ns(true, 1_000_000_000);
        assert!((clock.seconds_at_monotonic_ns(1_500_000_000) - 0.5).abs() < 1e-3);

        // Seek to 1.25s at t=2.0s, check at t=2.5s -> 1.75s
        clock.seek_at_ns(1.25, 2_000_000_000);
        assert!((clock.seconds_at_monotonic_ns(2_500_000_000) - 1.75).abs() < 1e-3);

        // Enable loop and advance past 2.0s -> wraps cleanly to ~0.25s
        clock.set_looping(true);
        let wrapped = clock.seconds_at_monotonic_ns(3_000_000_000);
        assert!(
            (wrapped - 0.25).abs() < 0.02,
            "expected looped clock near 0.25s, got {wrapped}"
        );

        // Pause freezes clock
        clock.set_playing_at_ns(false, 3_000_000_000);
        let paused_t = clock.seconds_at_monotonic_ns(9_000_000_000);
        assert!((paused_t - wrapped).abs() < 1e-4);
    }

    #[test]
    fn realtime_audio_player_constructs_safely_with_or_without_audio_device() {
        let track = AudioTrack::synthesize_cyber_pv(0.5, 128.0, 44_100);
        let player = RealtimeAudioPlayer::new(track);
        assert!(!player.is_playing());
        player.seek(0.25);
        assert!((player.current_seconds() - 0.25).abs() < 1e-3);
        player.set_volume(0.75);
        assert!((player.volume() - 0.75).abs() < 1e-6);
    }
}

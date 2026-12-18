//! Layer 1: Audio decoding, 2048-point FFT spectrum + waveform analysis, and LRC/SRT lyrics timeline.

pub mod analyzer;
pub mod lyrics;
pub mod mixer;
pub mod pcm;
pub mod player;

pub use analyzer::{AudioTimeline, BeatPeak};
pub use lyrics::{LyricCue, LyricsTrack};
pub use mixer::{AudioClip, AudioMixer, MixLoudnessReport, measure_integrated_lufs};
pub use pcm::{AudioError, AudioTrack};
pub use player::{
    AudioMasterClock, MICRO_FADE_MS, RealtimeAudioPlayer, render_pcm_frames, resample_audio_track,
};

#[cfg(test)]
mod tests {
    use super::*;
    use vmotion_core::{BeatClock, Rational};

    #[test]
    fn analyzes_synth_track_with_real_spectrum_and_waveform() {
        let track = AudioTrack::synthesize_cyber_pv(2.0, 128.0, 48_000);
        assert!(track.duration_seconds() >= 1.99);

        let beat = BeatClock::new(128.0, 0.0, 4).unwrap();
        let timeline = AudioTimeline::analyze(&track, Rational::FPS_60, 120, Some(beat));
        assert_eq!(timeline.len(), 120);

        let f = timeline.frame_at(30);
        let max_spec = f.spectrum.iter().copied().fold(0.0f32, f32::max);
        let max_wave = f.waveform.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        assert!(max_spec > 0.25, "expected active FFT spectrum, got {max_spec}");
        assert!(max_wave > 0.1, "expected active PCM waveform, got {max_wave}");
    }

    #[test]
    fn parses_lrc_and_srt_accurately() {
        let lrc = "[00:01.50] Switch on the power line\n[00:04.00] Remember to put on protection\n";
        let track = LyricsTrack::parse_lrc(lrc, 10.0);
        let active = track.at_seconds(2.75).unwrap();
        assert_eq!(active.text, "Switch on the power line");
        assert!((active.progress - 0.5).abs() < 1e-4);
        assert_eq!(
            active.next_text.as_deref(),
            Some("Remember to put on protection")
        );

        let srt = "1\n00:00:01,000 --> 00:00:03,000\nworld.execute(me);\n";
        let srt_track = LyricsTrack::parse_srt(srt);
        assert_eq!(
            srt_track.at_seconds(2.0).unwrap().text,
            "world.execute(me);"
        );
    }

    #[test]
    fn multi_track_mixer_ducks_voiceover_normalizes_lufs_and_detects_beat_cuts() {
        let bgm = AudioTrack::synthesize_cyber_pv(3.0, 128.0, 48_000);
        // Synthesize a strong 440Hz voiceover tone between 1.0s and 2.0s
        let vo_frames = 48_000usize;
        let mut vo_samples = Vec::with_capacity(vo_frames * 2);
        for i in 0..vo_frames {
            let s = (std::f32::consts::TAU * 440.0 * (i as f32 / 48_000.0)).sin() * 0.45;
            vo_samples.push(s);
            vo_samples.push(s);
        }
        let vo = AudioTrack {
            sample_rate: 48_000,
            channels: 2,
            samples: vo_samples,
        };

        let mut mixer = AudioMixer::new(48_000);
        mixer.target_lufs = Some(-14.0);
        mixer.voiceover_duck_db = -8.0;
        mixer
            .add_clip(AudioClip::new(bgm, 0.0))
            .add_clip(AudioClip::new(vo, 1.0).as_voiceover());

        let (mixed, report) = mixer.mix_down(3.0);
        assert!(
            (report.post_lufs - (-14.0)).abs() < 1.5,
            "expected post_lufs near -14 LUFS, got {}",
            report.post_lufs
        );
        assert!(
            report.true_peak <= 0.91,
            "soft limiter must cap true peak near -1 dBTP, got {}",
            report.true_peak
        );

        let beat = BeatClock::new(128.0, 0.0, 4).unwrap();
        let tl = AudioTimeline::analyze(&mixed, Rational::FPS_60, 180, Some(beat));
        let peaks = tl.detect_beat_peaks(0.35, 0.30);
        assert!(
            peaks.len() >= 3,
            "expected >= 3 beat-cut peaks in 3s @ 128 BPM, got {}",
            peaks.len()
        );
    }
}

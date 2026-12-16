//! Layer 2: Hardware video encoder (NVENC/QSV/AMF/x264), seekable MP4 clip decoder,
//! C++20 scene-cut detector, and PNG/contact-sheet sinks.

pub mod decoder;
pub mod encoder;
pub mod error;
pub mod image_sinks;

pub use decoder::{SceneCut, VideoClipDecoder, VideoMetadata, detect_scene_cuts, probe_video};
pub use encoder::{
    EncodeReport, EncodeSpeed, HardwareVideoEncoder, VideoCodec, VideoEncodeConfig,
    probe_available_encoders,
};
pub use error::MediaError;
pub use image_sinks::{ContactSheetSink, DeterminismSink, resize_rgba8_bilinear, write_png};

#[cfg(test)]
mod tests {
    use super::*;
    use vmotion_core::{FrameSink, Rational, RenderedFrame};

    #[test]
    fn video_decoder_and_scene_cut_detector_roundtrip_real_mp4() {
        let w = 320u32;
        let h = 180u32;
        let fps = Rational::new(24, 1).unwrap();
        let total = 24u64;
        let mp4_path = std::env::temp_dir().join(format!(
            "vmotion_v2_media_roundtrip_{}.mp4",
            std::process::id()
        ));

        let mut enc = HardwareVideoEncoder::start(VideoEncodeConfig {
            output_path: mp4_path.clone(),
            width: w,
            height: h,
            fps,
            codec: VideoCodec::AutoH264,
            speed: EncodeSpeed::Fast,
            bitrate_kbps: 2_500,
            audio_path: None,
        })
        .unwrap();

        let cyan: Vec<u8> = [20, 235, 250, 255].repeat((w * h) as usize);
        let crimson: Vec<u8> = [245, 28, 70, 255].repeat((w * h) as usize);

        for f in 0..total {
            enc.push_frame(RenderedFrame {
                frame: f,
                width: w,
                height: h,
                rgba8: if f < 12 { cyan.clone() } else { crimson.clone() },
                profile: vmotion_core::FrameProfile::default(),
            })
            .unwrap();
        }
        let report = enc.finish_with_report().unwrap();
        assert_eq!(report.frames_encoded, total);

        // 1. ffprobe metadata verification
        let meta = probe_video(&mp4_path).unwrap();
        assert_eq!(meta.width, w);
        assert_eq!(meta.height, h);
        assert!(meta.duration_sec >= 0.8);

        // 2. Sequential & random-seek VideoClipDecoder verification
        let dec = VideoClipDecoder::open(&mp4_path, Some((160, 90))).unwrap();
        let f_early = dec.decode_at_seconds(100, 0.15).unwrap();
        assert_eq!(f_early.width, 160);
        assert_eq!(f_early.height, 90);
        // Cyan frame: B and G should dominate R
        let p0 = &f_early.rgba8[80 * 160 * 4 + 80 * 4..][..4];
        assert!(p0[2] > 170 && p0[0] < 90, "expected cyan early frame, got {p0:?}");

        let f_late = dec.decode_at_seconds(100, 0.75).unwrap();
        // Crimson frame: R should dominate G/B
        let p1 = &f_late.rgba8[80 * 160 * 4 + 80 * 4..][..4];
        assert!(p1[0] > 170 && p1[1] < 90, "expected crimson late frame, got {p1:?}");

        // Random seek back to frame 0 + cache hit check
        let f_early_again = dec.decode_at_seconds(100, 0.15).unwrap();
        assert_eq!(f_early_again.version, f_early.version);
        assert_eq!(f_early_again.rgba8, f_early.rgba8);

        // 3. C++20 diff_rgba8 scene cut detector must catch the hard cut near t = 0.5s
        let cuts = detect_scene_cuts(&mp4_path, 12.0, 0.25).unwrap();
        assert!(
            !cuts.is_empty(),
            "expected hard cut between cyan and crimson halves"
        );
        assert!(
            cuts.iter().any(|c| (c.seconds - 0.5).abs() < 0.22),
            "expected cut near 0.5s, got {cuts:?}"
        );

        let _ = std::fs::remove_file(&mp4_path);
    }
}

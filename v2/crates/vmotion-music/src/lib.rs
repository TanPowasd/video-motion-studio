#![deny(missing_docs)]
//! Layer 1: AI-native deterministic music composition engine (FL-style Patterns, Piano Roll,
//! Subtractive/Wavetable/FM/Drum synthesizers, `.sf2` SoundFont support, Multi-Bus Mixer,
//! Sidechain Ducking, MIDI `.mid` I/O, and Stems export).

/// Workspace version of `vmotion-music`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn toolchain_smoke_midly_and_rustysynth() {
        let header = midly::Header::new(
            midly::Format::SingleTrack,
            midly::Timing::Metrical(midly::num::u15::new(480)),
        );
        assert_eq!(header.format, midly::Format::SingleTrack);
        let settings = rustysynth::SynthesizerSettings::new(48_000);
        assert_eq!(settings.sample_rate, 48_000);
    }
}

#![deny(missing_docs)]
//! Layer 1: AI-native multi-track Non-Linear Video Editing engine with atomic edit ops
//! (razor, ripple, roll, slip, slide, J/L cut, compound clip, auto silence cut), video scopes,
//! proxy media, and bidirectional FCPXML / OpenTimelineIO interchange.

/// Workspace version of `vmotion-nle`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn toolchain_smoke_quick_xml() {
        let mut reader = quick_xml::Reader::from_str("<fcpxml version=\"1.10\"/>");
        let ev = reader.read_event().unwrap();
        assert!(matches!(ev, quick_xml::events::Event::Empty(_)));
    }
}

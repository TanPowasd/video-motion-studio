//! Bidirectional professional NLE interchange supporting **FCPXML (v1.10)** and
//! **OpenTimelineIO (`.otio` JSON)** for seamless handoff with Premiere Pro,
//! DaVinci Resolve, and Final Cut Pro.

mod fcpxml_export;
mod fcpxml_import;
mod fcpxml_time;
mod otio_export;
mod otio_import;

pub use fcpxml_export::export_fcpxml;
pub use fcpxml_import::import_fcpxml;
pub use otio_export::export_otio;
pub use otio_import::import_otio;

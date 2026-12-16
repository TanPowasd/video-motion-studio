//! Starter project template generators shared between CLI (`vmotion init`) and Compact MCP (`project_init`).
//!
//! All templates produce validated projects written atomically via `vmotion-service` and verified
//! through [`UnifiedProjectService::validate_path`].

use std::path::{Path, PathBuf};
use vmotion_model3d::starter_mecha_bot_model;
use vmotion_music::starter_cyber_electronic_song;
use vmotion_nle::{export_fcpxml, export_otio};
use vmotion_project::{
    LayerKindSpec, ValidationReport, starter_ai_beat_edit, starter_antibody_pv,
    starter_geometry_2d_pv, starter_glass_rt_pv, starter_model3d_showcase, starter_music_pv,
    starter_nle_edit,
};
use vmotion_service::{UnifiedProjectService, atomic_write_text};

/// Clean runnable Code-First `video.tsx` starter template aligned with `@vmotion/sdk`.
///
/// Includes both static literal attributes (for `oxc` AST write-back verification) and
/// clock/audio-reactive expressions (safely skipped by AST write-back).
const STARTER_TSX_PV: &str = r##"/** @jsxImportSource @vmotion/sdk */
import { Video, Section, Text, Shape2D, PostFX, hdrBloom } from '@vmotion/sdk';

export const config = {
  title: "VMOTION v2 // Procedural TSX PV",
  width: 1920,
  height: 1080,
  fps: 60,
  duration: 4.0,
  bpm: 128,
  seed: 2026,
};

export default function PV({ clock, audio }: any) {
  const pulse = audio?.beat?.pulse ?? 0;
  return (
    <Video background="#090d18">
      <Section id="act-intro" start={0} duration={4.0}>
        <PostFX passes={[hdrBloom({ threshold: 1.0, intensity: 0.45 + pulse * 0.25 })]}>
          <Shape2D
            id="hero-ring"
            shape="circle"
            cx={960}
            cy={540}
            width={240 + clock.progress * 80}
            fill="#22d3ee"
          />
          <Text
            id="hero-title"
            x={160}
            y={140}
            width={1600}
            height={100}
            fontSize={64}
            align="center"
            color="#f8fafc"
          >
            VMOTION V2 TSX
          </Text>
          <Text
            id="hero-sub"
            x={160}
            y={900}
            width={1600}
            height={56}
            fontSize={28}
            align="center"
            color="#38bdf8"
          >
            CODE-FIRST MOTION ENGINE
          </Text>
        </PostFX>
      </Section>
    </Video>
  );
}
"##;

/// Infer the default template name from a target file path when `--template` is omitted.
pub(crate) fn infer_default_template(path: &Path) -> &'static str {
    let lower = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if lower.ends_with(".tsx") {
        "tsx-pv"
    } else if lower.ends_with(".vmmusic.json") {
        "music-pv"
    } else if lower.ends_with(".vm3d.json") {
        "model3d"
    } else if lower.ends_with(".otio") || lower.ends_with(".fcpxml") {
        "nle-edit"
    } else {
        "antibody"
    }
}

/// Normalize template alias into its canonical identifier.
pub(crate) fn canonical_template_name(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "tsx-pv" | "tsx" | "code" => Ok("tsx-pv"),
        "nle-edit" | "nle" => Ok("nle-edit"),
        "music-pv" | "music" | "daw" => Ok("music-pv"),
        "model3d" | "model-3d" | "model_3d" | "3d" => Ok("model3d"),
        "geometry" | "geom" | "2d" | "typo" => Ok("geometry"),
        "antibody" | "pv" => Ok("antibody"),
        "edit" | "montage" | "ai_edit" | "ai-edit" => Ok("edit"),
        "glass" | "rt" | "raytrace" => Ok("glass"),
        other => Err(format!(
            "unsupported template '{other}' (expected tsx-pv|nle-edit|music-pv|model3d|geometry|antibody|edit|glass)"
        )),
    }
}

/// Create and validate a starter Vmotion v2 project at `out_path`.
///
/// Returns `(saved_file_path, canonical_template, ValidationReport)`.
pub(crate) fn init_starter_project(
    service: &UnifiedProjectService,
    out_path: &Path,
    template_raw: Option<&str>,
    clips: &[String],
) -> Result<(PathBuf, &'static str, ValidationReport), String> {
    let raw = template_raw.unwrap_or_else(|| infer_default_template(out_path));
    let tpl = canonical_template_name(raw)?;
    let lower_name = out_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_dir_target = out_path.is_dir() || out_path.extension().is_none();

    let saved_path = match tpl {
        "tsx-pv" => {
            let target = if lower_name.ends_with(".tsx") {
                out_path.to_path_buf()
            } else if is_dir_target {
                out_path.join("video.tsx")
            } else {
                out_path.with_extension("tsx")
            };
            atomic_write_text(&target, STARTER_TSX_PV).map_err(|e| e.to_string())?;
            target
        }
        "music-pv" => {
            if lower_name.ends_with(".vmmusic.json") {
                let song = starter_cyber_electronic_song();
                let json = serde_json::to_string_pretty(&song).map_err(|e| e.to_string())?;
                atomic_write_text(out_path, &json).map_err(|e| e.to_string())?;
                out_path.to_path_buf()
            } else if is_dir_target && raw.eq_ignore_ascii_case("music") {
                let target = out_path.join("song.vmmusic.json");
                let song = starter_cyber_electronic_song();
                let json = serde_json::to_string_pretty(&song).map_err(|e| e.to_string())?;
                atomic_write_text(&target, &json).map_err(|e| e.to_string())?;
                target
            } else {
                let target = if is_dir_target {
                    out_path.join("project.vmotion.json")
                } else {
                    out_path.to_path_buf()
                };
                let spec = starter_music_pv();
                let json = serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
                atomic_write_text(&target, &json).map_err(|e| e.to_string())?;
                target
            }
        }
        "model3d" => {
            if lower_name.ends_with(".vm3d.json") {
                let model = starter_mecha_bot_model();
                let json = serde_json::to_string_pretty(&model).map_err(|e| e.to_string())?;
                atomic_write_text(out_path, &json).map_err(|e| e.to_string())?;
                out_path.to_path_buf()
            } else if is_dir_target {
                let target = out_path.join("model.vm3d.json");
                let model = starter_mecha_bot_model();
                let json = serde_json::to_string_pretty(&model).map_err(|e| e.to_string())?;
                atomic_write_text(&target, &json).map_err(|e| e.to_string())?;
                target
            } else {
                let spec = starter_model3d_showcase();
                let json = serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
                atomic_write_text(out_path, &json).map_err(|e| e.to_string())?;
                out_path.to_path_buf()
            }
        }
        "nle-edit" => {
            let spec = starter_nle_edit(clips);
            if lower_name.ends_with(".otio") || lower_name.ends_with(".fcpxml") {
                let seq = spec
                    .tracks
                    .iter()
                    .find_map(|t| match &t.kind {
                        LayerKindSpec::NleSequence { spec: Some(s), .. } => Some((**s).clone()),
                        _ => None,
                    })
                    .ok_or_else(|| "internal error: starter_nle_edit missing sequence".to_owned())?;
                let content = if lower_name.ends_with(".fcpxml") {
                    export_fcpxml(&seq).map_err(|e| e.to_string())?
                } else {
                    export_otio(&seq).map_err(|e| e.to_string())?
                };
                atomic_write_text(out_path, &content).map_err(|e| e.to_string())?;
                out_path.to_path_buf()
            } else {
                let target = if is_dir_target {
                    out_path.join("project.vmotion.json")
                } else {
                    out_path.to_path_buf()
                };
                let json = serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
                atomic_write_text(&target, &json).map_err(|e| e.to_string())?;
                target
            }
        }
        "geometry" | "antibody" | "edit" | "glass" => {
            let spec = match tpl {
                "geometry" => starter_geometry_2d_pv(),
                "edit" => starter_ai_beat_edit(clips),
                "glass" => starter_glass_rt_pv(),
                _ => starter_antibody_pv(),
            };
            let target = if is_dir_target {
                out_path.join("project.vmotion.json")
            } else {
                out_path.to_path_buf()
            };
            let json = serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
            atomic_write_text(&target, &json).map_err(|e| e.to_string())?;
            target
        }
        _ => unreachable!("canonical_template_name exhaustively validated"),
    };

    let report = service
        .validate_path(&saved_path)
        .map_err(|e| e.to_string())?;
    Ok((saved_path, tpl, report))
}

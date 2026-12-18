//! Starter project materializer for `vmotion-studio` zero-arg startup and `open_project { template }`.

use std::path::{Path, PathBuf};
use vmotion_model3d::{
    Color3DSpec, Model3DMaterialSpec, ProceduralTextureKind, ProceduralTextureSpec,
    bake_procedural_texture_png,
};
use vmotion_project::{
    save_project_atomic, starter_antibody_pv, starter_geometry_2d_pv, starter_model3d_showcase,
    starter_music_pv, starter_nle_edit,
};
use vmotion_service::atomic_write_text;

/// Starter TSX source with static literal props ready for Overrides + `oxc` AST Write-Back.
pub const STARTER_TSX_SOURCE: &str = r##"import { Video, Section, Text, Shape2D, Canvas, PostFX } from "@vmotion/sdk";

export const config = {
  title: "Vmotion Studio // Interactive TSX Starter",
  width: 1280,
  height: 720,
  fps: 60,
  duration: 4.0,
  bpm: 132,
  background: "#0B0D12",
};

export default function Scene(clock, audio) {
  const pulse = audio?.beat?.pulse ?? 0;
  const ringScale = 1 + pulse * 0.14;
  return (
    <Video background="#0B0D12">
      <Section id="intro" start={0} end={4.0}>
        <Shape2D
          id="hero-ring"
          shape="ring"
          cx={640}
          cy={360}
          width={340 * ringScale}
          height={340 * ringScale}
          param0={6}
          fill="#38BDF8"
        />
        <Shape2D
          id="hero-badge"
          shape="rounded_rect"
          cx={640}
          cy={360}
          width={640}
          height={176}
          cornerRadius={16}
          fill="#121724"
          fillEnd="#1A2236"
          stroke="#E11D48"
          strokeWidth={2.5}
        />
        <Text
          id="hero-title"
          text="VMOTION STUDIO v2"
          x={340}
          y={308}
          width={600}
          height={72}
          fontSize={46}
          weight={700}
          color="#EEF2F8"
          glowRadius={6}
          align="center"
        />
        <Text
          id="hero-subtitle"
          text="ZERO-COPY WGPU · OXC + QUICKJS · AUDIO-MASTER"
          x={340}
          y={382}
          width={600}
          height={36}
          fontSize={16}
          weight={600}
          color="#38BDF8"
          align="center"
        />
      </Section>
      <PostFX id="main-post" bloomIntensity={0.45} vignette={0.22} />
    </Video>
  );
}
"##;

/// Materialize a named starter template (`tsx-pv`, `nle-edit`, `music-pv`, `model3d`, `geometry`, `antibody`)
/// inside `target_dir` and return the canonical entry file path.
pub fn create_starter_project(template: &str, target_dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(target_dir)
        .map_err(|e| format!("failed to create starter directory '{}': {e}", target_dir.display()))?;

    let tpl = template.trim().to_ascii_lowercase();
    match tpl.as_str() {
        "tsx" | "tsx-pv" | "motion" => {
            let entry = target_dir.join("video.tsx");
            atomic_write_text(&entry, STARTER_TSX_SOURCE)
                .map_err(|e| format!("failed to write starter video.tsx: {e}"))?;
            Ok(entry)
        }
        "nle-empty" | "empty" | "cut" => {
            let mut spec = starter_nle_edit(&[]);
            spec.title = "Untitled Project".to_owned();
            spec.duration_sec = 10.0;
            for layer in &mut spec.tracks {
                match &mut layer.kind {
                    vmotion_project::LayerKindSpec::PostFx { clear_color, .. } => {
                        *clear_color = Some(vmotion_project::ColorSpec::Rgba([0.0, 0.0, 0.0, 1.0]));
                    }
                    vmotion_project::LayerKindSpec::NleSequence { spec: Some(seq), .. } => {
                        seq.title = "Untitled Timeline".to_owned();
                        seq.media_pool.clear();
                        seq.adjustment_tracks.clear();
                        seq.subtitle_tracks.clear();
                        seq.markers.clear();
                        for vt in &mut seq.video_tracks {
                            vt.clips.clear();
                        }
                        if seq.audio_tracks.is_empty() {
                            seq.audio_tracks
                                .push(vmotion_nle::AudioTrackSpec::new("A1", "Audio 1"));
                        } else {
                            for at in &mut seq.audio_tracks {
                                at.clips.clear();
                            }
                        }
                    }
                    _ => {}
                }
            }
            let entry = target_dir.join("project.vmotion.json");
            save_project_atomic(&entry, &spec)
                .map_err(|e| format!("failed to save empty NLE project: {e}"))?;
            Ok(entry)
        }
        "nle" | "nle-edit" | "edit" => {
            let plate_a = target_dir.join("plate_a.png");
            let plate_b = target_dir.join("plate_b.png");
            write_starter_nle_plates(&plate_a, &plate_b)?;
            let spec = starter_nle_edit(&["plate_a.png".to_owned(), "plate_b.png".to_owned()]);
            let entry = target_dir.join("project.vmotion.json");
            save_project_atomic(&entry, &spec)
                .map_err(|e| format!("failed to save starter NLE project: {e}"))?;
            Ok(entry)
        }
        "music" | "music-pv" => {
            let spec = starter_music_pv();
            let entry = target_dir.join("project.vmotion.json");
            save_project_atomic(&entry, &spec)
                .map_err(|e| format!("failed to save starter music project: {e}"))?;
            Ok(entry)
        }
        "model3d" | "forge3d" | "3d" => {
            let spec = starter_model3d_showcase();
            let entry = target_dir.join("project.vmotion.json");
            save_project_atomic(&entry, &spec)
                .map_err(|e| format!("failed to save starter 3D project: {e}"))?;
            Ok(entry)
        }
        "geometry" | "geometry-2d" => {
            let spec = starter_geometry_2d_pv();
            let entry = target_dir.join("project.vmotion.json");
            save_project_atomic(&entry, &spec)
                .map_err(|e| format!("failed to save starter geometry project: {e}"))?;
            Ok(entry)
        }
        _ => {
            let spec = starter_antibody_pv();
            let entry = target_dir.join("project.vmotion.json");
            save_project_atomic(&entry, &spec)
                .map_err(|e| format!("failed to save starter project: {e}"))?;
            Ok(entry)
        }
    }
}

/// Resolve a default starter project path when `vmotion-studio` starts with no CLI argument.
pub fn default_startup_project() -> Result<PathBuf, String> {
    let base = std::env::temp_dir().join("vmotion-studio-default-tsx");
    create_starter_project("tsx-pv", &base)
}

fn write_starter_nle_plates(plate_a: &Path, plate_b: &Path) -> Result<(), String> {
    let png_a = bake_procedural_texture_png(
        &Model3DMaterialSpec {
            name: Some("plate_a".to_owned()),
            base_color: Color3DSpec::Rgba([0.08, 0.42, 0.78, 1.0]),
            ..Default::default()
        },
        &ProceduralTextureSpec {
            kind: ProceduralTextureKind::Grid,
            scale: 6.0,
            resolution: 128,
            color_a: Some(Color3DSpec::Rgba([0.05, 0.14, 0.28, 1.0])),
            color_b: Some(Color3DSpec::Rgba([0.22, 0.74, 0.97, 1.0])),
        },
    )
    .map_err(|e| format!("failed to bake starter NLE plate_a: {e}"))?;

    let png_b = bake_procedural_texture_png(
        &Model3DMaterialSpec {
            name: Some("plate_b".to_owned()),
            base_color: Color3DSpec::Rgba([0.78, 0.12, 0.28, 1.0]),
            ..Default::default()
        },
        &ProceduralTextureSpec {
            kind: ProceduralTextureKind::Stripes,
            scale: 5.0,
            resolution: 128,
            color_a: Some(Color3DSpec::Rgba([0.10, 0.08, 0.14, 1.0])),
            color_b: Some(Color3DSpec::Rgba([0.88, 0.11, 0.28, 1.0])),
        },
    )
    .map_err(|e| format!("failed to bake starter NLE plate_b: {e}"))?;

    std::fs::write(plate_a, png_a).map_err(|e| format!("failed to write plate_a.png: {e}"))?;
    std::fs::write(plate_b, png_b).map_err(|e| format!("failed to write plate_b.png: {e}"))?;
    Ok(())
}

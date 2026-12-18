//! Atomic journal-backed mutations for Music FL DAW and 3D Forge workspaces.

use serde_json::Value as JsonValue;
use std::path::PathBuf;
use vmotion_model3d::{Color3DSpec, Model3DSpec};
use vmotion_music::{
    DrumStepEntry, DrumTrackPatternSpec, MusicInstrumentSpec, MusicSongSpec, NotePitch,
    PianoRollNoteSpec, resolve_pitch,
};
use vmotion_project::{LayerKindSpec, load_project, resolve_asset_path};
use vmotion_service::{EditActor, ProjectJournal, ProjectKind, ProjectSession};

/// Mutate the active [`MusicSongSpec`] (`music_toggle_step`, `music_edit_note`,
/// `music_update_channel`, `music_set_mixer`, `music_set_step_count`) and persist atomically via
/// [`ProjectJournal`].
pub fn mutate_music_song<F>(
    session: &mut ProjectSession,
    label: &str,
    mutator: F,
) -> Result<bool, String>
where
    F: FnOnce(&mut MusicSongSpec) -> Result<(), String>,
{
    let Some(mut song) = session.active().resolve_music_song().ok().flatten() else {
        return Ok(false);
    };
    mutator(&mut song)?;
    persist_music_song(session, &song, label)?;
    let _ = session.reload_candidate();
    Ok(true)
}

/// Toggle a step-sequencer trigger cell inside `pattern_id` for `channel_id` at `step_index`.
pub fn toggle_music_step(
    song: &mut MusicSongSpec,
    pattern_id: &str,
    channel_id: &str,
    step_index: usize,
    step_count: usize,
) -> Result<(), String> {
    let target_len = step_count.clamp(16, 32);
    if step_index >= target_len {
        return Err(format!(
            "step index {step_index} out of range 0..{target_len}"
        ));
    }
    let pat_key = if song.patterns.contains_key(pattern_id) {
        pattern_id.to_owned()
    } else if let Some(first) = song.patterns.keys().next() {
        first.clone()
    } else {
        return Err("song contains no patterns".to_owned());
    };
    let pat = song
        .patterns
        .get_mut(&pat_key)
        .ok_or_else(|| format!("pattern '{pat_key}' not found"))?;

    let is_drum = pat.drum_steps.contains_key(channel_id)
        || song.channels.iter().any(|c| {
            c.id == channel_id && matches!(c.instrument, MusicInstrumentSpec::DrumSynth(_))
        });

    if is_drum {
        let entry = pat.drum_steps.entry(channel_id.to_owned()).or_insert_with(|| {
            DrumTrackPatternSpec::Steps(vec![DrumStepEntry::Flag(false); target_len])
        });
        let mut steps_vec = match entry {
            DrumTrackPatternSpec::Steps(v) => v.clone(),
            DrumTrackPatternSpec::Euclidean { euclidean } => {
                vmotion_music::euclid(euclidean.pulses, euclidean.steps, euclidean.rotation)
                    .into_iter()
                    .map(DrumStepEntry::Flag)
                    .collect()
            }
        };
        if steps_vec.len() < target_len {
            steps_vec.resize(target_len, DrumStepEntry::Flag(false));
        }
        let was_active = steps_vec[step_index].resolve().is_some();
        steps_vec[step_index] = DrumStepEntry::Flag(!was_active);
        *entry = DrumTrackPatternSpec::Steps(steps_vec);
    } else {
        let spb = f64::from(pat.steps_per_beat.max(1));
        let beat = step_index as f64 / spb;
        if let Some(pos) = pat.notes.iter().position(|n| {
            n.channel_id == channel_id && (n.start_beat - beat).abs() < (0.45 / spb)
        }) {
            pat.notes.remove(pos);
        } else {
            pat.notes.push(PianoRollNoteSpec {
                channel_id: channel_id.to_owned(),
                pitch: NotePitch::Midi(60),
                start_beat: beat,
                duration_beats: 1.0 / spb,
                velocity: 0.85,
                slide: false,
                slide_to: None,
                pan: 0.0,
                micro_timing_ms: 0.0,
            });
        }
    }
    Ok(())
}

/// Apply `music_edit_note` (`add` | `delete` | `resize`) on the active pattern.
pub fn edit_music_note(
    song: &mut MusicSongSpec,
    pattern_id: &str,
    action: &str,
    note_val: &JsonValue,
) -> Result<(), String> {
    let pat_key = if song.patterns.contains_key(pattern_id) {
        pattern_id.to_owned()
    } else if let Some(first) = song.patterns.keys().next() {
        first.clone()
    } else {
        return Err("song contains no patterns".to_owned());
    };
    let pat = song
        .patterns
        .get_mut(&pat_key)
        .ok_or_else(|| format!("pattern '{pat_key}' not found"))?;
    let spb = f64::from(pat.steps_per_beat.max(1));
    let channel_id = note_val
        .get("channelId")
        .and_then(JsonValue::as_str)
        .unwrap_or("lead")
        .to_owned();

    match action {
        "add" => {
            let pitch = note_val
                .get("pitch")
                .and_then(JsonValue::as_u64)
                .unwrap_or(60)
                .min(127) as u8;
            let start_step = note_val
                .get("startStep")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0)
                .max(0.0);
            let dur_steps = note_val
                .get("durationSteps")
                .and_then(JsonValue::as_f64)
                .unwrap_or(2.0)
                .max(1.0);
            let vel = note_val
                .get("velocity")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.85) as f32;
            pat.notes.push(PianoRollNoteSpec {
                channel_id,
                pitch: NotePitch::Midi(pitch),
                start_beat: start_step / spb,
                duration_beats: dur_steps / spb,
                velocity: vel.clamp(0.05, 1.0),
                slide: false,
                slide_to: None,
                pan: 0.0,
                micro_timing_ms: 0.0,
            });
        }
        "delete" => {
            if let Some(idx) = parse_note_index(note_val)
                && idx < pat.notes.len()
            {
                pat.notes.remove(idx);
            } else if let (Some(pitch), Some(start_step)) = (
                note_val.get("pitch").and_then(JsonValue::as_u64),
                note_val.get("startStep").and_then(JsonValue::as_f64),
            ) {
                let beat = start_step / spb;
                if let Some(pos) = pat.notes.iter().position(|n| {
                    n.channel_id == channel_id
                        && resolve_pitch(&n.pitch).ok() == Some(pitch as u8)
                        && (n.start_beat - beat).abs() < (0.45 / spb)
                }) {
                    pat.notes.remove(pos);
                }
            }
        }
        "resize" => {
            let dur_steps = note_val
                .get("durationSteps")
                .and_then(JsonValue::as_f64)
                .unwrap_or(1.0)
                .max(1.0);
            if let Some(idx) = parse_note_index(note_val)
                && let Some(target) = pat.notes.get_mut(idx)
            {
                target.duration_beats = dur_steps / spb;
            }
        }
        other => return Err(format!("unsupported music_edit_note action '{other}'")),
    }
    Ok(())
}

/// Apply `music_update_channel` patch onto `channel_id`.
pub fn patch_music_channel(
    song: &mut MusicSongSpec,
    channel_id: &str,
    patch: &JsonValue,
) -> Result<(), String> {
    let ch = song
        .channels
        .iter_mut()
        .find(|c| c.id == channel_id)
        .ok_or_else(|| format!("music channel '{channel_id}' not found"))?;
    if let Some(m) = patch.get("muted").and_then(JsonValue::as_bool) {
        ch.muted = m;
    }
    if let Some(s) = patch.get("solo").and_then(JsonValue::as_bool) {
        ch.solo = s;
    }
    match &mut ch.instrument {
        MusicInstrumentSpec::Subtractive(s) | MusicInstrumentSpec::Wavetable(s) => {
            if let Some(v) = patch.get("cutoffHz").and_then(JsonValue::as_f64) {
                s.cutoff_hz = (v as f32).clamp(40.0, 20_000.0);
            }
            if let Some(v) = patch.get("resonance").and_then(JsonValue::as_f64) {
                s.resonance = (v as f32).clamp(0.0, 0.96);
            }
            if let Some(v) = patch.get("attackMs").and_then(JsonValue::as_f64) {
                s.amp_adsr.attack_sec = ((v as f32) / 1000.0).clamp(0.001, 4.0);
            }
            if let Some(v) = patch.get("releaseMs").and_then(JsonValue::as_f64) {
                s.amp_adsr.release_sec = ((v as f32) / 1000.0).clamp(0.005, 8.0);
            }
            if let Some(v) = patch.get("unison").and_then(JsonValue::as_u64) {
                s.unison_voices = (v as u8).clamp(1, 7);
            }
            if let Some(v) = patch.get("detune").and_then(JsonValue::as_f64) {
                s.unison_detune_cents = ((v as f32) * 50.0).clamp(0.0, 80.0);
            }
        }
        MusicInstrumentSpec::Fm4(fm) => {
            if let Some(v) = patch.get("attackMs").and_then(JsonValue::as_f64) {
                fm.operators[0].adsr.attack_sec = ((v as f32) / 1000.0).clamp(0.001, 4.0);
            }
            if let Some(v) = patch.get("releaseMs").and_then(JsonValue::as_f64) {
                fm.operators[0].adsr.release_sec = ((v as f32) / 1000.0).clamp(0.005, 8.0);
            }
        }
        MusicInstrumentSpec::DrumSynth(d) => {
            if let Some(v) = patch.get("releaseMs").and_then(JsonValue::as_f64) {
                d.decay_sec = Some(((v as f32) / 1000.0).clamp(0.02, 2.0));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Apply `music_set_mixer` patch onto mixer strip `strip_id`.
pub fn patch_music_mixer(
    song: &mut MusicSongSpec,
    strip_id: &str,
    patch: &JsonValue,
) -> Result<(), String> {
    if strip_id == "master" {
        if let Some(g) = patch.get("gainDb").and_then(JsonValue::as_f64) {
            song.mixer.master.gain_db = (g as f32).clamp(-36.0, 12.0);
        }
        return Ok(());
    }
    let bus = song
        .mixer
        .buses
        .iter_mut()
        .find(|b| b.id == strip_id)
        .ok_or_else(|| format!("mixer strip '{strip_id}' not found"))?;
    if let Some(g) = patch.get("gainDb").and_then(JsonValue::as_f64) {
        bus.gain_db = (g as f32).clamp(-48.0, 12.0);
    }
    if let Some(p) = patch.get("pan").and_then(JsonValue::as_f64) {
        bus.pan = (p as f32).clamp(-1.0, 1.0);
    }
    if let Some(m) = patch.get("muted").and_then(JsonValue::as_bool) {
        bus.muted = m;
    }
    if let Some(s) = patch.get("solo").and_then(JsonValue::as_bool) {
        bus.solo = s;
    }
    Ok(())
}

/// Mutate a PBR material on the active [`Model3DSpec`] and persist atomically via
/// [`ProjectJournal`].
pub fn update_forge3d_material(
    session: &mut ProjectSession,
    material_id: &str,
    patch: &JsonValue,
) -> Result<bool, String> {
    let Some(mut model) = session.active().resolve_model3d_spec().ok().flatten() else {
        return Ok(false);
    };
    let mat = model
        .materials
        .get_mut(material_id)
        .ok_or_else(|| format!("3D material '{material_id}' not found"))?;
    if let Some(hex) = patch.get("baseColor").and_then(JsonValue::as_str) {
        mat.base_color = Color3DSpec::Hex(hex.to_owned());
    }
    if let Some(v) = patch.get("metallic").and_then(JsonValue::as_f64) {
        mat.metallic = (v as f32).clamp(0.0, 1.0);
    }
    if let Some(v) = patch.get("roughness").and_then(JsonValue::as_f64) {
        mat.roughness = (v as f32).clamp(0.04, 1.0);
    }
    if let Some(v) = patch.get("emissive").and_then(JsonValue::as_f64) {
        let strength = (v as f32).max(0.0);
        mat.emissive_strength = strength;
        if strength > 0.001 && mat.emissive.is_none() {
            mat.emissive = Some(mat.base_color.clone());
        } else if strength <= 0.001 {
            mat.emissive = None;
        }
    }
    if let Some(v) = patch.get("transmission").and_then(JsonValue::as_f64) {
        mat.transmission = (v as f32).clamp(0.0, 1.0);
    }
    if let Some(v) = patch.get("ior").and_then(JsonValue::as_f64) {
        mat.ior = (v as f32).clamp(1.0, 2.5);
    }

    persist_model3d_spec(session, &model, &format!("Update 3D material {material_id}"))?;
    let _ = session.reload_candidate();
    Ok(true)
}

/// Select an active 3D animation clip on a `.vmotion.json` `Model3D` layer (persisted via journal).
pub fn select_forge3d_animation(
    session: &mut ProjectSession,
    animation_id: &str,
) -> Result<bool, String> {
    if session.active().kind() != ProjectKind::VmotionJson {
        return Ok(false);
    }
    let entry = session.entry_path().to_path_buf();
    let mut spec = load_project(&entry).map_err(|e| format!("failed to load project: {e}"))?;
    let mut changed = false;
    for layer in &mut spec.tracks {
        if let LayerKindSpec::Model3D { clip, .. } = &mut layer.kind {
            *clip = Some(animation_id.to_owned());
            changed = true;
            break;
        }
    }
    if changed {
        let pretty = serde_json::to_string_pretty(&spec)
            .map_err(|e| format!("serialize project failed: {e}"))?;
        let journal = ProjectJournal::new(session.project_dir());
        journal
            .record_write(
                EditActor::Human,
                format!("Select 3D animation {animation_id}"),
                &entry,
                &pretty,
            )
            .map_err(|e| e.to_string())?;
        let _ = session.reload_candidate();
    }
    Ok(changed)
}

fn persist_music_song(
    session: &ProjectSession,
    song: &MusicSongSpec,
    label: &str,
) -> Result<(), String> {
    let journal = ProjectJournal::new(session.project_dir());
    let entry = session.entry_path().to_path_buf();
    match session.active().kind() {
        ProjectKind::Music => {
            let pretty = serde_json::to_string_pretty(song).map_err(|e| e.to_string())?;
            journal
                .record_write(EditActor::Human, label, &entry, &pretty)
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        ProjectKind::VmotionJson => {
            let mut spec = load_project(&entry).map_err(|e| e.to_string())?;
            if let Some(mf) = spec.audio.music_file.clone()
                && spec.audio.music_song.is_none()
            {
                let abs = resolve_asset_path(session.project_dir(), &mf);
                let pretty = serde_json::to_string_pretty(song).map_err(|e| e.to_string())?;
                journal
                    .record_write(EditActor::Human, label, &abs, &pretty)
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
            spec.audio.music_song = Some(song.clone());
            spec.audio.bpm = song.bpm;
            let pretty = serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
            journal
                .record_write(EditActor::Human, label, &entry, &pretty)
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn persist_model3d_spec(
    session: &ProjectSession,
    model: &Model3DSpec,
    label: &str,
) -> Result<(), String> {
    let journal = ProjectJournal::new(session.project_dir());
    let entry = session.entry_path().to_path_buf();
    match session.active().kind() {
        ProjectKind::Model3d => {
            let pretty = serde_json::to_string_pretty(model).map_err(|e| e.to_string())?;
            journal
                .record_write(EditActor::Human, label, &entry, &pretty)
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        ProjectKind::VmotionJson => {
            let mut spec = load_project(&entry).map_err(|e| e.to_string())?;
            let mut external_target: Option<PathBuf> = None;
            let mut updated_inline = false;
            for layer in &mut spec.tracks {
                if let LayerKindSpec::Model3D {
                    spec: inline_slot,
                    model_id,
                    ..
                } = &mut layer.kind
                {
                    if inline_slot.is_some() {
                        *inline_slot = Some(Box::new(model.clone()));
                        updated_inline = true;
                        break;
                    }
                    if let Some(mid) = model_id
                        && let Some(raw_path) = spec.assets.models_3d.get(mid)
                    {
                        external_target = Some(resolve_asset_path(session.project_dir(), raw_path));
                        break;
                    }
                }
            }
            if updated_inline {
                let pretty = serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
                journal
                    .record_write(EditActor::Human, label, &entry, &pretty)
                    .map_err(|e| e.to_string())?;
                Ok(())
            } else if let Some(abs) = external_target {
                let pretty = serde_json::to_string_pretty(model).map_err(|e| e.to_string())?;
                journal
                    .record_write(EditActor::Human, label, &abs, &pretty)
                    .map_err(|e| e.to_string())?;
                Ok(())
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

fn parse_note_index(note_val: &JsonValue) -> Option<usize> {
    let id = note_val.get("id").and_then(JsonValue::as_str)?;
    id.strip_prefix("n-").and_then(|s| s.parse::<usize>().ok())
}

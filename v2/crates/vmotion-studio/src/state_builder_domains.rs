//! Music FL DAW & 3D Forge workspace state builders (`MusicStateUi`, `Forge3DStateUi`).

use crate::ipc_types::{
    Forge3DAnimUi, Forge3DMaterialUi, Forge3DNodeUi, Forge3DStateUi, MixerStripUi, MusicChannelUi,
    MusicPatternSummaryUi, MusicStateUi, PianoNoteUi, SkeletonJointUi, SynthEngineKind,
};
use std::collections::HashMap;
use vmotion_model3d::{
    Color3DSpec, Model3DSpec, ParametricGeometrySpec, RigConstraintSpec, SdfNode,
};
use vmotion_music::{
    DrumTrackPatternSpec, MixerFxUnitSpec, MusicInstrumentSpec, MusicSongSpec, euclid,
    resolve_pitch,
};
use vmotion_service::ProjectSession;

pub(crate) const CHANNEL_PALETTE: [&str; 6] = [
    "#e11d48", "#f59e0b", "#38bdf8", "#a855f7", "#22c55e", "#14b8a6",
];

/// Build [`MusicStateUi`] from the active `MusicSongSpec` (or starter DAW state).
pub fn build_music_state(
    session: &ProjectSession,
    active_pattern_id: Option<&str>,
    selected_channel_id: Option<&str>,
    step_count_pref: u32,
) -> MusicStateUi {
    let loudness = session.active().loudness();
    let master_peak_db = if loudness.true_peak > 1e-5 {
        20.0 * loudness.true_peak.log10()
    } else {
        -60.0
    };

    let song = session
        .active()
        .resolve_music_song()
        .ok()
        .flatten()
        .unwrap_or_else(vmotion_music::starter_cyber_electronic_song);

    build_music_state_from_song(
        &song,
        active_pattern_id,
        selected_channel_id,
        step_count_pref,
        loudness.post_lufs,
        master_peak_db,
    )
}

/// Build [`MusicStateUi`] directly from a [`MusicSongSpec`].
pub fn build_music_state_from_song(
    song: &MusicSongSpec,
    active_pattern_id: Option<&str>,
    selected_channel_id: Option<&str>,
    step_count_pref: u32,
    master_lufs: f32,
    master_peak_db: f32,
) -> MusicStateUi {
    let step_count = if step_count_pref == 32 { 32u32 } else { 16u32 };
    let patterns: Vec<MusicPatternSummaryUi> = song
        .patterns
        .iter()
        .map(|(id, p)| MusicPatternSummaryUi {
            id: id.clone(),
            name: id.clone(),
            bars: ((p.length_beats / 4.0).round() as u32).max(1),
        })
        .collect();

    let resolved_pat_id = active_pattern_id
        .filter(|id| song.patterns.contains_key(*id))
        .map(str::to_owned)
        .or_else(|| patterns.first().map(|p| p.id.clone()))
        .unwrap_or_else(|| "main".to_owned());

    let pat = song.patterns.get(&resolved_pat_id);
    let steps_per_beat = pat.map(|p| p.steps_per_beat.max(1)).unwrap_or(4);

    let mut channels = Vec::with_capacity(song.channels.len());
    for (idx, ch) in song.channels.iter().enumerate() {
        let mut steps = vec![false; step_count as usize];
        if let Some(p) = pat {
            if let Some(drum_pat) = p.drum_steps.get(&ch.id) {
                match drum_pat {
                    DrumTrackPatternSpec::Steps(list) => {
                        for (i, entry) in list.iter().enumerate().take(step_count as usize) {
                            steps[i] = entry.resolve().is_some();
                        }
                    }
                    DrumTrackPatternSpec::Euclidean { euclidean } => {
                        let hits = euclid(euclidean.pulses, euclidean.steps, euclidean.rotation);
                        for (i, &hit) in hits.iter().enumerate().take(step_count as usize) {
                            steps[i] = hit;
                        }
                    }
                }
            } else {
                for note in &p.notes {
                    if note.channel_id == ch.id {
                        let step_idx =
                            (note.start_beat * f64::from(steps_per_beat)).round() as usize;
                        if step_idx < steps.len() {
                            steps[step_idx] = true;
                        }
                    }
                }
            }
        }

        let (engine, cutoff_hz, resonance, attack_ms, release_ms, unison, detune, sf2_preset) =
            match &ch.instrument {
                MusicInstrumentSpec::Subtractive(s) => (
                    SynthEngineKind::Subtractive,
                    s.cutoff_hz,
                    s.resonance,
                    s.amp_adsr.attack_sec * 1000.0,
                    s.amp_adsr.release_sec * 1000.0,
                    s.unison_voices,
                    (s.unison_detune_cents / 50.0).clamp(0.0, 1.0),
                    None,
                ),
                MusicInstrumentSpec::Wavetable(s) => (
                    SynthEngineKind::Wavetable,
                    s.cutoff_hz,
                    s.resonance,
                    s.amp_adsr.attack_sec * 1000.0,
                    s.amp_adsr.release_sec * 1000.0,
                    s.unison_voices,
                    (s.unison_detune_cents / 50.0).clamp(0.0, 1.0),
                    None,
                ),
                MusicInstrumentSpec::Fm4(fm) => (
                    SynthEngineKind::Fm4,
                    3200.0,
                    0.25,
                    fm.operators[0].adsr.attack_sec * 1000.0,
                    fm.operators[0].adsr.release_sec * 1000.0,
                    1,
                    0.1,
                    None,
                ),
                MusicInstrumentSpec::DrumSynth(d) => (
                    SynthEngineKind::Drum,
                    6400.0,
                    0.15,
                    2.0,
                    d.decay_sec.unwrap_or(0.22) * 1000.0,
                    1,
                    0.0,
                    None,
                ),
                MusicInstrumentSpec::Sampler(_) => (
                    SynthEngineKind::Drum,
                    12000.0,
                    0.1,
                    2.0,
                    200.0,
                    1,
                    0.0,
                    None,
                ),
                MusicInstrumentSpec::Soundfont(sf) => (
                    SynthEngineKind::Sf2,
                    9000.0,
                    0.15,
                    8.0,
                    300.0,
                    1,
                    0.0,
                    Some(format!("Bank {} Preset {}", sf.bank, sf.preset)),
                ),
            };

        let (reverb_send, delay_send) = song
            .mixer
            .buses
            .iter()
            .find(|b| b.id == ch.bus)
            .map(|b| {
                let rev = b
                    .sends
                    .iter()
                    .find(|s| s.target_bus.to_ascii_lowercase().contains("rev"))
                    .map(|s| ((s.gain_db + 36.0) / 36.0).clamp(0.0, 1.0))
                    .unwrap_or(0.15);
                let del = b
                    .sends
                    .iter()
                    .find(|s| s.target_bus.to_ascii_lowercase().contains("del"))
                    .map(|s| ((s.gain_db + 36.0) / 36.0).clamp(0.0, 1.0))
                    .unwrap_or(0.1);
                (rev, del)
            })
            .unwrap_or((0.15, 0.1));

        channels.push(MusicChannelUi {
            id: ch.id.clone(),
            name: ch.name.clone().unwrap_or_else(|| ch.id.clone()),
            engine,
            color: CHANNEL_PALETTE[idx % CHANNEL_PALETTE.len()].to_owned(),
            steps,
            muted: ch.muted,
            solo: ch.solo,
            cutoff_hz,
            resonance,
            attack_ms,
            release_ms,
            unison,
            detune,
            reverb_send,
            delay_send,
            sf2_preset,
        });
    }

    let mut notes = Vec::new();
    if let Some(p) = pat {
        for (idx, n) in p.notes.iter().enumerate() {
            let pitch = resolve_pitch(&n.pitch).unwrap_or(60);
            let start_step = (n.start_beat * f64::from(steps_per_beat)).round().max(0.0) as u32;
            let duration_steps = (n.duration_beats * f64::from(steps_per_beat))
                .round()
                .max(1.0) as u32;
            notes.push(PianoNoteUi {
                id: format!("n-{idx}"),
                channel_id: n.channel_id.clone(),
                pitch,
                start_step,
                duration_steps,
                velocity: n.velocity,
            });
        }
    }

    let sidechain_by_target: HashMap<&str, &str> = song
        .mixer
        .sidechains
        .iter()
        .map(|sc| (sc.target_channel.as_str(), sc.source_channel.as_str()))
        .collect();

    let mut mixer: Vec<MixerStripUi> = song
        .mixer
        .buses
        .iter()
        .map(|b| {
            let sc_from_insert = b.inserts.iter().find_map(|fx| {
                if let MixerFxUnitSpec::Compressor {
                    sidechain_source, ..
                } = fx
                {
                    sidechain_source.as_deref()
                } else {
                    None
                }
            });
            let sc_src = sc_from_insert
                .or_else(|| sidechain_by_target.get(b.id.as_str()).copied())
                .map(str::to_owned);
            let level = ((b.gain_db + 24.0) / 30.0).clamp(0.05, 0.92);
            MixerStripUi {
                id: b.id.clone(),
                name: b.name.clone().unwrap_or_else(|| b.id.clone()),
                gain_db: b.gain_db,
                pan: b.pan,
                muted: b.muted,
                solo: b.solo,
                sidechain_active: sc_src.is_some(),
                sidechain_source: sc_src,
                peak_l: if b.muted { 0.0 } else { level },
                peak_r: if b.muted { 0.0 } else { (level * 0.96).min(1.0) },
            }
        })
        .collect();

    if mixer.is_empty() {
        mixer.push(MixerStripUi {
            id: "master".to_owned(),
            name: "Master".to_owned(),
            gain_db: song.mixer.master.gain_db,
            pan: 0.0,
            muted: false,
            solo: false,
            sidechain_source: None,
            sidechain_active: false,
            peak_l: 0.72,
            peak_r: 0.70,
        });
    }

    let scale_lock = song
        .scale_lock
        .as_ref()
        .map(|s| format!("{} {:?}", s.root, s.mode))
        .unwrap_or_else(|| "Chromatic".to_owned());

    let resolved_ch = selected_channel_id
        .filter(|id| channels.iter().any(|c| c.id == *id))
        .map(str::to_owned)
        .or_else(|| channels.first().map(|c| c.id.clone()))
        .unwrap_or_default();

    MusicStateUi {
        bpm: song.bpm,
        scale_lock,
        step_count,
        active_pattern_id: resolved_pat_id,
        patterns,
        channels,
        selected_channel_id: resolved_ch,
        notes,
        mixer,
        master_lufs,
        master_peak_db,
    }
}

/// Build [`Forge3DStateUi`] from the active [`Model3DSpec`] (or starter mecha spec for inspection).
pub fn build_forge3d_state(
    session: &ProjectSession,
    selected_node_id: Option<&str>,
    active_animation_id: Option<&str>,
    last_glb_path: Option<&str>,
) -> Forge3DStateUi {
    let spec = session
        .active()
        .resolve_model3d_spec()
        .ok()
        .flatten()
        .unwrap_or_else(vmotion_model3d::starter_mecha_bot_model);

    build_forge3d_state_from_spec(&spec, selected_node_id, active_animation_id, last_glb_path)
}

/// Build [`Forge3DStateUi`] directly from a [`Model3DSpec`].
pub fn build_forge3d_state_from_spec(
    spec: &Model3DSpec,
    selected_node_id: Option<&str>,
    active_animation_id: Option<&str>,
    last_glb_path: Option<&str>,
) -> Forge3DStateUi {
    let nodes: Vec<Forge3DNodeUi> = spec
        .nodes
        .iter()
        .map(|n| {
            let op_kind = if let Some(sdf) = &n.sdf {
                classify_sdf_op(&sdf.tree)
            } else if let Some(param) = &n.parametric {
                match param {
                    ParametricGeometrySpec::Extrude2d { .. } => "extrude",
                    ParametricGeometrySpec::Lathe { .. } => "lathe",
                    ParametricGeometrySpec::LoftSweep { .. } => "loft",
                    ParametricGeometrySpec::Primitive { .. } => "subd",
                }
            } else {
                "group"
            };
            Forge3DNodeUi {
                id: n.id.clone(),
                name: n.id.clone(),
                op_kind: op_kind.to_owned(),
                depth: u32::from(n.parent.is_some()),
                material_id: n
                    .material
                    .clone()
                    .or_else(|| spec.materials.keys().next().cloned())
                    .unwrap_or_default(),
            }
        })
        .collect();

    let materials: Vec<Forge3DMaterialUi> = spec
        .materials
        .iter()
        .map(|(id, m)| Forge3DMaterialUi {
            id: id.clone(),
            name: m.name.clone().unwrap_or_else(|| id.clone()),
            base_color: color3d_to_hex(&m.base_color),
            metallic: m.metallic,
            roughness: m.roughness,
            emissive: if m.emissive.is_some() {
                m.emissive_strength
            } else {
                0.0
            },
            transmission: m.transmission,
            ior: m.ior,
        })
        .collect();

    let mut ik_by_bone: HashMap<&str, String> = HashMap::new();
    for c in &spec.constraints {
        if let RigConstraintSpec::TwoBoneIk {
            id,
            root_bone,
            mid_bone,
            end_bone,
            ..
        } = c
        {
            ik_by_bone.insert(root_bone.as_str(), id.clone());
            ik_by_bone.insert(mid_bone.as_str(), id.clone());
            ik_by_bone.insert(end_bone.as_str(), id.clone());
        }
    }

    let skeleton_joints: Vec<SkeletonJointUi> = spec
        .skeleton
        .as_ref()
        .map(|sk| {
            sk.bones
                .iter()
                .map(|b| SkeletonJointUi {
                    id: b.id.clone(),
                    name: b.id.clone(),
                    parent: b.parent.clone(),
                    ik_target: ik_by_bone.get(b.id.as_str()).cloned(),
                })
                .collect()
        })
        .unwrap_or_default();

    let animations: Vec<Forge3DAnimUi> = spec
        .animations
        .iter()
        .map(|a| Forge3DAnimUi {
            id: a.name.clone(),
            name: a.name.clone(),
            duration_sec: a.duration_sec,
            beat_sync: a.bpm_sync.is_some() || !a.beat_oscillations.is_empty(),
        })
        .collect();

    let (vertex_count, triangle_count) = vmotion_model3d::compile_model3d(spec)
        .map(|compiled| {
            let v: usize = compiled.parts.iter().map(|p| p.mesh.vertices.len()).sum();
            let t: usize = compiled.parts.iter().map(|p| p.mesh.indices.len() / 3).sum();
            (v, t)
        })
        .unwrap_or((spec.nodes.len() * 256, spec.nodes.len() * 480));

    let resolved_node = selected_node_id
        .filter(|id| nodes.iter().any(|n| n.id == *id))
        .map(str::to_owned)
        .or_else(|| nodes.first().map(|n| n.id.clone()))
        .unwrap_or_default();

    let resolved_anim = active_animation_id
        .filter(|id| animations.iter().any(|a| a.id == *id))
        .map(str::to_owned)
        .or_else(|| animations.first().map(|a| a.id.clone()))
        .unwrap_or_default();

    Forge3DStateUi {
        nodes,
        selected_node_id: resolved_node,
        materials,
        skeleton_joints,
        animations,
        active_animation_id: resolved_anim,
        vertex_count,
        triangle_count,
        last_glb_path: last_glb_path.map(str::to_owned),
    }
}

fn classify_sdf_op(node: &SdfNode) -> &'static str {
    match node {
        SdfNode::Union { .. } | SdfNode::SmoothUnion { .. } => "sdf_union",
        SdfNode::Subtract { .. } | SdfNode::SmoothSubtract { .. } => "sdf_subtract",
        _ => "sdf_prim",
    }
}

pub(crate) fn rgb_to_hex(rgb: [f32; 3]) -> String {
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn color3d_to_hex(c: &Color3DSpec) -> String {
    match c {
        Color3DSpec::Hex(s) => s.clone(),
        Color3DSpec::Rgb(rgb) => rgb_to_hex(*rgb),
        Color3DSpec::Rgba([r, g, b, _]) => rgb_to_hex([*r, *g, *b]),
    }
}

//! Broadcast DAW Multi-Bus Mixer, send/return topological routing, true sidechain ducking,
//! brickwall true-peak limiter, and EBU R128 integrated loudness calibration via `vmotion-audio`.

pub use crate::fx_dsp::{
    db_to_linear, linear_to_db, process_beat_delay, process_bitcrusher, process_compressor,
    process_eq_4band, process_fdn_reverb, process_modulated_delay, process_phaser,
    process_saturation, process_stereo_width,
};

use crate::drums_sampler::equal_power_pan;
use crate::schema::{MixerFxUnitSpec, MusicMixerBusSpec, MusicSongSpec};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use vmotion_audio::{AudioTrack, MixLoudnessReport, measure_integrated_lufs};

/// Apply a single `MixerFxUnitSpec` to `buf`, resolving optional sidechain sources from `sc_sources`.
#[allow(clippy::too_many_arguments)]
pub fn apply_fx_unit(
    buf: &mut [f32],
    fx: &MixerFxUnitSpec,
    sc_sources: &BTreeMap<String, Vec<f32>>,
    bpm: f64,
    sample_rate: u32,
    duck_curve_out: Option<&mut [f32]>,
) {
    match fx {
        MixerFxUnitSpec::Eq4band { bands } => process_eq_4band(buf, bands, sample_rate),
        MixerFxUnitSpec::Compressor {
            threshold_db,
            ratio,
            attack_ms,
            release_ms,
            makeup_db,
            sidechain_source,
        } => {
            let sc = sidechain_source
                .as_ref()
                .and_then(|id| sc_sources.get(id).map(Vec::as_slice));
            process_compressor(
                buf,
                sc,
                *threshold_db,
                *ratio,
                *attack_ms,
                *release_ms,
                *makeup_db,
                sample_rate,
                duck_curve_out,
            );
        }
        MixerFxUnitSpec::BeatDelay {
            sync_beats,
            feedback,
            ping_pong,
            high_cut_hz,
            mix,
        } => process_beat_delay(
            buf,
            bpm,
            *sync_beats,
            *feedback,
            *ping_pong,
            *high_cut_hz,
            *mix,
            sample_rate,
        ),
        MixerFxUnitSpec::FdnReverb {
            decay_sec,
            damping,
            pre_delay_ms,
            mix,
        } => process_fdn_reverb(buf, *decay_sec, *damping, *pre_delay_ms, *mix, sample_rate),
        MixerFxUnitSpec::Chorus {
            rate_hz,
            depth_ms,
            mix,
        } => process_modulated_delay(buf, *rate_hz, *depth_ms, 12.0, 0.0, *mix, sample_rate),
        MixerFxUnitSpec::Flanger {
            rate_hz,
            depth_ms,
            feedback,
            mix,
        } => process_modulated_delay(buf, *rate_hz, *depth_ms, 0.8, *feedback, *mix, sample_rate),
        MixerFxUnitSpec::Phaser {
            rate_hz,
            stages,
            feedback,
            mix,
        } => process_phaser(buf, *rate_hz, *stages, *feedback, *mix, sample_rate),
        MixerFxUnitSpec::Saturation { mode, drive, mix } => {
            process_saturation(buf, *mode, *drive, *mix)
        }
        MixerFxUnitSpec::Bitcrusher {
            bits,
            downsample,
            mix,
        } => process_bitcrusher(buf, *bits, *downsample, *mix),
        MixerFxUnitSpec::StereoWidth { width } => process_stereo_width(buf, *width),
    }
}

/// Output bundle returned by `mix_song_buses`.
pub struct MixedSongOutput {
    /// Final mastered stereo track.
    pub master: AudioTrack,
    /// EBU R128 loudness and true-peak mastering telemetry.
    pub loudness: MixLoudnessReport,
    /// Per-target (channel ID or bus ID) per-sample sidechain ducking envelope in `[0.0, 1.0]`.
    pub sidechain_envelopes: BTreeMap<String, Vec<f32>>,
}

/// Mix rendered per-channel stereo stems through buses, sends, sidechains, FX, and mastering.
pub fn mix_song_buses(
    spec: &MusicSongSpec,
    channel_stems: &BTreeMap<String, Vec<f32>>,
    bus_gain_auto: &BTreeMap<String, Vec<f32>>,
    sample_rate: u32,
    total_frames: usize,
) -> MixedSongOutput {
    let total_samples = total_frames * 2;
    let bus_map: BTreeMap<String, &MusicMixerBusSpec> = spec
        .mixer
        .buses
        .iter()
        .map(|b| (b.id.clone(), b))
        .collect();

    let any_ch_solo = spec.channels.iter().any(|c| c.solo);
    let any_bus_solo = spec.mixer.buses.iter().any(|b| b.solo);

    let mut processed_stems: BTreeMap<String, Vec<f32>> = channel_stems.clone();
    let mut sidechain_envelopes: BTreeMap<String, Vec<f32>> = BTreeMap::new();

    for sc in &spec.mixer.sidechains {
        if let Some(src_buf) = channel_stems.get(&sc.source_channel).cloned()
            && let Some(dst_buf) = processed_stems.get_mut(&sc.target_channel)
        {
            let curve = sidechain_envelopes
                .entry(sc.target_channel.clone())
                .or_insert_with(|| vec![0.0f32; total_frames]);
            process_compressor(
                dst_buf,
                Some(&src_buf),
                sc.threshold_db,
                sc.ratio,
                sc.attack_ms,
                sc.release_ms,
                0.0,
                sample_rate,
                Some(curve),
            );
        }
    }

    let mut bus_buffers: BTreeMap<String, Vec<f32>> = bus_map
        .keys()
        .map(|id| (id.clone(), vec![0.0f32; total_samples]))
        .collect();
    let mut master_buf = vec![0.0f32; total_samples];

    for ch in &spec.channels {
        let active = !ch.muted && (!any_ch_solo || ch.solo);
        if !active {
            continue;
        }
        let Some(stem) = processed_stems.get(&ch.id) else {
            continue;
        };
        if let Some(bus_buf) = bus_buffers.get_mut(&ch.bus) {
            sum_into(bus_buf, stem, 1.0);
        } else {
            sum_into(&mut master_buf, stem, 1.0);
        }
    }

    let mut sc_pool: BTreeMap<String, Vec<f32>> = processed_stems;
    let bus_order = topo_order_buses(&spec.mixer.buses);

    for bus_id in &bus_order {
        let Some(bus_spec) = bus_map.get(bus_id).copied() else {
            continue;
        };
        let mut buf = bus_buffers
            .remove(bus_id)
            .unwrap_or_else(|| vec![0.0f32; total_samples]);

        let mut bus_duck = vec![0.0f32; total_frames];
        let mut had_sidechain = false;

        for fx in &bus_spec.inserts {
            let is_sc = matches!(
                fx,
                MixerFxUnitSpec::Compressor {
                    sidechain_source: Some(_),
                    ..
                }
            );
            if is_sc {
                had_sidechain = true;
            }
            apply_fx_unit(
                &mut buf,
                fx,
                &sc_pool,
                spec.bpm,
                sample_rate,
                if is_sc { Some(&mut bus_duck) } else { None },
            );
        }

        for sc in &spec.mixer.sidechains {
            if sc.target_channel == *bus_id
                && let Some(src_buf) = sc_pool.get(&sc.source_channel).cloned()
            {
                had_sidechain = true;
                process_compressor(
                    &mut buf,
                    Some(&src_buf),
                    sc.threshold_db,
                    sc.ratio,
                    sc.attack_ms,
                    sc.release_ms,
                    0.0,
                    sample_rate,
                    Some(&mut bus_duck),
                );
            }
        }

        let base_gain = db_to_linear(bus_spec.gain_db);
        let (pl, pr) = equal_power_pan(bus_spec.pan);
        let pan_l = pl * std::f32::consts::SQRT_2;
        let pan_r = pr * std::f32::consts::SQRT_2;

        if let Some(gain_curve) = bus_gain_auto.get(bus_id) {
            for i in 0..total_frames {
                let g = gain_curve
                    .get(i)
                    .copied()
                    .map(db_to_linear)
                    .unwrap_or(base_gain);
                buf[i * 2] *= g * pan_l;
                buf[i * 2 + 1] *= g * pan_r;
            }
        } else if (base_gain - 1.0).abs() > 1e-6 || bus_spec.pan.abs() > 1e-5 {
            for i in 0..total_frames {
                buf[i * 2] *= base_gain * pan_l;
                buf[i * 2 + 1] *= base_gain * pan_r;
            }
        }

        if had_sidechain {
            sidechain_envelopes.insert(bus_id.clone(), bus_duck.clone());
            for ch in &spec.channels {
                if ch.bus == *bus_id {
                    let entry = sidechain_envelopes
                        .entry(ch.id.clone())
                        .or_insert_with(|| vec![0.0f32; total_frames]);
                    for (dst, &src) in entry.iter_mut().zip(bus_duck.iter()) {
                        *dst = dst.max(src);
                    }
                }
            }
        }

        let bus_active = !bus_spec.muted && (!any_bus_solo || bus_spec.solo);
        if bus_active {
            for send in &bus_spec.sends {
                if send.target_bus != *bus_id
                    && let Some(target_buf) = bus_buffers.get_mut(&send.target_bus)
                {
                    let sg = db_to_linear(send.gain_db);
                    sum_into(target_buf, &buf, sg);
                }
            }
            sum_into(&mut master_buf, &buf, 1.0);
        }

        sc_pool.insert(bus_id.clone(), buf);
    }

    for fx in &spec.mixer.master.inserts {
        apply_fx_unit(&mut master_buf, fx, &sc_pool, spec.bpm, sample_rate, None);
    }

    let master_base_gain = db_to_linear(spec.mixer.master.gain_db);
    if let Some(m_curve) = bus_gain_auto.get("master") {
        for i in 0..total_frames {
            let g = m_curve
                .get(i)
                .copied()
                .map(db_to_linear)
                .unwrap_or(master_base_gain);
            master_buf[i * 2] *= g;
            master_buf[i * 2 + 1] *= g;
        }
    } else if (master_base_gain - 1.0).abs() > 1e-6 {
        for s in &mut master_buf {
            *s *= master_base_gain;
        }
    }

    for s in &mut master_buf {
        if !s.is_finite() {
            *s = 0.0;
        }
    }

    let pre_lufs = measure_integrated_lufs(&master_buf, sample_rate);
    let mut applied_gain_db = 0.0f32;
    if let Some(target) = spec.mixer.master.target_lufs
        && pre_lufs > -60.0
    {
        applied_gain_db = (target - pre_lufs).clamp(-20.0, 20.0);
        let g = db_to_linear(applied_gain_db);
        for s in &mut master_buf {
            *s *= g;
        }
    }

    let ceiling = db_to_linear(spec.mixer.master.limiter_ceiling_dbtp.clamp(-12.0, 0.0));
    let mut true_peak = 0.0f32;
    if spec.mixer.master.target_lufs.is_some()
        || spec.mixer.master.limiter_ceiling_dbtp < -0.001
        || master_buf.iter().any(|s| s.abs() > ceiling)
    {
        let knee_start = ceiling * 0.88;
        let knee_span = (ceiling - knee_start).max(1e-4);
        for s in &mut master_buf {
            let a = s.abs();
            if a > knee_start {
                let excess = (a - knee_start) / knee_span;
                let limited = (knee_start + knee_span * excess.tanh()).min(ceiling);
                *s = s.signum() * limited;
            }
            true_peak = true_peak.max(s.abs());
        }
    } else {
        for &s in &master_buf {
            true_peak = true_peak.max(s.abs());
        }
    }

    let post_lufs = measure_integrated_lufs(&master_buf, sample_rate);
    MixedSongOutput {
        master: AudioTrack {
            sample_rate,
            channels: 2,
            samples: master_buf,
        },
        loudness: MixLoudnessReport {
            pre_lufs,
            post_lufs,
            applied_gain_db,
            true_peak,
        },
        sidechain_envelopes,
    }
}

fn sum_into(dst: &mut [f32], src: &[f32], gain: f32) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d += s * gain;
    }
}

fn topo_order_buses(buses: &[MusicMixerBusSpec]) -> Vec<String> {
    let bus_ids: BTreeSet<String> = buses.iter().map(|b| b.id.clone()).collect();
    let mut in_deg: BTreeMap<String, usize> = buses.iter().map(|b| (b.id.clone(), 0)).collect();
    let mut adj: BTreeMap<String, Vec<String>> =
        buses.iter().map(|b| (b.id.clone(), Vec::new())).collect();

    for b in buses {
        for send in &b.sends {
            if send.target_bus != b.id && bus_ids.contains(&send.target_bus) {
                adj.entry(b.id.clone())
                    .or_default()
                    .push(send.target_bus.clone());
                *in_deg.entry(send.target_bus.clone()).or_insert(0) += 1;
            }
        }
        for fx in &b.inserts {
            if let MixerFxUnitSpec::Compressor {
                sidechain_source: Some(src),
                ..
            } = fx
                && src != &b.id
                && bus_ids.contains(src)
            {
                adj.entry(src.clone()).or_default().push(b.id.clone());
                *in_deg.entry(b.id.clone()).or_insert(0) += 1;
            }
        }
    }

    let mut queue: VecDeque<String> = buses
        .iter()
        .filter(|b| in_deg.get(&b.id).copied().unwrap_or(0) == 0)
        .map(|b| b.id.clone())
        .collect();

    let mut order = Vec::with_capacity(buses.len());
    let mut visited = BTreeSet::new();

    while let Some(id) = queue.pop_front() {
        if !visited.insert(id.clone()) {
            continue;
        }
        order.push(id.clone());
        if let Some(neighbors) = adj.get(&id) {
            for next in neighbors {
                if let Some(deg) = in_deg.get_mut(next) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        queue.push_back(next.clone());
                    }
                }
            }
        }
    }

    for b in buses {
        if !visited.contains(&b.id) {
            order.push(b.id.clone());
        }
    }
    order
}

//! Music theory helpers: pitch & chord parsing, scale quantization, arpeggiator,
//! Euclidean rhythm generation, tempo-map time integration, and deterministic humanize.

use crate::error::MusicError;
use crate::schema::{ArpMode, NotePitch, ScaleLock, ScaleMode, TempoEvent, TempoRamp};
use vmotion_core::DeterministicRng;

const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Convert a continuous MIDI note number (`69.0 = A4`) to frequency in Hz.
#[inline]
pub fn midi_to_freq_hz(midi: f64) -> f64 {
    440.0 * 2.0f64.powf((midi - 69.0) / 12.0)
}

/// Convert a MIDI pitch (`0..=127`) into scientific pitch notation (e.g. `60 -> "C4"`).
pub fn midi_to_note_name(midi: u8) -> String {
    let clamped = midi.min(127);
    let pc = usize::from(clamped % 12);
    let octave = (i32::from(clamped) / 12) - 1;
    format!("{}{}", NOTE_NAMES[pc], octave)
}

/// Parse a pitch-class root name (e.g. `"C"`, `"F#"`, `"Bb"`, `"Db"`) into `0..12`.
pub fn parse_pitch_class(input: &str) -> Result<u8, MusicError> {
    let trimmed = input.trim();
    let (pc, consumed) = parse_pitch_class_prefix(trimmed)?;
    if consumed != trimmed.len() {
        return Err(MusicError::InvalidPitch(input.to_string()));
    }
    Ok(pc)
}

/// Parse a pitch-class prefix from `input`, returning `(pitch_class_0_to_11, bytes_consumed)`.
fn parse_pitch_class_prefix(input: &str) -> Result<(u8, usize), MusicError> {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Err(MusicError::InvalidPitch(input.to_string()));
    }
    let base: i32 = match bytes[0].to_ascii_uppercase() {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return Err(MusicError::InvalidPitch(input.to_string())),
    };
    let mut consumed = 1usize;
    let mut offset = 0i32;
    while consumed < bytes.len() {
        match bytes[consumed] {
            b'#' => {
                offset += 1;
                consumed += 1;
            }
            b'b' => {
                offset -= 1;
                consumed += 1;
            }
            _ => break,
        }
    }
    let pc = (base + offset).rem_euclid(12) as u8;
    Ok((pc, consumed))
}

/// Parse scientific pitch notation (`"C4" -> 60`, `"F#3" -> 54`, `"Bb2" -> 46`, `"C-1" -> 0`).
pub fn parse_pitch_name(input: &str) -> Result<u8, MusicError> {
    let trimmed = input.trim();
    if let Ok(num) = trimmed.parse::<u8>() {
        if num <= 127 {
            return Ok(num);
        }
        return Err(MusicError::InvalidPitch(input.to_string()));
    }
    let (pc, consumed) = parse_pitch_class_prefix(trimmed)?;
    let oct_str = &trimmed[consumed..];
    let octave: i32 = oct_str
        .parse()
        .map_err(|_| MusicError::InvalidPitch(input.to_string()))?;
    let midi = (octave + 1) * 12 + i32::from(pc);
    if !(0..=127).contains(&midi) {
        return Err(MusicError::InvalidPitch(input.to_string()));
    }
    Ok(midi as u8)
}

/// Resolve a `NotePitch` (`Midi` or `Name`) to a validated MIDI pitch in `0..=127`.
pub fn resolve_pitch(pitch: &NotePitch) -> Result<u8, MusicError> {
    match pitch {
        NotePitch::Midi(n) if *n <= 127 => Ok(*n),
        NotePitch::Midi(n) => Err(MusicError::InvalidPitch(n.to_string())),
        NotePitch::Name(name) => parse_pitch_name(name),
    }
}

/// Semitone intervals relative to root for a `ScaleMode`.
pub const fn scale_intervals(mode: ScaleMode) -> &'static [u8] {
    match mode {
        ScaleMode::Major => &[0, 2, 4, 5, 7, 9, 11],
        ScaleMode::Minor => &[0, 2, 3, 5, 7, 8, 10],
        ScaleMode::Dorian => &[0, 2, 3, 5, 7, 9, 10],
        ScaleMode::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
        ScaleMode::Lydian => &[0, 2, 4, 6, 7, 9, 11],
        ScaleMode::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
        ScaleMode::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
        ScaleMode::Pentatonic => &[0, 3, 5, 7, 10],
        ScaleMode::PentatonicMajor => &[0, 2, 4, 7, 9],
        ScaleMode::Hirajoshi => &[0, 2, 3, 7, 8],
    }
}

/// Snap a MIDI note number to the nearest pitch inside `lock` (ties resolve downward).
pub fn quantize_to_scale(midi: u8, lock: &ScaleLock) -> Result<u8, MusicError> {
    let root_pc = parse_pitch_class(&lock.root)?;
    let intervals = scale_intervals(lock.mode);
    let clamped = midi.min(127);
    let rel = (clamped + 12 - root_pc) % 12;
    if intervals.contains(&rel) {
        return Ok(clamped);
    }

    let mut best_midi = clamped;
    let mut best_dist = i32::MAX;
    let center = i32::from(clamped);
    for delta in -6..=6 {
        let candidate = center + delta;
        if !(0..=127).contains(&candidate) {
            continue;
        }
        let cand_rel = ((candidate - i32::from(root_pc)).rem_euclid(12)) as u8;
        if intervals.contains(&cand_rel) {
            let dist = delta.abs();
            if dist < best_dist || (dist == best_dist && candidate < i32::from(best_midi)) {
                best_dist = dist;
                best_midi = candidate as u8;
            }
        }
    }
    Ok(best_midi)
}

/// Parsed chord structure returned by `parse_chord_symbol`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedChord {
    /// Root pitch class (`0..12`).
    pub root_pc: u8,
    /// Semitone intervals above root (e.g. `[0, 4, 7, 11, 14]` for `maj9`).
    pub intervals: Vec<i8>,
    /// Optional slash-bass pitch class (e.g. `G` in `"Am7/G"`).
    pub bass_pc: Option<u8>,
    /// Normalized original symbol.
    pub symbol: String,
}

/// Parse a rich chord symbol (`"Cmaj9"`, `"Am7"`, `"F#m7b5"`, `"Dsus4"`, `"Am7/G"`) into intervals.
pub fn parse_chord_symbol(symbol: &str) -> Result<ParsedChord, MusicError> {
    let trimmed = symbol.trim();
    if trimmed.is_empty() {
        return Err(MusicError::InvalidChord(symbol.to_string()));
    }

    let (main_part, bass_pc) = if let Some(slash_idx) = trimmed.rfind('/') {
        let right = &trimmed[slash_idx + 1..];
        // Distinguish "6/9" chords from slash bass notes
        if right == "9" && trimmed[..slash_idx].ends_with('6') {
            (trimmed, None)
        } else {
            let bass = parse_pitch_class(right)
                .map_err(|_| MusicError::InvalidChord(symbol.to_string()))?;
            (&trimmed[..slash_idx], Some(bass))
        }
    } else {
        (trimmed, None)
    };

    let (root_pc, consumed) = parse_pitch_class_prefix(main_part)
        .map_err(|_| MusicError::InvalidChord(symbol.to_string()))?;
    let qual = main_part[consumed..].trim();
    let intervals = parse_chord_quality(qual, symbol)?;

    Ok(ParsedChord {
        root_pc,
        intervals,
        bass_pc,
        symbol: trimmed.to_string(),
    })
}

fn parse_chord_quality(qual: &str, original: &str) -> Result<Vec<i8>, MusicError> {
    if qual.is_empty() || qual.eq_ignore_ascii_case("maj") {
        return Ok(vec![0, 4, 7]);
    }
    if qual == "5" {
        return Ok(vec![0, 7]);
    }

    // Handle exact common symbols cleanly before generic alteration parsing
    match qual {
        "m" | "min" | "-" => return Ok(vec![0, 3, 7]),
        "dim" | "o" => return Ok(vec![0, 3, 6]),
        "aug" | "+" => return Ok(vec![0, 4, 8]),
        "sus2" => return Ok(vec![0, 2, 7]),
        "sus4" | "sus" => return Ok(vec![0, 5, 7]),
        "6" => return Ok(vec![0, 4, 7, 9]),
        "m6" | "min6" => return Ok(vec![0, 3, 7, 9]),
        "6/9" => return Ok(vec![0, 4, 7, 9, 14]),
        "add9" => return Ok(vec![0, 4, 7, 14]),
        "madd9" | "minadd9" => return Ok(vec![0, 3, 7, 14]),
        "7" => return Ok(vec![0, 4, 7, 10]),
        "maj7" | "M7" | "Δ7" => return Ok(vec![0, 4, 7, 11]),
        "m7" | "min7" | "-7" => return Ok(vec![0, 3, 7, 10]),
        "mM7" | "m(maj7)" | "minmaj7" => return Ok(vec![0, 3, 7, 11]),
        "dim7" | "o7" => return Ok(vec![0, 3, 6, 9]),
        "m7b5" | "min7b5" | "-7b5" | "ø7" | "ø" => return Ok(vec![0, 3, 6, 10]),
        "7sus4" => return Ok(vec![0, 5, 7, 10]),
        "7sus2" => return Ok(vec![0, 2, 7, 10]),
        "aug7" | "+7" | "7#5" => return Ok(vec![0, 4, 8, 10]),
        "maj7#5" | "M7#5" => return Ok(vec![0, 4, 8, 11]),
        "9" => return Ok(vec![0, 4, 7, 10, 14]),
        "maj9" | "M9" => return Ok(vec![0, 4, 7, 11, 14]),
        "m9" | "min9" | "-9" => return Ok(vec![0, 3, 7, 10, 14]),
        "m9b5" => return Ok(vec![0, 3, 6, 10, 14]),
        "9sus4" => return Ok(vec![0, 5, 7, 10, 14]),
        "11" => return Ok(vec![0, 4, 7, 10, 14, 17]),
        "maj11" | "M11" => return Ok(vec![0, 4, 7, 11, 14, 17]),
        "m11" | "min11" | "-11" => return Ok(vec![0, 3, 7, 10, 14, 17]),
        "13" => return Ok(vec![0, 4, 7, 10, 14, 21]),
        "maj13" | "M13" => return Ok(vec![0, 4, 7, 11, 14, 21]),
        "m13" | "min13" | "-13" => return Ok(vec![0, 3, 7, 10, 14, 21]),
        "7alt" => return Ok(vec![0, 4, 8, 10, 13, 15]),
        _ => {}
    }

    // Generic compositional parser for altered extensions (e.g. 7b9, 7#9, 7#11, maj7#11, m7b9)
    let mut rest = qual;
    let mut third: Option<i8> = Some(4);
    let mut fifth: i8 = 7;
    let mut seventh: Option<i8> = None;
    let mut extras: Vec<i8> = Vec::new();

    if let Some(r) = rest.strip_prefix("maj") {
        seventh = Some(11);
        rest = r;
    } else if let Some(r) = rest.strip_prefix('M') {
        seventh = Some(11);
        rest = r;
    } else if let Some(r) = rest.strip_prefix("min") {
        third = Some(3);
        rest = r;
    } else if let Some(r) = rest.strip_prefix("dim") {
        third = Some(3);
        fifth = 6;
        rest = r;
    } else if let Some(r) = rest.strip_prefix("aug") {
        fifth = 8;
        rest = r;
    } else if let Some(r) = rest.strip_prefix('m') {
        third = Some(3);
        rest = r;
    } else if let Some(r) = rest.strip_prefix('-') {
        third = Some(3);
        rest = r;
    } else if let Some(r) = rest.strip_prefix('+') {
        fifth = 8;
        rest = r;
    }

    if let Some(r) = rest.strip_prefix("13") {
        seventh = seventh.or(Some(10));
        extras.push(14);
        extras.push(21);
        rest = r;
    } else if let Some(r) = rest.strip_prefix("11") {
        seventh = seventh.or(Some(10));
        extras.push(14);
        extras.push(17);
        rest = r;
    } else if let Some(r) = rest.strip_prefix('9') {
        seventh = seventh.or(Some(10));
        extras.push(14);
        rest = r;
    } else if let Some(r) = rest.strip_prefix('7') {
        seventh = seventh.or(Some(10));
        rest = r;
    } else if let Some(r) = rest.strip_prefix('6') {
        extras.push(9);
        rest = r;
    }

    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("sus4") {
            third = Some(5);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("sus2") {
            third = Some(2);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("b5") {
            fifth = 6;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("#5") {
            fifth = 8;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("b9") {
            extras.push(13);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("#9") {
            extras.push(15);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("#11") {
            extras.push(18);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("b13") {
            extras.push(20);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("add9") {
            extras.push(14);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("add11") {
            extras.push(17);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("no3") {
            third = None;
            rest = r;
        } else {
            return Err(MusicError::InvalidChord(original.to_string()));
        }
    }

    let mut out = vec![0i8];
    if let Some(t) = third {
        out.push(t);
    }
    out.push(fifth);
    if let Some(s) = seventh {
        out.push(s);
    }
    for e in extras {
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out.sort_unstable();
    Ok(out)
}

/// Expand a chord symbol into sorted MIDI note numbers anchored at `octave` (`4` => C4 = 60).
pub fn parse_chord_pitches(symbol: &str, octave: i8) -> Result<Vec<u8>, MusicError> {
    let parsed = parse_chord_symbol(symbol)?;
    let root_midi = (i32::from(octave) + 1) * 12 + i32::from(parsed.root_pc);
    let mut pitches = Vec::with_capacity(parsed.intervals.len() + 1);
    if let Some(bass_pc) = parsed.bass_pc {
        // Place slash bass strictly below the chord root
        let mut bass = (i32::from(octave) + 1) * 12 + i32::from(bass_pc);
        while bass >= root_midi {
            bass -= 12;
        }
        if (0..=127).contains(&bass) {
            pitches.push(bass as u8);
        }
    }
    for interval in parsed.intervals {
        let midi = root_midi + i32::from(interval);
        if (0..=127).contains(&midi) {
            let p = midi as u8;
            if !pitches.contains(&p) {
                pitches.push(p);
            }
        }
    }
    pitches.sort_unstable();
    if pitches.is_empty() {
        return Err(MusicError::InvalidChord(symbol.to_string()));
    }
    Ok(pitches)
}

/// Single note emitted by `arpeggiate`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArpeggiatedNote {
    /// MIDI note number (`0..=127`).
    pub pitch: u8,
    /// Start beat on the pattern grid.
    pub start_beat: f64,
    /// Note duration in beats.
    pub duration_beats: f64,
    /// Normalized velocity `[0.0, 1.0]`.
    pub velocity: f32,
}

/// Expand a set of MIDI chord pitches into simultaneous chord notes or stepped arpeggio notes.
pub fn arpeggiate(
    pitches: &[u8],
    start_beat: f64,
    duration_beats: f64,
    velocity: f32,
    mode: ArpMode,
    step_beats: f64,
    octaves: u8,
) -> Vec<ArpeggiatedNote> {
    if pitches.is_empty() || duration_beats <= 0.0 {
        return Vec::new();
    }
    let vel = velocity.clamp(0.05, 1.0);
    if mode == ArpMode::Chord {
        return pitches
            .iter()
            .copied()
            .map(|pitch| ArpeggiatedNote {
                pitch: pitch.min(127),
                start_beat,
                duration_beats,
                velocity: vel,
            })
            .collect();
    }

    let oct_count = octaves.clamp(1, 4);
    let mut pool = Vec::with_capacity(pitches.len() * usize::from(oct_count));
    for oct in 0..oct_count {
        for &p in pitches {
            let candidate = u16::from(p) + u16::from(oct) * 12;
            if candidate <= 127 {
                pool.push(candidate as u8);
            }
        }
    }
    pool.sort_unstable();
    pool.dedup();
    if pool.is_empty() {
        return Vec::new();
    }

    let cycle: Vec<u8> = match mode {
        ArpMode::Chord | ArpMode::Up => pool,
        ArpMode::Down => {
            pool.reverse();
            pool
        }
        ArpMode::PingPong => {
            if pool.len() <= 2 {
                pool
            } else {
                let mut seq = pool.clone();
                for &p in pool[1..pool.len() - 1].iter().rev() {
                    seq.push(p);
                }
                seq
            }
        }
    };

    let step = step_beats.max(1.0 / 32.0);
    let total_steps = ((duration_beats / step).ceil() as usize).max(1);
    let mut out = Vec::with_capacity(total_steps);
    for i in 0..total_steps {
        let note_start = start_beat + (i as f64) * step;
        let rem = (start_beat + duration_beats) - note_start;
        if rem <= 1e-6 {
            break;
        }
        let dur = (step * 0.92).min(rem);
        out.push(ArpeggiatedNote {
            pitch: cycle[i % cycle.len()],
            start_beat: note_start,
            duration_beats: dur,
            velocity: vel,
        });
    }
    out
}

/// Generate a Bjorklund Euclidean rhythm distributing `pulses` evenly across `steps`,
/// rotated right by `rotation` steps.
pub fn euclid(pulses: usize, steps: usize, rotation: usize) -> Vec<bool> {
    if steps == 0 {
        return Vec::new();
    }
    if pulses == 0 {
        return vec![false; steps];
    }
    if pulses >= steps {
        return vec![true; steps];
    }

    let mut pattern: Vec<Vec<bool>> = (0..pulses).map(|_| vec![true]).collect();
    let mut remainder: Vec<Vec<bool>> = (0..(steps - pulses)).map(|_| vec![false]).collect();

    while remainder.len() > 1 {
        let count = pattern.len().min(remainder.len());
        let mut next_pattern = Vec::with_capacity(count);
        for i in 0..count {
            let mut merged = pattern[i].clone();
            merged.extend_from_slice(&remainder[i]);
            next_pattern.push(merged);
        }
        if pattern.len() > count {
            remainder = pattern.split_off(count);
        } else {
            remainder = remainder.split_off(count);
        }
        pattern = next_pattern;
    }

    let mut result = Vec::with_capacity(steps);
    for group in pattern {
        result.extend(group);
    }
    for group in remainder {
        result.extend(group);
    }

    let rot = rotation % steps;
    if rot > 0 {
        result.rotate_right(rot);
    }
    result
}

/// Deterministic humanization delta for a single musical event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HumanizeResult {
    /// Micro-timing offset in milliseconds (`[-timing_ms, +timing_ms]`).
    pub timing_offset_ms: f64,
    /// Humanized velocity clamped to `[0.05, 1.0]`.
    pub velocity: f32,
}

/// Apply deterministic seeded micro-timing and velocity humanization to a note event.
pub fn humanize_event(
    seed: u64,
    event_index: u64,
    base_velocity: f32,
    timing_ms: f64,
    velocity_jitter: f32,
) -> HumanizeResult {
    let mut rng = DeterministicRng::from_seed(seed).fork(event_index.wrapping_add(0x51A7_0001));
    let t_rand = f64::from(rng.range_f32(-1.0, 1.0));
    let v_rand = rng.range_f32(-1.0, 1.0);
    let timing_offset_ms = if timing_ms.is_finite() && timing_ms > 0.0 {
        t_rand * timing_ms
    } else {
        0.0
    };
    let v_delta = if velocity_jitter.is_finite() && velocity_jitter > 0.0 {
        v_rand * velocity_jitter.min(0.5)
    } else {
        0.0
    };
    HumanizeResult {
        timing_offset_ms,
        velocity: (base_velocity + v_delta).clamp(0.05, 1.0),
    }
}

/// Tempo-map integrator mapping continuous musical beats to exact wall-clock seconds.
#[derive(Debug, Clone)]
pub struct TempoMap {
    segments: Vec<TempoSegment>,
}

#[derive(Debug, Clone, Copy)]
struct TempoSegment {
    start_beat: f64,
    start_sec: f64,
    bpm: f64,
    ramp: TempoRamp,
}

impl TempoMap {
    /// Build a validated tempo map from base BPM and optional beat-indexed `TempoEvent`s.
    pub fn new(base_bpm: f64, events: &[TempoEvent]) -> Result<Self, MusicError> {
        if !base_bpm.is_finite() || base_bpm <= 0.0 || base_bpm > 999.0 {
            return Err(MusicError::InvalidSpec(format!(
                "base BPM must be in (0, 999], got {base_bpm}"
            )));
        }

        let mut sorted: Vec<TempoEvent> = events.to_vec();
        for ev in &sorted {
            if !ev.beat.is_finite() || ev.beat < 0.0 {
                return Err(MusicError::InvalidSpec(format!(
                    "tempo event beat must be finite and >= 0, got {}",
                    ev.beat
                )));
            }
            if !ev.bpm.is_finite() || ev.bpm <= 0.0 || ev.bpm > 999.0 {
                return Err(MusicError::InvalidSpec(format!(
                    "tempo event BPM must be in (0, 999], got {}",
                    ev.bpm
                )));
            }
        }
        sorted.sort_by(|a, b| a.beat.total_cmp(&b.beat));

        let mut points: Vec<TempoEvent> = Vec::with_capacity(sorted.len() + 1);
        if sorted.first().is_none_or(|e| e.beat > 1e-9) {
            points.push(TempoEvent {
                beat: 0.0,
                bpm: base_bpm,
                ramp: TempoRamp::Step,
            });
        }
        for ev in sorted {
            if let Some(last) = points.last_mut()
                && (ev.beat - last.beat).abs() <= 1e-9
            {
                *last = ev;
                continue;
            }
            points.push(ev);
        }

        let mut segments = Vec::with_capacity(points.len());
        let mut accum_sec = 0.0;
        for i in 0..points.len() {
            let cur = &points[i];
            segments.push(TempoSegment {
                start_beat: cur.beat,
                start_sec: accum_sec,
                bpm: cur.bpm,
                ramp: cur.ramp,
            });
            if i + 1 < points.len() {
                let next = &points[i + 1];
                accum_sec += integrate_segment(cur.beat, next.beat, cur.bpm, next.bpm, cur.ramp);
            }
        }
        Ok(Self { segments })
    }

    /// Convert a musical beat position into exact elapsed seconds.
    pub fn beat_to_seconds(&self, beat: f64) -> f64 {
        if beat <= 0.0 {
            return beat * 60.0 / self.segments[0].bpm;
        }
        let idx = self
            .segments
            .partition_point(|s| s.start_beat <= beat)
            .saturating_sub(1);
        let seg = self.segments[idx];
        let next_opt = self.segments.get(idx + 1);
        match (seg.ramp, next_opt) {
            (TempoRamp::Linear, Some(next)) if (next.start_beat - seg.start_beat) > 1e-9 => {
                let span = next.start_beat - seg.start_beat;
                let frac = ((beat - seg.start_beat) / span).clamp(0.0, 1.0);
                let end_bpm = seg.bpm + (next.bpm - seg.bpm) * frac;
                seg.start_sec
                    + integrate_segment(seg.start_beat, beat, seg.bpm, end_bpm, TempoRamp::Linear)
            }
            _ => seg.start_sec + (beat - seg.start_beat) * 60.0 / seg.bpm,
        }
    }

    /// Instantaneous tempo in BPM at `beat`.
    pub fn bpm_at_beat(&self, beat: f64) -> f64 {
        if beat <= 0.0 {
            return self.segments[0].bpm;
        }
        let idx = self
            .segments
            .partition_point(|s| s.start_beat <= beat)
            .saturating_sub(1);
        let seg = self.segments[idx];
        match (seg.ramp, self.segments.get(idx + 1)) {
            (TempoRamp::Linear, Some(next)) if (next.start_beat - seg.start_beat) > 1e-9 => {
                let frac = ((beat - seg.start_beat) / (next.start_beat - seg.start_beat))
                    .clamp(0.0, 1.0);
                seg.bpm + (next.bpm - seg.bpm) * frac
            }
            _ => seg.bpm,
        }
    }
}

fn integrate_segment(b0: f64, b1: f64, bpm0: f64, bpm1: f64, ramp: TempoRamp) -> f64 {
    let db = (b1 - b0).max(0.0);
    if db <= 0.0 {
        return 0.0;
    }
    match ramp {
        TempoRamp::Step => db * 60.0 / bpm0,
        TempoRamp::Linear => {
            let diff = bpm1 - bpm0;
            if diff.abs() < 1e-6 {
                db * 60.0 / bpm0
            } else {
                60.0 * db / diff * (bpm1 / bpm0).ln()
            }
        }
    }
}

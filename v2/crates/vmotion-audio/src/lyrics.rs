//! LRC and SRT lyrics parser with O(log N) random-seek lookup.

use vmotion_core::ActiveLyric;

/// Single timed lyric cue.
#[derive(Debug, Clone, PartialEq)]
pub struct LyricCue {
    /// Start timestamp in seconds.
    pub start: f64,
    /// End timestamp in seconds.
    pub end: f64,
    /// Lyric line text.
    pub text: String,
}

/// Sorted lyrics timeline supporting LRC and SRT formats.
#[derive(Debug, Clone, Default)]
pub struct LyricsTrack {
    cues: Vec<LyricCue>,
}

impl LyricsTrack {
    /// Build a track directly from cues (sorted automatically by start time).
    pub fn from_cues(mut cues: Vec<LyricCue>) -> Self {
        cues.sort_by(|a, b| a.start.total_cmp(&b.start));
        Self { cues }
    }

    /// Parse standard `.lrc` format (`[mm:ss.xx] lyric text`).
    pub fn parse_lrc(input: &str, fallback_end_seconds: f64) -> Self {
        let mut raw: Vec<(f64, String)> = Vec::new();
        for line in input.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with('[') {
                continue;
            }
            let Some(close) = trimmed.find(']') else {
                continue;
            };
            let tag = &trimmed[1..close];
            let text = trimmed[close + 1..].trim();
            if let Some(secs) = parse_lrc_timestamp(tag) {
                raw.push((secs, text.to_owned()));
            }
        }
        raw.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut cues = Vec::with_capacity(raw.len());
        for (i, (start, text)) in raw.iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            let end = raw
                .get(i + 1)
                .map(|(next_start, _)| *next_start)
                .unwrap_or(fallback_end_seconds.max(*start + 2.0));
            cues.push(LyricCue {
                start: *start,
                end: end.max(*start + 0.05),
                text: text.clone(),
            });
        }
        Self { cues }
    }

    /// Parse standard `.srt` subtitle format.
    pub fn parse_srt(input: &str) -> Self {
        let mut cues = Vec::new();
        for block in input.replace("\r\n", "\n").split("\n\n") {
            let lines: Vec<&str> = block
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            let Some(time_idx) = lines.iter().position(|l| l.contains("-->")) else {
                continue;
            };
            let mut parts = lines[time_idx].split("-->");
            let (Some(a), Some(b)) = (parts.next(), parts.next()) else {
                continue;
            };
            let (Some(start), Some(end)) =
                (parse_srt_timestamp(a.trim()), parse_srt_timestamp(b.trim()))
            else {
                continue;
            };
            let text = lines[time_idx + 1..].join("\n");
            if !text.is_empty() {
                cues.push(LyricCue {
                    start,
                    end: end.max(start + 0.05),
                    text,
                });
            }
        }
        Self::from_cues(cues)
    }

    /// O(log N) lookup of the active lyric at `seconds`.
    pub fn at_seconds(&self, seconds: f64) -> Option<ActiveLyric> {
        if self.cues.is_empty() {
            return None;
        }
        let idx = self.cues.partition_point(|c| c.start <= seconds);
        if idx == 0 {
            return None;
        }
        let i = idx - 1;
        let cue = &self.cues[i];
        if seconds > cue.end {
            return None;
        }
        let span = (cue.end - cue.start).max(1e-4);
        let progress = ((seconds - cue.start) / span).clamp(0.0, 1.0) as f32;
        Some(ActiveLyric {
            text: cue.text.clone(),
            progress,
            index: i,
            next_text: self.cues.get(i + 1).map(|c| c.text.clone()),
        })
    }

    /// All parsed cues.
    #[inline]
    pub fn cues(&self) -> &[LyricCue] {
        &self.cues
    }
}

fn parse_lrc_timestamp(tag: &str) -> Option<f64> {
    let (m_str, s_str) = tag.split_once(':')?;
    let mins: f64 = m_str.trim().parse().ok()?;
    let secs: f64 = s_str.trim().parse().ok()?;
    Some(mins * 60.0 + secs)
}

fn parse_srt_timestamp(ts: &str) -> Option<f64> {
    let normalized = ts.replace(',', ".");
    let mut parts = normalized.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

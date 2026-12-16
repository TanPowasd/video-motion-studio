//! Native HarfBuzz CJK / Latin / Monospace Typography & Incremental Glyph Rasterizer.
//!
//! Powered by `cosmic-text` (`rustybuzz` HarfBuzz shaping + `swash` antialiased rasterizer +
//! `fontdb` automatic OS system CJK/Latin/Monospace font discovery + custom `.ttf`/`.otf` loading).
//!
//! Emits `GlyphBitmap` ONLY once per newly rasterized glyph key so `vmotion-gpu`'s persistent GPU
//! Dynamic Glyph Atlas performs **ZERO** steady-state glyph uploads per frame!

use crate::error::AssetError;
use cosmic_text::{
    Align, Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, Style as FontStyle,
    SwashCache, SwashContent, Weight, Wrap,
};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::Path;
use vmotion_core::{
    BlendMode, DrawStream, Easing, GlyphBitmap, HdrColor, RoundedRect2D, TextGlyphInstance,
};

/// Horizontal text alignment inside a layout box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    /// Flush left.
    #[default]
    Left,
    /// Centered horizontally.
    Center,
    /// Flush right.
    Right,
}

/// Font family selector (auto-resolves system CJK/Latin/Monospace fonts or custom named fonts).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum FontFamily {
    /// System sans-serif (auto-falls back to CJK system fonts like Microsoft YaHei / PingFang / Noto).
    #[default]
    SansSerif,
    /// System monospace (Consolas / Cascadia / JetBrains Mono — ideal for cyber terminals & code).
    Monospace,
    /// System serif.
    Serif,
    /// Explicit font family name (e.g. `"Microsoft YaHei"` or a loaded custom font family).
    Named(String),
}

/// Styled text specification shaped and rasterized into GPU glyph instances.
#[derive(Debug, Clone)]
pub struct TextStyle {
    /// Font size in pixels.
    pub font_size: f32,
    /// Line height in pixels (typically `font_size * 1.25..1.45`).
    pub line_height: f32,
    /// Font family selection.
    pub family: FontFamily,
    /// Font weight (`400` regular, `600` semibold, `700` bold).
    pub weight: u16,
    /// Horizontal alignment inside the box.
    pub align: TextAlign,
    /// Linear HDR foreground color (`> 1.0` triggers Kawase HDR Bloom!).
    pub color: HdrColor,
    /// Optional subtle linear HDR drop-shadow `(offset_x, offset_y, color)`.
    pub shadow: Option<(f32, f32, HdrColor)>,
    /// Optional additive HDR neon glow pass behind the text (`(strength_color, radius_px)`).
    pub glow: Option<(HdrColor, f32)>,
    /// Blend mode for the main text glyphs.
    pub blend: BlendMode,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_size: 32.0,
            line_height: 42.0,
            family: FontFamily::SansSerif,
            weight: 600,
            align: TextAlign::Left,
            color: HdrColor::WHITE,
            shadow: Some((1.5, 2.0, HdrColor::new(0.0, 0.0, 0.0, 0.72))),
            glow: None,
            blend: BlendMode::Alpha,
        }
    }
}

/// Measured screen-space bounding box of shaped & placed text glyphs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextBounds {
    /// Leftmost pixel X.
    pub min_x: f32,
    /// Topmost pixel Y.
    pub min_y: f32,
    /// Rightmost pixel X.
    pub max_x: f32,
    /// Bottommost pixel Y.
    pub max_y: f32,
}

impl TextBounds {
    /// Bounding box width in pixels.
    #[inline]
    pub fn width(self) -> f32 {
        (self.max_x - self.min_x).max(0.0)
    }

    /// Bounding box height in pixels.
    #[inline]
    pub fn height(self) -> f32 {
        (self.max_y - self.min_y).max(0.0)
    }

    /// Center pivot `(cx, cy)` in screen pixels.
    #[inline]
    pub fn center(self) -> (f32, f32) {
        (
            (self.min_x + self.max_x) * 0.5,
            (self.min_y + self.max_y) * 0.5,
        )
    }
}

/// Editorial & kinetic typography options for `TextEngine::layout_editorial_text`:
/// - `italic`: true italic font face (`cosmic_text::Style::Italic`)
/// - `letter_spacing_px`: wide luxury / Swiss-Tech horizontal (or vertical) tracking
/// - `vertical`: top-to-bottom Japanese/Chinese editorial column layout
/// - `rotation_rad` & `skew_x`: crisp GPU pivot rotation & brutalist italic shear (tilted stamps!)
/// - `stagger_progress` + `slide_px` + `tracking_spread_px`: per-character AE Range-Selector reveal
/// - `cipher_progress` + `cipher_seed`: deterministic technical scramble-to-resolve decrypt reveal
/// - `outline_px` + `outline_color` + `inner_fill`: hollow or double-stroked display typography
#[derive(Debug, Clone, Default)]
pub struct TypographyOptions {
    /// Use true italic font style when available.
    pub italic: bool,
    /// Extra tracking between consecutive glyphs in pixels (positive = wide editorial spacing).
    pub letter_spacing_px: f32,
    /// Stack glyphs vertically top-to-bottom (editorial Japanese/Chinese side-margin credits!).
    pub vertical: bool,
    /// Whole-block GPU rotation in radians around the measured text center.
    pub rotation_rad: f32,
    /// Horizontal italic/brutalist GPU skew factor (`-1.5..1.5`).
    pub skew_x: f32,
    /// Optional per-character kinetic reveal progress in `[0.0, 1.0]`.
    pub stagger_progress: Option<f32>,
    /// Upward entry slide distance in pixels during `stagger_progress` (`24.0` typical).
    pub slide_px: f32,
    /// Dynamic tracking contraction spread in pixels during `stagger_progress` (glides inward!).
    pub tracking_spread_px: f32,
    /// Optional deterministic cipher/glitch decrypt reveal progress in `[0.0, 1.0]`.
    pub cipher_progress: Option<f32>,
    /// Deterministic seed driving scramble glyphs (typically frame index or quantized time step).
    pub cipher_seed: u64,
    /// Optional 8-way contour outline width in pixels (`> 0.0` enables outlined/hollow typography!).
    pub outline_px: f32,
    /// Contour outline color when `outline_px > 0.0`.
    pub outline_color: Option<HdrColor>,
    /// Optional interior fill override when `outline_px > 0.0` (`None` = true hollow outline!).
    pub inner_fill: Option<HdrColor>,
    /// Optional screen-space clip rectangle `[x, y, width, height]`.
    pub clip_rect: [f32; 4],
}

/// Thread-safe HarfBuzz CJK/Latin/Monospace text shaper + incremental glyph bitmap cache.
///
/// Safe to share inside `SceneProducer` across lookahead threads (`Send + Sync`).
pub struct TextEngine {
    inner: Mutex<TextEngineInner>,
}

struct TextEngineInner {
    font_system: FontSystem,
    swash_cache: SwashCache,
    emitted_keys: HashSet<u64>,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    /// Initialize a new `TextEngine` discovering all installed OS system fonts (including CJK & Monospace)
    /// as well as any bundled `.ttf` / `.otf` / `.ttc` fonts placed under `<exe_dir>/fonts/`.
    pub fn new() -> Self {
        let engine = Self {
            inner: Mutex::new(TextEngineInner {
                font_system: FontSystem::new(),
                swash_cache: SwashCache::new(),
                emitted_keys: HashSet::with_capacity(512),
            }),
        };
        if let Ok(exe) = std::env::current_exe()
            && let Some(exe_dir) = exe.parent()
        {
            let bundled_dir = exe_dir.join("fonts");
            if bundled_dir.is_dir() {
                let _ = engine.load_fonts_from_dir(&bundled_dir);
            }
        }
        engine
    }

    /// Recursively discover and load all `.ttf`, `.otf`, and `.ttc` font files inside `dir`
    /// in deterministic sorted path order. Returns the number of loaded font files.
    pub fn load_fonts_from_dir(&self, dir: impl AsRef<Path>) -> usize {
        let dir = dir.as_ref();
        if !dir.is_dir() {
            return 0;
        }
        let mut font_paths = Vec::new();
        collect_font_files(dir, &mut font_paths);
        font_paths.sort();

        let mut loaded = 0usize;
        for path in font_paths {
            if let Ok(bytes) = std::fs::read(&path) {
                self.load_font_bytes(bytes);
                loaded += 1;
            }
        }
        loaded
    }

    /// Load a custom `.ttf` / `.otf` / `.ttc` font file from disk into the font database.
    pub fn load_font_file(&self, path: impl AsRef<Path>) -> Result<(), AssetError> {
        let bytes = std::fs::read(path.as_ref())?;
        self.load_font_bytes(bytes);
        Ok(())
    }

    /// Load custom `.ttf` / `.otf` font bytes into the font database.
    pub fn load_font_bytes(&self, bytes: Vec<u8>) {
        let mut guard = self.inner.lock();
        guard.font_system.db_mut().load_font_data(bytes);
    }

    /// Check whether a named font family is currently installed/loaded in the font database.
    pub fn has_font_family(&self, family_name: &str) -> bool {
        let guard = self.inner.lock();
        let needle = family_name.to_ascii_lowercase();
        guard.font_system.db().faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.to_ascii_lowercase() == needle)
        })
    }

    /// Resolve an editorial font preset (`"serif"`, `"mincho"`, `"condensed"`, `"script"`,
    /// `"sans"`, `"mono"`, or any explicit installed family name) into the highest-craft `FontFamily`.
    pub fn resolve_editorial_family(&self, family: &str) -> FontFamily {
        let pick_first = |candidates: &[&str], fallback: FontFamily| -> FontFamily {
            for &name in candidates {
                if self.has_font_family(name) {
                    return FontFamily::Named(name.to_owned());
                }
            }
            fallback
        };
        match family.trim() {
            "serif" | "mincho" | "editorial" => pick_first(
                &[
                    "Noto Serif SC",
                    "Noto Serif JP",
                    "Source Han Serif SC",
                    "Yu Mincho",
                    "STSong",
                    "Georgia",
                ],
                FontFamily::Serif,
            ),
            "condensed" | "industrial" | "din" | "swiss" => pick_first(
                &["Bahnschrift", "DIN Alternate", "Noto Sans SC", "Arial Narrow"],
                FontFamily::SansSerif,
            ),
            "script" | "handwriting" | "signature" => pick_first(
                &["Segoe Script", "Georgia", "Cambria"],
                FontFamily::Serif,
            ),
            "mono" | "monospace" | "code" => pick_first(
                &["Cascadia Mono", "JetBrains Mono", "Consolas"],
                FontFamily::Monospace,
            ),
            "sans" | "sans_serif" | "" => pick_first(
                &["Noto Sans SC", "Segoe UI", "Microsoft YaHei UI"],
                FontFamily::SansSerif,
            ),
            other => FontFamily::Named(other.to_owned()),
        }
    }

    /// Full editorial & kinetic typography engine supporting:
    /// - True italic faces (`opts.italic`), full font weights (`100..900`), and CJK/Latin HarfBuzz shaping
    /// - Wide luxury tracking (`opts.letter_spacing_px`) with exact Left/Center/Right re-centering
    /// - True vertical CJK/Latin editorial column layout (`opts.vertical`)
    /// - After Effects Range-Selector per-character stagger reveal (`opts.stagger_progress`, `slide_px`, `tracking_spread_px`)
    /// - Deterministic technical cipher/decrypt reveal (`opts.cipher_progress`, `cipher_seed`)
    /// - Hollow or filled 8-way outlined display typography (`opts.outline_px`)
    /// - Crisp GPU group rotation & brutalist skew around the exact measured glyph bounds!
    ///
    /// Returns the measured axis-aligned pre-rotation `TextBounds` so callers can draw pixel-exact
    /// underlines, flanking rules, or tilted archival stamp frames!
    #[allow(clippy::too_many_arguments)]
    pub fn layout_editorial_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        max_height: f32,
        style: &TextStyle,
        opts: &TypographyOptions,
        out_bitmaps: &mut Vec<GlyphBitmap>,
        out_glyphs: &mut Vec<TextGlyphInstance>,
    ) -> Option<TextBounds> {
        if text.is_empty() {
            return None;
        }

        // Apply deterministic cipher scramble when requested
        let display_text: String = if let Some(cp) = opts.cipher_progress {
            scramble_cipher_text(text, cp, opts.cipher_seed)
        } else {
            text.to_owned()
        };

        let font_size = style.font_size.max(6.0);
        let line_height = style.line_height.max(font_size * 1.05);
        let stagger_p = opts.stagger_progress.map(|p| p.clamp(0.0, 1.0));
        let dynamic_extra_track = if let Some(sp) = stagger_p {
            opts.tracking_spread_px * (1.0 - Easing::EaseOutExpo.sample(sp))
        } else {
            0.0
        };
        let eff_tracking = opts.letter_spacing_px + dynamic_extra_track;

        let mut guard = self.inner.lock();
        let inner = &mut *guard;

        let family = match &style.family {
            FontFamily::SansSerif => Family::SansSerif,
            FontFamily::Monospace => Family::Monospace,
            FontFamily::Serif => Family::Serif,
            FontFamily::Named(name) => Family::Name(name.as_str()),
        };
        let attrs = Attrs::new()
            .family(family)
            .weight(Weight(style.weight.clamp(100, 900)))
            .style(if opts.italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            });

        // Placed glyph record: (atlas_key, x, y, w, h, logical_char_index)
        let mut placed: Vec<(u64, f32, f32, f32, f32, usize)> =
            Vec::with_capacity(display_text.chars().count());

        if opts.vertical {
            let step_y = font_size * 1.12 + eff_tracking;
            let col_cx = match style.align {
                TextAlign::Center => x + max_width * 0.5,
                TextAlign::Right => x + max_width - font_size * 0.5,
                TextAlign::Left => x + font_size * 0.5,
            };
            let metrics = Metrics::new(font_size, line_height);
            for (ci, ch) in display_text.chars().enumerate() {
                if ch.is_whitespace() {
                    continue;
                }
                let s_ch = ch.to_string();
                let mut buf = Buffer::new(&mut inner.font_system, metrics);
                buf.set_wrap(Wrap::None);
                buf.set_size(Some(font_size * 2.4), Some(line_height * 1.5));
                buf.set_text(&s_ch, &attrs, Shaping::Advanced, Some(Align::Left));
                buf.shape_until_scroll(&mut inner.font_system, false);
                let base_y = y + ci as f32 * step_y;
                for run in buf.layout_runs() {
                    for glyph in run.glyphs.iter() {
                        let phys = glyph.physical((col_cx, base_y + run.line_y), 1.0);
                        if let Some((key, gx, gy, gw, gh)) =
                            rasterize_physical_glyph(inner, phys, out_bitmaps)
                        {
                            // Horizontally center each character cleanly along the vertical spine
                            let centered_x = col_cx - gw * 0.5;
                            let _ = gx;
                            placed.push((key, centered_x, gy, gw, gh, ci));
                        }
                    }
                }
            }
        } else {
            let metrics = Metrics::new(font_size, line_height);
            let mut buffer = Buffer::new(&mut inner.font_system, metrics);
            buffer.set_wrap(Wrap::WordOrGlyph);
            buffer.set_size(
                Some(max_width.max(1.0)),
                Some(max_height.max(line_height)),
            );
            let align = match style.align {
                TextAlign::Left => Some(Align::Left),
                TextAlign::Center => Some(Align::Center),
                TextAlign::Right => Some(Align::Right),
            };
            buffer.set_text(&display_text, &attrs, Shaping::Advanced, align);
            buffer.shape_until_scroll(&mut inner.font_system, false);

            let mut global_idx = 0usize;
            for run in buffer.layout_runs() {
                let line_y = run.line_y;
                let glyph_count = run.glyphs.len();
                let total_track = if glyph_count > 1 {
                    (glyph_count - 1) as f32 * eff_tracking
                } else {
                    0.0
                };
                let align_shift = match style.align {
                    TextAlign::Center => -0.5 * total_track,
                    TextAlign::Right => -total_track,
                    TextAlign::Left => 0.0,
                };
                for (gi, glyph) in run.glyphs.iter().enumerate() {
                    let phys = glyph.physical((x, y + line_y), 1.0);
                    if let Some((key, gx, gy, gw, gh)) =
                        rasterize_physical_glyph(inner, phys, out_bitmaps)
                    {
                        let tracked_x = gx + align_shift + gi as f32 * eff_tracking;
                        placed.push((key, tracked_x, gy, gw, gh, global_idx));
                    }
                    global_idx += 1;
                }
            }
        }
        drop(guard);

        if placed.is_empty() {
            return None;
        }

        // Compute exact bounding box BEFORE stagger/rotation so rules, stamps & pivot never jitter!
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &(_, gx, gy, gw, gh, _) in &placed {
            min_x = min_x.min(gx);
            min_y = min_y.min(gy);
            max_x = max_x.max(gx + gw);
            max_y = max_y.max(gy + gh);
        }
        let bounds = TextBounds {
            min_x,
            min_y,
            max_x,
            max_y,
        };
        let (piv_x, piv_y) = bounds.center();
        let xform = if opts.rotation_rad.abs() > 1e-4 || opts.skew_x.abs() > 1e-4 {
            [opts.rotation_rad, opts.skew_x, piv_x, piv_y]
        } else {
            [0.0; 4]
        };

        let total_chars = placed.len().max(1) as f32;
        let mut final_glyphs: Vec<(u64, f32, f32, f32, f32, f32)> =
            Vec::with_capacity(placed.len());
        for (i, &(key, gx, gy, gw, gh, _)) in placed.iter().enumerate() {
            let (alpha_mul, dy, scale_mul) = if let Some(sp) = stagger_p {
                // Smooth overlapping Range-Selector wave across all characters
                let start = (i as f32 / total_chars) * 0.62;
                let local_u = ((sp - start) / 0.38).clamp(0.0, 1.0);
                let eased = Easing::EaseOutExpo.sample(local_u);
                let dy_v = (1.0 - eased) * opts.slide_px;
                let scl = 0.86 + 0.14 * eased;
                (eased, dy_v, scl)
            } else {
                (1.0, 0.0, 1.0)
            };
            if alpha_mul <= 0.005 {
                continue;
            }
            let nw = gw * scale_mul;
            let nh = gh * scale_mul;
            let nx = gx + (gw - nw) * 0.5;
            let ny = gy + dy + (gh - nh) * 0.5;
            final_glyphs.push((key, nx, ny, nw, nh, alpha_mul));
        }

        // 1. Optional additive neon bloom halo
        if let Some((glow_col, r)) = style.glow {
            let r = r.clamp(0.5, 4.0);
            let offsets = [(-r, 0.0), (r, 0.0), (0.0, -r), (0.0, r)];
            for &(key, gx, gy, gw, gh, am) in &final_glyphs {
                let tap_col = HdrColor::new(
                    glow_col.r * 0.35,
                    glow_col.g * 0.35,
                    glow_col.b * 0.35,
                    glow_col.a * am,
                );
                for (ox, oy) in offsets {
                    out_glyphs.push(TextGlyphInstance {
                        x: gx + ox,
                        y: gy + oy,
                        width: gw,
                        height: gh,
                        glyph_key: key,
                        color: tap_col,
                        blend: BlendMode::Additive,
                        clip_rect: opts.clip_rect,
                        xform,
                    });
                }
            }
        }

        // 2. Optional crisp drop shadow
        if let Some((sh_x, sh_y, sh_col)) = style.shadow {
            for &(key, gx, gy, gw, gh, am) in &final_glyphs {
                out_glyphs.push(TextGlyphInstance {
                    x: gx + sh_x,
                    y: gy + sh_y,
                    width: gw,
                    height: gh,
                    glyph_key: key,
                    color: sh_col.with_alpha(sh_col.a * am),
                    blend: BlendMode::Alpha,
                    clip_rect: opts.clip_rect,
                    xform,
                });
            }
        }

        // 3. Optional 8-way outline / hollow typography
        if opts.outline_px > 0.05 {
            let r = opts.outline_px.clamp(0.6, 5.0);
            let diag = r * std::f32::consts::FRAC_1_SQRT_2;
            let ring = [
                (-r, 0.0),
                (r, 0.0),
                (0.0, -r),
                (0.0, r),
                (-diag, -diag),
                (diag, -diag),
                (-diag, diag),
                (diag, diag),
            ];
            let oc = opts.outline_color.unwrap_or(style.color);
            for &(key, gx, gy, gw, gh, am) in &final_glyphs {
                let c = oc.with_alpha(oc.a * am);
                for (ox, oy) in ring {
                    out_glyphs.push(TextGlyphInstance {
                        x: gx + ox,
                        y: gy + oy,
                        width: gw,
                        height: gh,
                        glyph_key: key,
                        color: c,
                        blend: style.blend,
                        clip_rect: opts.clip_rect,
                        xform,
                    });
                }
            }
            if let Some(fill) = opts.inner_fill {
                for &(key, gx, gy, gw, gh, am) in &final_glyphs {
                    out_glyphs.push(TextGlyphInstance {
                        x: gx,
                        y: gy,
                        width: gw,
                        height: gh,
                        glyph_key: key,
                        color: fill.with_alpha(fill.a * am),
                        blend: style.blend,
                        clip_rect: opts.clip_rect,
                        xform,
                    });
                }
            }
        } else {
            // Standard crisp linear HDR glyphs
            for (key, gx, gy, gw, gh, am) in final_glyphs {
                out_glyphs.push(TextGlyphInstance {
                    x: gx,
                    y: gy,
                    width: gw,
                    height: gh,
                    glyph_key: key,
                    color: style.color.with_alpha(style.color.a * am),
                    blend: style.blend,
                    clip_rect: opts.clip_rect,
                    xform,
                });
            }
        }

        Some(bounds)
    }

    /// Shape and lay out `text` inside `(x, y, max_width, max_height)`, appending newly rasterized
    /// `GlyphBitmap`s (each emitted at most once!) and placed `TextGlyphInstance`s into `out_bitmaps`
    /// and `out_glyphs`.
    #[allow(clippy::too_many_arguments)]
    pub fn layout_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        max_height: f32,
        style: &TextStyle,
        out_bitmaps: &mut Vec<GlyphBitmap>,
        out_glyphs: &mut Vec<TextGlyphInstance>,
    ) {
        if text.is_empty() {
            return;
        }
        let mut guard = self.inner.lock();
        let inner = &mut *guard;

        let font_size = style.font_size.max(6.0);
        let line_height = style.line_height.max(font_size * 1.05);
        let metrics = Metrics::new(font_size, line_height);

        let mut buffer = Buffer::new(&mut inner.font_system, metrics);
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_size(
            Some(max_width.max(1.0)),
            Some(max_height.max(line_height)),
        );

        let family = match &style.family {
            FontFamily::SansSerif => Family::SansSerif,
            FontFamily::Monospace => Family::Monospace,
            FontFamily::Serif => Family::Serif,
            FontFamily::Named(name) => Family::Name(name.as_str()),
        };
        let attrs = Attrs::new()
            .family(family)
            .weight(Weight(style.weight.clamp(100, 900)));
        let align = match style.align {
            TextAlign::Left => Some(Align::Left),
            TextAlign::Center => Some(Align::Center),
            TextAlign::Right => Some(Align::Right),
        };

        buffer.set_text(text, &attrs, Shaping::Advanced, align);
        buffer.shape_until_scroll(&mut inner.font_system, false);

        // Collect positioned physical glyphs once so optional glow/shadow layers reuse exact placement
        let mut placed: Vec<(u64, f32, f32, f32, f32)> = Vec::with_capacity(text.len());

        for run in buffer.layout_runs() {
            let line_y = run.line_y;
            for glyph in run.glyphs.iter() {
                let phys = glyph.physical((x, y + line_y), 1.0);
                let Some(image) = inner
                    .swash_cache
                    .get_image(&mut inner.font_system, phys.cache_key)
                else {
                    continue;
                };
                let gw = image.placement.width;
                let gh = image.placement.height;
                if gw == 0 || gh == 0 {
                    continue;
                }

                let key = hash_cache_key(phys.cache_key);
                if inner.emitted_keys.insert(key) {
                    let alpha = match image.content {
                        SwashContent::Mask => image.data.clone(),
                        SwashContent::SubpixelMask => {
                            // Average RGB subpixel coverage into clean grayscale linear mask
                            image
                                .data
                                .chunks_exact(4)
                                .map(|c| {
                                    ((u16::from(c[0]) + u16::from(c[1]) + u16::from(c[2])) / 3)
                                        as u8
                                })
                                .collect()
                        }
                        SwashContent::Color => {
                            image.data.chunks_exact(4).map(|c| c[3]).collect()
                        }
                    };
                    if alpha.len() == (gw as usize) * (gh as usize) {
                        out_bitmaps.push(GlyphBitmap {
                            key,
                            width: gw,
                            height: gh,
                            alpha,
                        });
                    }
                }

                let gx = phys.x as f32 + image.placement.left as f32;
                let gy = phys.y as f32 - image.placement.top as f32;
                placed.push((key, gx, gy, gw as f32, gh as f32));
            }
        }

        // 1. Optional additive neon bloom halo behind glyphs
        if let Some((glow_col, r)) = style.glow {
            let r = r.clamp(0.5, 4.0);
            let offsets = [(-r, 0.0), (r, 0.0), (0.0, -r), (0.0, r)];
            let tap_col = HdrColor::new(
                glow_col.r * 0.35,
                glow_col.g * 0.35,
                glow_col.b * 0.35,
                glow_col.a,
            );
            for &(key, gx, gy, gw, gh) in &placed {
                for (ox, oy) in offsets {
                    out_glyphs.push(TextGlyphInstance {
                        x: gx + ox,
                        y: gy + oy,
                        width: gw,
                        height: gh,
                        glyph_key: key,
                        color: tap_col,
                        blend: BlendMode::Additive,
                        clip_rect: [0.0; 4],
                        xform: [0.0; 4],
                    });
                }
            }
        }

        // 2. Optional crisp drop shadow
        if let Some((sx, sy, sh_col)) = style.shadow {
            for &(key, gx, gy, gw, gh) in &placed {
                out_glyphs.push(TextGlyphInstance {
                    x: gx + sx,
                    y: gy + sy,
                    width: gw,
                    height: gh,
                    glyph_key: key,
                    color: sh_col,
                    blend: BlendMode::Alpha,
                    clip_rect: [0.0; 4],
                    xform: [0.0; 4],
                });
            }
        }

        // 3. Main crisp linear HDR glyphs
        for (key, gx, gy, gw, gh) in placed {
            out_glyphs.push(TextGlyphInstance {
                x: gx,
                y: gy,
                width: gw,
                height: gh,
                glyph_key: key,
                color: style.color,
                blend: style.blend,
                clip_rect: [0.0; 4],
                xform: [0.0; 4],
            });
        }
    }

    /// Per-character animated PV kinetic typography & karaoke subtitle sweep!
    ///
    /// Sweeps `karaoke_progress` in `[0, 1]` smoothly across the glyphs from left to right:
    /// - Glyphs behind the sweep glow in `active_color` with a vertical beat-pop bounce (`pop_px`)
    /// - Upcoming glyphs render in `style.color`
    #[allow(clippy::too_many_arguments)]
    pub fn layout_karaoke_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        max_height: f32,
        style: &TextStyle,
        karaoke_progress: f32,
        active_color: HdrColor,
        pop_px: f32,
        out_bitmaps: &mut Vec<GlyphBitmap>,
        out_glyphs: &mut Vec<TextGlyphInstance>,
    ) {
        if text.is_empty() {
            return;
        }
        let mut guard = self.inner.lock();
        let inner = &mut *guard;

        let font_size = style.font_size.max(6.0);
        let line_height = style.line_height.max(font_size * 1.05);
        let metrics = Metrics::new(font_size, line_height);

        let mut buffer = Buffer::new(&mut inner.font_system, metrics);
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_size(
            Some(max_width.max(1.0)),
            Some(max_height.max(line_height)),
        );

        let family = match &style.family {
            FontFamily::SansSerif => Family::SansSerif,
            FontFamily::Monospace => Family::Monospace,
            FontFamily::Serif => Family::Serif,
            FontFamily::Named(name) => Family::Name(name.as_str()),
        };
        let attrs = Attrs::new()
            .family(family)
            .weight(Weight(style.weight.clamp(100, 900)));
        let align = match style.align {
            TextAlign::Left => Some(Align::Left),
            TextAlign::Center => Some(Align::Center),
            TextAlign::Right => Some(Align::Right),
        };

        buffer.set_text(text, &attrs, Shaping::Advanced, align);
        buffer.shape_until_scroll(&mut inner.font_system, false);

        let mut placed: Vec<(u64, f32, f32, f32, f32)> = Vec::with_capacity(text.len());
        for run in buffer.layout_runs() {
            let line_y = run.line_y;
            for glyph in run.glyphs.iter() {
                let phys = glyph.physical((x, y + line_y), 1.0);
                let Some(image) = inner
                    .swash_cache
                    .get_image(&mut inner.font_system, phys.cache_key)
                else {
                    continue;
                };
                let gw = image.placement.width;
                let gh = image.placement.height;
                if gw == 0 || gh == 0 {
                    continue;
                }
                let key = hash_cache_key(phys.cache_key);
                if inner.emitted_keys.insert(key) {
                    let alpha = match image.content {
                        SwashContent::Mask => image.data.clone(),
                        SwashContent::SubpixelMask => image
                            .data
                            .chunks_exact(4)
                            .map(|c| {
                                ((u16::from(c[0]) + u16::from(c[1]) + u16::from(c[2])) / 3) as u8
                            })
                            .collect(),
                        SwashContent::Color => {
                            image.data.chunks_exact(4).map(|c| c[3]).collect()
                        }
                    };
                    if alpha.len() == (gw as usize) * (gh as usize) {
                        out_bitmaps.push(GlyphBitmap {
                            key,
                            width: gw,
                            height: gh,
                            alpha,
                        });
                    }
                }
                let gx = phys.x as f32 + image.placement.left as f32;
                let gy = phys.y as f32 - image.placement.top as f32;
                placed.push((key, gx, gy, gw as f32, gh as f32));
            }
        }

        let n = placed.len().max(1) as f32;
        let prog = karaoke_progress.clamp(0.0, 1.0);

        for (idx, &(key, gx, gy, gw, gh)) in placed.iter().enumerate() {
            let char_t = idx as f32 / n;
            let active = ((prog - char_t) * (n * 0.45).max(3.0)).clamp(0.0, 1.0);
            // Smooth upward pop wave right at the active karaoke sweep front!
            let front_pulse = (1.0 - ((prog - char_t).abs() * 7.5).min(1.0)).powi(2);
            let dy = -front_pulse * pop_px;

            if let Some((sx, sy, sh_col)) = style.shadow {
                out_glyphs.push(TextGlyphInstance {
                    x: gx + sx,
                    y: gy + dy + sy,
                    width: gw,
                    height: gh,
                    glyph_key: key,
                    color: sh_col,
                    blend: BlendMode::Alpha,
                    clip_rect: [0.0; 4],
                    xform: [0.0; 4],
                });
            }
            if active > 0.05
                && let Some((glow_col, r)) = style.glow
            {
                let tap = HdrColor::new(
                    glow_col.r * 0.35 * active,
                    glow_col.g * 0.35 * active,
                    glow_col.b * 0.35 * active,
                    glow_col.a * active,
                );
                for (ox, oy) in [(-r, 0.0), (r, 0.0), (0.0, -r), (0.0, r)] {
                    out_glyphs.push(TextGlyphInstance {
                        x: gx + ox,
                        y: gy + dy + oy,
                        width: gw,
                        height: gh,
                        glyph_key: key,
                        color: tap,
                        blend: BlendMode::Additive,
                        clip_rect: [0.0; 4],
                        xform: [0.0; 4],
                    });
                }
            }
            let col = style.color.lerp(active_color, active);
            out_glyphs.push(TextGlyphInstance {
                x: gx,
                y: gy + dy,
                width: gw,
                height: gh,
                glyph_key: key,
                color: col,
                blend: style.blend,
                clip_rect: [0.0; 4],
                xform: [0.0; 4],
            });
        }
    }

    /// Hollow / stroked display typography (`8`-direction contour outline + optional interior knockout fill)
    /// matching classic Swiss-Tech / `world.execute(me);` outlined titles (`EXECUTION`, `05:41`, `AM / PM`).
    #[allow(clippy::too_many_arguments)]
    pub fn layout_outlined_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        max_height: f32,
        style: &TextStyle,
        outline_px: f32,
        outline_color: HdrColor,
        inner_fill: Option<HdrColor>,
        clip_rect: [f32; 4],
        out_bitmaps: &mut Vec<GlyphBitmap>,
        out_glyphs: &mut Vec<TextGlyphInstance>,
    ) {
        let start_idx = out_glyphs.len();
        let mut base_style = style.clone();
        base_style.shadow = None;
        base_style.glow = None;
        self.layout_text(
            text,
            x,
            y,
            max_width,
            max_height,
            &base_style,
            out_bitmaps,
            out_glyphs,
        );
        let base_glyphs: Vec<TextGlyphInstance> = out_glyphs.drain(start_idx..).collect();
        let r = outline_px.clamp(0.8, 5.0);
        let diag = r * std::f32::consts::FRAC_1_SQRT_2;
        let ring = [
            (-r, 0.0),
            (r, 0.0),
            (0.0, -r),
            (0.0, r),
            (-diag, -diag),
            (diag, -diag),
            (-diag, diag),
            (diag, diag),
        ];
        for g in &base_glyphs {
            for (ox, oy) in ring {
                out_glyphs.push(TextGlyphInstance {
                    x: g.x + ox,
                    y: g.y + oy,
                    width: g.width,
                    height: g.height,
                    glyph_key: g.glyph_key,
                    color: outline_color,
                    blend: style.blend,
                    clip_rect,
                    xform: g.xform,
                });
            }
        }
        if let Some(fill) = inner_fill {
            for g in base_glyphs {
                out_glyphs.push(TextGlyphInstance {
                    color: fill,
                    clip_rect,
                    ..g
                });
            }
        }
    }

    /// Swiss-Tech **Redaction Bar Wipe Reveal** (exact 《靶向抗体》 `WARN. / UNDER ATK.` & `AREA BFR_012` style!):
    ///
    /// - `progress in [0.0, 0.45]`: solid bar expands left-to-right covering the text box.
    /// - `progress in [0.45, 1.0]`: bar retracts rightwards while revealing clipped HarfBuzz glyphs cleanly behind it!
    #[allow(clippy::too_many_arguments)]
    pub fn layout_redaction_text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        box_width: f32,
        box_height: f32,
        style: &TextStyle,
        progress: f32,
        bar_color: HdrColor,
        out_stream: &mut DrawStream,
        out_bitmaps: &mut Vec<GlyphBitmap>,
        out_glyphs: &mut Vec<TextGlyphInstance>,
    ) {
        let p = progress.clamp(0.0, 1.0);
        if p <= 0.005 {
            return;
        }

        let (bar_x, bar_w, reveal_w) = if p < 0.45 {
            let k = Easing::EaseOutExpo.sample(p / 0.45);
            (x, box_width * k, 0.0)
        } else {
            let k = Easing::EaseInOutCubic.sample((p - 0.45) / 0.55);
            let left_edge = x + box_width * k;
            let rem_w = (box_width * (1.0 - k)).max(0.0);
            (left_edge, rem_w, box_width * k)
        };

        if reveal_w > 1.0 {
            let clip = [x, y - 4.0, reveal_w, box_height + 12.0];
            let start_idx = out_glyphs.len();
            self.layout_text(
                text,
                x,
                y,
                box_width,
                box_height,
                style,
                out_bitmaps,
                out_glyphs,
            );
            for g in &mut out_glyphs[start_idx..] {
                g.clip_rect = clip;
            }
        }

        if bar_w > 1.5 {
            out_stream.rounded_rect(RoundedRect2D {
                x: bar_x,
                y: y + 2.0,
                width: bar_w,
                height: (box_height - 4.0).max(4.0),
                radii: [0.0; 4],
                fill: bar_color.to_array(),
                stroke: [0.0; 4],
                stroke_width: 0.0,
                feather_px: 0.6,
                blend: BlendMode::Alpha as u32,
                _pad: 0,
            });
        }
    }

    /// Number of unique glyphs currently cached in this engine.
    #[inline]
    pub fn cached_glyph_count(&self) -> usize {
        self.inner.lock().emitted_keys.len()
    }
}

fn rasterize_physical_glyph(
    inner: &mut TextEngineInner,
    phys: cosmic_text::PhysicalGlyph,
    out_bitmaps: &mut Vec<GlyphBitmap>,
) -> Option<(u64, f32, f32, f32, f32)> {
    let image = inner
        .swash_cache
        .get_image(&mut inner.font_system, phys.cache_key)
        .as_ref()?;
    let gw = image.placement.width;
    let gh = image.placement.height;
    if gw == 0 || gh == 0 {
        return None;
    }
    let key = hash_cache_key(phys.cache_key);
    if inner.emitted_keys.insert(key) {
        let alpha = match image.content {
            SwashContent::Mask => image.data.clone(),
            SwashContent::SubpixelMask => image
                .data
                .chunks_exact(4)
                .map(|c| ((u16::from(c[0]) + u16::from(c[1]) + u16::from(c[2])) / 3) as u8)
                .collect(),
            SwashContent::Color => image.data.chunks_exact(4).map(|c| c[3]).collect(),
        };
        if alpha.len() == (gw as usize) * (gh as usize) {
            out_bitmaps.push(GlyphBitmap {
                key,
                width: gw,
                height: gh,
                alpha,
            });
        }
    }
    let gx = phys.x as f32 + image.placement.left as f32;
    let gy = phys.y as f32 - image.placement.top as f32;
    Some((key, gx, gy, gw as f32, gh as f32))
}

fn scramble_cipher_text(text: &str, progress: f32, seed: u64) -> String {
    const POOL: &[u8] = b"0123456789ABCDEF/#*+<>[]";
    let p = progress.clamp(0.0, 1.0);
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len().max(1);
    let resolved = (p * total as f32).floor() as usize;
    let mut out = String::with_capacity(text.len());
    for (i, &ch) in chars.iter().enumerate() {
        if ch.is_whitespace() || i < resolved {
            out.push(ch);
        } else if i < resolved + 4 {
            let mut h = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add((i as u64).wrapping_mul(1_442_695_040_888_963_407))
                ^ 0x9E37_79B9_7F4A_7C15;
            h ^= h >> 30;
            h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            out.push(POOL[(h as usize) % POOL.len()] as char);
        }
    }
    out
}

fn hash_cache_key(k: CacheKey) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    k.hash(&mut h);
    let out = h.finish();
    if out == 0 { 1 } else { out }
}

fn collect_font_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_font_files(&path, out);
        } else if path.is_file()
            && let Some(ext) = path.extension().and_then(|e| e.to_str())
            && matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc")
        {
            out.push(path);
        }
    }
}

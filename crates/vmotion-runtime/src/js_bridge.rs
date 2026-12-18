//! QuickJS-NG marshaling bridge: `PrepareContext`, `AudioFrame`, `Clock`, and zero-JSON VNode/Buffer extraction.

use crate::canvas_stream::{CanvasImageDraw, CanvasTextDraw};
use crate::error::{RuntimeError, SourceLocation};
use crate::js_types::{CanvasPayload, JsxElement, JsxNode, RuntimeAudioInput, TypedBuffer, VideoConfig};
use crate::prepare_cache::{js_to_json, json_to_js_with_bin};
use crate::transpile::normalize_source_path;
use rquickjs::{ArrayBuffer, Ctx, Function, Object, TypedArray, Value};
use serde_json::{Map, Value as JsonValue};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vmotion_core::{BeatClock, BlendMode, FrameClock, HdrColor, Path2D};

pub(crate) fn qjs_err(e: rquickjs::Error) -> RuntimeError {
    RuntimeError::JsException {
        message: e.to_string(),
        stack: None,
    }
}

pub(crate) fn format_js_exception(ctx: &Ctx<'_>, err: rquickjs::Error) -> RuntimeError {
    let caught = ctx.catch();
    if let Some(obj) = caught.as_object() {
        let message: String = obj
            .get::<_, String>("message")
            .unwrap_or_else(|_| err.to_string());
        let stack: Option<String> = obj.get("stack").ok();
        return RuntimeError::JsException { message, stack };
    }
    if let Some(s) = caught.as_string() {
        return RuntimeError::JsException {
            message: s.to_string().unwrap_or_else(|_| err.to_string()),
            stack: None,
        };
    }
    RuntimeError::JsException {
        message: err.to_string(),
        stack: None,
    }
}

fn safe_project_path(project_dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let candidate = project_dir.join(rel);
    let canon_root = project_dir
        .canonicalize()
        .unwrap_or_else(|_| project_dir.to_path_buf());
    let canon_target = candidate
        .canonicalize()
        .map_err(|e| format!("failed to access '{rel}': {e}"))?;
    if !canon_target.starts_with(&canon_root) {
        return Err(format!("path '{rel}' escapes project directory"));
    }
    Ok(canon_target)
}

pub(crate) fn build_prepare_context<'js>(
    ctx: &Ctx<'js>,
    project_dir: &Path,
    cache_dir: &Path,
    cfg: &VideoConfig,
    params_js: &Value<'js>,
) -> Result<Object<'js>, RuntimeError> {
    let obj = Object::new(ctx.clone()).map_err(qjs_err)?;
    let cfg_val = json_to_js_with_bin(ctx, &serde_json::to_value(cfg)?, &[])?;
    obj.set("config", cfg_val).map_err(qjs_err)?;
    obj.set("width", cfg.width).map_err(qjs_err)?;
    obj.set("height", cfg.height).map_err(qjs_err)?;
    obj.set("fps", cfg.fps.as_f64()).map_err(qjs_err)?;
    obj.set("duration", cfg.duration_sec).map_err(qjs_err)?;
    obj.set("durationFrames", cfg.duration_frames() as f64)
        .map_err(qjs_err)?;
    obj.set("seed", cfg.seed as f64).map_err(qjs_err)?;
    obj.set("params", params_js.clone()).map_err(qjs_err)?;
    obj.set("projectDir", normalize_source_path(project_dir))
        .map_err(qjs_err)?;
    obj.set("cacheDir", normalize_source_path(cache_dir))
        .map_err(qjs_err)?;
    obj.set("cancelled", false).map_err(qjs_err)?;

    let base_seed = cfg.seed;
    let rng_fn = Function::new(
        ctx.clone(),
        move |c: Ctx<'js>, salt: rquickjs::prelude::Opt<Value<'js>>| -> rquickjs::Result<Value<'js>> {
            let seed_fn: Function<'js> = c.globals().get("seedRandom")?;
            let combined = match salt.0 {
                Some(v) if !v.is_undefined() && !v.is_null() => {
                    if let Some(s) = v.as_string() {
                        format!("{base_seed}:{}", s.to_string().unwrap_or_default())
                    } else if let Some(n) = v.as_number() {
                        format!("{base_seed}:{}", n as i64)
                    } else {
                        base_seed.to_string()
                    }
                }
                _ => base_seed.to_string(),
            };
            seed_fn.call((combined,))
        },
    )
    .map_err(qjs_err)?;
    obj.set("rng", rng_fn).map_err(qjs_err)?;

    let root_text = project_dir.to_path_buf();
    let read_text = Function::new(
        ctx.clone(),
        move |c: Ctx<'js>, rel: String| -> rquickjs::Result<String> {
            let path = safe_project_path(&root_text, &rel)
                .map_err(|msg| rquickjs::Exception::throw_message(&c, &msg))?;
            std::fs::read_to_string(&path).map_err(|e| {
                rquickjs::Exception::throw_message(&c, &format!("readText('{rel}'): {e}"))
            })
        },
    )
    .map_err(qjs_err)?;
    obj.set("readText", read_text).map_err(qjs_err)?;

    let root_bytes = project_dir.to_path_buf();
    let read_bytes = Function::new(
        ctx.clone(),
        move |c: Ctx<'js>, rel: String| -> rquickjs::Result<TypedArray<'js, u8>> {
            let path = safe_project_path(&root_bytes, &rel)
                .map_err(|msg| rquickjs::Exception::throw_message(&c, &msg))?;
            let bytes = std::fs::read(&path).map_err(|e| {
                rquickjs::Exception::throw_message(&c, &format!("readBytes('{rel}'): {e}"))
            })?;
            TypedArray::new(c, bytes)
        },
    )
    .map_err(qjs_err)?;
    obj.set("readBytes", read_bytes).map_err(qjs_err)?;

    let root_probe = project_dir.to_path_buf();
    let probe_media = Function::new(
        ctx.clone(),
        move |c: Ctx<'js>, rel: String| -> rquickjs::Result<Object<'js>> {
            let out = Object::new(c.clone())?;
            out.set("path", rel.as_str())?;
            let ext = Path::new(&rel)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let kind = match ext.as_str() {
                "png" | "jpg" | "jpeg" | "webp" | "hdr" => "image",
                "mp4" | "mov" | "mkv" | "webm" => "video",
                "wav" | "mp3" | "flac" | "ogg" => "audio",
                "glb" | "gltf" => "gltf",
                "mid" | "midi" => "midi",
                "sf2" => "soundfont",
                _ => "unknown",
            };
            out.set("kind", kind)?;
            if kind == "image"
                && let Ok(abs) = safe_project_path(&root_probe, &rel)
                && let Ok((w, h)) = image::image_dimensions(&abs)
            {
                out.set("width", w)?;
                out.set("height", h)?;
            }
            Ok(out)
        },
    )
    .map_err(qjs_err)?;
    obj.set("probeMedia", probe_media).map_err(qjs_err)?;

    let sample_svg = Function::new(
        ctx.clone(),
        move |c: Ctx<'js>, svg_d: String, count: u32| -> rquickjs::Result<TypedArray<'js, f32>> {
            let sampled = sample_svg_path_points(&svg_d, count.clamp(2, 200_000) as usize);
            TypedArray::new(c, sampled)
        },
    )
    .map_err(qjs_err)?;
    obj.set("sampleSvgPath", sample_svg).map_err(qjs_err)?;

    let report_prog = Function::new(
        ctx.clone(),
        move |_frac: f64, _msg: rquickjs::prelude::Opt<String>| {},
    )
    .map_err(qjs_err)?;
    obj.set("reportProgress", report_prog).map_err(qjs_err)?;

    Ok(obj)
}

fn sample_svg_path_points(svg_d: &str, sample_count: usize) -> Vec<f32> {
    let path = Path2D::from_svg_d(svg_d);
    let mut flat_pts = Vec::new();
    for (pts, closed) in path.flatten(0.5) {
        flat_pts.extend_from_slice(&pts);
        if closed && let Some(&first) = pts.first() {
            flat_pts.push(first);
        }
    }
    if flat_pts.is_empty() {
        return Vec::new();
    }
    if flat_pts.len() == 1 {
        return vec![flat_pts[0].x, flat_pts[0].y];
    }
    let mut cum = Vec::with_capacity(flat_pts.len());
    cum.push(0.0f32);
    for w in flat_pts.windows(2) {
        cum.push(cum.last().copied().unwrap_or(0.0) + w[0].distance(w[1]));
    }
    let total_len = cum.last().copied().unwrap_or(0.0);
    let mut out = Vec::with_capacity(sample_count * 2);
    if total_len <= 1e-6 {
        for _ in 0..sample_count {
            out.push(flat_pts[0].x);
            out.push(flat_pts[0].y);
        }
        return out;
    }
    let denom = (sample_count.saturating_sub(1)).max(1) as f32;
    let mut seg = 0usize;
    for i in 0..sample_count {
        let target = (i as f32 / denom) * total_len;
        while seg + 1 < cum.len() - 1 && cum[seg + 1] < target {
            seg += 1;
        }
        let d0 = cum[seg];
        let d1 = cum[seg + 1];
        let u = if (d1 - d0) > 1e-6 {
            ((target - d0) / (d1 - d0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let p = flat_pts[seg].lerp(flat_pts[seg + 1], u);
        out.push(p.x);
        out.push(p.y);
    }
    out
}

pub(crate) fn build_audio_frame_js<'js>(
    ctx: &Ctx<'js>,
    seconds: f64,
    audio: &RuntimeAudioInput,
) -> Result<Object<'js>, RuntimeError> {
    let obj = Object::new(ctx.clone()).map_err(qjs_err)?;
    let spectrum = TypedArray::<f32>::new_copy(ctx.clone(), audio.gpu.spectrum).map_err(qjs_err)?;
    let waveform = TypedArray::<f32>::new_copy(ctx.clone(), audio.gpu.waveform).map_err(qjs_err)?;
    obj.set("spectrum", spectrum).map_err(qjs_err)?;
    obj.set("waveform", waveform).map_err(qjs_err)?;
    obj.set("rms", audio.gpu.summary[0]).map_err(qjs_err)?;
    obj.set("peak", audio.gpu.summary[1]).map_err(qjs_err)?;
    obj.set("onset", audio.gpu.summary[2]).map_err(qjs_err)?;

    let bands = Object::new(ctx.clone()).map_err(qjs_err)?;
    bands.set("subBass", audio.gpu.bands_lo[0]).map_err(qjs_err)?;
    bands.set("bass", audio.gpu.bands_lo[1]).map_err(qjs_err)?;
    bands.set("lowMid", audio.gpu.bands_lo[2]).map_err(qjs_err)?;
    bands.set("mid", audio.gpu.bands_lo[3]).map_err(qjs_err)?;
    bands.set("highMid", audio.gpu.bands_hi[0]).map_err(qjs_err)?;
    bands.set("presence", audio.gpu.bands_hi[1]).map_err(qjs_err)?;
    bands.set("brilliance", audio.gpu.bands_hi[2]).map_err(qjs_err)?;
    obj.set("bands", bands).map_err(qjs_err)?;

    let bc = BeatClock::new(audio.bpm.max(1.0), audio.beat_offset_sec, audio.beats_per_bar)
        .unwrap_or(BeatClock {
            bpm: 120.0,
            offset_seconds: 0.0,
            beats_per_bar: 4,
        });
    let beat_idx = bc.beat_index(seconds);
    let beat_pulse = if audio.gpu.summary[3] > 0.0 {
        audio.gpu.summary[3]
    } else {
        bc.pulse(seconds, 6.0)
    };

    let beat_obj = Object::new(ctx.clone()).map_err(qjs_err)?;
    beat_obj.set("bpm", bc.bpm).map_err(qjs_err)?;
    beat_obj.set("beat", bc.beat(seconds)).map_err(qjs_err)?;
    beat_obj.set("index", beat_idx as f64).map_err(qjs_err)?;
    beat_obj.set("phase", bc.phase(seconds)).map_err(qjs_err)?;
    beat_obj.set("bar", bc.bar(seconds) as f64).map_err(qjs_err)?;
    beat_obj
        .set("beatInBar", (beat_idx % u64::from(bc.beats_per_bar)) as f64)
        .map_err(qjs_err)?;
    beat_obj.set("pulse", beat_pulse).map_err(qjs_err)?;
    beat_obj.set("onset", audio.gpu.summary[2]).map_err(qjs_err)?;
    obj.set("beat", beat_obj).map_err(qjs_err)?;

    if let Some(lyric) = &audio.lyric {
        let lobj = Object::new(ctx.clone()).map_err(qjs_err)?;
        lobj.set("text", lyric.text.as_str()).map_err(qjs_err)?;
        lobj.set("progress", lyric.progress).map_err(qjs_err)?;
        lobj.set("index", lyric.index as f64).map_err(qjs_err)?;
        match &lyric.next_text {
            Some(nt) => lobj.set("nextText", nt.as_str()).map_err(qjs_err)?,
            None => lobj.set("nextText", Value::new_null(ctx.clone())).map_err(qjs_err)?,
        }
        obj.set("lyrics", lobj).map_err(qjs_err)?;
    } else {
        obj.set("lyrics", Value::new_null(ctx.clone())).map_err(qjs_err)?;
    }

    if let Some(triggers) = &audio.music_triggers {
        let t_val = json_to_js_with_bin(ctx, triggers, &[])?;
        obj.set("musicTriggers", t_val).map_err(qjs_err)?;
    } else {
        obj.set("musicTriggers", Value::new_null(ctx.clone()))
            .map_err(qjs_err)?;
    }

    Ok(obj)
}

pub(crate) fn build_clock_js<'js>(
    ctx: &Ctx<'js>,
    clock: FrameClock,
    audio_obj: &Object<'js>,
) -> Result<Object<'js>, RuntimeError> {
    let obj = Object::new(ctx.clone()).map_err(qjs_err)?;
    let sec = clock.seconds();
    obj.set("frame", clock.frame as f64).map_err(qjs_err)?;
    obj.set("durationFrames", clock.duration_frames as f64)
        .map_err(qjs_err)?;
    obj.set("duration", clock.fps.frame_to_seconds(clock.duration_frames))
        .map_err(qjs_err)?;
    obj.set("seconds", sec).map_err(qjs_err)?;
    obj.set("globalFrame", clock.frame as f64).map_err(qjs_err)?;
    obj.set("globalSeconds", sec).map_err(qjs_err)?;
    obj.set("progress", clock.progress()).map_err(qjs_err)?;
    obj.set("fps", clock.fps.as_f64()).map_err(qjs_err)?;

    let fps_rat = Object::new(ctx.clone()).map_err(qjs_err)?;
    fps_rat.set("num", clock.fps.num).map_err(qjs_err)?;
    fps_rat.set("den", clock.fps.den).map_err(qjs_err)?;
    obj.set("fpsRational", fps_rat).map_err(qjs_err)?;

    obj.set("width", clock.width).map_err(qjs_err)?;
    obj.set("height", clock.height).map_err(qjs_err)?;
    obj.set("aspect", clock.aspect()).map_err(qjs_err)?;
    obj.set("seed", clock.seed as f64).map_err(qjs_err)?;
    obj.set("audio", audio_obj.clone()).map_err(qjs_err)?;
    Ok(obj)
}

pub(crate) fn extract_jsx_node<'js>(
    ctx: &Ctx<'js>,
    val: &Value<'js>,
) -> Result<Option<JsxNode>, RuntimeError> {
    let Some(obj) = val.as_object() else {
        return Ok(None);
    };
    let kind: String = obj.get("kind").unwrap_or_default();
    if kind == "text" {
        return Ok(Some(JsxNode::Text(obj.get("text").unwrap_or_default())));
    }
    if kind != "element" {
        return Ok(None);
    }

    let tag: String = obj.get("tag").unwrap_or_default();
    let key: Option<String> = obj.get("key").ok();
    let source = obj.get::<_, Object<'_>>("source").ok().and_then(|s| {
        Some(SourceLocation {
            file: s.get("file").ok()?,
            line: s.get("line").ok()?,
            col: s.get("col").ok()?,
        })
    });

    let props = match obj.get::<_, Value<'_>>("props") {
        Ok(pv) => match js_to_json(ctx, &pv)? {
            JsonValue::Object(m) => m,
            _ => Map::new(),
        },
        Err(_) => Map::new(),
    };

    let canvas = match obj.get::<_, Object<'_>>("canvas") {
        Ok(cobj) => Some(extract_canvas_payload(&cobj)?),
        Err(_) => None,
    };

    let mut buffers = HashMap::new();
    if let Ok(bobj) = obj.get::<_, Object<'_>>("buffers") {
        for (k, v) in bobj.props::<String, Value<'js>>().flatten() {
            if let Some(buf) = extract_typed_buffer(&v) {
                buffers.insert(k, buf);
            }
        }
    }

    let mut children = Vec::new();
    if let Ok(carr) = obj.get::<_, rquickjs::Array<'_>>("children") {
        for i in 0..carr.len() {
            if let Ok(item) = carr.get::<Value<'_>>(i)
                && let Some(child) = extract_jsx_node(ctx, &item)?
            {
                children.push(child);
            }
        }
    }

    let mut matte = Vec::new();
    if let Ok(marr) = obj.get::<_, rquickjs::Array<'_>>("matte") {
        for i in 0..marr.len() {
            if let Ok(item) = marr.get::<Value<'_>>(i)
                && let Some(mchild) = extract_jsx_node(ctx, &item)?
            {
                matte.push(mchild);
            }
        }
    }

    Ok(Some(JsxNode::Element(Box::new(JsxElement {
        tag,
        key,
        source,
        props,
        children,
        canvas,
        buffers,
        matte,
    }))))
}

fn extract_typed_buffer(val: &Value<'_>) -> Option<TypedBuffer> {
    let obj = val.as_object()?;
    if let Some(ta) = obj.as_typed_array::<f32>() {
        // SAFETY: No JS executes while slicing; data is copied immediately into Vec.
        return Some(TypedBuffer::F32(unsafe { ta.as_slice() }.to_vec()));
    }
    if let Some(ta) = obj.as_typed_array::<u32>() {
        return Some(TypedBuffer::U32(unsafe { ta.as_slice() }.to_vec()));
    }
    if let Some(ta) = obj.as_typed_array::<u8>() {
        return Some(TypedBuffer::U8(unsafe { ta.as_slice() }.to_vec()));
    }
    None
}

fn extract_canvas_payload(cobj: &Object<'_>) -> Result<CanvasPayload, RuntimeError> {
    let byte_len: usize = cobj.get::<_, usize>("byteLength").unwrap_or(0);
    let mut bytes = Vec::new();
    if byte_len > 0
        && let Ok(ab) = cobj.get::<_, ArrayBuffer<'_>>("buffer")
        && let Some(raw) = unsafe { ab.as_bytes() }
    {
        bytes.extend_from_slice(&raw[..byte_len.min(raw.len())]);
    }

    let mut texts = Vec::new();
    if let Ok(tarr) = cobj.get::<_, rquickjs::Array<'_>>("texts") {
        for i in 0..tarr.len() {
            if let Ok(tobj) = tarr.get::<Object<'_>>(i) {
                let c = tobj
                    .get::<_, Vec<f32>>("color")
                    .unwrap_or_else(|_| vec![1.0, 1.0, 1.0, 1.0]);
                let blend_raw = tobj.get::<_, u32>("blend").unwrap_or(0);
                texts.push(CanvasTextDraw {
                    text: tobj.get("text").unwrap_or_default(),
                    x: tobj.get("x").unwrap_or(0.0),
                    y: tobj.get("y").unwrap_or(0.0),
                    max_width: tobj.get("maxWidth").ok(),
                    font_size: tobj.get("fontSize").unwrap_or(24.0),
                    family: tobj.get("family").unwrap_or_else(|_| "sans".to_owned()),
                    align: tobj.get("align").unwrap_or_else(|_| "left".to_owned()),
                    color: HdrColor::new(
                        c.first().copied().unwrap_or(1.0),
                        c.get(1).copied().unwrap_or(1.0),
                        c.get(2).copied().unwrap_or(1.0),
                        c.get(3).copied().unwrap_or(1.0),
                    ),
                    stroke_only: tobj.get("strokeOnly").unwrap_or(false),
                    blend: match blend_raw {
                        1 => BlendMode::Additive,
                        2 => BlendMode::Multiply,
                        3 => BlendMode::Screen,
                        4 => BlendMode::Difference,
                        _ => BlendMode::Alpha,
                    },
                });
            }
        }
    }

    let mut images = Vec::new();
    if let Ok(iarr) = cobj.get::<_, rquickjs::Array<'_>>("images") {
        for i in 0..iarr.len() {
            if let Ok(iobj) = iarr.get::<Object<'_>>(i) {
                let blend_raw = iobj.get::<_, u32>("blend").unwrap_or(0);
                images.push(CanvasImageDraw {
                    src: iobj.get("src").unwrap_or_default(),
                    x: iobj.get("x").unwrap_or(0.0),
                    y: iobj.get("y").unwrap_or(0.0),
                    width: iobj.get("width").ok(),
                    height: iobj.get("height").ok(),
                    alpha: iobj.get("alpha").unwrap_or(1.0),
                    blend: match blend_raw {
                        1 => BlendMode::Additive,
                        2 => BlendMode::Multiply,
                        3 => BlendMode::Screen,
                        4 => BlendMode::Difference,
                        _ => BlendMode::Alpha,
                    },
                });
            }
        }
    }

    Ok(CanvasPayload {
        bytes,
        texts,
        images,
    })
}

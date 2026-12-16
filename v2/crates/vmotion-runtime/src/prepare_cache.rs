//! SHA-256 content-hashed disk cache (`.vmotion/cache/<hash>.json` + `.bin` sidecar) for
//! `prepare(ctx)` pre-simulation outputs, preserving `Float32Array` / `Uint32Array` / `Uint8Array`
//! TypedArrays losslessly across random-seeking sessions.

use crate::error::RuntimeError;
use rquickjs::{Array, Ctx, Object, TypedArray, Value};
use serde_json::{Map, Value as JsonValue};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Cache format tag hashed into every cache key so format upgrades invalidate cleanly.
const CACHE_SCHEMA_VERSION: &str = "vmotion-prepare-cache-v1";

/// Marker key inside JSON signaling a zero-loss TypedArray slice inside the `.bin` sidecar.
const BIN_MARKER_KEY: &str = "$vmotion_typed_array";

/// Compute a deterministic hex SHA-256 cache key for `prepare(ctx)` from:
/// - Sorted `(relative_path, content_sha256)` of all loaded source modules
/// - Video configuration parameters affecting simulation (width, height, fps, duration, seed, bpm)
/// - Resolved user parameters JSON
pub fn compute_prepare_cache_key(
    module_hashes: &[(String, [u8; 32])],
    config_json: &JsonValue,
    params_json: &JsonValue,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(CACHE_SCHEMA_VERSION.as_bytes());
    hasher.update(b"\0");

    let mut sorted = module_hashes.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, digest) in &sorted {
        hasher.update(path.as_bytes());
        hasher.update(b"=");
        hasher.update(digest);
        hasher.update(b"\n");
    }

    hasher.update(b"\0config\0");
    hasher.update(canonical_json_string(config_json).as_bytes());
    hasher.update(b"\0params\0");
    hasher.update(canonical_json_string(params_json).as_bytes());

    let digest = hasher.finalize();
    hex_encode(&digest)
}

/// Compute SHA-256 of arbitrary bytes.
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    let out = h.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

/// Format bytes as lowercase hex string.
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Deterministic canonical JSON string (keys sorted lexicographically at every depth).
pub fn canonical_json_string(val: &JsonValue) -> String {
    let normalized = sort_json_keys(val);
    serde_json::to_string(&normalized).unwrap_or_default()
}

fn sort_json_keys(val: &JsonValue) -> JsonValue {
    match val {
        JsonValue::Object(map) => {
            let mut entries: Vec<(&String, &JsonValue)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let mut out = Map::with_capacity(entries.len());
            for (k, v) in entries {
                out.insert(k.clone(), sort_json_keys(v));
            }
            JsonValue::Object(out)
        }
        JsonValue::Array(arr) => JsonValue::Array(arr.iter().map(sort_json_keys).collect()),
        other => other.clone(),
    }
}

/// Path pair `(json_path, bin_path)` inside `<cache_dir>`.
pub fn cache_paths(cache_dir: &Path, key: &str) -> (PathBuf, PathBuf) {
    (
        cache_dir.join(format!("{key}.json")),
        cache_dir.join(format!("{key}.bin")),
    )
}

/// Try loading a cached `prepare(ctx)` output from `<cache_dir>/<key>.json` (+ optional `.bin`).
///
/// Returns `Ok(Some(js_value))` on cache hit, `Ok(None)` on cache miss (or corrupt cache entry).
pub fn load_cached_prepared<'js>(
    ctx: &Ctx<'js>,
    cache_dir: &Path,
    key: &str,
) -> Result<Option<Value<'js>>, RuntimeError> {
    let (json_path, bin_path) = cache_paths(cache_dir, key);
    if !json_path.is_file() {
        return Ok(None);
    }
    let json_text = match std::fs::read_to_string(&json_path) {
        Ok(s) => s,
        Err(_) => return Ok(None),
    };
    let json_val: JsonValue = match serde_json::from_str(&json_text) {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    let bin_bytes: Vec<u8> = if bin_path.is_file() {
        match std::fs::read(&bin_path) {
            Ok(b) => b,
            Err(_) => return Ok(None),
        }
    } else {
        Vec::new()
    };

    let restored = json_to_js_with_bin(ctx, &json_val, &bin_bytes)?;
    Ok(Some(restored))
}

/// Persist a `prepare(ctx)` JS return value into `<cache_dir>/<key>.json` (+ `.bin` when TypedArrays exist).
pub fn save_cached_prepared<'js>(
    ctx: &Ctx<'js>,
    cache_dir: &Path,
    key: &str,
    value: &Value<'js>,
) -> Result<(), RuntimeError> {
    std::fs::create_dir_all(cache_dir)?;
    let mut bin = Vec::new();
    let json_val = js_to_json_with_bin(ctx, value, &mut bin, 0)?;

    let (json_path, bin_path) = cache_paths(cache_dir, key);
    let pid = std::process::id();

    if !bin.is_empty() {
        let tmp_bin = cache_dir.join(format!("{key}.{pid}.bin.tmp"));
        std::fs::write(&tmp_bin, &bin)?;
        atomic_replace(&tmp_bin, &bin_path)?;
    }

    let json_bytes = serde_json::to_vec(&json_val)?;
    let tmp_json = cache_dir.join(format!("{key}.{pid}.json.tmp"));
    std::fs::write(&tmp_json, &json_bytes)?;
    atomic_replace(&tmp_json, &json_path)?;
    Ok(())
}

fn atomic_replace(tmp: &Path, dst: &Path) -> Result<(), std::io::Error> {
    if dst.exists() {
        let _ = std::fs::remove_file(dst);
    }
    std::fs::rename(tmp, dst)
}

/// Convert a JS value into `serde_json::Value`, appending any TypedArray backing bytes to `bin`.
pub fn js_to_json_with_bin<'js>(
    ctx: &Ctx<'js>,
    val: &Value<'js>,
    bin: &mut Vec<u8>,
    depth: usize,
) -> Result<JsonValue, RuntimeError> {
    if depth > 64 {
        return Ok(JsonValue::Null);
    }
    if val.is_null() || val.is_undefined() {
        return Ok(JsonValue::Null);
    }
    if let Some(b) = val.as_bool() {
        return Ok(JsonValue::Bool(b));
    }
    if let Some(i) = val.as_int() {
        return Ok(JsonValue::from(i));
    }
    if let Some(f) = val.as_float() {
        if f.is_finite() {
            return Ok(serde_json::Number::from_f64(f)
                .map(JsonValue::Number)
                .unwrap_or(JsonValue::Null));
        }
        return Ok(JsonValue::Null);
    }
    if let Some(s) = val.as_string() {
        return Ok(JsonValue::String(s.to_string().unwrap_or_default()));
    }
    if let Some(obj) = val.as_object() {
        // Detect TypedArrays and store raw aligned bytes in the `.bin` sidecar.
        if let Some(marker) = try_extract_typed_array(obj, bin) {
            return Ok(marker);
        }
        if let Some(arr) = val.as_array() {
            let mut items = Vec::with_capacity(arr.len());
            for i in 0..arr.len() {
                let elem: Value<'js> = arr.get(i).unwrap_or_else(|_| Value::new_null(ctx.clone()));
                items.push(js_to_json_with_bin(ctx, &elem, bin, depth + 1)?);
            }
            return Ok(JsonValue::Array(items));
        }
        let mut map = Map::new();
        for (k, v) in obj.props::<String, Value<'js>>().flatten() {
            if v.is_function() || v.is_undefined() {
                continue;
            }
            map.insert(k, js_to_json_with_bin(ctx, &v, bin, depth + 1)?);
        }
        return Ok(JsonValue::Object(map));
    }
    Ok(JsonValue::Null)
}

fn push_bin_slice(bin: &mut Vec<u8>, kind: &str, raw: &[u8]) -> JsonValue {
    // Pad to 8-byte alignment for clean TypedArray casts on readback.
    let pad = (8 - (bin.len() % 8)) % 8;
    bin.resize(bin.len() + pad, 0);
    let offset = bin.len();
    bin.extend_from_slice(raw);

    let mut inner = Map::new();
    inner.insert("kind".to_owned(), JsonValue::String(kind.to_owned()));
    inner.insert("offset".to_owned(), JsonValue::from(offset as u64));
    inner.insert("byteLength".to_owned(), JsonValue::from(raw.len() as u64));

    let mut outer = Map::new();
    outer.insert(BIN_MARKER_KEY.to_owned(), JsonValue::Object(inner));
    JsonValue::Object(outer)
}

fn try_extract_typed_array<'js>(obj: &Object<'js>, bin: &mut Vec<u8>) -> Option<JsonValue> {
    // SAFETY: No JS runs while borrowing the backing slice; we immediately copy bytes into `bin`.
    if let Some(ta) = obj.as_typed_array::<f32>() {
        let bytes = unsafe { ta.as_bytes()? };
        return Some(push_bin_slice(bin, "Float32Array", bytes));
    }
    if let Some(ta) = obj.as_typed_array::<f64>() {
        let bytes = unsafe { ta.as_bytes()? };
        return Some(push_bin_slice(bin, "Float64Array", bytes));
    }
    if let Some(ta) = obj.as_typed_array::<u32>() {
        let bytes = unsafe { ta.as_bytes()? };
        return Some(push_bin_slice(bin, "Uint32Array", bytes));
    }
    if let Some(ta) = obj.as_typed_array::<i32>() {
        let bytes = unsafe { ta.as_bytes()? };
        return Some(push_bin_slice(bin, "Int32Array", bytes));
    }
    if let Some(ta) = obj.as_typed_array::<u8>() {
        let bytes = unsafe { ta.as_bytes()? };
        return Some(push_bin_slice(bin, "Uint8Array", bytes));
    }
    None
}

/// Convert `serde_json::Value` (+ `.bin` sidecar) back into live QuickJS values & TypedArrays.
pub fn json_to_js_with_bin<'js>(
    ctx: &Ctx<'js>,
    val: &JsonValue,
    bin: &[u8],
) -> Result<Value<'js>, RuntimeError> {
    match val {
        JsonValue::Null => Ok(Value::new_null(ctx.clone())),
        JsonValue::Bool(b) => Ok(Value::new_bool(ctx.clone(), *b)),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64()
                && let Ok(i32_val) = i32::try_from(i)
            {
                return Ok(Value::new_int(ctx.clone(), i32_val));
            }
            Ok(Value::new_float(ctx.clone(), n.as_f64().unwrap_or(0.0)))
        }
        JsonValue::String(s) => rquickjs::String::from_str(ctx.clone(), s)
            .map(rquickjs::String::into_value)
            .map_err(|e| RuntimeError::JsException {
                message: e.to_string(),
                stack: None,
            }),
        JsonValue::Array(items) => {
            let arr = Array::new(ctx.clone()).map_err(|e| RuntimeError::JsException {
                message: e.to_string(),
                stack: None,
            })?;
            for (i, item) in items.iter().enumerate() {
                let js_item = json_to_js_with_bin(ctx, item, bin)?;
                arr.set(i, js_item).map_err(|e| RuntimeError::JsException {
                    message: e.to_string(),
                    stack: None,
                })?;
            }
            Ok(arr.into_value())
        }
        JsonValue::Object(map) => {
            if map.len() == 1
                && let Some(JsonValue::Object(meta)) = map.get(BIN_MARKER_KEY)
            {
                return restore_typed_array(ctx, meta, bin);
            }
            let obj = Object::new(ctx.clone()).map_err(|e| RuntimeError::JsException {
                message: e.to_string(),
                stack: None,
            })?;
            for (k, v) in map {
                let js_v = json_to_js_with_bin(ctx, v, bin)?;
                obj.set(k.as_str(), js_v)
                    .map_err(|e| RuntimeError::JsException {
                        message: e.to_string(),
                        stack: None,
                    })?;
            }
            Ok(obj.into_value())
        }
    }
}

fn restore_typed_array<'js>(
    ctx: &Ctx<'js>,
    meta: &Map<String, JsonValue>,
    bin: &[u8],
) -> Result<Value<'js>, RuntimeError> {
    let kind = meta.get("kind").and_then(JsonValue::as_str).unwrap_or("");
    let offset = meta.get("offset").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
    let byte_len = meta
        .get("byteLength")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0) as usize;
    let end = offset.saturating_add(byte_len);
    let slice = bin.get(offset..end).ok_or_else(|| {
        RuntimeError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "corrupt prepare() cache .bin sidecar",
        ))
    })?;

    let map_err = |e: rquickjs::Error| RuntimeError::JsException {
        message: e.to_string(),
        stack: None,
    };

    match kind {
        "Float32Array" => {
            let mut vec = vec![0.0f32; byte_len / 4];
            bytemuck::cast_slice_mut::<f32, u8>(&mut vec).copy_from_slice(slice);
            TypedArray::<f32>::new(ctx.clone(), vec)
                .map(TypedArray::into_value)
                .map_err(map_err)
        }
        "Float64Array" => {
            let mut vec = vec![0.0f64; byte_len / 8];
            bytemuck::cast_slice_mut::<f64, u8>(&mut vec).copy_from_slice(slice);
            TypedArray::<f64>::new(ctx.clone(), vec)
                .map(TypedArray::into_value)
                .map_err(map_err)
        }
        "Uint32Array" => {
            let mut vec = vec![0u32; byte_len / 4];
            bytemuck::cast_slice_mut::<u32, u8>(&mut vec).copy_from_slice(slice);
            TypedArray::<u32>::new(ctx.clone(), vec)
                .map(TypedArray::into_value)
                .map_err(map_err)
        }
        "Int32Array" => {
            let mut vec = vec![0i32; byte_len / 4];
            bytemuck::cast_slice_mut::<i32, u8>(&mut vec).copy_from_slice(slice);
            TypedArray::<i32>::new(ctx.clone(), vec)
                .map(TypedArray::into_value)
                .map_err(map_err)
        }
        "Uint8Array" => TypedArray::<u8>::new_copy(ctx.clone(), slice)
            .map(TypedArray::into_value)
            .map_err(map_err),
        _ => Ok(Value::new_null(ctx.clone())),
    }
}

/// Convert plain JS value to `serde_json::Value` (ignoring functions/undefined).
pub fn js_to_json<'js>(ctx: &Ctx<'js>, val: &Value<'js>) -> Result<JsonValue, RuntimeError> {
    let mut dummy = Vec::new();
    js_to_json_with_bin(ctx, val, &mut dummy, 0)
}

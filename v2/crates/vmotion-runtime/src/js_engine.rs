//! Embedded `QuickJS-NG` (`rquickjs`) deterministic `video.tsx` runtime with zero Node.js dependency.
//!
//! Features:
//! - Custom ES module resolver & loader backed by `oxc` transpilation and `oxc_resolver`
//!   (supports `.ts`/`.tsx`/`.jsx`/`.js`/`.mjs`, `.json`, `.wgsl`, and project `node_modules/`).
//! - Built-in `@vmotion/sdk` globals (`__vmotion_jsx`, `seedRandom`, `ease`, `lerp`, `clamp`,
//!   `smoothstep`, `beat`, `timecode`, `hdr`, `hex`, `mixColor`, PostFX builders, all 27 components).
//! - `export const config` extraction + `export function prepare(ctx)` with SHA-256 disk caching
//!   under `.vmotion/cache/<hash>.json` (+ `.bin` sidecar for TypedArrays).
//! - Per-frame `default` component evaluation with full `Clock` + `AudioFrame` (`spectrum[128]`,
//!   `waveform[512]`, `bands`, `beat`, `lyrics`, `musicTriggers`) and zero-JSON binary `<Canvas>`
//!   buffer extraction.

use crate::error::RuntimeError;
use crate::js_bridge::{
    build_audio_frame_js, build_clock_js, build_prepare_context, extract_jsx_node,
    format_js_exception, qjs_err,
};
use crate::js_builtins::{
    CANVAS_CTX_JS, SDK_PRELUDE_JS, TREE_EVALUATOR_JS, VIRTUAL_JSX_RUNTIME_MODULE_JS,
    VIRTUAL_SDK_MODULE_JS,
};
pub use crate::js_types::{
    CanvasPayload, EngineBudgets, EvaluatedJsxTree, JsxElement, JsxNode, RuntimeAudioInput,
    TypedBuffer, VideoConfig, parse_color_json, parse_timecode_str, parse_timecode_value,
    parse_video_config,
};
use crate::prepare_cache::{
    compute_prepare_cache_key, js_to_json, json_to_js_with_bin, load_cached_prepared,
    save_cached_prepared, sha256_bytes,
};
use crate::transpile::{
    ModuleResolver, ResolvedModule, VIRTUAL_JSX_DEV_RUNTIME_SPECIFIER,
    VIRTUAL_JSX_RUNTIME_SPECIFIER, VIRTUAL_SDK_SPECIFIER, normalize_source_path,
    source_type_for_path, transpile_source, transpile_source_with_type,
};
use parking_lot::Mutex;
use rquickjs::loader::{ImportAttributes, Loader, Resolver as QjsResolver};
use rquickjs::module::Declared;
use rquickjs::{Context, Ctx, Function, Module, Object, Runtime, Value};
use serde_json::{Map, Value as JsonValue};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vmotion_core::FrameClock;

struct ModuleTracker {
    project_root: PathBuf,
    in_memory: HashMap<String, String>,
    loaded_hashes: HashMap<String, [u8; 32]>,
    loaded_files: Vec<PathBuf>,
    last_error: Option<RuntimeError>,
}

struct VmotionQjsResolver {
    resolver: ModuleResolver,
    tracker: Arc<Mutex<ModuleTracker>>,
}

impl QjsResolver for VmotionQjsResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        if name == VIRTUAL_SDK_SPECIFIER
            || name == VIRTUAL_JSX_RUNTIME_SPECIFIER
            || name == VIRTUAL_JSX_DEV_RUNTIME_SPECIFIER
        {
            return Ok(name.to_owned());
        }

        let from_path = if base.is_empty() || base.starts_with("@vmotion/") {
            self.resolver.project_root().to_path_buf()
        } else {
            PathBuf::from(base)
        };

        match self.resolver.resolve(&from_path, name) {
            Ok(ResolvedModule::Virtual(v)) => Ok(v),
            Ok(ResolvedModule::File(p)) => Ok(normalize_source_path(&p)),
            Err(err) => {
                self.tracker.lock().last_error = Some(err);
                Err(rquickjs::Error::new_resolving(base, name))
            }
        }
    }
}

struct VmotionQjsLoader {
    tracker: Arc<Mutex<ModuleTracker>>,
}

impl Loader for VmotionQjsLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        if name == VIRTUAL_SDK_SPECIFIER {
            return Module::declare(ctx.clone(), name, VIRTUAL_SDK_MODULE_JS);
        }
        if name == VIRTUAL_JSX_RUNTIME_SPECIFIER || name == VIRTUAL_JSX_DEV_RUNTIME_SPECIFIER {
            return Module::declare(ctx.clone(), name, VIRTUAL_JSX_RUNTIME_MODULE_JS);
        }

        let (raw_source, path_buf) = {
            let guard = self.tracker.lock();
            if let Some(src) = guard.in_memory.get(name) {
                (src.clone(), PathBuf::from(name))
            } else {
                drop(guard);
                let p = PathBuf::from(name);
                match std::fs::read_to_string(&p) {
                    Ok(s) => (s, p),
                    Err(io_err) => {
                        self.tracker.lock().last_error = Some(RuntimeError::Io(io_err));
                        return Err(rquickjs::Error::new_loading(name));
                    }
                }
            }
        };

        {
            let mut guard = self.tracker.lock();
            let rel = path_buf
                .strip_prefix(&guard.project_root)
                .map(normalize_source_path)
                .unwrap_or_else(|_| normalize_source_path(&path_buf));
            guard
                .loaded_hashes
                .insert(rel, sha256_bytes(raw_source.as_bytes()));
            if path_buf.is_file() && !guard.loaded_files.contains(&path_buf) {
                guard.loaded_files.push(path_buf.clone());
            }
        }

        let ext = path_buf
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        let js_code = match ext.as_str() {
            "json" => format!("export default ({raw_source});\n"),
            "wgsl" | "glsl" | "txt" | "lrc" | "srt" => {
                let escaped =
                    serde_json::to_string(&raw_source).unwrap_or_else(|_| "\"\"".to_owned());
                format!("export default {escaped};\n")
            }
            _ => {
                let file_label = {
                    let guard = self.tracker.lock();
                    path_buf
                        .strip_prefix(&guard.project_root)
                        .map(normalize_source_path)
                        .unwrap_or_else(|_| normalize_source_path(&path_buf))
                };
                match transpile_source_with_type(
                    &raw_source,
                    &path_buf,
                    &file_label,
                    source_type_for_path(&path_buf),
                ) {
                    Ok(out) => out.code,
                    Err(compile_err) => {
                        self.tracker.lock().last_error = Some(compile_err);
                        return Err(rquickjs::Error::new_loading(name));
                    }
                }
            }
        };

        Module::declare(ctx.clone(), name, js_code)
    }
}

/// Embedded `QuickJS-NG` runtime hosting a compiled `video.tsx` project.
pub struct JsRuntime {
    _rt: Runtime,
    ctx: Context,
    project_dir: PathBuf,
    entry_path: PathBuf,
    config: VideoConfig,
    tracker: Arc<Mutex<ModuleTracker>>,
    prepare_cache_hit: bool,
    prepare_cache_key: Option<String>,
}

impl JsRuntime {
    /// Load and initialize a `video.tsx` entry file from disk, resolving all imports and running
    /// (or cache-loading) exported `prepare(ctx)`.
    pub fn load_file(
        entry_path: impl AsRef<Path>,
        user_params: JsonValue,
    ) -> Result<Self, RuntimeError> {
        let entry = entry_path.as_ref();
        let abs_entry = entry.canonicalize().unwrap_or_else(|_| entry.to_path_buf());
        let project_dir = abs_entry
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let source = std::fs::read_to_string(&abs_entry)?;
        let entry_name = abs_entry
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("video.tsx");
        Self::load_internal(&project_dir, &abs_entry, entry_name, &source, user_params)
    }

    /// Load an in-memory TSX source string rooted at `project_dir` (relative imports still resolve on disk).
    pub fn load_source(
        project_dir: impl AsRef<Path>,
        entry_name: &str,
        source: &str,
        user_params: JsonValue,
    ) -> Result<Self, RuntimeError> {
        let root = project_dir
            .as_ref()
            .canonicalize()
            .unwrap_or_else(|_| project_dir.as_ref().to_path_buf());
        let entry_path = root.join(entry_name);
        Self::load_internal(&root, &entry_path, entry_name, source, user_params)
    }

    fn load_internal(
        project_dir: &Path,
        entry_path: &Path,
        entry_name: &str,
        source: &str,
        user_params: JsonValue,
    ) -> Result<Self, RuntimeError> {
        let file_label = entry_path
            .strip_prefix(project_dir)
            .map(normalize_source_path)
            .unwrap_or_else(|_| entry_name.to_owned());
        let transpiled = transpile_source_with_type(
            source,
            entry_path,
            &file_label,
            source_type_for_path(entry_path),
        )?;

        let rt = Runtime::new().map_err(qjs_err)?;
        let entry_module_id = normalize_source_path(entry_path);

        let mut loaded_hashes = HashMap::new();
        loaded_hashes.insert(file_label, sha256_bytes(source.as_bytes()));
        let mut in_memory = HashMap::new();
        in_memory.insert(entry_module_id.clone(), source.to_owned());

        let tracker = Arc::new(Mutex::new(ModuleTracker {
            project_root: project_dir.to_path_buf(),
            in_memory,
            loaded_hashes,
            loaded_files: if entry_path.is_file() {
                vec![entry_path.to_path_buf()]
            } else {
                Vec::new()
            },
            last_error: None,
        }));

        rt.set_loader(
            VmotionQjsResolver {
                resolver: ModuleResolver::new(project_dir),
                tracker: Arc::clone(&tracker),
            },
            VmotionQjsLoader {
                tracker: Arc::clone(&tracker),
            },
        );

        let ctx = Context::full(&rt).map_err(qjs_err)?;

        ctx.with(|ctx| -> Result<(), RuntimeError> {
            eval_prelude(&ctx, SDK_PRELUDE_JS)?;
            eval_prelude(&ctx, CANVAS_CTX_JS)?;
            eval_prelude(&ctx, TREE_EVALUATOR_JS)?;
            Ok(())
        })?;

        let (config, prepare_cache_hit, prepare_cache_key) =
            ctx.with(|ctx| -> Result<(VideoConfig, bool, Option<String>), RuntimeError> {
                let declared = Module::declare(ctx.clone(), entry_module_id.as_str(), transpiled.code)
                    .map_err(|e| take_or_format_js_err(&ctx, &tracker, e))?;
                let (evaluated, promise) = declared
                    .eval()
                    .map_err(|e| take_or_format_js_err(&ctx, &tracker, e))?;
                let _: Value<'_> = promise
                    .finish()
                    .map_err(|e| take_or_format_js_err(&ctx, &tracker, e))?;

                let ns = evaluated
                    .namespace()
                    .map_err(|e| take_or_format_js_err(&ctx, &tracker, e))?;

                let default_export: Value<'_> = ns
                    .get("default")
                    .unwrap_or_else(|_| Value::new_undefined(ctx.clone()));

                let config_obj = if default_export.is_function() {
                    None
                } else {
                    default_export.as_object()
                };
                let (config_val, prepare_val, root_fn_val) = if let Some(obj) = config_obj {
                    (
                        obj.get("config")
                            .unwrap_or_else(|_| Value::new_undefined(ctx.clone())),
                        obj.get("prepare")
                            .unwrap_or_else(|_| Value::new_undefined(ctx.clone())),
                        obj.get("default")
                            .unwrap_or_else(|_| Value::new_undefined(ctx.clone())),
                    )
                } else {
                    (
                        ns.get("config")
                            .unwrap_or_else(|_| Value::new_undefined(ctx.clone())),
                        ns.get("prepare")
                            .unwrap_or_else(|_| Value::new_undefined(ctx.clone())),
                        default_export,
                    )
                };

                if !root_fn_val.is_function() {
                    return Err(RuntimeError::InvalidConfig(
                        "video module must export a default component function".to_owned(),
                    ));
                }

                let config_json = if config_val.is_object() {
                    js_to_json(&ctx, &config_val)?
                } else {
                    JsonValue::Object(Map::new())
                };
                let config = parse_video_config(&config_json, &user_params)?;
                sync_state_config(&ctx, &config)?;

                let params_json = JsonValue::Object(config.parameters.clone());
                let params_js = json_to_js_with_bin(&ctx, &params_json, &[])?;

                let (prepared_js, cache_hit, cache_key) = if let Some(prepare_fn) =
                    prepare_val.as_function().cloned()
                {
                    let hashes: Vec<(String, [u8; 32])> = tracker
                        .lock()
                        .loaded_hashes
                        .iter()
                        .map(|(k, v)| (k.clone(), *v))
                        .collect();
                    let cfg_hash_input = serde_json::json!({
                        "width": config.width,
                        "height": config.height,
                        "fps_num": config.fps.num,
                        "fps_den": config.fps.den,
                        "duration_sec": config.duration_sec,
                        "seed": config.seed,
                        "bpm": config.bpm,
                    });
                    let key = compute_prepare_cache_key(&hashes, &cfg_hash_input, &params_json);
                    let cache_dir = project_dir.join(".vmotion").join("cache");

                    if let Some(cached) = load_cached_prepared(&ctx, &cache_dir, &key)? {
                        (cached, true, Some(key))
                    } else {
                        let prep_ctx = build_prepare_context(
                            &ctx,
                            project_dir,
                            &cache_dir,
                            &config,
                            &params_js,
                        )?;
                        let result: Value<'_> = prepare_fn
                            .call((prep_ctx,))
                            .map_err(|e| take_or_format_js_err(&ctx, &tracker, e))?;
                        let _ = save_cached_prepared(&ctx, &cache_dir, &key, &result);
                        (result, false, Some(key))
                    }
                } else {
                    (Value::new_undefined(ctx.clone()), false, None)
                };

                let entry_obj = Object::new(ctx.clone()).map_err(qjs_err)?;
                entry_obj.set("root", root_fn_val).map_err(qjs_err)?;
                entry_obj.set("prepared", prepared_js).map_err(qjs_err)?;
                entry_obj.set("params", params_js).map_err(qjs_err)?;
                ctx.globals()
                    .set("__vmotion_entry", entry_obj)
                    .map_err(qjs_err)?;

                Ok((config, cache_hit, cache_key))
            })?;

        Ok(Self {
            _rt: rt,
            ctx,
            project_dir: project_dir.to_path_buf(),
            entry_path: entry_path.to_path_buf(),
            config,
            tracker,
            prepare_cache_hit,
            prepare_cache_key,
        })
    }

    /// Return the parsed `VideoConfig`.
    #[inline]
    pub fn config(&self) -> &VideoConfig {
        &self.config
    }

    /// Return the project root directory.
    #[inline]
    pub fn project_dir(&self) -> &Path {
        &self.project_dir
    }

    /// Return the entry file path.
    #[inline]
    pub fn entry_path(&self) -> &Path {
        &self.entry_path
    }

    /// Return all local files resolved and loaded by this runtime (useful for hot-reload file watchers).
    pub fn loaded_modules(&self) -> Vec<PathBuf> {
        self.tracker.lock().loaded_files.clone()
    }

    /// Whether `prepare()` was served from the `.vmotion/cache/` disk cache.
    #[inline]
    pub fn prepare_cache_hit(&self) -> bool {
        self.prepare_cache_hit
    }

    /// SHA-256 hex cache key computed for `prepare()`, if the module exports `prepare`.
    #[inline]
    pub fn prepare_cache_key(&self) -> Option<&str> {
        self.prepare_cache_key.as_deref()
    }

    /// Build the default frame-0 `FrameClock` for this project's `VideoConfig`.
    pub fn base_clock(&self) -> Result<FrameClock, RuntimeError> {
        Ok(FrameClock::new(
            0,
            self.config.duration_frames(),
            self.config.fps,
            self.config.width,
            self.config.height,
            self.config.seed,
        )?)
    }

    /// Evaluate the root `video.tsx` component at `clock` and `audio`, returning the normalized
    /// JSX tree with raw binary `<Canvas>` buffers and TypedArrays extracted zero-JSON.
    pub fn evaluate_jsx(
        &self,
        clock: FrameClock,
        audio: &RuntimeAudioInput,
    ) -> Result<EvaluatedJsxTree, RuntimeError> {
        self.ctx.with(|ctx| {
            let audio_obj = build_audio_frame_js(&ctx, clock.seconds(), audio)?;
            let clock_obj = build_clock_js(&ctx, clock, &audio_obj)?;

            let globals = ctx.globals();
            let eval_root: Function<'_> = globals.get("__vmotion_evalRoot").map_err(qjs_err)?;
            let entry: Object<'_> = globals.get("__vmotion_entry").map_err(qjs_err)?;
            let root_fn: Value<'_> = entry.get("root").map_err(qjs_err)?;
            let prepared: Value<'_> = entry.get("prepared").map_err(qjs_err)?;
            let params: Value<'_> = entry.get("params").map_err(qjs_err)?;

            let raw_roots: Value<'_> = eval_root
                .call((root_fn, clock_obj, audio_obj, prepared, params))
                .map_err(|e| take_or_format_js_err(&ctx, &self.tracker, e))?;

            let mut roots = Vec::new();
            if let Some(arr) = raw_roots.as_array() {
                for i in 0..arr.len() {
                    if let Ok(item) = arr.get::<Value<'_>>(i)
                        && let Some(node) = extract_jsx_node(&ctx, &item)?
                    {
                        roots.push(node);
                    }
                }
            }
            Ok(EvaluatedJsxTree { roots })
        })
    }
}

/// Transpile a single standalone `.ts`/`.tsx` file convenience wrapper.
pub fn transpile_file(
    path: impl AsRef<Path>,
) -> Result<crate::transpile::TranspileOutput, RuntimeError> {
    let source = std::fs::read_to_string(path.as_ref())?;
    transpile_source(&source, path)
}

fn eval_prelude(ctx: &Ctx<'_>, code: &str) -> Result<(), RuntimeError> {
    let res: rquickjs::Result<Value<'_>> = ctx.eval(code);
    res.map(|_| ()).map_err(|e| format_js_exception(ctx, e))
}

fn take_or_format_js_err(
    ctx: &Ctx<'_>,
    tracker: &Arc<Mutex<ModuleTracker>>,
    err: rquickjs::Error,
) -> RuntimeError {
    if let Some(structured) = tracker.lock().last_error.take() {
        return structured;
    }
    format_js_exception(ctx, err)
}

fn sync_state_config(ctx: &Ctx<'_>, cfg: &VideoConfig) -> Result<(), RuntimeError> {
    let state: Object<'_> = ctx.globals().get("__vmotion_state").map_err(qjs_err)?;
    state.set("bpm", cfg.bpm).map_err(qjs_err)?;
    state.set("beatOffset", cfg.beat_offset_sec).map_err(qjs_err)?;
    state.set("beatsPerBar", cfg.beats_per_bar).map_err(qjs_err)?;
    state.set("fps", cfg.fps.as_f64()).map_err(qjs_err)?;
    Ok(())
}

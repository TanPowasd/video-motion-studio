//! Built-in `@vmotion/sdk` JavaScript globals, automatic JSX runtime (`__vmotion_jsx`,
//! `__vmotion_jsxs`, `__vmotion_Fragment`), deterministic PRNG/easing/timecode helpers,
//! and the binary immediate `Canvas2DContext` writer embedded in `QuickJS-NG`.

/// Core `@vmotion/sdk` prelude installed on `globalThis` before any user module executes.
///
/// Matches `v2/sdk/index.d.ts` 1:1 with zero Node.js dependencies and 100% deterministic math.
pub const SDK_PRELUDE_JS: &str = include_str!("js/sdk_prelude.js");

/// Binary immediate-mode `Canvas2DContext` implementation writing 4-byte-aligned opcodes into a
/// growable `ArrayBuffer` (1:1 with `crate::canvas_stream::opcodes`).
pub const CANVAS_CTX_JS: &str = include_str!("js/canvas_ctx.js");

/// Helper JS that evaluates a VNode tree (expanding user functional components, applying local
/// `<Section>` clocks, and executing `<Canvas draw={...} />` binary callbacks) into a normalized
/// tree whose TypedArrays and binary Canvas buffers remain intact for zero-copy Rust extraction.
pub const TREE_EVALUATOR_JS: &str = include_str!("js/tree_eval.js");

/// Virtual ES module source for `@vmotion/sdk`.
pub const VIRTUAL_SDK_MODULE_JS: &str = r#"
export const ease = globalThis.ease;
export const seedRandom = globalThis.seedRandom;
export const clamp = globalThis.clamp;
export const lerp = globalThis.lerp;
export const smoothstep = globalThis.smoothstep;
export const beat = globalThis.beat;
export const beatClock = globalThis.beatClock;
export const timecode = globalThis.timecode;
export const formatTimecode = globalThis.formatTimecode;
export const hdr = globalThis.hdr;
export const hex = globalThis.hex;
export const mixColor = globalThis.mixColor;
export const defineVideo = globalThis.defineVideo;
export const useClock = globalThis.useClock;
export const useAudio = globalThis.useAudio;
export const hdrBloom = globalThis.hdrBloom;
export const waterReflection = globalThis.waterReflection;
export const crtScanlines = globalThis.crtScanlines;
export const pvStylize = globalThis.pvStylize;
export const colorGrade3Way = globalThis.colorGrade3Way;
export const lut3d = globalThis.lut3d;

export const Video = globalThis.Video;
export const Section = globalThis.Section;
export const Audio = globalThis.Audio;
export const Text = globalThis.Text;
export const Shape2D = globalThis.Shape2D;
export const Repeater2D = globalThis.Repeater2D;
export const Path2D = globalThis.Path2D;
export const MathCurve2D = globalThis.MathCurve2D;
export const MatteGroup = globalThis.MatteGroup;
export const Scene3D = globalThis.Scene3D;
export const PointCloud = globalThis.PointCloud;
export const Wireframe = globalThis.Wireframe;
export const Mesh3D = globalThis.Mesh3D;
export const CardRing = globalThis.CardRing;
export const CardTexture = globalThis.CardTexture;
export const Canvas = globalThis.Canvas;
export const Shader = globalThis.Shader;
export const PostFX = globalThis.PostFX;
export const VideoClip = globalThis.VideoClip;
export const NleSequence = globalThis.NleSequence;
export const Music = globalThis.Music;
export const Model3D = globalThis.Model3D;
export const PythonLayer = globalThis.PythonLayer;
export const WebLayer = globalThis.WebLayer;
export const Group = globalThis.Group;
export const Image2D = globalThis.Image2D;
export const GlassPanel = globalThis.GlassPanel;
export const Fragment = globalThis.Fragment;
export const jsx = globalThis.__vmotion_jsx;
export const jsxs = globalThis.__vmotion_jsxs;
export const jsxDEV = globalThis.__vmotion_jsxDEV;
"#;

/// Virtual ES module source for `@vmotion/sdk/jsx-runtime` and `@vmotion/sdk/jsx-dev-runtime`.
pub const VIRTUAL_JSX_RUNTIME_MODULE_JS: &str = r#"
export const jsx = globalThis.__vmotion_jsx;
export const jsxs = globalThis.__vmotion_jsxs;
export const jsxDEV = globalThis.__vmotion_jsxDEV;
export const Fragment = globalThis.__vmotion_Fragment;
"#;

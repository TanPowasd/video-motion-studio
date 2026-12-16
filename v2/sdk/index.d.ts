/**
 * @vmotion/sdk v0.1.0-pre.1
 *
 * Strict TypeScript declarations for Vmotion v2:
 * - Code-First `video.tsx` authoring (embedded oxc + QuickJS-NG runtime, zero Node.js required)
 * - Binary immediate `<Canvas>` draw stream (100,000+ lines/particles/wires per frame)
 * - Retained JSX + Taffy layout + 3D / WGSL / PostFX / `<PythonLayer>` / `<WebLayer>`
 * - Unified declarative JSON/TSX schemas:
 *   1. `.vmotion.json` (`ProjectSpec`) — PV Motion Graphics & 2D/3D Hybrid
 *   2. `NleTimelineSpec` — AI PR/DaVinci Multi-Track NLE + Chroma Key / Mask / Curves / HSL / FCPXML / OTIO
 *   3. `MusicSongSpec` (`.vmmusic.json`) — AI FL Studio Patterns / Piano Roll / Synth / SF2 / Mixer / MIDI / Stems
 *   4. `Model3DSpec` (`.vm3d.json`) — AI Parametric + Smooth SDF Sculpt / Rig / Auto-Skin / 2-Bone IK / Morph -> `.glb` Blender
 */

// ============================================================================
// 1. Primitives, Time, Color, Math & Determinism
// ============================================================================

/** Exact rational frame rate (e.g. `{ num: 60, den: 1 }` or `{ num: 24000, den: 1001 }`). */
export interface Rational {
  readonly num: number;
  readonly den: number;
}

/**
 * Timestamp literal accepted across `<Section>`, `<Audio>`, and helpers:
 * - Seconds as a number (`12.5`)
 * - Timecode string (`"00:49.0"`, `"01:25.400"`, `"00:01:25:12"`, `"1.5s"`, `"90f"`, `"beat(32)"`)
 */
export type Timecode = number | string;

/** 2D vector `[x, y]`. */
export type Vec2 = readonly [number, number];

/** 3D vector `[x, y, z]`. */
export type Vec3 = readonly [number, number, number];

/** 4D vector `[x, y, z, w]`. */
export type Vec4 = readonly [number, number, number, number];

/** Column-major 4x4 transformation matrix. */
export type Mat4 = readonly [Vec4, Vec4, Vec4, Vec4];

/** Linear-light HDR RGBA color (RGB values > 1.0 emit HDR Bloom). */
export interface HdrColor {
  readonly r: number;
  readonly g: number;
  readonly b: number;
  readonly a: number;
}

/**
 * Color literal accepted by `.vmotion.json` (`ColorSpec`) and TSX props:
 * - sRGB hex string (`"#E11D48"`, `"#141620CC"`), automatically converted to linear light
 * - Linear HDR RGB tuple `[r, g, b]` (alpha = 1.0; values > 1.0 drive HDR Bloom)
 * - Linear HDR RGBA tuple `[r, g, b, a]`
 */
export type ColorSpec = string | Vec3 | Vec4;

/** Color value accepted by TSX components and Canvas2D helpers. */
export type ColorValue = ColorSpec | HdrColor;

/** Exact Rust serde blend modes for `.vmotion.json` and `DrawStream`. */
export type BlendMode = 'Alpha' | 'Additive' | 'Multiply' | 'Screen' | 'Difference';

/** Ergonomic blend mode accepted in TSX props (case-insensitive aliases supported). */
export type JsxBlendMode =
  | BlendMode
  | 'alpha'
  | 'additive'
  | 'multiply'
  | 'screen'
  | 'difference';

/** Built-in GPU linear-HDR transition styles matching `vmotion_core::TransitionKind`. */
export type TransitionKind =
  | 'CrossDissolve'
  | 'HdrFlash'
  | 'WhipPan'
  | 'ZoomPunch'
  | 'GlitchSplit'
  | 'DiagonalWipe';

/** Ergonomic transition name accepted in TSX props. */
export type JsxTransitionKind =
  | TransitionKind
  | 'cross_dissolve'
  | 'hdr_flash'
  | 'whip_pan'
  | 'zoom_punch'
  | 'glitch_split'
  | 'diagonal_wipe';

/** 3D solid mesh shading models matching `vmotion_core::MeshShadingMode`. */
export type MeshShadingMode =
  | 'Pbr'
  | 'ClayMatte'
  | 'CelToon'
  | 'UnlitEmissive'
  | 'TechBlueprint';

/** Named JSON easing curves matching `vmotion_project::EasingName`. */
export type EasingName =
  | 'hold'
  | 'linear'
  | 'ease_in_out_cubic'
  | 'ease_out_expo'
  | 'ease_in_expo'
  | 'back_out';

/** Easing function mapping normalized `t in [0, 1]` to eased value. */
export type EasingFn = (t: number) => number;

/** Named easing identifier or custom easing function for `ease.remap`. */
export type EasingLike =
  | EasingName
  | 'inCubic'
  | 'outCubic'
  | 'inOutCubic'
  | 'inExpo'
  | 'outExpo'
  | 'backOut'
  | 'inOutQuart'
  | 'outElastic'
  | 'smoothstep'
  | EasingFn;

/** Domain-separated deterministic PRNG (SplitMix64, safe for parallel and random-seek rendering). */
export interface SeededRandom {
  /** Next uniform float in `[0, 1)`. */
  (): number;
  /** Next uniform float in `[0, 1)`. */
  next(): number;
  /** Next unsigned 32-bit integer. */
  u32(): number;
  /** Uniform float in `[min, max)`. */
  range(min: number, max: number): number;
  /** Uniform integer in `[min, max]` inclusive. */
  int(min: number, max: number): number;
  /** Deterministic Box-Muller standard normal sample (mean 0, stddev 1). */
  gaussian(): number;
  /** Deterministic pick from a non-empty readonly array. */
  pick<T>(items: readonly T[]): T;
  /** Derive an independent deterministic substream for a named salt/index. */
  fork(salt: number | string): SeededRandom;
}

/** Options for `ease.remap`. */
export interface RemapOptions {
  /** Easing curve applied across each input segment (default `'linear'`). */
  readonly easing?: EasingLike;
  /** Clamp output to range bounds (default `true`). */
  readonly clamp?: boolean;
}

/** Options for deterministic analytic damped spring `ease.spring`. */
export interface SpringOptions {
  /** Starting value (default `0`). */
  readonly from?: number;
  /** Target value (default `1`). */
  readonly to?: number;
  /** Start delay in seconds (default `0`). */
  readonly start?: number;
  /** Oscillation frequency in rad/s (default `24`). */
  readonly frequency?: number;
  /** Exponential damping coefficient (default `8.5`). */
  readonly damping?: number;
  /** Optional physical stiffness alternative to `frequency`. */
  readonly stiffness?: number;
  /** Optional physical mass (default `1`). */
  readonly mass?: number;
}

/** Deterministic easing, interpolation, and spring math utilities. */
export interface EaseHelpers {
  readonly hold: EasingFn;
  readonly linear: EasingFn;
  readonly inCubic: EasingFn;
  readonly outCubic: EasingFn;
  readonly inOutCubic: EasingFn;
  readonly easeInOutCubic: EasingFn;
  readonly inExpo: EasingFn;
  readonly outExpo: EasingFn;
  readonly easeInExpo: EasingFn;
  readonly easeOutExpo: EasingFn;
  readonly backOut: EasingFn;
  readonly inOutQuart: EasingFn;
  readonly outElastic: EasingFn;
  /** Hermite smoothstep clamped to `[0, 1]`. */
  smoothstep(edge0: number, edge1: number, x: number): number;
  /** Exact CSS / After Effects cubic-Bezier easing (`x1, x2 in [0, 1]`). */
  cubicBezier(x1: number, y1: number, x2: number, y2: number): EasingFn;
  /** Clamp scalar `v` to `[min, max]`. */
  clamp(v: number, min: number, max: number): number;
  /** Linear interpolation `a + (b - a) * t`. */
  lerp(a: number, b: number, t: number): number;
  /** Piecewise range mapping with optional easing and clamping. */
  remap(
    value: number,
    inRange: readonly [number, number] | readonly number[],
    outRange: readonly [number, number] | readonly number[],
    options?: RemapOptions,
  ): number;
  /** Random-seekable closed-form damped spring evaluation. */
  spring(clockOrSeconds: Clock | number, options?: SpringOptions): number;
}

/** Global easing & interpolation helpers. */
export declare const ease: EaseHelpers;

/** Create a deterministic SplitMix64 PRNG seeded from `clock.seed` + optional salt. */
export declare function seedRandom(seed: number | string): SeededRandom;

/**
 * Convert a musical beat index into exact seconds.
 * When `bpm` is omitted inside a frame evaluation, uses the active `VideoConfig.bpm`.
 */
export declare function beat(index: number, bpm?: number, offsetSec?: number): number;

/** Compute a full `BeatState` from a `Clock` and optional tempo override. */
export declare function beatClock(
  clock: Clock,
  bpm?: number,
  offsetSec?: number,
  beatsPerBar?: number,
): BeatState;

/** Parse a `Timecode` literal (`"00:49.0"`, `"00:01:25:12"`, `"90f"`, `12.5`) into seconds. */
export declare function timecode(input: Timecode, fps?: number): number;

/** Format seconds into SMPTE timecode `HH:MM:SS:FF`. */
export declare function formatTimecode(seconds: number, fps?: number): string;

/** Construct a linear-light HDR color directly (RGB > 1.0 drives HDR Bloom). */
export declare function hdr(r: number, g: number, b: number, a?: number): HdrColor;

/** Parse sRGB `#RRGGBB` / `#RRGGBBAA` into linear light with optional HDR emission multiplier. */
export declare function hex(color: string, emission?: number): HdrColor;

/** Linearly interpolate two colors in linear HDR space. */
export declare function mixColor(a: ColorValue, b: ColorValue, t: number): HdrColor;

// ============================================================================
// 2. Video Configuration, Frame Clock, AudioFrame & PrepareContext
// ============================================================================

/** Studio-exposed tunable parameter definition (persisted in `.vmotion/overrides.json`). */
export type ParameterDef =
  | { readonly type: 'number'; readonly default: number; readonly min?: number; readonly max?: number; readonly step?: number; readonly label?: string }
  | { readonly type: 'boolean'; readonly default: boolean; readonly label?: string }
  | { readonly type: 'string'; readonly default: string; readonly label?: string }
  | { readonly type: 'color'; readonly default: ColorValue; readonly label?: string }
  | { readonly type: 'enum'; readonly default: string; readonly options: readonly string[]; readonly label?: string }
  | { readonly type: 'vec2'; readonly default: Vec2; readonly label?: string }
  | { readonly type: 'vec3'; readonly default: Vec3; readonly label?: string };

/** Configurable soft/hard runtime budgets (no arbitrary hard walls). */
export interface EngineBudgets {
  /** Preview frame soft-warning budget in ms (default `16.67`). */
  readonly previewFrameWarnMs?: number;
  /** Timeout for `prepare()` pre-simulation in ms (default `60000`). */
  readonly prepareTimeoutMs?: number;
  /** Per-frame timeout for `<PythonLayer>` / `<WebLayer>` in ms (default `15000`). */
  readonly escapeHatchTimeoutMs?: number;
  /** GPU texture pool budget in MB (default `1024`). */
  readonly vramBudgetMb?: number;
}

/** Exported `export const config: VideoConfig = { ... }` in Code-First `video.tsx`. */
export interface VideoConfig<P extends Record<string, ParameterDef> = Record<string, ParameterDef>> {
  /** Project display title. */
  readonly title?: string;
  /** Output width in pixels (must be even, `>= 64`, default `1920`). */
  readonly width: number;
  /** Output height in pixels (must be even, `>= 64`, default `1080`). */
  readonly height: number;
  /** Exact frame rate (`60` or `{ num: 24000, den: 1001 }`, default `60`). */
  readonly fps?: number | Rational;
  /** Total timeline duration in seconds or timecode string. */
  readonly duration: Timecode;
  /** Global deterministic PRNG seed (`determinism_max_diff == 0`). */
  readonly seed?: number;
  /** Primary musical tempo in BPM. */
  readonly bpm?: number;
  /** Beat 0 offset in seconds (default `0`). */
  readonly beatOffset?: number;
  /** Beats per musical bar (default `4`). */
  readonly beatsPerBar?: number;
  /** Default soundtrack path (`assets/song.flac`), `.vmmusic.json` path, or full `AudioSpec`. */
  readonly audio?: string | AudioSpec;
  /** Path to `.lrc` / `.srt` lyrics file or inline `.lrc` text. */
  readonly lyrics?: string;
  /** Default linear/hex clear color. */
  readonly background?: ColorValue;
  /** Tunable Studio Inspector parameters (merged with `.vmotion/overrides.json`). */
  readonly parameters?: P;
  /** Optional engine budget overrides. */
  readonly budgets?: EngineBudgets;
}

/** 7 perceptual frequency energy bands aggregated from the 128-bin log FFT spectrum (`0..1`). */
export interface AudioBands {
  readonly subBass: number;
  readonly bass: number;
  readonly lowMid: number;
  readonly mid: number;
  readonly highMid: number;
  readonly presence: number;
  readonly brilliance: number;
}

/** Exact beat-grid state derived from timeline clock and BPM (zero drift on seek). */
export interface BeatState {
  readonly bpm: number;
  /** Continuous beat position (`0.0, 0.25, 1.0, ...`). */
  readonly beat: number;
  /** Zero-based integer beat index. */
  readonly index: number;
  /** Fractional phase within current beat `[0, 1)`. */
  readonly phase: number;
  /** Zero-based musical bar index. */
  readonly bar: number;
  /** Zero-based beat within the current bar. */
  readonly beatInBar: number;
  /** Exponential beat-impact pulse (`1.0` at beat onset, decays smoothly). */
  readonly pulse: number;
  /** Spectral-flux transient onset intensity `[0, 1]`. */
  readonly onset: number;
}

/** Active timed lyric / subtitle snapshot at the current frame. */
export interface ActiveLyric {
  readonly text: string;
  readonly progress: number;
  readonly index: number;
  readonly nextText?: string | null;
  readonly currentWord?: string | null;
  readonly timeToNext?: number | null;
}

/** Per-channel note/gate telemetry emitted by `vmotion-music` (`MusicTriggerTrack`). */
export interface MusicChannelTrigger {
  readonly channelId: string;
  /** Instantaneous trigger impulse `[0, 1]`. */
  readonly gate: number;
  /** Triggered note velocity `[0, 1]`. */
  readonly velocity: number;
  /** Active MIDI note numbers currently sounding on this channel. */
  readonly activeNotes: readonly number[];
  /** Active fundamental frequency in Hz (`0` if silent). */
  readonly pitchHz: number;
  /** Smoothed channel amplitude envelope `[0, 1]`. */
  readonly envelope: number;
  /** Active sidechain ducking attenuation `[0, 1]`. */
  readonly sidechainDuck: number;
}

/** Cross-modal trigger bundle synchronizing `vmotion-music` notes/drums directly with visuals. */
export interface MusicTriggersFrame {
  /** Per-channel trigger telemetry keyed by `MusicChannelSpec.id`. */
  readonly channels: Readonly<Record<string, MusicChannelTrigger>>;
  /** Convenience kick drum gate `[0, 1]`. */
  readonly kick: number;
  /** Convenience snare/clap gate `[0, 1]`. */
  readonly snare: number;
  /** Convenience hi-hat gate `[0, 1]`. */
  readonly hat: number;
  /** Most recent active bass MIDI note, if any. */
  readonly bassNote: number | null;
  /** Most recent active lead MIDI note, if any. */
  readonly leadNote: number | null;
  /** Active chord symbol (e.g. `"Cmaj9"`), if authored via chord events. */
  readonly chordSymbol?: string | null;
  /** Global sidechain pump envelope `[0, 1]`. */
  readonly sidechain: number;
}

/** Complete per-frame audio telemetry exposed to TSX components, `<Canvas>`, and WGSL Storage Buffers. */
export interface AudioFrame {
  /** 128 log-spaced normalized FFT frequency bins (`24 Hz..18 kHz`) in `[0, 1]`. */
  readonly spectrum: Float32Array;
  /** 512 centered time-domain PCM waveform samples in `[-1, 1]`. */
  readonly waveform: Float32Array;
  /** Windowed RMS loudness `[0, 1]`. */
  readonly rms: number;
  /** Windowed peak amplitude `[0, 1]`. */
  readonly peak: number;
  /** Spectral-flux transient onset strength `[0, 1]`. */
  readonly onset: number;
  /** 7 perceptual frequency bands. */
  readonly bands: AudioBands;
  /** Beat-grid telemetry and beat pulse. */
  readonly beat: BeatState;
  /** Active lyric / subtitle cue from `.lrc` or `.srt` (or `null` when silent). */
  readonly lyrics: ActiveLyric | null;
  /** Exact note, drum-gate, and sidechain triggers from `<Music>` / `.vmmusic.json` (or `null`). */
  readonly musicTriggers: MusicTriggersFrame | null;
}

/** Immutable deterministic frame clock passed to every component and `<Canvas>` draw callback. */
export interface Clock {
  /** Local zero-based frame index (equals `globalFrame` outside `<Section>`). */
  readonly frame: number;
  /** Local duration in frames. */
  readonly durationFrames: number;
  /** Local duration in seconds. */
  readonly duration: number;
  /** Local elapsed seconds (`frame / fps`). */
  readonly seconds: number;
  /** Global timeline frame index. */
  readonly globalFrame: number;
  /** Global timeline timestamp in seconds. */
  readonly globalSeconds: number;
  /** Local normalized progress in `[0, 1]`. */
  readonly progress: number;
  /** Frames per second as float. */
  readonly fps: number;
  /** Exact rational frame rate. */
  readonly fpsRational: Rational;
  /** Frame width in pixels. */
  readonly width: number;
  /** Frame height in pixels. */
  readonly height: number;
  /** Viewport aspect ratio (`width / height`). */
  readonly aspect: number;
  /** Deterministic project seed. */
  readonly seed: number;
  /** Active `<Section id="...">` identifier, if inside a section. */
  readonly sectionId?: string;
  /** Per-frame audio FFT, waveform, bands, beat, lyrics, and music triggers. */
  readonly audio: AudioFrame;
}

/** Metadata returned by `PrepareContext.probeMedia`. */
export interface MediaProbeSummary {
  readonly path: string;
  readonly kind: 'video' | 'audio' | 'image' | 'gltf' | 'midi' | 'soundfont' | 'unknown';
  readonly width?: number;
  readonly height?: number;
  readonly fps?: number;
  readonly durationSec?: number;
  readonly sampleRate?: number;
  readonly channels?: number;
}

/**
 * Deterministic pre-simulation context passed to exported `prepare(ctx)`.
 * Results are content-hashed and cached under `.vmotion/cache/` for instant random seeking.
 */
export interface PrepareContext<P extends Record<string, unknown> = Record<string, unknown>> {
  readonly config: Readonly<VideoConfig>;
  readonly width: number;
  readonly height: number;
  readonly fps: number;
  readonly duration: number;
  readonly durationFrames: number;
  readonly seed: number;
  readonly params: Readonly<P>;
  readonly projectDir: string;
  readonly cacheDir: string;
  /** Create a deterministic PRNG seeded from project seed + optional salt. */
  rng(salt?: number | string): SeededRandom;
  /** Synchronously read a UTF-8 project asset file relative to `projectDir`. */
  readText(relativePath: string): string;
  /** Synchronously read a binary project asset file relative to `projectDir`. */
  readBytes(relativePath: string): Uint8Array;
  /** Zero-registration cached media metadata probe. */
  probeMedia(relativePath: string): MediaProbeSummary;
  /** Sample an SVG path `d` string into packed `[x0, y0, x1, y1, ...]` points for particle/hair physics. */
  sampleSvgPath(svgD: string, sampleCount: number): Float32Array;
  /** Report pre-simulation progress `[0, 1]` to CLI / Studio UI. */
  reportProgress(fraction: number, message?: string): void;
  /** `true` if Studio or CLI requested cancellation of a long pre-simulation. */
  readonly cancelled: boolean;
}

/** Resolved parameter map inferred from `VideoConfig.parameters`. */
export type InferParams<P extends Record<string, ParameterDef>> = {
  readonly [K in keyof P]: P[K]['default'];
};

/** Props passed to the root `export default function VideoRoot(props)` in `video.tsx`. */
export interface RootComponentProps<
  P extends Record<string, unknown> = Record<string, unknown>,
  S = unknown,
> {
  readonly clock: Clock;
  readonly audio: AudioFrame;
  readonly params: Readonly<P>;
  /** Output returned by `prepare(ctx)`, cached deterministically across frames. */
  readonly prepared: S;
}

/** Optional typed wrapper for single-file Code-First `video.tsx` authoring. */
export interface VideoModule<
  P extends Record<string, ParameterDef> = Record<string, ParameterDef>,
  S = undefined,
> {
  readonly config: VideoConfig<P>;
  readonly prepare?: (ctx: PrepareContext<InferParams<P>>) => S;
  readonly default: (props: RootComponentProps<InferParams<P>, S>) => VNode;
}

/** Identity helper providing full type inference for `config`, `prepare()`, and root component. */
export declare function defineVideo<
  P extends Record<string, ParameterDef> = Record<string, ParameterDef>,
  S = undefined,
>(module: VideoModule<P, S>): VideoModule<P, S>;

/** Read the active frame `Clock` inside any function component during evaluation. */
export declare function useClock(): Clock;

/** Read the active `AudioFrame` inside any function component during evaluation. */
export declare function useAudio(): AudioFrame;

// ============================================================================
// 3. Binary Immediate `<Canvas>` Context (`Canvas2DContext`, No Node Limit)
// ============================================================================

/** Stroke cap style. */
export type CanvasLineCap = 'butt' | 'round' | 'square';

/** Stroke join style. */
export type CanvasLineJoin = 'miter' | 'round' | 'bevel';

/** Bulk 2D polyline batch options (`drawPolylines`). */
export interface BulkPolylineOptions {
  /** Stroke width in pixels (default `1.5`). */
  readonly width?: number;
  /** Soft anti-aliasing / glow feather in pixels (default `0.75`). */
  readonly feather?: number;
  /** Start linear/hex color (`u = 0`). */
  readonly color?: ColorValue;
  /** Optional end linear/hex color (`u = 1`) for per-stroke gradient. */
  readonly endColor?: ColorValue;
  /** Compositing blend mode (default `'Alpha'`). */
  readonly blend?: JsxBlendMode;
  /** Close each polyline loop (default `false`). */
  readonly closed?: boolean;
  /**
   * Optional per-polyline vertex counts when packing multiple disjoint strokes
   * (e.g. 1,134 hair strands) into a single `Float32Array` of `[x, y, x, y, ...]`.
   */
  readonly lengths?: Uint32Array | readonly number[];
  /** Fixed vertices per polyline when all strokes share the same segment count. */
  readonly pointsPerLine?: number;
}

/** Bulk 3D instanced point-cloud options (`drawParticles3D`). */
export interface BulkParticles3DOptions {
  /** Compositing blend mode (default `'Additive'`). */
  readonly blend?: JsxBlendMode;
  /** Uniform fallback particle diameter in world units when using 3-float `[x, y, z]` stride. */
  readonly size?: number;
  /** Uniform fallback HDR color when using 3-float or 4-float stride. */
  readonly color?: ColorValue;
  /**
   * Float stride per particle in `data` (default `8`):
   * - `8`: `[x, y, z, size, r, g, b, a]` (zero-copy 32-byte `Particle3D`)
   * - `4`: `[x, y, z, size]`
   * - `3`: `[x, y, z]`
   */
  readonly stride?: 3 | 4 | 8;
}

/** Bulk 3D glowing wireframe edge options (`drawWires3D`). */
export interface BulkWires3DOptions {
  /** Compositing blend mode (default `'Additive'`). */
  readonly blend?: JsxBlendMode;
  /** Uniform fallback line width in screen pixels when using 6-float `[x0,y0,z0, x1,y1,z1]` stride. */
  readonly widthPx?: number;
  /** Uniform fallback AA/glow feather in pixels. */
  readonly featherPx?: number;
  /** Uniform fallback HDR color. */
  readonly color?: ColorValue;
  /**
   * Float stride per edge in `data` (default `12`):
   * - `12`: `[x0, y0, z0, widthPx, x1, y1, z1, featherPx, r, g, b, a]` (zero-copy 48-byte `WireEdge3D`)
   * - `6`: `[x0, y0, z0, x1, y1, z1]`
   */
  readonly stride?: 6 | 12;
}

/** Bulk radial ray-burst options (`drawRadialRays`). */
export interface RadialRaysOptions {
  /** Inner radius in pixels (default `0`). */
  readonly innerRadius?: number;
  /** Outer radius in pixels (default `600`). */
  readonly outerRadius?: number;
  /** Optional per-ray length multiplier array (e.g. `audio.spectrum`). */
  readonly weights?: Float32Array | readonly number[];
  /** Starting rotation angle in radians (default `0`). */
  readonly startAngle?: number;
  /** Total angular sweep in radians (default `Math.PI * 2`). */
  readonly sweepAngle?: number;
  /** Stroke width in pixels (default `1.5`). */
  readonly width?: number;
  /** Soft feather in pixels (default `1.0`). */
  readonly feather?: number;
  /** Inner color at `innerRadius`. */
  readonly color?: ColorValue;
  /** Outer color at `outerRadius`. */
  readonly endColor?: ColorValue;
  /** Blend mode (default `'Additive'`). */
  readonly blend?: JsxBlendMode;
}

/** Bulk cubic Bezier stroke options (`drawCubicBeziers`). */
export interface BulkCubicBezierOptions {
  readonly width?: number;
  readonly feather?: number;
  readonly tolerance?: number;
  readonly color?: ColorValue;
  readonly endColor?: ColorValue;
  readonly blend?: JsxBlendMode;
  readonly closed?: boolean;
}

/**
 * High-speed binary immediate-mode 2D/3D canvas context passed to `<Canvas draw={(ctx, clock, audio) => ...} />`.
 * Encodes directly into Vmotion's 4-byte-aligned `DrawStream` with zero JSON overhead and no 10,000-node ceiling.
 */
export interface Canvas2DContext {
  readonly width: number;
  readonly height: number;

  // State properties
  globalAlpha: number;
  blendMode: JsxBlendMode;
  fillStyle: ColorValue;
  strokeStyle: ColorValue;
  lineWidth: number;
  lineCap: CanvasLineCap;
  lineJoin: CanvasLineJoin;
  miterLimit: number;
  featherPx: number;

  // Transform stack
  save(): void;
  restore(): void;
  translate(x: number, y: number): void;
  rotate(angleRad: number): void;
  scale(sx: number, sy?: number): void;
  transform(a: number, b: number, c: number, d: number, e: number, f: number): void;
  setTransform(a: number, b: number, c: number, d: number, e: number, f: number): void;
  resetTransform(): void;
  setLineDash(segments: readonly number[]): void;

  // Standard 2D immediate drawing
  clear(color?: ColorValue): void;
  clearRect(x: number, y: number, w: number, h: number): void;
  fillRect(x: number, y: number, w: number, h: number): void;
  strokeRect(x: number, y: number, w: number, h: number): void;
  roundedRect(
    x: number,
    y: number,
    w: number,
    h: number,
    radii?: number | readonly [number, number, number, number],
  ): void;
  radialGlow(
    cx: number,
    cy: number,
    innerRadius: number,
    outerRadius: number,
    color: ColorValue,
    falloffPower?: number,
  ): void;

  // Path API
  beginPath(): void;
  closePath(): void;
  moveTo(x: number, y: number): void;
  lineTo(x: number, y: number): void;
  quadraticCurveTo(cpx: number, cpy: number, x: number, y: number): void;
  bezierCurveTo(cp1x: number, cp1y: number, cp2x: number, cp2y: number, x: number, y: number): void;
  arc(
    cx: number,
    cy: number,
    radius: number,
    startAngle: number,
    endAngle: number,
    counterclockwise?: boolean,
  ): void;
  arcTo(x1: number, y1: number, x2: number, y2: number, radius: number): void;
  ellipse(
    cx: number,
    cy: number,
    rx: number,
    ry: number,
    rotation?: number,
    startAngle?: number,
    endAngle?: number,
    counterclockwise?: boolean,
  ): void;
  rect(x: number, y: number, w: number, h: number): void;
  fill(fillRule?: 'nonzero' | 'evenodd'): void;
  stroke(): void;
  clip(fillRule?: 'nonzero' | 'evenodd'): void;

  // Text & Images
  font: string;
  textAlign: 'left' | 'center' | 'right';
  fillText(text: string, x: number, y: number, maxWidth?: number): void;
  strokeText(text: string, x: number, y: number, maxWidth?: number): void;
  drawImage(src: string, dx: number, dy: number, dw?: number, dh?: number): void;

  // High-speed bulk binary primitives (100,000+ elements per frame, zero-allocation replay)
  /** Emit one or thousands of 2D polylines from packed `[x0, y0, x1, y1, ...]` floats. */
  drawPolylines(points: Float32Array, options?: BulkPolylineOptions): void;
  /** Emit bulk 3D GPU instanced particles directly into `DrawStream::point_cloud_3d`. */
  drawParticles3D(data: Float32Array, options?: BulkParticles3DOptions): void;
  /** Emit bulk 3D screen-space anti-aliased glowing wireframes into `DrawStream::wireframe_3d`. */
  drawWires3D(data: Float32Array, options?: BulkWires3DOptions): void;
  /** Emit a radial burst of `count` glowing rays (supports `audio.spectrum` per-ray weights). */
  drawRadialRays(cx: number, cy: number, count: number, options?: RadialRaysOptions): void;
  /** Emit cubic Bezier chains (`1 + 3 * segments` points, C++20 adaptive tessellation). */
  drawCubicBeziers(controlPoints: Float32Array, options?: BulkCubicBezierOptions): void;
  /** Emit a precision `+` industrial crosshair mark. */
  drawCrosshair(cx: number, cy: number, armLen: number, thickness?: number, color?: ColorValue): void;
  /** Emit four corner targeting brackets `[  ]`. */
  drawBracketBox(
    x: number,
    y: number,
    w: number,
    h: number,
    arm?: number,
    thickness?: number,
    color?: ColorValue,
  ): void;
  /** Emit a Swiss-Tech `cols x rows` hairline architectural grid. */
  drawGrid(
    x: number,
    y: number,
    w: number,
    h: number,
    cols: number,
    rows: number,
    thickness?: number,
    color?: ColorValue,
  ): void;
}

// ============================================================================
// 4. Built-in GPU PostFX Pass Factories & Camera / Layout Types
// ============================================================================

/** DaVinci-style 3-way color correction matching `vmotion_core::ColorGrade3Way`. */
export interface ColorGrade3Way {
  readonly lift?: Vec3;
  readonly gamma?: Vec3;
  readonly gain?: Vec3;
  readonly contrast?: number;
  readonly saturation?: number;
  readonly temperature?: number;
  readonly tint?: number;
}

/** Iconic PV stylized GPU post-processing suite matching `vmotion_core::PvStylizeSettings`. */
export interface PvStylizeSettings {
  readonly quadtree_strength?: number;
  readonly quadtree_max_block_px?: number;
  readonly quadtree_edge_threshold?: number;
  readonly quadtree_grid_opacity?: number;
  readonly halftone_strength?: number;
  readonly halftone_cell_px?: number;
  readonly halftone_angle_rad?: number;
  readonly radial_blur_strength?: number;
  readonly radial_blur_center?: Vec2;
  readonly directional_blur_vec?: Vec2;
  readonly film_grain?: number;
  readonly halation_strength?: number;
}

/** Dual-filter Kawase HDR Bloom pass configuration. */
export interface HdrBloomPassOptions {
  readonly enabled?: boolean;
  readonly threshold?: number;
  readonly softKnee?: number;
  readonly intensity?: number;
  readonly mipLevels?: number;
}

/** Procedural horizon water reflection & animated ripple refraction pass configuration. */
export interface WaterReflectionPassOptions {
  readonly enabled?: boolean;
  readonly horizon?: number;
  readonly horizonY?: number;
  readonly rippleStrength?: number;
  readonly rippleFrequency?: number;
  readonly reflectivity?: number;
}

/** CRT scanlines / chromatic aberration / vignette pass options. */
export interface CrtScanlinesPassOptions {
  readonly opacity?: number;
  readonly chromaticAberrationPx?: number;
  readonly vignette?: number;
}

/** Discriminated GPU post-processing pass descriptor consumed by `<PostFX passes={[...]} />`. */
export type PostFxPassSpec =
  | ({ readonly kind: 'hdr_bloom' } & HdrBloomPassOptions)
  | ({ readonly kind: 'water_reflection' } & WaterReflectionPassOptions)
  | ({ readonly kind: 'crt_scanlines' } & CrtScanlinesPassOptions)
  | ({ readonly kind: 'pv_stylize' } & PvStylizeSettings)
  | ({ readonly kind: 'color_3way' } & ColorGrade3Way)
  | { readonly kind: 'lut_3d'; readonly src: string; readonly strength?: number }
  | { readonly kind: 'custom_wgsl'; readonly id?: string; readonly wgsl: string; readonly uniforms?: readonly Vec4[] };

/** Create an HDR Kawase Bloom pass for `<PostFX passes={[...]} />`. */
export declare function hdrBloom(options?: HdrBloomPassOptions): PostFxPassSpec;
/** Create a water reflection & ripple refraction pass for `<PostFX passes={[...]} />`. */
export declare function waterReflection(options?: WaterReflectionPassOptions): PostFxPassSpec;
/** Create a CRT scanlines pass for `<PostFX passes={[...]} />`. */
export declare function crtScanlines(options?: CrtScanlinesPassOptions): PostFxPassSpec;
/** Create a PV stylized post-processing pass (quadtree/halftone/radial blur/grain/halation). */
export declare function pvStylize(options?: PvStylizeSettings): PostFxPassSpec;
/** Create a 3-way color grading pass. */
export declare function colorGrade3Way(options?: ColorGrade3Way): PostFxPassSpec;
/** Create a 3D `.cube` LUT pass (accepts path or `"builtin:cyber_teal_orange"`). */
export declare function lut3d(src: string, strength?: number): PostFxPassSpec;

/** Perspective 3D camera specification for `<Scene3D>`. */
export interface Camera3DSpec {
  readonly eye: Vec3;
  readonly target?: Vec3;
  readonly up?: Vec3;
  readonly fovYDeg?: number;
  readonly near?: number;
  readonly far?: number;
  readonly rollRad?: number;
  readonly dofAperture?: number;
  readonly focusDistance?: number;
  readonly springShake?: number;
}

/** Native Taffy Flex/Grid + 2.5D styling for retained JSX nodes. */
export interface LayoutStyle {
  readonly display?: 'flex' | 'grid' | 'none';
  readonly position?: 'relative' | 'absolute';
  readonly flexDirection?: 'row' | 'row-reverse' | 'column' | 'column-reverse';
  readonly flexWrap?: 'nowrap' | 'wrap' | 'wrap-reverse';
  readonly justifyContent?: 'flex-start' | 'flex-end' | 'center' | 'space-between' | 'space-around' | 'space-evenly';
  readonly alignItems?: 'flex-start' | 'flex-end' | 'center' | 'stretch' | 'baseline';
  readonly alignSelf?: 'auto' | 'flex-start' | 'flex-end' | 'center' | 'stretch';
  readonly flexGrow?: number;
  readonly flexShrink?: number;
  readonly flexBasis?: number | string;
  readonly gap?: number | string;
  readonly rowGap?: number | string;
  readonly columnGap?: number | string;
  readonly gridTemplateColumns?: string;
  readonly gridTemplateRows?: string;
  readonly gridColumn?: string;
  readonly gridRow?: string;
  readonly width?: number | string;
  readonly height?: number | string;
  readonly minWidth?: number | string;
  readonly minHeight?: number | string;
  readonly maxWidth?: number | string;
  readonly maxHeight?: number | string;
  readonly aspectRatio?: number;
  readonly top?: number | string;
  readonly right?: number | string;
  readonly bottom?: number | string;
  readonly left?: number | string;
  readonly padding?: number | string;
  readonly paddingTop?: number | string;
  readonly paddingRight?: number | string;
  readonly paddingBottom?: number | string;
  readonly paddingLeft?: number | string;
  readonly margin?: number | string;
  readonly marginTop?: number | string;
  readonly marginRight?: number | string;
  readonly marginBottom?: number | string;
  readonly marginLeft?: number | string;
  readonly background?: ColorValue;
  readonly borderRadius?: number | readonly [number, number, number, number];
  readonly borderColor?: ColorValue;
  readonly borderWidth?: number;
  readonly opacity?: number;
  readonly clipPath?: string;
  readonly perspective?: number;
  readonly rotateX?: number;
  readonly rotateY?: number;
  readonly rotateZ?: number;
  readonly zIndex?: number;
}

// ============================================================================
// 5. Declarative `.vmotion.json` Project Schema (1:1 with `schema.rs` v2)
// ============================================================================

/** Single scalar keyframe entry inside `AnimScalar`. */
export interface ScalarKey {
  /** Time in seconds relative to owning layer's `start_sec`. */
  readonly t: number;
  /** Value at time `t`. */
  readonly v: number;
  /** Outgoing easing curve toward the next keyframe. */
  readonly ease?: EasingName;
}

/**
 * Animatable scalar parameter in `.vmotion.json`:
 * - Plain constant number (`42.0`)
 * - Keyframed curve (`{ keys: [...] }`)
 * - Audio/time-reactive formula (`{ base, ramp, sin_amp, sin_freq, beat, bass, mid }`)
 */
export type AnimScalar =
  | number
  | { readonly keys: readonly ScalarKey[] }
  | {
      readonly base?: number;
      readonly ramp?: number;
      readonly sin_amp?: number;
      readonly sin_freq?: number;
      readonly sin_phase?: number;
      readonly beat?: number;
      readonly bass?: number;
      readonly mid?: number;
    };

/** Animatable 3D vector `[x, y, z]` of `AnimScalar` values. */
export type AnimVec3 = readonly [AnimScalar, AnimScalar, AnimScalar];

/** Placed external audio clip on the project audio mixer. */
export interface AudioClipSpec {
  readonly path: string;
  readonly timeline_start_sec?: number;
  readonly source_in_sec?: number;
  readonly duration_sec?: number;
  readonly gain_db?: number;
  readonly fade_in_sec?: number;
  readonly fade_out_sec?: number;
  readonly is_voiceover?: boolean;
}

/** Multi-track audio, loudness mastering, beat clock & lyrics specification. */
export interface AudioSpec {
  readonly bpm?: number;
  readonly beat_offset_sec?: number;
  readonly synth_cyber_pv?: boolean;
  readonly clips?: readonly AudioClipSpec[];
  readonly voiceover_duck_db?: number;
  readonly target_lufs?: number | null;
  readonly lyrics_lrc?: string | null;
  readonly lyrics_file?: string | null;
}

/** Named asset registry resolved relative to `.vmotion.json`. */
export interface AssetsSpec {
  readonly videos?: Readonly<Record<string, string>>;
  readonly images?: Readonly<Record<string, string>>;
  readonly models?: Readonly<Record<string, string>>;
  readonly luts?: Readonly<Record<string, string>>;
  readonly hdris?: Readonly<Record<string, string>>;
  readonly fonts?: readonly string[];
}

/** Supported built-in procedural 3D meshes and external glTF imports. */
export type MeshGeneratorSpec =
  | {
      readonly kind: 'displaced_crater_terrain';
      readonly size_x: number;
      readonly size_z: number;
      readonly grid_n: number;
      readonly height_scale: number;
      readonly crater_radius: number;
      readonly crater_depth: number;
      readonly seed: number;
    }
  | { readonly kind: 'beveled_monolith'; readonly half: Vec3; readonly bevel: number }
  | { readonly kind: 'containment_canister'; readonly radius: number; readonly height: number; readonly segs: number }
  | { readonly kind: 'spline_piano_ribbon'; readonly key_count: number; readonly radius: number; readonly arc_rad: number; readonly rise_y: number }
  | { readonly kind: 'plane_xz'; readonly size_x: number; readonly size_z: number }
  | { readonly kind: 'box'; readonly half: Vec3 }
  | { readonly kind: 'uv_sphere'; readonly radius: number; readonly rings: number; readonly segs: number }
  | { readonly kind: 'torus'; readonly major: number; readonly minor: number; readonly major_segs: number; readonly minor_segs: number }
  | { readonly kind: 'crystal_octahedron'; readonly radius: number; readonly height: number }
  | {
      readonly kind: 'gothic_arch';
      readonly span: number;
      readonly pier_height: number;
      readonly apex_height: number;
      readonly thickness: number;
      readonly depth: number;
      readonly segs: number;
    }
  | { readonly kind: 'triangular_prism'; readonly radius: number; readonly height: number }
  | { readonly kind: 'cut_diamond'; readonly radius: number; readonly facets: number }
  | { readonly kind: 'glass_chalice'; readonly scale: number; readonly segs: number }
  | { readonly kind: 'glass_lens'; readonly radius: number; readonly thickness: number; readonly segs: number }
  | { readonly kind: 'geodesic_icosahedron'; readonly radius: number; readonly subdivisions?: number }
  | { readonly kind: 'gyro_astrolabe'; readonly outer_radius: number; readonly ring_thickness: number; readonly rings?: number }
  | { readonly kind: 'stepped_monolith'; readonly half: Vec3; readonly steps?: number }
  | { readonly kind: 'gltf_ref'; readonly model_id: string; readonly mesh_index?: number };

/** Declarative procedural or glTF 3D mesh asset. */
export type MeshAssetSpec = { readonly id: number } & MeshGeneratorSpec;

/** Automatic beat-peak montage specification. */
export interface AutoBeatCutSpec {
  readonly video_ids: readonly string[];
  readonly min_gap_sec?: number;
  readonly threshold?: number;
  readonly transition_duration?: number;
}

/** Explicit NLE video clip specification inside `video_montage`. */
export interface EditClipSpec {
  readonly video_id: string;
  readonly timeline_start: number;
  readonly timeline_duration: number;
  readonly source_in?: number;
  readonly speed_knots?: readonly Vec2[];
  readonly transition_in?: TransitionKind | null;
  readonly transition_duration?: number;
}

/** Material definition for `raster_3d`. */
export interface RasterMaterialSpec {
  readonly shading?: MeshShadingMode;
  readonly base_color?: ColorSpec;
  readonly emissive_strength?: number;
  readonly roughness?: number;
  readonly metallic?: number;
  readonly rim_strength?: number;
  readonly wireframe_overlay?: number;
  readonly wireframe_color?: ColorSpec;
}

/** Single 3D object instance in `raster_3d`. */
export interface RasterInstanceSpec {
  readonly mesh_id: number;
  readonly material_index?: number;
  readonly position?: AnimVec3;
  readonly rotation?: AnimVec3;
  readonly scale?: AnimVec3;
  readonly matte_breakout?: boolean;
  readonly wireframe_box?: ColorSpec | null;
  readonly anchor_tag?: string | null;
}

/** Directional or point light for `raster_3d` and `Model3DSpec`. */
export interface LightSpec {
  readonly vector: Vec3;
  readonly color?: ColorSpec;
  readonly intensity?: number;
  readonly is_point?: boolean;
}

/** Ray-trace material specification for DXR 1.1 `ray_trace_3d`. */
export interface RtMaterialSpec {
  readonly preset: 'diffuse' | 'metal' | 'glass' | 'prism_glass' | 'diamond' | 'frosted_glass' | 'emissive' | string;
  readonly color?: ColorSpec;
  readonly roughness?: number;
  readonly ior?: number;
  readonly strength?: number;
}

/** Ray-trace object instance. */
export interface RtInstanceSpec {
  readonly mesh_id: number;
  readonly material_index?: number;
  readonly position?: AnimVec3;
  readonly rotation?: AnimVec3;
  readonly scale?: AnimVec3;
}

/** Precision 2D vector / editorial HUD shapes inside `vector_2d`. */
export type Vector2DShapeSpec =
  | {
      readonly shape: 'rounded_rect';
      readonly x: AnimScalar;
      readonly y: AnimScalar;
      readonly width: AnimScalar;
      readonly height: AnimScalar;
      readonly radius?: number;
      readonly fill?: ColorSpec;
      readonly stroke?: ColorSpec | null;
      readonly stroke_width?: number;
      readonly blend?: BlendMode;
    }
  | {
      readonly shape: 'radial_glow';
      readonly cx: AnimScalar;
      readonly cy: AnimScalar;
      readonly inner_radius: AnimScalar;
      readonly outer_radius: AnimScalar;
      readonly falloff_power?: number;
      readonly color?: ColorSpec;
    }
  | {
      readonly shape: 'grid';
      readonly x: number;
      readonly y: number;
      readonly width: number;
      readonly height: number;
      readonly cols: number;
      readonly rows: number;
      readonly color?: ColorSpec;
    }
  | { readonly shape: 'crosshair'; readonly cx: AnimScalar; readonly cy: AnimScalar; readonly arm_len: number; readonly color?: ColorSpec }
  | {
      readonly shape: 'bracket_box';
      readonly x: AnimScalar;
      readonly y: AnimScalar;
      readonly width: AnimScalar;
      readonly height: AnimScalar;
      readonly arm: number;
      readonly color?: ColorSpec;
    }
  | {
      readonly shape: 'audio_waveform';
      readonly x: number;
      readonly y: number;
      readonly width: number;
      readonly amplitude: number;
      readonly thickness?: number;
      readonly start_color?: ColorSpec;
      readonly end_color?: ColorSpec;
    }
  | { readonly shape: 'timeline_bar'; readonly x: number; readonly y: number; readonly width: number; readonly height: number; readonly accent?: ColorSpec }
  | {
      readonly shape: 'print_crop_frame';
      readonly margin_x?: number;
      readonly margin_y?: number;
      readonly paper_color?: ColorSpec;
      readonly ink_color?: ColorSpec;
      readonly swatches?: readonly ColorSpec[];
    }
  | {
      readonly shape: 'ruler_ticks';
      readonly x: number;
      readonly y: number;
      readonly length: number;
      readonly ticks: number;
      readonly major_every?: number;
      readonly tick_size?: number;
      readonly vertical?: boolean;
      readonly color?: ColorSpec;
    }
  | { readonly shape: 'registration_mark'; readonly cx: AnimScalar; readonly cy: AnimScalar; readonly radius?: number; readonly color?: ColorSpec }
  | {
      readonly shape: 'barcode';
      readonly x: AnimScalar;
      readonly y: AnimScalar;
      readonly width: number;
      readonly height: number;
      readonly seed?: number;
      readonly color?: ColorSpec;
    };

/** Supported analytic GPU SDF 2D shape primitives. */
export type Shape2DPrimitive =
  | 'rounded_rect'
  | 'circle'
  | 'ring'
  | 'arc'
  | 'polygon'
  | 'star'
  | 'swiss_sparkle'
  | 'cross'
  | 'capsule'
  | 'chevron';

/** Declarative infinite-resolution analytic GPU SDF 2D shape (`shape_2d`). */
export interface Shape2DSpec {
  readonly shape: Shape2DPrimitive;
  readonly cx?: AnimScalar;
  readonly cy?: AnimScalar;
  readonly width?: AnimScalar;
  readonly height?: AnimScalar;
  readonly rotation_rad?: AnimScalar;
  readonly skew_x?: AnimScalar;
  readonly corner_radius?: AnimScalar;
  readonly stroke_width?: AnimScalar;
  readonly param0?: AnimScalar;
  readonly param1?: AnimScalar;
  readonly param2?: AnimScalar;
  readonly fill_start?: ColorSpec;
  readonly fill_end?: ColorSpec | null;
  readonly gradient_mode?: 'solid' | 'linear' | 'radial' | null;
  readonly gradient_angle_rad?: AnimScalar;
  readonly stroke_color?: ColorSpec | null;
  readonly clip_rect?: Vec4 | null;
  readonly blend?: BlendMode;
}

/** Declarative procedural 2D shape repeater (`repeater_2d`). */
export interface Repeater2DSpec {
  readonly mode: 'linear' | 'radial' | 'grid';
  readonly template: Shape2DSpec;
  readonly count?: number;
  readonly cols?: number;
  readonly rows?: number;
  readonly center_x?: AnimScalar;
  readonly center_y?: AnimScalar;
  readonly radius?: AnimScalar;
  readonly start_angle_rad?: AnimScalar;
  readonly sweep_angle_rad?: AnimScalar;
  readonly align_tangent?: boolean;
  readonly delta_x?: AnimScalar;
  readonly delta_y?: AnimScalar;
  readonly delta_rot?: AnimScalar;
  readonly scale_step?: AnimScalar;
  readonly end_color?: ColorSpec | null;
}

/** Declarative SVG `d` vector path (`path_2d`) with C++20 concave fill & animated Trim Paths. */
export interface Path2DSpec {
  readonly svg_d: string;
  readonly offset_x?: AnimScalar;
  readonly offset_y?: AnimScalar;
  readonly rotation_rad?: AnimScalar;
  readonly scale_x?: AnimScalar;
  readonly scale_y?: AnimScalar;
  readonly fill_start?: ColorSpec | null;
  readonly fill_end?: ColorSpec | null;
  readonly gradient_angle_rad?: AnimScalar;
  readonly stroke_width?: AnimScalar;
  readonly stroke_start?: ColorSpec | null;
  readonly stroke_end?: ColorSpec | null;
  readonly trim_start?: AnimScalar;
  readonly trim_end?: AnimScalar;
  readonly trim_offset?: AnimScalar;
  readonly blend?: BlendMode;
}

/** Declarative parametric mathematical curve (`math_curve_2d`). */
export interface MathCurve2DSpec {
  readonly curve: 'sine_wave' | 'lissajous' | 'rose_curve' | 'heart_curve' | 'spiral';
  readonly cx?: AnimScalar;
  readonly cy?: AnimScalar;
  readonly size_x?: AnimScalar;
  readonly size_y?: AnimScalar;
  readonly param0?: AnimScalar;
  readonly param1?: AnimScalar;
  readonly phase_rad?: AnimScalar;
  readonly samples?: number;
  readonly width_px?: AnimScalar;
  readonly start_color?: ColorSpec;
  readonly end_color?: ColorSpec | null;
  readonly trim_start?: AnimScalar;
  readonly trim_end?: AnimScalar;
  readonly trim_offset?: AnimScalar;
  readonly show_tangent_dot?: boolean;
  readonly dot_color?: ColorSpec | null;
  readonly blend?: BlendMode;
}

/** Editorial & kinetic typography controls flattened onto `text_2d`. */
export interface EditorialTypoSpec {
  readonly italic?: boolean;
  readonly letter_spacing?: AnimScalar;
  readonly vertical?: boolean;
  readonly rotation_rad?: AnimScalar;
  readonly skew_x?: AnimScalar;
  readonly rule_style?: 'underline' | 'overline' | 'strike' | 'flanking' | 'box' | 'stamp' | null;
  readonly shadow?: boolean;
  readonly glow_radius?: number;
  readonly slide_px?: number;
  readonly tracking_spread?: number;
  readonly outline_px?: number;
}

/** Text-as-Mask silhouette definition inside `MatteGroup2DSpec`. */
export interface MatteTextSpec {
  readonly text: string;
  readonly x?: AnimScalar;
  readonly y?: AnimScalar;
  readonly width: number;
  readonly height: number;
  readonly font_size?: number;
  readonly family?: string;
  readonly weight?: number;
  readonly align?: 'left' | 'center' | 'right';
  readonly italic?: boolean;
  readonly letter_spacing?: AnimScalar;
  readonly vertical?: boolean;
  readonly rotation_rad?: AnimScalar;
  readonly skew_x?: AnimScalar;
}

/** Sub-pixel anti-aliased 2D Track Matte Group (`matte_group_2d`). */
export interface MatteGroup2DSpec {
  readonly invert?: boolean;
  readonly matte_shapes?: readonly Shape2DSpec[];
  readonly matte_texts?: readonly MatteTextSpec[];
  readonly content_shapes?: readonly Shape2DSpec[];
  readonly content_repeaters?: readonly Repeater2DSpec[];
  readonly content_image_id?: string | null;
  readonly content_image_rect?: Vec4 | null;
}

/** 3D procedural array & radial voxel burst generator (`raster_repeater_3d`). */
export interface RasterRepeater3DSpec {
  readonly mode: 'radial' | 'burst' | 'grid' | 'spiral';
  readonly mesh_id: number;
  readonly material: RasterMaterialSpec;
  readonly accent_material?: RasterMaterialSpec | null;
  readonly accent_every?: number;
  readonly count?: number;
  readonly cols?: number;
  readonly rows?: number;
  readonly center?: AnimVec3;
  readonly radius?: AnimScalar;
  readonly secondary?: AnimScalar;
  readonly angle_rad?: AnimScalar;
  readonly item_scale?: AnimVec3;
  readonly seed?: number;
  readonly lights?: readonly LightSpec[];
  readonly ambient_sky?: Vec3 | null;
  readonly ambient_ground?: Vec3 | null;
  readonly matte_breakout?: boolean;
  readonly accent_wireframe_box?: ColorSpec | null;
}

/** Composable `.vmotion.json` track/layer payload union. */
export type LayerKindSpec =
  | {
      readonly type: 'video_montage';
      readonly auto_beat_cut?: AutoBeatCutSpec | null;
      readonly clips?: readonly EditClipSpec[];
      readonly beat_zoom?: number;
    }
  | {
      readonly type: 'camera';
      readonly eye: AnimVec3;
      readonly target?: AnimVec3;
      readonly fov_y_deg?: AnimScalar;
      readonly roll_rad?: AnimScalar;
      readonly dof_aperture?: AnimScalar;
      readonly spring_shake?: number;
    }
  | {
      readonly type: 'raster_3d';
      readonly materials: readonly RasterMaterialSpec[];
      readonly instances: readonly RasterInstanceSpec[];
      readonly lights?: readonly LightSpec[];
      readonly ambient_sky?: Vec3 | null;
      readonly ambient_ground?: Vec3 | null;
      readonly fog_density?: number;
      readonly fog_color?: Vec3;
      readonly fog_start?: number;
    }
  | ({ readonly type: 'raster_repeater_3d' } & RasterRepeater3DSpec)
  | {
      readonly type: 'ray_trace_3d';
      readonly spp?: number;
      readonly max_bounces?: number;
      readonly denoise?: 'atrous' | 'svgf' | 'off';
      readonly hdri_id?: string | null;
      readonly volumetric_density?: number;
      readonly materials: readonly RtMaterialSpec[];
      readonly instances: readonly RtInstanceSpec[];
    }
  | {
      readonly type: 'glass_panel';
      readonly cx: AnimScalar;
      readonly cy: AnimScalar;
      readonly track_world_pos?: AnimVec3 | null;
      readonly width: AnimScalar;
      readonly height: AnimScalar;
      readonly corner_radius?: number;
      readonly rotation_rad?: AnimScalar;
      readonly blur_radius_px?: number;
      readonly refraction_px?: number;
      readonly tint?: ColorSpec;
      readonly border_color?: ColorSpec;
      readonly border_width?: number;
    }
  | ({ readonly type: 'vector_2d' } & Vector2DShapeSpec)
  | ({ readonly type: 'shape_2d' } & Shape2DSpec)
  | ({ readonly type: 'repeater_2d' } & Repeater2DSpec)
  | ({ readonly type: 'path_2d' } & Path2DSpec)
  | ({ readonly type: 'math_curve_2d' } & MathCurve2DSpec)
  | ({ readonly type: 'matte_group_2d' } & MatteGroup2DSpec)
  | {
      readonly type: 'image_2d';
      readonly image_id: string;
      readonly x: AnimScalar;
      readonly y: AnimScalar;
      readonly width: AnimScalar;
      readonly height: AnimScalar;
      readonly radius?: number;
      readonly tint?: ColorSpec;
      readonly layer?: number;
      readonly blend?: BlendMode;
    }
  | ({
      readonly type: 'text_2d';
      readonly text: string;
      readonly x: AnimScalar;
      readonly y: AnimScalar;
      readonly width: number;
      readonly height: number;
      readonly font_size?: number;
      readonly family?: string;
      readonly weight?: number;
      readonly align?: 'left' | 'center' | 'right';
      readonly mode?: 'standard' | 'outlined' | 'redaction_wipe' | 'karaoke' | 'stagger_reveal' | 'cipher_reveal' | 'stamp';
      readonly color?: ColorSpec;
      readonly accent_color?: ColorSpec | null;
      readonly inner_fill?: ColorSpec | null;
      readonly progress?: AnimScalar | null;
      readonly blend?: BlendMode;
    } & EditorialTypoSpec)
  | {
      readonly type: 'custom_wgsl';
      readonly shader_id: string;
      readonly wgsl_source: string;
      readonly uniforms?: readonly (readonly [AnimScalar, AnimScalar, AnimScalar, AnimScalar])[];
    }
  | {
      readonly type: 'post_fx';
      readonly clear_color?: ColorSpec | null;
      readonly pv_stylize?: PvStylizeSettings | null;
      readonly bloom_intensity?: AnimScalar | null;
      readonly bloom_threshold?: number | null;
      readonly exposure?: AnimScalar | null;
      readonly vignette?: number | null;
      readonly chromatic_aberration_px?: AnimScalar | null;
      readonly scanlines?: number | null;
      readonly color_3way?: ColorGrade3Way | null;
      readonly lut_id?: string | null;
      readonly lut_strength?: number;
    };

/** Single active timeline track / layer item in `.vmotion.json`. */
export type LayerItemSpec = {
  readonly id: string;
  readonly start_sec?: number;
  readonly end_sec?: number;
  readonly enabled?: boolean;
} & LayerKindSpec;

/** Top-level `.vmotion.json` declarative project IR (Schema v2). */
export interface ProjectSpec {
  readonly version?: 2;
  readonly title?: string;
  readonly width?: number;
  readonly height?: number;
  readonly fps_num?: number;
  readonly fps_den?: number;
  readonly duration_sec?: number;
  readonly seed?: number;
  readonly audio?: AudioSpec;
  readonly assets?: AssetsSpec;
  readonly meshes?: readonly MeshAssetSpec[];
  readonly tracks?: readonly LayerItemSpec[];
}

/** Atomic edit patches accepted by `project_edit` MCP tool & CLI. */
export type ProjectPatch =
  | {
      readonly op: 'set_meta';
      readonly title?: string;
      readonly width?: number;
      readonly height?: number;
      readonly duration_sec?: number;
      readonly bpm?: number;
      readonly lyrics_lrc?: string;
    }
  | { readonly op: 'upsert_mesh'; readonly mesh: MeshAssetSpec }
  | { readonly op: 'upsert_layer'; readonly layer: LayerItemSpec }
  | { readonly op: 'update_layer_timing'; readonly id: string; readonly start_sec?: number; readonly end_sec?: number; readonly enabled?: boolean }
  | { readonly op: 'remove_layer'; readonly id: string }
  | { readonly op: 'set_video_asset'; readonly id: string; readonly path: string }
  | { readonly op: 'set_image_asset'; readonly id: string; readonly path: string }
  | { readonly op: 'set_lut_asset'; readonly id: string; readonly path: string }
  | { readonly op: 'set_override'; readonly node_id: string; readonly props: Readonly<Record<string, unknown>> }
  | { readonly op: 'nle_op'; readonly edit: NleEditOp };

// ============================================================================
// 6. AI NLE Editing Schema (`NleTimelineSpec` — PR / DaVinci + FCPXML / OTIO)
// ============================================================================

/** GPU Chroma Key settings with spill suppression and edge choke (`nle_composite.wgsl`). */
export interface NleChromaKeySpec {
  readonly enabled?: boolean;
  /** Key color in hex or linear RGB (e.g. `"#00B140"` green screen, `"#0047BB"` blue screen). */
  readonly key_color: ColorSpec;
  /** Chroma distance similarity threshold (`0.0..1.0`, typical `0.28..0.42`). */
  readonly similarity?: number;
  /** Edge feather/smoothness width (`0.0..0.5`, typical `0.06..0.15`). */
  readonly smoothness?: number;
  /** Green/blue spill suppression strength (`0.0..1.0`). */
  readonly spill_suppress?: number;
  /** Alpha matte edge choke (`-1.0` expand .. `+1.0` shrink). */
  readonly edge_choke?: number;
}

/** Keyframeable GPU vector mask (Rectangle / Ellipse / Polygon SDF + feather + invert). */
export interface NleVectorMaskSpec {
  readonly enabled?: boolean;
  readonly shape: 'rect' | 'ellipse' | 'polygon';
  /** Normalized `[cx, cy]` in `[0, 1]` (used by `rect` and `ellipse`). */
  readonly center?: readonly [AnimScalar, AnimScalar];
  /** Normalized `[width, height]` in `[0, 1]` (used by `rect` and `ellipse`). */
  readonly size?: readonly [AnimScalar, AnimScalar];
  /** Uniform corner rounding for `rect` in normalized units. */
  readonly corner_radius?: AnimScalar;
  /** Rotation in radians. */
  readonly rotation_rad?: AnimScalar;
  /** Normalized polygon vertices `[[x, y], ...]` (used when `shape === 'polygon'`). */
  readonly points?: readonly Vec2[];
  /** Soft edge feather in normalized UV units (`0.0..0.25`). */
  readonly feather?: AnimScalar;
  /** Invert matte region (`true` punches hole). */
  readonly invert?: boolean;
}

/** Track matte binding referencing another video track's alpha or luminance. */
export interface NleTrackMatteSpec {
  readonly source_track_id: string;
  readonly mode: 'alpha' | 'alpha_inverted' | 'luma' | 'luma_inverted';
}

/** 256-point or control-point RGB & Luma curve grading specification. */
export interface NleCurveSpec {
  /** Master luma control points `[[x, y], ...]` in `[0, 1]` (evaluated to 256-entry GPU LUT). */
  readonly luma?: readonly Vec2[];
  readonly red?: readonly Vec2[];
  readonly green?: readonly Vec2[];
  readonly blue?: readonly Vec2[];
}

/** DaVinci-style HSL Qualifier for targeted secondary color adjustments (e.g. skin tones / sky). */
export interface NleHslQualifierSpec {
  readonly enabled?: boolean;
  /** Target center hue in degrees `[0, 360)`. */
  readonly hue_center_deg: number;
  /** Hue passband half-width in degrees (`1..180`). */
  readonly hue_width_deg?: number;
  /** Hue transition softness in degrees. */
  readonly hue_softness_deg?: number;
  /** Minimum & maximum saturation `[min, max]` in `[0, 1]`. */
  readonly sat_range?: Vec2;
  /** Minimum & maximum luminance `[min, max]` in `[0, 1]`. */
  readonly luma_range?: Vec2;
  /** Secondary adjustment inside qualified mask: hue shift (deg), saturation mult, gain mult. */
  readonly shift_hue_deg?: number;
  readonly scale_saturation?: number;
  readonly scale_luma?: number;
}

/** Complete DaVinci-grade per-clip or adjustment-layer color pipeline. */
export interface NleColorGradeSpec {
  readonly color_3way?: ColorGrade3Way;
  readonly curves?: NleCurveSpec;
  readonly hsl_qualifier?: NleHslQualifierSpec;
  /** Path to `.cube` 3D LUT or `"builtin:cyber_teal_orange"`. */
  readonly lut?: string | null;
  readonly lut_strength?: number;
}

/** Keyframeable 2D transform & crop for NLE clips. */
export interface NleTransformSpec {
  readonly x?: AnimScalar;
  readonly y?: AnimScalar;
  readonly scale_x?: AnimScalar;
  readonly scale_y?: AnimScalar;
  readonly rotation_rad?: AnimScalar;
  readonly anchor_x?: number;
  readonly anchor_y?: number;
  readonly opacity?: AnimScalar;
  /** Normalized crop insets `[left, top, right, bottom]` in `[0, 1]`. */
  readonly crop?: Vec4;
}

/** Single video, audio, or adjustment clip on an NLE track. */
export interface NleClipSpec {
  readonly id: string;
  /** Media file path, `compound:<id>`, or `"adjustment"` for adjustment layers. */
  readonly source: string;
  readonly timeline_start: number;
  readonly timeline_duration: number;
  readonly source_in?: number;
  readonly source_out?: number;
  /** Velocity speed-ramp knots `[[local_sec, rate], ...]`. */
  readonly speed_ramp?: readonly Vec2[];
  readonly transform?: NleTransformSpec;
  readonly blend?: BlendMode;
  readonly transition_in?: { readonly kind: TransitionKind; readonly duration_sec: number } | null;
  readonly chroma_key?: NleChromaKeySpec | null;
  readonly mask?: NleVectorMaskSpec | null;
  readonly track_matte?: NleTrackMatteSpec | null;
  readonly grade?: NleColorGradeSpec | null;
  readonly gain_db?: number;
  readonly pan?: number;
  readonly fade_in_sec?: number;
  readonly fade_out_sec?: number;
  /** Linked counterpart clip ID for A/V sync & J-Cut / L-Cut offsets. */
  readonly linked_clip_id?: string | null;
  readonly muted?: boolean;
  readonly enabled?: boolean;
  readonly label?: string;
}

/** Subtitle / karaoke cue on an NLE subtitle track (SRT / ASS compatible). */
export interface NleSubtitleCueSpec {
  readonly id?: string;
  readonly start_sec: number;
  readonly end_sec: number;
  readonly text: string;
  readonly words?: readonly { readonly start_sec: number; readonly end_sec: number; readonly text: string }[];
  readonly family?: string;
  readonly font_size?: number;
  readonly color?: ColorSpec;
  readonly accent_color?: ColorSpec;
  readonly y?: number;
}

/** Multi-track NLE track (`video`, `audio`, `adjustment`, `subtitle`). */
export type NleTrackSpec =
  | {
      readonly id: string;
      readonly kind: 'video' | 'adjustment';
      readonly name?: string;
      readonly blend?: BlendMode;
      readonly opacity?: number;
      readonly locked?: boolean;
      readonly hidden?: boolean;
      readonly solo?: boolean;
      readonly clips: readonly NleClipSpec[];
    }
  | {
      readonly id: string;
      readonly kind: 'audio';
      readonly name?: string;
      readonly gain_db?: number;
      readonly pan?: number;
      readonly bus?: string;
      readonly is_voiceover?: boolean;
      readonly muted?: boolean;
      readonly solo?: boolean;
      readonly locked?: boolean;
      readonly clips: readonly NleClipSpec[];
    }
  | {
      readonly id: string;
      readonly kind: 'subtitle';
      readonly name?: string;
      readonly hidden?: boolean;
      readonly locked?: boolean;
      readonly cues: readonly NleSubtitleCueSpec[];
    };

/** Nested compound clip / sub-sequence. */
export interface NleCompoundClipSpec {
  readonly id: string;
  readonly name: string;
  readonly duration_sec: number;
  readonly tracks: readonly NleTrackSpec[];
}

/** Timeline marker / chapter point (round-trips through FCPXML & OTIO). */
export interface NleMarkerSpec {
  readonly id?: string;
  readonly time_sec: number;
  readonly duration_sec?: number;
  readonly name: string;
  readonly color?: ColorSpec;
  readonly comment?: string;
}

/** Optional edit-proxy media configuration (auto-switches back to master on final render). */
export interface NleProxyConfig {
  readonly enabled: boolean;
  readonly height?: number;
  readonly cache_dir?: string;
}

/** Complete AI NLE multi-track sequence IR (interchangeable with FCPXML 1.10 & OpenTimelineIO `.otio`). */
export interface NleTimelineSpec {
  readonly version?: 1;
  readonly title: string;
  readonly width?: number;
  readonly height?: number;
  readonly fps_num?: number;
  readonly fps_den?: number;
  readonly bpm?: number;
  readonly target_lufs?: number | null;
  readonly voiceover_duck_db?: number;
  readonly tracks: readonly NleTrackSpec[];
  readonly compound_clips?: Readonly<Record<string, NleCompoundClipSpec>>;
  readonly markers?: readonly NleMarkerSpec[];
  readonly proxy?: NleProxyConfig;
}

/** Atomic PR / DaVinci NLE editing primitives (`vmotion-nle::ops`, zero manual offset math). */
export type NleEditOp =
  | { readonly op: 'razor_cut'; readonly track_id: string; readonly time_sec: number }
  | { readonly op: 'ripple_delete'; readonly track_id: string; readonly clip_id: string }
  | { readonly op: 'ripple_trim'; readonly track_id: string; readonly clip_id: string; readonly edge: 'in' | 'out'; readonly delta_sec: number }
  | { readonly op: 'roll_edit'; readonly track_id: string; readonly left_clip_id: string; readonly right_clip_id: string; readonly delta_sec: number }
  | { readonly op: 'slip_edit'; readonly track_id: string; readonly clip_id: string; readonly delta_sec: number }
  | { readonly op: 'slide_edit'; readonly track_id: string; readonly clip_id: string; readonly delta_sec: number }
  | {
      readonly op: 'split_av_jl_cut';
      readonly clip_id: string;
      /** Negative shifts audio earlier (J-Cut); positive delays audio entry. */
      readonly audio_head_delta: number;
      /** Positive extends audio past video cut (L-Cut); negative trims audio tail. */
      readonly audio_tail_delta: number;
    }
  | { readonly op: 'nest_compound_clip'; readonly clip_ids: readonly string[]; readonly name: string }
  | {
      readonly op: 'auto_silence_cut';
      readonly track_id: string;
      readonly clip_id: string;
      readonly threshold_db?: number;
      readonly min_silence_sec?: number;
      readonly padding_sec?: number;
    }
  | {
      readonly op: 'auto_beat_assembly';
      readonly track_id: string;
      readonly sources: readonly string[];
      readonly beat_times_sec?: readonly number[];
      readonly min_gap_sec?: number;
      readonly transition_duration?: number;
    };

/** Supported NLE interchange formats (bidirectional import & export). */
export type NleInterchangeFormat = 'fcpxml' | 'otio';

/** AI-readable GPU/CPU video scope telemetry returned by `visual_audit` (`compute_frame_scopes`). */
export interface NleFrameScopes {
  /** 16-bin normalized luma distribution `[0..1]`. */
  readonly luma_histogram: readonly number[];
  /** Mean RGB values in `[0, 1]`. */
  readonly rgb_means: Vec3;
  /** Fraction of pixels crushed below IRE 2% (`0..1`). */
  readonly black_clip_ratio: number;
  /** Fraction of pixels clipped above IRE 98% (`0..1`). */
  readonly highlight_clip_ratio: number;
  /** Mean HSV saturation `[0, 1]`. */
  readonly saturation_mean: number;
  /** 95th-percentile saturation `[0, 1]`. */
  readonly saturation_p95: number;
  /** Angular deviation from the I-line skin-tone vector in degrees (when skin pixels detected). */
  readonly skin_tone_deviation_deg?: number | null;
  /** Estimated exposure offset in stops relative to balanced mid-gray. */
  readonly exposure_ev_offset: number;
}

// ============================================================================
// 7. AI Music Production Schema (`MusicSongSpec` — `.vmmusic.json`, AI FL Studio)
// ============================================================================

/** Pitch specified as MIDI note number (`0..127`, 60 = C4) or scientific pitch string (`"C4"`, `"F#3"`). */
export type MusicNotePitch = number | string;

/** Scale constraint helping AI stay strictly in key across notes, chords, and arpeggios. */
export interface ScaleLockSpec {
  /** Tonic pitch class (e.g. `"C"`, `"F#"`, `"Bb"`). */
  readonly root: string;
  /** Scale mode (`"major"`, `"minor"`, `"dorian"`, `"phrygian"`, `"lydian"`, `"mixolydian"`, `"harmonic_minor"`, `"pentatonic_minor"`, `"hirajoshi"`). */
  readonly mode: string;
}

/** Tempo automation point in `MusicSongSpec.tempo_map`. */
export interface TempoPointSpec {
  readonly beat: number;
  readonly bpm: number;
  readonly ramp?: 'step' | 'linear';
}

/** Standard ADSR envelope in seconds and normalized sustain `[0, 1]`. */
export interface AdsrSpec {
  readonly attack_sec: number;
  readonly decay_sec: number;
  readonly sustain: number;
  readonly release_sec: number;
}

/** Oscillator waveform for subtractive / wavetable synthesis. */
export type SynthWaveform = 'sine' | 'triangle' | 'saw' | 'square' | 'pulse' | 'noise' | 'supersaw' | 'wavetable';

/** Single FM operator configuration inside `fm4` synth. */
export interface FmOperatorSpec {
  /** Frequency ratio relative to note fundamental (e.g. `1.0`, `2.0`, `3.5`). */
  readonly ratio: number;
  /** Output / modulation index level (`0..4`). */
  readonly level: number;
  /** Detune in cents. */
  readonly detune_cents?: number;
  /** Self-feedback amount (`0..1`). */
  readonly feedback?: number;
  readonly adsr: AdsrSpec;
}

/** Pure-Rust deterministic instrument engines in `vmotion-music`. */
export type MusicInstrumentSpec =
  | {
      readonly kind: 'subtractive' | 'wavetable';
      readonly osc1_wave: SynthWaveform;
      readonly osc2_wave?: SynthWaveform;
      readonly osc2_semitones?: number;
      readonly osc2_mix?: number;
      readonly sub_osc_mix?: number;
      /** Unison voice count (`1..7`). */
      readonly unison_voices?: number;
      readonly unison_detune_cents?: number;
      readonly stereo_spread?: number;
      readonly filter_type?: 'ladder_4p' | 'svf_lp' | 'svf_bp' | 'svf_hp';
      readonly cutoff_hz?: number;
      readonly resonance?: number;
      readonly filter_env_amount_hz?: number;
      readonly amp_adsr: AdsrSpec;
      readonly filter_adsr?: AdsrSpec;
      readonly lfo_rate_hz?: number;
      readonly lfo_target?: 'cutoff' | 'pitch' | 'amp' | 'pan';
      readonly lfo_depth?: number;
      readonly glide_sec?: number;
    }
  | {
      readonly kind: 'fm4';
      /** Classic 4-op FM routing topology (`1..6`). */
      readonly algorithm: 1 | 2 | 3 | 4 | 5 | 6;
      readonly operators: readonly [FmOperatorSpec, FmOperatorSpec, FmOperatorSpec, FmOperatorSpec];
      readonly glide_sec?: number;
    }
  | {
      readonly kind: 'drum_synth';
      /** Physical-modeled 808/909 drum voice. */
      readonly voice: 'kick' | 'snare' | 'clap' | 'closed_hat' | 'open_hat' | 'rim' | 'tom';
      readonly tune_hz?: number;
      readonly decay_sec?: number;
      readonly punch?: number;
      readonly tone?: number;
      readonly drive?: number;
    }
  | {
      readonly kind: 'sampler';
      /** Path to `.wav` sample file (or multi-layer velocity/pitch zones). */
      readonly wav_path: string;
      readonly root_note?: MusicNotePitch;
      readonly pitch_semitones?: number;
      readonly loop_start_sample?: number;
      readonly loop_end_sample?: number;
      readonly adsr?: AdsrSpec;
    }
  | {
      readonly kind: 'soundfont';
      /** Path to `.sf2` SoundFont 2 bank rendered deterministically via `rustysynth`. */
      readonly sf2_path: string;
      readonly bank?: number;
      readonly preset: number;
    };

/** Instrument channel rack slot. */
export interface MusicChannelSpec {
  readonly id: string;
  readonly name?: string;
  readonly instrument: MusicInstrumentSpec;
  /** Target mixer bus ID (defaults to `"master"`). */
  readonly bus?: string;
  readonly gain_db?: number;
  readonly pan?: number;
  readonly muted?: boolean;
  readonly solo?: boolean;
}

/** Single Piano Roll note event. */
export interface PianoRollNoteSpec {
  readonly channel_id: string;
  readonly pitch: MusicNotePitch;
  readonly start_beat: number;
  readonly duration_beats: number;
  /** Normalized velocity `[0, 1]` (default `0.85`). */
  readonly velocity?: number;
  /** Portamento / slide target flag. */
  readonly slide?: boolean;
  readonly pan?: number;
  /** Micro-timing offset in milliseconds for human groove. */
  readonly micro_timing_ms?: number;
}

/** Chord / arpeggio macro expanded deterministically by `vmotion-music::theory`. */
export interface ChordEventSpec {
  readonly channel_id: string;
  /** Chord symbol (e.g. `"Cmaj9"`, `"F#m7b5"`, `"Asus2"`, `"G13"`). */
  readonly symbol: string;
  readonly octave?: number;
  readonly start_beat: number;
  readonly duration_beats: number;
  readonly velocity?: number;
  readonly arp_mode?: 'chord' | 'up' | 'down' | 'ping_pong';
  readonly arp_step_beats?: number;
}

/** Step sequencer entry or Euclidean rhythm generator (`pulses` distributed over `steps`). */
export type DrumTrackPatternSpec =
  | readonly (number | { readonly active: boolean; readonly velocity?: number; readonly micro_timing_ms?: number })[]
  | { readonly euclidean: { readonly pulses: number; readonly steps: number; readonly rotation?: number; readonly velocity?: number } };

/** Reusable FL Studio-style musical Pattern (Piano Roll + Chords + Step Sequencer). */
export interface MusicPatternSpec {
  readonly length_beats: number;
  readonly steps_per_beat?: number;
  readonly notes?: readonly PianoRollNoteSpec[];
  readonly chords?: readonly ChordEventSpec[];
  /** Keyed by drum `channel_id`. */
  readonly drum_steps?: Readonly<Record<string, DrumTrackPatternSpec>>;
  readonly humanize?: {
    readonly timing_ms?: number;
    readonly velocity_jitter?: number;
    readonly seed?: number;
  };
}

/** Placement of a Pattern onto the song arrangement Playlist timeline. */
export interface MusicPlaylistItemSpec {
  readonly pattern_id: string;
  readonly start_beat: number;
  readonly repeats?: number;
  readonly transpose_semitones?: number;
  readonly gain_db?: number;
}

/** Smooth parameter automation lane targeting any synth or mixer parameter (`"<target>.<param>"`). */
export interface MusicAutomationLaneSpec {
  /** Target path (e.g. `"lead.cutoff_hz"`, `"pad_bus.gain_db"`, `"master.reverb_mix"`). */
  readonly target: string;
  readonly points: readonly { readonly beat: number; readonly value: number; readonly ease?: EasingName }[];
}

/** DAW insert effect units available on every mixer bus. */
export type MixerFxUnitSpec =
  | {
      readonly kind: 'eq_4band';
      readonly bands: readonly { readonly freq_hz: number; readonly gain_db: number; readonly q?: number; readonly type?: 'low_shelf' | 'peak' | 'high_shelf' | 'high_pass' | 'low_pass' }[];
    }
  | {
      readonly kind: 'compressor';
      readonly threshold_db: number;
      readonly ratio: number;
      readonly attack_ms?: number;
      readonly release_ms?: number;
      readonly makeup_db?: number;
      /** Optional trigger channel/bus ID for true sidechain ducking (e.g. `"kick"`). */
      readonly sidechain_source?: string | null;
    }
  | { readonly kind: 'beat_delay'; readonly sync_beats: number; readonly feedback: number; readonly ping_pong?: boolean; readonly high_cut_hz?: number; readonly mix: number }
  | { readonly kind: 'fdn_reverb'; readonly decay_sec: number; readonly damping?: number; readonly pre_delay_ms?: number; readonly mix: number }
  | { readonly kind: 'chorus'; readonly rate_hz: number; readonly depth_ms: number; readonly mix: number }
  | { readonly kind: 'phaser'; readonly rate_hz: number; readonly stages?: number; readonly feedback?: number; readonly mix: number }
  | { readonly kind: 'saturation'; readonly mode?: 'soft_clip' | 'hard_clip' | 'tape'; readonly drive: number; readonly mix?: number }
  | { readonly kind: 'bitcrusher'; readonly bits: number; readonly downsample: number; readonly mix?: number }
  | { readonly kind: 'stereo_width'; readonly width: number };

/** Multi-bus mixer channel strip. */
export interface MusicMixerBusSpec {
  readonly id: string;
  readonly name?: string;
  readonly gain_db?: number;
  readonly pan?: number;
  readonly muted?: boolean;
  readonly solo?: boolean;
  readonly inserts?: readonly MixerFxUnitSpec[];
  readonly sends?: readonly { readonly target_bus: string; readonly gain_db: number }[];
}

/** Complete multi-bus mixer and EBU R128 mastering chain. */
export interface MusicMixerSpec {
  readonly buses: readonly MusicMixerBusSpec[];
  readonly master?: {
    readonly gain_db?: number;
    readonly inserts?: readonly MixerFxUnitSpec[];
    readonly limiter_ceiling_dbtp?: number;
    /** Target integrated loudness in LUFS (default `-14.0`). */
    readonly target_lufs?: number | null;
  };
}

/** Top-level `.vmmusic.json` AI Music Song IR (renders Master WAV, Stems, `.mid`, and `MusicTriggerTrack`). */
export interface MusicSongSpec {
  readonly version?: 1;
  readonly title: string;
  readonly bpm: number;
  readonly tempo_map?: readonly TempoPointSpec[];
  readonly time_signature?: readonly [number, number];
  readonly scale_lock?: ScaleLockSpec | null;
  readonly seed?: number;
  readonly sample_rate?: number;
  readonly channels: readonly MusicChannelSpec[];
  readonly patterns: Readonly<Record<string, MusicPatternSpec>>;
  readonly playlist: readonly MusicPlaylistItemSpec[];
  readonly automation?: readonly MusicAutomationLaneSpec[];
  readonly mixer: MusicMixerSpec;
}

// ============================================================================
// 8. AI 3D Modeling, Rigging & Blender Export Schema (`Model3DSpec` — `.vm3d.json`)
// ============================================================================

/** PBR material specification supporting glTF 2.0 extensions (`transmission`, `ior`, `emissive_strength`). */
export interface Model3DMaterialSpec {
  readonly base_color?: ColorSpec;
  readonly metallic?: number;
  readonly roughness?: number;
  readonly emissive?: ColorSpec;
  readonly emissive_strength?: number;
  readonly transmission?: number;
  readonly ior?: number;
  readonly shading?: MeshShadingMode;
  readonly double_sided?: boolean;
  /** Optional procedural texture baked into embedded PNG on `.glb` export. */
  readonly procedural_texture?: {
    readonly kind: 'grid' | 'brushed_metal' | 'noise_bump' | 'stripes' | 'panel_seams';
    readonly scale?: number;
    readonly color_a?: ColorSpec;
    readonly color_b?: ColorSpec;
    readonly resolution?: number;
  } | null;
}

/** Hard-surface parametric geometry generators (`vmotion-model3d::parametric`). */
export type ParametricGeometrySpec =
  | {
      readonly kind: 'extrude_2d';
      /** SVG `d` path or explicit 2D polygon contour. */
      readonly svg_d?: string;
      readonly contour?: readonly Vec2[];
      readonly depth: number;
      readonly bevel_size?: number;
      readonly bevel_segments?: number;
      readonly center_z?: boolean;
    }
  | {
      readonly kind: 'lathe';
      /** 2D `[radius, y]` profile curve spun around the Y axis. */
      readonly profile: readonly Vec2[];
      readonly segments?: number;
      readonly angle_rad?: number;
    }
  | {
      readonly kind: 'loft_sweep';
      /** 3D spine curve control points. */
      readonly spine: readonly Vec3[];
      /** Cross-section 2D profile(s) swept along the spine. */
      readonly profile: readonly Vec2[];
      readonly steps?: number;
      readonly twist_rad?: number;
      readonly scale_start?: number;
      readonly scale_end?: number;
      readonly closed_spine?: boolean;
      readonly cap_ends?: boolean;
    }
  | {
      readonly kind: 'primitive';
      readonly shape: 'box' | 'sphere' | 'cylinder' | 'cone' | 'torus' | 'capsule' | 'monolith' | 'icosahedron';
      readonly size?: Vec3;
      readonly radius?: number;
      readonly radius_minor?: number;
      readonly height?: number;
      readonly bevel?: number;
      readonly segments?: number;
    };

/** Non-destructive parametric mesh modifier stack (applied in order). */
export type MeshModifierSpec =
  | { readonly kind: 'subdivide'; readonly algorithm?: 'catmull_clark' | 'loop'; readonly levels: number }
  | { readonly kind: 'mirror'; readonly axis: 'x' | 'y' | 'z'; readonly offset?: number; readonly merge_threshold?: number }
  | { readonly kind: 'linear_array'; readonly count: number; readonly offset: Vec3; readonly rotation_step?: Vec3; readonly scale_step?: Vec3 }
  | { readonly kind: 'polar_array'; readonly count: number; readonly axis?: 'x' | 'y' | 'z'; readonly radius?: number; readonly sweep_rad?: number }
  | { readonly kind: 'grid_array'; readonly counts: readonly [number, number, number]; readonly spacing: Vec3 }
  | { readonly kind: 'taper'; readonly axis?: 'x' | 'y' | 'z'; readonly factor: number }
  | { readonly kind: 'bend'; readonly axis?: 'x' | 'y' | 'z'; readonly angle_rad: number }
  | { readonly kind: 'twist'; readonly axis?: 'x' | 'y' | 'z'; readonly angle_rad: number }
  | { readonly kind: 'crease'; readonly angle_deg: number }
  | { readonly kind: 'auto_uv'; readonly projection: 'box' | 'cylindrical' | 'spherical' | 'triplanar'; readonly scale?: number };

/** Recursive Smooth SDF Sculpting Tree extracted to watertight manifold mesh via Surface Nets / Dual Contouring. */
export type SdfNodeSpec =
  | { readonly op: 'sphere'; readonly radius: number; readonly center?: Vec3 }
  | { readonly op: 'round_box'; readonly half: Vec3; readonly radius?: number; readonly center?: Vec3 }
  | { readonly op: 'capsule'; readonly a: Vec3; readonly b: Vec3; readonly radius: number }
  | { readonly op: 'torus'; readonly major: number; readonly minor: number; readonly center?: Vec3 }
  | { readonly op: 'cone'; readonly radius: number; readonly height: number; readonly center?: Vec3 }
  | { readonly op: 'cylinder'; readonly radius: number; readonly height: number; readonly center?: Vec3 }
  | { readonly op: 'prism'; readonly sides: number; readonly radius: number; readonly height: number; readonly center?: Vec3 }
  | { readonly op: 'ellipsoid'; readonly radii: Vec3; readonly center?: Vec3 }
  | { readonly op: 'union' | 'subtract' | 'intersect'; readonly children: readonly SdfNodeSpec[] }
  | { readonly op: 'smooth_union' | 'smooth_subtract' | 'smooth_intersect'; readonly k: number; readonly children: readonly SdfNodeSpec[] }
  | { readonly op: 'transform'; readonly translate?: Vec3; readonly rotate?: Vec3; readonly scale?: number | Vec3; readonly child: SdfNodeSpec }
  | { readonly op: 'mirror'; readonly axis: 'x' | 'y' | 'z'; readonly child: SdfNodeSpec }
  | { readonly op: 'polar_repeat'; readonly count: number; readonly axis?: 'x' | 'y' | 'z'; readonly child: SdfNodeSpec }
  | { readonly op: 'twist'; readonly strength: number; readonly axis?: 'x' | 'y' | 'z'; readonly child: SdfNodeSpec }
  | { readonly op: 'bend'; readonly strength: number; readonly axis?: 'x' | 'y' | 'z'; readonly child: SdfNodeSpec }
  | { readonly op: 'onion_shell'; readonly thickness: number; readonly child: SdfNodeSpec }
  | { readonly op: 'fbm_displace'; readonly amplitude: number; readonly frequency: number; readonly octaves?: number; readonly seed?: number; readonly child: SdfNodeSpec };

/** Single parametric or SDF-sculpted node in a `Model3DSpec` scene hierarchy. */
export interface Model3DNodeSpec {
  readonly id: string;
  readonly parent?: string | null;
  readonly material?: string;
  readonly position?: Vec3;
  readonly rotation?: Vec3;
  readonly scale?: Vec3;
  /** Hard-surface parametric geometry generator (mutually exclusive with `sdf`). */
  readonly parametric?: ParametricGeometrySpec;
  /** Optional modifier stack applied to `parametric` or extracted `sdf` mesh. */
  readonly modifiers?: readonly MeshModifierSpec[];
  /** Smooth SDF sculpt tree extracted into a watertight manifold mesh. */
  readonly sdf?: {
    readonly tree: SdfNodeSpec;
    /** Voxel grid resolution along longest axis (`24..192`, default `64`). */
    readonly resolution?: number;
    /** Explicit bounding box `[min, max]` (auto-estimated when omitted). */
    readonly bounds?: readonly [Vec3, Vec3];
    /** Feature-preserving Laplacian smoothing iterations (`0..6`). */
    readonly smooth_iters?: number;
  };
  /** Optional direct attachment to a bone ID (rigid attachment, skips soft skinning). */
  readonly attach_bone?: string | null;
}

/** Single bone inside `SkeletonSpec`. */
export interface BoneSpec {
  readonly id: string;
  readonly parent?: string | null;
  readonly head: Vec3;
  readonly tail: Vec3;
  readonly roll_rad?: number;
}

/** Declarative skeleton + automatic Top-4 capsule/heat skinning weights. */
export interface SkeletonSpec {
  readonly bones: readonly BoneSpec[];
  readonly auto_skin?: {
    readonly method?: 'capsule_heat' | 'distance_falloff';
    readonly falloff?: number;
    readonly max_influences?: 4;
  };
}

/** Procedural rigging constraints (2-Bone IK, Look-At, pre-baked deterministic Spring Chain). */
export type RigConstraintSpec =
  | {
      readonly kind: 'two_bone_ik';
      readonly id: string;
      readonly root_bone: string;
      readonly mid_bone: string;
      readonly end_bone: string;
      readonly target: Vec3;
      readonly pole_vector?: Vec3;
      readonly weight?: number;
    }
  | {
      readonly kind: 'look_at' | 'aim';
      readonly id: string;
      readonly bone: string;
      readonly target: Vec3;
      readonly up_axis?: Vec3;
      readonly weight?: number;
    }
  | {
      readonly kind: 'spring_chain';
      readonly id: string;
      readonly bones: readonly string[];
      readonly stiffness?: number;
      readonly damping?: number;
      readonly gravity?: Vec3;
      readonly prebake_fps?: number;
    };

/** Declarative Morph Target (Shape Key) exported cleanly into glTF 2.0 `targets`. */
export interface MorphTargetSpec {
  readonly name: string;
  readonly node_id: string;
  readonly default_weight?: number;
  readonly mode:
    | { readonly kind: 'sdf_target'; readonly tree: SdfNodeSpec }
    | { readonly kind: 'radial_bulge'; readonly center: Vec3; readonly radius: number; readonly strength: number }
    | { readonly kind: 'scale_axis'; readonly axis: Vec3; readonly factor: number }
    | { readonly kind: 'vertex_deltas'; readonly deltas: readonly Vec3[] };
}

/** Keyframed or beat-synced animation track targeting a bone, IK target, morph weight, or node. */
export interface Model3DAnimTrackSpec {
  /** Target path (`"bone:<id>.rotation"`, `"bone:<id>.position"`, `"ik:<id>.target"`, `"morph:<name>"`, `"node:<id>.rotation"`). */
  readonly target: string;
  readonly keys: readonly { readonly t: number; readonly value: number | Vec3; readonly ease?: EasingName }[];
}

/** Named animation clip exported into glTF 2.0 `animations[]` for Blender NLA/Action Editor. */
export interface Model3DAnimationSpec {
  readonly name: string;
  readonly duration_sec: number;
  readonly loop?: boolean;
  readonly bpm_sync?: number | null;
  readonly tracks: readonly Model3DAnimTrackSpec[];
}

/** Camera exported inside `.glb` and optional `import_to_blender.py`. */
export interface Model3DCameraSpec {
  readonly name: string;
  readonly eye: Vec3;
  readonly target: Vec3;
  readonly fov_y_deg?: number;
}

/** Top-level `.vm3d.json` AI 3D Modeling, Rigging & Animation IR (exports lossless `.glb` + Blender `.py`). */
export interface Model3DSpec {
  readonly version?: 1;
  readonly name: string;
  readonly materials: Readonly<Record<string, Model3DMaterialSpec>>;
  readonly nodes: readonly Model3DNodeSpec[];
  readonly skeleton?: SkeletonSpec | null;
  readonly constraints?: readonly RigConstraintSpec[];
  readonly morph_targets?: readonly MorphTargetSpec[];
  readonly animations?: readonly Model3DAnimationSpec[];
  readonly cameras?: readonly Model3DCameraSpec[];
  readonly lights?: readonly LightSpec[];
}

/** Export options for lossless Blender `.glb` + optional `import_to_blender.py`. */
export interface BlenderExportOptions {
  readonly glb_path: string;
  readonly generate_blender_py?: boolean;
  readonly render_engine?: 'CYCLES' | 'BLENDER_EEVEE_NEXT';
  readonly hdri_path?: string;
  readonly embed_textures?: boolean;
}

// ============================================================================
// 9. JSX Element Model & All 24 Vmotion v2 Components
// ============================================================================

/** Opaque retained JSX virtual node lowered by `vmotion-runtime` into a `FramePlan`. */
export interface VNode<P = unknown> {
  readonly type: string | ((props: never) => VChild);
  readonly props: P;
  readonly key?: string | number | null;
}

/** Valid JSX child values. */
export type VChild = VNode | string | number | boolean | null | undefined | readonly VChild[];

/** Stateless pure function component evaluated per frame. */
export type FunctionComponent<P = Record<string, never>> = (props: P) => VChild;

/** Common props supported on retained Vmotion JSX elements (stable IDs power Studio Overrides & AST Write-Back). */
export interface CommonNodeProps {
  /** Stable identifier for Studio selection, `.vmotion/overrides.json`, and `oxc` AST write-back. */
  readonly id?: string;
  readonly key?: string | number;
  readonly enabled?: boolean;
  readonly opacity?: number;
  readonly blend?: JsxBlendMode;
  readonly zIndex?: number;
  readonly style?: LayoutStyle;
}

/** Props for `<Video>` root timeline container. */
export interface VideoProps extends CommonNodeProps {
  readonly width?: number;
  readonly height?: number;
  readonly fps?: number | Rational;
  readonly duration?: Timecode;
  readonly bpm?: number;
  readonly background?: ColorValue;
  readonly children?: VChild;
}

/** Props for `<Section>` time-sliced scene/act container (shifts `clock.seconds` and `clock.frame` locally). */
export interface SectionProps extends CommonNodeProps {
  /** Start timestamp on parent timeline (`0`, `"00:49.0"`, `"beat(32)"`). */
  readonly start: Timecode;
  /** Duration in seconds or timecode (mutually exclusive with `end`). */
  readonly duration?: Timecode;
  /** End timestamp on parent timeline. */
  readonly end?: Timecode;
  readonly transitionIn?: JsxTransitionKind;
  readonly transitionDuration?: number;
  readonly children?: VChild;
}

/** Props for `<Audio>` first-class component-scoped audio/SFX declaration (auto-sunk into `vmotion-audio` mixer). */
export interface AudioProps extends CommonNodeProps {
  /** Path to `.wav` / `.mp3` / `.flac` / `.ogg` file (auto-discovered, zero manual registration). */
  readonly src: string;
  /** Local start offset inside enclosing `<Section>` (seconds, timecode, or `beat(n)`). */
  readonly at?: Timecode;
  readonly sourceIn?: Timecode;
  readonly duration?: Timecode;
  /** Linear gain multiplier (`1.0` unity). */
  readonly gain?: number;
  /** Gain in decibels (`0.0` unity). */
  readonly gainDb?: number;
  readonly fadeIn?: number;
  readonly fadeOut?: number;
  readonly pan?: number;
  readonly loop?: boolean;
  /** Mark as voiceover/dialogue to automatically duck background music. */
  readonly isVoiceover?: boolean;
}

/** Props for `<Text>` HarfBuzz CJK/Latin/Monospace kinetic typography. */
export interface TextProps extends CommonNodeProps {
  readonly x?: number;
  readonly y?: number;
  readonly width?: number;
  readonly height?: number;
  readonly fontSize?: number;
  readonly family?: string;
  readonly weight?: number;
  readonly align?: 'left' | 'center' | 'right';
  readonly mode?: 'standard' | 'outlined' | 'redaction_wipe' | 'karaoke' | 'stagger_reveal' | 'cipher_reveal' | 'stamp';
  readonly color?: ColorValue;
  readonly accentColor?: ColorValue;
  readonly innerFill?: ColorValue;
  readonly progress?: number;
  readonly italic?: boolean;
  readonly letterSpacing?: number;
  readonly vertical?: boolean;
  readonly rotationRad?: number;
  readonly skewX?: number;
  readonly ruleStyle?: 'underline' | 'overline' | 'strike' | 'flanking' | 'box' | 'stamp';
  readonly shadow?: boolean;
  readonly glowRadius?: number;
  readonly slidePx?: number;
  readonly trackingSpread?: number;
  readonly outlinePx?: number;
  readonly children?: string | number | readonly (string | number | boolean | null | undefined)[];
}

/** Props for `<Shape2D>` infinite-resolution analytic GPU SDF 2D shape. */
export interface Shape2DProps extends CommonNodeProps {
  readonly shape: Shape2DPrimitive;
  readonly cx?: number;
  readonly cy?: number;
  readonly width?: number;
  readonly height?: number;
  readonly rotationRad?: number;
  readonly skewX?: number;
  readonly cornerRadius?: number;
  readonly strokeWidth?: number;
  readonly param0?: number;
  readonly param1?: number;
  readonly param2?: number;
  readonly fill?: ColorValue;
  readonly fillEnd?: ColorValue;
  readonly gradientMode?: 'solid' | 'linear' | 'radial';
  readonly gradientAngleRad?: number;
  readonly stroke?: ColorValue;
  readonly clipRect?: Vec4;
}

/** Props for `<Repeater2D>` procedural linear/radial/grid 2D shape repeater. */
export interface Repeater2DProps extends CommonNodeProps {
  readonly mode: 'linear' | 'radial' | 'grid';
  readonly template: Shape2DSpec | Shape2DProps;
  readonly count?: number;
  readonly cols?: number;
  readonly rows?: number;
  readonly centerX?: number;
  readonly centerY?: number;
  readonly radius?: number;
  readonly startAngleRad?: number;
  readonly sweepAngleRad?: number;
  readonly alignTangent?: boolean;
  readonly deltaX?: number;
  readonly deltaY?: number;
  readonly deltaRot?: number;
  readonly scaleStep?: number;
  readonly endColor?: ColorValue;
}

/** Props for `<Path2D>` arbitrary SVG `d` vector path with concave fill & Trim Paths. */
export interface Path2DProps extends CommonNodeProps {
  readonly d: string;
  readonly offsetX?: number;
  readonly offsetY?: number;
  readonly rotationRad?: number;
  readonly scaleX?: number;
  readonly scaleY?: number;
  readonly fill?: ColorValue;
  readonly fillEnd?: ColorValue;
  readonly gradientAngleRad?: number;
  readonly strokeWidth?: number;
  readonly stroke?: ColorValue;
  readonly strokeEnd?: ColorValue;
  readonly trimStart?: number;
  readonly trimEnd?: number;
  readonly trimOffset?: number;
}

/** Props for `<MathCurve2D>` parametric curve with Trim Paths and optional leading tangent dot. */
export interface MathCurve2DProps extends CommonNodeProps {
  readonly curve: 'sine_wave' | 'lissajous' | 'rose_curve' | 'heart_curve' | 'spiral';
  readonly cx?: number;
  readonly cy?: number;
  readonly sizeX?: number;
  readonly sizeY?: number;
  readonly param0?: number;
  readonly param1?: number;
  readonly phaseRad?: number;
  readonly samples?: number;
  readonly widthPx?: number;
  readonly color?: ColorValue;
  readonly endColor?: ColorValue;
  readonly trimStart?: number;
  readonly trimEnd?: number;
  readonly trimOffset?: number;
  readonly showTangentDot?: boolean;
  readonly dotColor?: ColorValue;
}

/** Props for `<MatteGroup>` sub-pixel anti-aliased 2D Track Matte (Alpha / Inverted / Text-as-Mask). */
export interface MatteGroupProps extends CommonNodeProps {
  readonly invert?: boolean;
  /** Matte silhouette element(s) (`<Shape2D>`, `<Text>`, etc.). */
  readonly matte: VChild;
  /** Content clipped by `matte`. */
  readonly children?: VChild;
}

/** Props for `<Scene3D>` 4x MSAA + 2048² PCF shadow / point-cloud / wireframe / RTT 3D stage. */
export interface Scene3DProps extends CommonNodeProps {
  readonly camera: Camera3DSpec;
  readonly lights?: readonly LightSpec[];
  readonly ambientSky?: Vec3;
  readonly ambientGround?: Vec3;
  readonly fogColor?: Vec3;
  readonly fogDensity?: number;
  readonly fogStart?: number;
  readonly clearColor?: ColorValue;
  readonly children?: VChild;
}

/** Props for `<PointCloud>` single-draw-call GPU instanced 3D point cloud (up to 500,000+ points). */
export interface PointCloudProps extends CommonNodeProps {
  /** Packed floats (`[x,y,z, size, r,g,b,a]` stride 8, or `[x,y,z]` stride 3). */
  readonly data: Float32Array;
  readonly stride?: 3 | 4 | 8;
  readonly size?: number;
  readonly color?: ColorValue;
  readonly additive?: boolean;
  readonly position?: Vec3;
  readonly rotation?: Vec3;
  readonly scale?: Vec3;
}

/** Props for `<Wireframe>` screen-space anti-aliased glowing 3D wireframe / morphing mesh lines. */
export interface WireframeProps extends CommonNodeProps {
  /** Packed edge floats (`stride 12` or `stride 6`) or indexed mesh geometry. */
  readonly edges?: Float32Array;
  readonly vertices?: Float32Array;
  readonly indices?: Uint32Array;
  readonly widthPx?: number;
  readonly featherPx?: number;
  readonly glow?: number;
  readonly color?: ColorValue;
  readonly position?: Vec3;
  readonly rotation?: Vec3;
  readonly scale?: Vec3;
}

/** Props for `<Mesh3D>` procedural or glTF 3D solid mesh instance inside `<Scene3D>`. */
export interface Mesh3DProps extends CommonNodeProps {
  /** Procedural mesh generator spec OR path to `.glb` / `.gltf` asset. */
  readonly mesh: MeshGeneratorSpec | string;
  readonly material?: RasterMaterialSpec;
  readonly position?: Vec3;
  readonly rotation?: Vec3;
  readonly scale?: Vec3;
  readonly matteBreakout?: boolean;
  readonly wireframeBox?: ColorValue;
  readonly anchorTag?: string;
}

/** Props for `<CardRing>` 3D orbital carousel of live Sub-Scene Render-to-Texture `<CardTexture>` planes. */
export interface CardRingProps extends CommonNodeProps {
  readonly radius: number;
  readonly cardWidth?: number;
  readonly cardHeight?: number;
  readonly rotationY?: number;
  readonly tiltX?: number;
  readonly yOffset?: number;
  readonly borderWidth?: number;
  readonly cornerRadius?: number;
  readonly borderColor?: ColorValue;
  readonly children?: VChild;
}

/** Props for `<CardTexture>` offscreen `RGBA16F` Sub-Scene rendered onto a 3D perspective card. */
export interface CardTextureProps extends CommonNodeProps {
  readonly width: number;
  readonly height: number;
  readonly clearColor?: ColorValue;
  readonly camera?: Camera3DSpec;
  readonly model?: Mat4;
  readonly position?: Vec3;
  readonly rotation?: Vec3;
  readonly scale?: Vec3;
  readonly borderWidth?: number;
  readonly cornerRadius?: number;
  readonly borderColor?: ColorValue;
  readonly children?: VChild;
}

/** Props for `<Canvas>` binary immediate-mode 2D/3D procedural drawing surface. */
export interface CanvasProps extends CommonNodeProps {
  readonly width?: number;
  readonly height?: number;
  readonly draw: (ctx: Canvas2DContext, clock: Clock, audio: AudioFrame) => void;
}

/** Props for `<Shader>` first-class inline or file-based single/multi-pass WGSL shader. */
export interface ShaderProps extends CommonNodeProps {
  /** Inline WGSL fragment/compute source (`fn fs_main(in: FsIn) -> @location(0) vec4<f32>`). */
  readonly wgsl?: string;
  /** Path to `.wgsl` shader file relative to project directory. */
  readonly src?: string;
  /** Up to 16 `vec4<f32>` user uniforms bound to `u.user[i]`. */
  readonly uniforms?: readonly Vec4[] | Readonly<Record<string, number | Vec2 | Vec3 | Vec4>>;
  /** Optional ordered multi-pass WGSL chain (ping-pong buffers managed automatically). */
  readonly passes?: readonly { readonly id?: string; readonly wgsl?: string; readonly src?: string; readonly uniforms?: readonly Vec4[] }[];
  /** Optional children rendered into upstream input texture `@binding(0)`. */
  readonly children?: VChild;
}

/** Props for `<PostFX>` linear-HDR post-processing wrapper (Kawase Bloom, Water, CRT, Stylize, 3-Way Grade, 3D LUT). */
export interface PostFXProps extends CommonNodeProps {
  readonly passes?: readonly PostFxPassSpec[];
  readonly clearColor?: ColorValue;
  readonly bloom?: HdrBloomPassOptions;
  readonly water?: WaterReflectionPassOptions;
  readonly pvStylize?: PvStylizeSettings;
  readonly color3Way?: ColorGrade3Way;
  readonly lut?: string;
  readonly lutStrength?: number;
  readonly exposure?: number;
  readonly vignette?: number;
  readonly scanlines?: number;
  readonly chromaticAberrationPx?: number;
  readonly children?: VChild;
}

/** Props for `<VideoClip>` hardware-decoded video clip with NLE speed ramp, Chroma Key, Mask & Color Grading. */
export interface VideoClipProps extends CommonNodeProps {
  readonly src: string;
  readonly sourceIn?: Timecode;
  readonly speed?: number;
  readonly speedKnots?: readonly Vec2[];
  readonly transform?: NleTransformSpec;
  readonly chromaKey?: NleChromaKeySpec;
  readonly mask?: NleVectorMaskSpec;
  readonly grade?: NleColorGradeSpec;
  readonly transitionIn?: JsxTransitionKind;
  readonly transitionDuration?: number;
  readonly muted?: boolean;
  readonly gainDb?: number;
}

/** Props for `<NleSequence>` embedding a multi-track PR/DaVinci NLE timeline, `.otio`, or `.fcpxml` directly in TSX. */
export interface NleSequenceProps extends CommonNodeProps {
  /** Path to `.otio`, `.fcpxml`, or `.nle.json` sequence file. */
  readonly src?: string;
  /** Inline declarative `NleTimelineSpec`. */
  readonly spec?: NleTimelineSpec;
  readonly beatZoom?: number;
  readonly children?: VChild;
}

/** Props for `<Music>` declarative AI FL Studio song (renders audio + exposes `audio.musicTriggers` to visuals). */
export interface MusicProps extends CommonNodeProps {
  /** Path to `.vmmusic.json` or `.mid` file. */
  readonly src?: string;
  /** Inline declarative `MusicSongSpec`. */
  readonly spec?: MusicSongSpec;
  readonly at?: Timecode;
  readonly gainDb?: number;
  readonly targetLufs?: number | null;
  /** Optional override path to `.sf2` SoundFont bank. */
  readonly soundfont?: string;
}

/** Props for `<Model3D>` AI parametric + Smooth SDF sculpted rigged 3D character/prop inside `<Scene3D>`. */
export interface Model3DProps extends CommonNodeProps {
  /** Path to `.vm3d.json` or `.glb` / `.gltf` file. */
  readonly src?: string;
  /** Inline declarative `Model3DSpec`. */
  readonly spec?: Model3DSpec;
  readonly position?: Vec3;
  readonly rotation?: Vec3;
  readonly scale?: Vec3;
  /** Active named animation clip from `Model3DSpec.animations`. */
  readonly animation?: string;
  /** Explicit animation evaluation time in seconds (defaults to `clock.seconds`). */
  readonly animationTime?: number;
  /** Per-morph-target weight overrides (`0..1`). */
  readonly morphWeights?: Readonly<Record<string, number>>;
  /** Per-IK-constraint world target overrides. */
  readonly ikTargets?: Readonly<Record<string, Vec3>>;
  readonly matteBreakout?: boolean;
  readonly anchorTag?: string;
}

/**
 * Props for `<PythonLayer>` Phase 3 Escape Hatch #1:
 * Shared-memory double-buffered (`memmap2`) Python worker (NumPy / PyTorch / Pillow / Matplotlib).
 * Requires a trusted workspace (`Workspace Trust`).
 */
export interface PythonLayerProps extends CommonNodeProps {
  /** Path to Python script implementing `render_frame(frame_info, out_rgba_buf)`. */
  readonly src: string;
  readonly args?: readonly string[];
  readonly params?: Readonly<Record<string, unknown>>;
  readonly width?: number;
  readonly height?: number;
  readonly timeoutMs?: number;
  /** Number of SHM ring slots (`2` double-buffered default). */
  readonly shmBuffers?: number;
}

/**
 * Props for `<WebLayer>` Phase 3 Escape Hatch #2:
 * Deterministic offscreen WebView2 texture capture with injected clock/PRNG lock
 * (`requestAnimationFrame` / `Date.now` / `performance.now` / `Math.random` / `window.__VMOTION__.seek`).
 * Supports Three.js, HTML+CSS3D, ECharts, and Lottie. Requires a trusted workspace (`Workspace Trust`).
 */
export interface WebLayerProps extends CommonNodeProps {
  /** Path to local HTML entry file (e.g. `"./stage.html"`). */
  readonly src: string;
  readonly width?: number;
  readonly height?: number;
  readonly dpr?: number;
  readonly params?: Readonly<Record<string, unknown>>;
  readonly timeoutMs?: number;
  readonly transparent?: boolean;
}

/** Props for `<Group>` Taffy Flex/Grid layout container. */
export interface GroupProps extends CommonNodeProps {
  readonly x?: number;
  readonly y?: number;
  readonly width?: number;
  readonly height?: number;
  readonly children?: VChild;
}

/** Props for `<Image2D>` rounded HDR-composited 2D image quad. */
export interface Image2DProps extends CommonNodeProps {
  readonly src: string;
  readonly x?: number;
  readonly y?: number;
  readonly width?: number;
  readonly height?: number;
  readonly radius?: number;
  readonly tint?: ColorValue;
}

/** Props for `<GlassPanel>` frosted & refractive backdrop glass UI panel. */
export interface GlassPanelProps extends CommonNodeProps {
  readonly cx?: number;
  readonly cy?: number;
  readonly trackWorldPos?: Vec3;
  readonly width: number;
  readonly height: number;
  readonly cornerRadius?: number;
  readonly rotationRad?: number;
  readonly blurRadiusPx?: number;
  readonly refractionPx?: number;
  readonly tint?: ColorValue;
  readonly borderColor?: ColorValue;
  readonly borderWidth?: number;
  readonly children?: VChild;
}

// Exported PascalCase JSX Components (all 24 required components + layout helpers)
export declare function Video(props: VideoProps): VNode<VideoProps>;
export declare function Section(props: SectionProps): VNode<SectionProps>;
export declare function Audio(props: AudioProps): VNode<AudioProps>;
export declare function Text(props: TextProps): VNode<TextProps>;
export declare function Shape2D(props: Shape2DProps): VNode<Shape2DProps>;
export declare function Repeater2D(props: Repeater2DProps): VNode<Repeater2DProps>;
export declare function Path2D(props: Path2DProps): VNode<Path2DProps>;
export declare function MathCurve2D(props: MathCurve2DProps): VNode<MathCurve2DProps>;
export declare function MatteGroup(props: MatteGroupProps): VNode<MatteGroupProps>;
export declare function Scene3D(props: Scene3DProps): VNode<Scene3DProps>;
export declare function PointCloud(props: PointCloudProps): VNode<PointCloudProps>;
export declare function Wireframe(props: WireframeProps): VNode<WireframeProps>;
export declare function Mesh3D(props: Mesh3DProps): VNode<Mesh3DProps>;
export declare function CardRing(props: CardRingProps): VNode<CardRingProps>;
export declare function CardTexture(props: CardTextureProps): VNode<CardTextureProps>;
export declare function Canvas(props: CanvasProps): VNode<CanvasProps>;
export declare function Shader(props: ShaderProps): VNode<ShaderProps>;
export declare function PostFX(props: PostFXProps): VNode<PostFXProps>;
export declare function VideoClip(props: VideoClipProps): VNode<VideoClipProps>;
export declare function NleSequence(props: NleSequenceProps): VNode<NleSequenceProps>;
export declare function Music(props: MusicProps): VNode<MusicProps>;
export declare function Model3D(props: Model3DProps): VNode<Model3DProps>;
export declare function PythonLayer(props: PythonLayerProps): VNode<PythonLayerProps>;
export declare function WebLayer(props: WebLayerProps): VNode<WebLayerProps>;
export declare function Group(props: GroupProps): VNode<GroupProps>;
export declare function Image2D(props: Image2DProps): VNode<Image2DProps>;
export declare function GlassPanel(props: GlassPanelProps): VNode<GlassPanelProps>;
export declare function Fragment(props: { readonly children?: VChild }): VNode<{ readonly children?: VChild }>;

// Automatic JSX Runtime (`/** @jsxImportSource @vmotion/sdk */`)
export declare function jsx<P>(type: string | FunctionComponent<P>, props: P, key?: string | number): VNode<P>;
export declare function jsxs<P>(type: string | FunctionComponent<P>, props: P, key?: string | number): VNode<P>;
export declare function jsxDEV<P>(
  type: string | FunctionComponent<P>,
  props: P,
  key?: string | number,
  isStaticChildren?: boolean,
  source?: { readonly fileName: string; readonly lineNumber: number; readonly columnNumber: number },
  self?: unknown,
): VNode<P>;

/** JSX type definitions for `@vmotion/sdk` automatic and classic runtimes. */
export namespace JSX {
  export type Element = VNode;
  export type ElementType = keyof IntrinsicElements | ((props: never) => VChild);
  export interface ElementChildrenAttribute {
    children: {};
  }
  export interface IntrinsicAttributes {
    readonly key?: string | number;
  }
  export interface IntrinsicElements {
    video: VideoProps;
    section: SectionProps;
    audio: AudioProps;
    text: TextProps;
    shape2d: Shape2DProps;
    repeater2d: Repeater2DProps;
    path2d: Path2DProps;
    mathcurve2d: MathCurve2DProps;
    mattegroup: MatteGroupProps;
    scene3d: Scene3DProps;
    pointcloud: PointCloudProps;
    wireframe: WireframeProps;
    mesh3d: Mesh3DProps;
    cardring: CardRingProps;
    cardtexture: CardTextureProps;
    canvas: CanvasProps;
    shader: ShaderProps;
    postfx: PostFXProps;
    videoclip: VideoClipProps;
    nlesequence: NleSequenceProps;
    music: MusicProps;
    model3d: Model3DProps;
    python: PythonLayerProps;
    pythonlayer: PythonLayerProps;
    web: WebLayerProps;
    weblayer: WebLayerProps;
    group: GroupProps;
    image: Image2DProps;
    glasspanel: GlassPanelProps;
  }
}

// ============================================================================
// 10. Global `<WebLayer>` Bridge Declaration (Optional inside stage.html)
// ============================================================================

/** Deterministic frame-stepping bridge injected into `<WebLayer>` offscreen WebView2 pages. */
export interface VmotionWebBridge {
  /** Register a deterministic per-frame callback invoked by Vmotion before texture capture. */
  seek(callback: (clock: Clock, audio: AudioFrame, params: Readonly<Record<string, unknown>>) => void | Promise<void>): void;
  /** Signal initial HTML/Three.js scene readiness (called automatically after `load` if omitted). */
  ready(): void;
}

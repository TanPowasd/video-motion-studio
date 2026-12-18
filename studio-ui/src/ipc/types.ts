export type WorkspaceMode = 'edit' | 'motion' | 'music' | 'forge3d' | 'overview';
export type PreviewScale = '1/1' | '1/2' | '1/4';
export type ViewportTool = 'select' | 'hand' | 'box' | 'brush' | 'orbit';
export type InspectorTab = 'properties' | 'copilot';
export type NleToolMode = 'select' | 'razor' | 'ripple' | 'slip';

export interface ViewportBounds {
  x: number;
  y: number;
  width: number;
  height: number;
  dpr: number;
  cssWidth: number;
  cssHeight: number;
}

export interface ProjectMeta {
  name: string;
  path: string;
  entryFile: string;
  kind: 'tsx' | 'vmotion-json' | 'music' | 'model3d' | 'nle';
  width: number;
  height: number;
  fps: number;
  durationSec: number;
}

export interface TransportState {
  playing: boolean;
  loop: boolean;
  frame: number;
  totalFrames: number;
  fps: number;
  seconds: number;
  bpm: number;
  beat: number;
  previewScale: PreviewScale;
  agentOnHold: boolean;
  canUndo: boolean;
  canRedo: boolean;
  undoLabel: string | null;
  redoLabel: string | null;
  peakL?: number;
  peakR?: number;
}

export interface WorkspaceTrustState {
  trusted: boolean;
  workspacePath: string;
  allowPythonLayer: boolean;
  allowWebLayer: boolean;
  reason?: string;
}

export type TrackKind = 'video' | 'audio' | 'adjustment' | 'subtitle' | 'motion';

export interface TimelineClip {
  id: string;
  trackId: string;
  label: string;
  startSec: number;
  durationSec: number;
  sourceInSec: number;
  color: string;
  hasOverride?: boolean;
  transitionIn?: string;
  waveform?: { left: number[]; right: number[] };
}

export interface TimelineTrack {
  id: string;
  name: string;
  kind: TrackKind;
  muted: boolean;
  solo: boolean;
  locked: boolean;
  visible: boolean;
}

export interface TimelineMarker {
  id: string;
  timeSec: number;
  label: string;
  color: string;
}

export interface MediaPoolItem {
  id: string;
  name: string;
  kind: 'video' | 'audio' | 'image' | 'lut';
  path: string;
  durationSec?: number;
  width?: number;
  height?: number;
  hasAudio: boolean;
}

export interface TimelineState {
  tracks: TimelineTrack[];
  clips: TimelineClip[];
  markers: TimelineMarker[];
  mediaPool?: MediaPoolItem[];
  selectedClipId: string | null;
  inSec: number;
  outSec: number;
}

export interface ClipTransformEffect {
  x: number;
  y: number;
  scale: number;
  rotationDeg: number;
  opacity: number;
  cropLeft: number;
  cropRight: number;
  cropTop: number;
  cropBottom: number;
  speed: number;
}

export interface ColorGrade3Way {
  lift: [number, number, number];
  gamma: [number, number, number];
  gain: [number, number, number];
  contrast: number;
  saturation: number;
  temperature: number;
  tint: number;
}

export interface CurvePoint {
  x: number;
  y: number;
}

export interface CurveChannels {
  luma: CurvePoint[];
  r: CurvePoint[];
  g: CurvePoint[];
  b: CurvePoint[];
}

export interface ChromaKeyState {
  enabled: boolean;
  keyColor: string;
  similarity: number;
  smoothness: number;
  spillSuppress: number;
}

export interface VectorMaskState {
  shape: 'none' | 'rect' | 'ellipse';
  featherPx: number;
  invert: boolean;
  cx: number;
  cy: number;
  rx: number;
  ry: number;
}

export interface VideoScopes {
  lumaMean: number;
  rMean: number;
  gMean: number;
  bMean: number;
  blackClipPct: number;
  whiteClipPct: number;
  skinDeviationDeg: number;
  histogramLuma: number[];
}

export interface KeyframeItem {
  timeSec: number;
  value: number;
  easing: 'linear' | 'ease_in_out' | 'ease_out' | 'ease_in' | 'back_out' | 'hold' | string;
}

export interface ClipTransitionState {
  kind: 'cross_dissolve' | 'hdr_flash' | 'whip_pan' | 'zoom_punch' | 'glitch_split' | 'diagonal_wipe' | string;
  durationSec: number;
}

export interface AeLayerItem {
  id: string;
  kind: 'text' | 'shape' | 'glass' | string;
  name: string;
  enabled: boolean;
  startSec: number;
  endSec: number;
  x: number;
  y: number;
  width: number;
  height: number;
  rotationDeg: number;
  color: string;
  accentColor: string;
  blend: 'alpha' | 'additive' | 'screen' | 'multiply' | 'difference' | string;
  text?: string;
  fontSize?: number;
  textMode?: string;
  glowRadius?: number;
  shape?: string;
  cornerRadius?: number;
  strokeWidth?: number;
  blurRadius?: number;
  keyframes?: Record<string, KeyframeItem[]>;
}

export interface CompPostFxState {
  bloomIntensity: number;
  chromaticAberrationPx: number;
  vignette: number;
  scanlines: number;
  filmGrain: number;
  halationStrength: number;
  radialBlurStrength: number;
  halftoneStrength: number;
  quadtreeStrength: number;
  exposure: number;
}

export interface EditInspectorState {
  transform: ClipTransformEffect;
  grade: ColorGrade3Way;
  curves: CurveChannels;
  chromaKey: ChromaKeyState;
  vectorMask: VectorMaskState;
  scopes: VideoScopes;
  clipStartSec?: number;
  clipDurationSec?: number;
  blendMode?: string;
  transitionIn?: ClipTransitionState | null;
  keyframes?: Record<string, KeyframeItem[]>;
  aeLayers?: AeLayerItem[];
  postFx?: CompPostFxState;
}

export type NleOp =
  | { op: 'razor_cut'; trackId: string; timeSec: number }
  | { op: 'ripple_delete'; trackId: string; clipId: string }
  | { op: 'ripple_trim'; clipId: string; edge: 'in' | 'out'; deltaSec: number }
  | { op: 'slip_edit'; clipId: string; deltaSec: number }
  | { op: 'move_clip'; clipId: string; trackId: string; newStartSec: number }
  | { op: 'split_av_jl_cut'; clipId: string; audioHeadDeltaSec: number; audioTailDeltaSec: number }
  | { op: 'auto_silence_cut'; clipId: string; thresholdDb: number; minSilenceSec: number }
  | { op: 'auto_beat_assembly'; trackId: string }
  | { op: 'import_media'; paths?: string[]; autoAppend?: boolean }
  | { op: 'append_clip'; mediaId: string; trackId?: string; startSec?: number }
  | { op: 'add_subtitle'; text: string; startSec?: number; durationSec?: number }
  | { op: 'add_adjustment'; label?: string; startSec?: number; durationSec?: number }
  | { op: 'update_clip_effect'; clipId: string; patch: Partial<EditInspectorState>; timeSec?: number; coalesceKey?: string }
  | { op: 'set_keyframe'; clipId: string; channel: string; timeSec: number; value: number; easing?: string }
  | { op: 'delete_keyframe'; clipId: string; channel: string; timeSec: number }
  | { op: 'clear_keyframes'; clipId: string; channel: string }
  | { op: 'apply_motion_preset'; clipId: string; preset: string }
  | { op: 'set_clip_blend'; clipId: string; blend: string }
  | { op: 'set_clip_transition'; clipId: string; kind: string; durationSec?: number }
  | { op: 'add_ae_layer'; kind: 'text' | 'shape' | 'glass'; text?: string; shape?: string; startSec?: number; durationSec?: number }
  | { op: 'update_ae_layer'; layerId: string; patch: Record<string, unknown>; timeSec?: number; coalesceKey?: string }
  | { op: 'set_ae_layer_keyframe'; layerId: string; channel: string; timeSec: number; value: number; easing?: string }
  | { op: 'delete_ae_layer_keyframe'; layerId: string; channel: string; timeSec: number }
  | { op: 'apply_ae_layer_preset'; layerId: string; preset: string }
  | { op: 'delete_ae_layer'; layerId: string }
  | { op: 'update_post_fx'; patch: Partial<CompPostFxState>; coalesceKey?: string };

export interface MotionNode {
  id: string;
  label: string;
  kind: string;
  depth: number;
  sourceFile: string;
  sourceLine: number;
  hasOverride: boolean;
  props: Record<string, number | string | boolean>;
}

export interface OverrideEntry {
  nodeId: string;
  prop: string;
  value: number | string | boolean;
  originalValue?: number | string | boolean;
  dynamic?: boolean;
}

export type SynthEngineKind = 'subtractive' | 'wavetable' | 'fm4' | 'drum' | 'sf2';

export interface MusicChannel {
  id: string;
  name: string;
  engine: SynthEngineKind;
  color: string;
  steps: boolean[];
  muted: boolean;
  solo: boolean;
  cutoffHz: number;
  resonance: number;
  attackMs: number;
  releaseMs: number;
  unison: number;
  detune: number;
  reverbSend: number;
  delaySend: number;
  sf2Preset?: string;
}

export interface PianoNote {
  id: string;
  channelId: string;
  pitch: number; // MIDI 0..127
  startStep: number;
  durationSteps: number;
  velocity: number;
}

export interface MixerStrip {
  id: string;
  name: string;
  gainDb: number;
  pan: number;
  muted: boolean;
  solo: boolean;
  sidechainSource: string | null;
  sidechainActive: boolean;
  peakL: number;
  peakR: number;
}

export interface MusicState {
  bpm: number;
  scaleLock: string;
  stepCount: 16 | 32;
  activePatternId: string;
  patterns: { id: string; name: string; bars: number }[];
  channels: MusicChannel[];
  selectedChannelId: string;
  notes: PianoNote[];
  mixer: MixerStrip[];
  masterLufs: number;
  masterPeakDb: number;
}

export interface Forge3DNode {
  id: string;
  name: string;
  opKind: 'extrude' | 'lathe' | 'loft' | 'subd' | 'sdf_union' | 'sdf_subtract' | 'sdf_prim' | 'group';
  depth: number;
  materialId: string;
}

export interface Forge3DMaterial {
  id: string;
  name: string;
  baseColor: string;
  metallic: number;
  roughness: number;
  emissive: number;
  transmission: number;
  ior: number;
}

export interface Forge3DState {
  nodes: Forge3DNode[];
  selectedNodeId: string;
  materials: Forge3DMaterial[];
  skeletonJoints: { id: string; name: string; parent: string | null; ikTarget?: string }[];
  animations: { id: string; name: string; durationSec: number; beatSync: boolean }[];
  activeAnimationId: string;
  vertexCount: number;
  triangleCount: number;
  lastGlbPath: string | null;
}

export interface PassTiming {
  name: string;
  micros: number;
}

export interface FrameProfileState {
  frame: number;
  totalMicros: number;
  fps: number;
  vramMb: number;
  drawCalls: number;
  drawCommands: number;
  ribbonVertices: number;
  particleCount: number;
  wireframeEdges: number;
  passes: PassTiming[];
}

export type InboxStatus = 'pending' | 'claimed' | 'question' | 'done';

export interface InboxQuestion {
  id: string;
  prompt: string;
  options: { id: string; label: string }[];
}

export interface InboxRequest {
  id: string;
  status: InboxStatus;
  prompt: string;
  frame: number;
  seconds: number;
  hitNodeId: string | null;
  sourceRef: string | null;
  maskKind: 'box' | 'brush' | 'point';
  question?: InboxQuestion | null;
  summary?: string | null;
  createdAt: string;
}

export interface InboxCreatePayload {
  prompt: string;
  maskKind: 'box' | 'brush';
  boxNorm?: { x: number; y: number; w: number; h: number };
  brushStrokesNorm?: Array<Array<{ x: number; y: number }>>;
}

export interface HotReloadError {
  file: string;
  line: number;
  col: number;
  message: string;
  snippet?: string;
}

export interface AuditWarning {
  id: string;
  severity: 'info' | 'warn' | 'error';
  code: string;
  message: string;
  frame?: number;
}

export interface DiagnosticsState {
  hotReloadError: HotReloadError | null;
  auditWarnings: AuditWarning[];
  lastDeterminismDiff: number | null;
}

export interface WritebackItem {
  id: string;
  nodeId: string;
  prop: string;
  file: string;
  line: number;
  status: 'apply' | 'skip_dynamic';
  reason?: string;
  oldExpr: string;
  newLiteral: string;
}

export interface WritebackPlan {
  items: WritebackItem[];
  unifiedDiff: string;
}

export type ExportTarget = 'mp4' | 'glb' | 'music' | 'nle';

export interface ExportJobConfig {
  target: ExportTarget;
  outputPath: string;
  codec?: 'h264_hw' | 'hevc_hw' | 'av1_hw' | 'libx264';
  speedPreset?: 'fast' | 'balanced' | 'quality';
  width?: number;
  height?: number;
  fps?: number;
  rangeMode?: 'full' | 'inout';
  normalizeLufs?: number;
  includeBlenderPy?: boolean;
  includeAnimations?: boolean;
  includeMidi?: boolean;
  includeStems?: boolean;
  nleFormat?: 'fcpxml' | 'otio';
}

export interface ExportProgressEvent {
  jobId: string;
  status: 'running' | 'done' | 'error';
  progress: number;
  encoderUsed?: string;
  message: string;
  outputPath?: string;
  determinismMaxDiff?: number;
}

export interface StudioState {
  project: ProjectMeta;
  workspace: WorkspaceMode;
  transport: TransportState;
  trust: WorkspaceTrustState;
  timeline: TimelineState;
  editInspector: EditInspectorState;
  motionNodes: MotionNode[];
  selectedMotionNodeId: string | null;
  overrides: OverrideEntry[];
  music: MusicState;
  forge3d: Forge3DState;
  perf: FrameProfileState;
  inbox: InboxRequest[];
  diagnostics: DiagnosticsState;
}

export interface StudioCommandMap {
  get_state: { params: Record<string, never>; result: StudioState };
  open_project: { params: { template?: string }; result: StudioState };
  set_workspace: { params: { workspace: WorkspaceMode }; result: { ok: boolean } };
  viewport_bounds: { params: ViewportBounds; result: { ok: boolean } };
  viewport_pointer: {
    params: { kind: 'click' | 'orbit'; nx: number; ny: number; dx?: number; dy?: number; wheel?: number };
    result: { hitNodeId?: string | null };
  };
  transport_play: { params: { playing: boolean }; result: { ok: boolean } };
  transport_loop: { params: { loop: boolean }; result: { ok: boolean } };
  transport_seek: { params: { frame: number }; result: { ok: boolean } };
  transport_step: { params: { delta: number }; result: { ok: boolean } };
  transport_set_volume: { params: { volume: number; muted: boolean }; result: { ok: boolean } };
  set_preview_scale: { params: { scale: PreviewScale }; result: { ok: boolean } };
  set_agent_hold: { params: { hold: boolean }; result: { ok: boolean } };
  undo: { params: Record<string, never>; result: { ok: boolean } };
  redo: { params: Record<string, never>; result: { ok: boolean } };
  set_trust: {
    params: { trusted: boolean; allowPythonLayer?: boolean; allowWebLayer?: boolean };
    result: WorkspaceTrustState;
  };
  nle_op: { params: NleOp; result: { ok: boolean } };
  track_toggle: {
    params: { trackId: string; field: 'muted' | 'solo' | 'locked' | 'visible' };
    result: { ok: boolean };
  };
  select_clip: { params: { clipId: string | null }; result: { ok: boolean } };
  select_motion_node: { params: { nodeId: string | null }; result: { ok: boolean } };
  set_override: { params: { nodeId: string; prop: string; value: number | string | boolean; coalesceKey?: string }; result: { ok: boolean } };
  clear_override: { params: { nodeId: string; prop?: string }; result: { ok: boolean } };
  writeback_plan: { params: Record<string, never>; result: WritebackPlan };
  writeback_apply: { params: { itemIds: string[] }; result: { applied: number; skipped: number } };
  music_select_pattern: { params: { patternId: string }; result: { ok: boolean } };
  music_set_step_count: { params: { stepCount: 16 | 32 }; result: { ok: boolean } };
  music_toggle_step: { params: { channelId: string; stepIndex: number }; result: { ok: boolean } };
  music_edit_note: {
    params: { action: 'add' | 'delete' | 'resize'; note: Partial<PianoNote> & { channelId: string } };
    result: { ok: boolean };
  };
  music_update_channel: { params: { channelId: string; patch: Partial<MusicChannel> }; result: { ok: boolean } };
  music_set_mixer: { params: { stripId: string; patch: Partial<MixerStrip> }; result: { ok: boolean } };
  forge3d_select_node: { params: { nodeId: string }; result: { ok: boolean } };
  forge3d_update_material: { params: { materialId: string; patch: Partial<Forge3DMaterial> }; result: { ok: boolean } };
  forge3d_select_animation: { params: { animationId: string }; result: { ok: boolean } };
  forge3d_export_blender: { params: { generatePy: boolean }; result: { glbPath: string; pyPath?: string } };
  inbox_create: { params: InboxCreatePayload; result: InboxRequest };
  inbox_answer: { params: { requestId: string; questionId: string; answer: string }; result: { ok: boolean } };
  inbox_resolve: { params: { requestId: string }; result: { ok: boolean } };
  run_visual_audit: { params: Record<string, never>; result: DiagnosticsState };
  export_start: { params: ExportJobConfig; result: { jobId: string } };
}

export type StudioMethod = keyof StudioCommandMap;

export interface IpcRequest<M extends StudioMethod = StudioMethod> {
  id: number;
  method: M;
  params: StudioCommandMap[M]['params'];
}

export interface IpcResponse {
  id: number;
  ok: boolean;
  result?: unknown;
  error?: string;
}

export interface ViewportFrameReadyEvent {
  seq: number;
  width: number;
  height: number;
}

export type HostEvent =
  | { type: 'rpc_response'; payload: IpcResponse }
  | { type: 'state_snapshot'; payload: StudioState }
  | { type: 'transport_tick'; payload: TransportState }
  | { type: 'perf_frame'; payload: FrameProfileState }
  | { type: 'scopes_update'; payload: VideoScopes }
  | { type: 'hot_reload_error'; payload: HotReloadError | null }
  | { type: 'inbox_updated'; payload: InboxRequest[] }
  | { type: 'export_progress'; payload: ExportProgressEvent }
  | { type: 'toast'; payload: { level: 'info' | 'warn' | 'error'; message: string } }
  | { type: 'viewport_frame_ready'; payload: ViewportFrameReadyEvent };

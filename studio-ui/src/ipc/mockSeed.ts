// Standalone browser preview seed data (NEVER used when native wry/wgpu host is attached).
import type { StudioState } from './types';

function makeWaveform(len: number, seed: number): { left: number[]; right: number[] } {
  const left: number[] = [];
  const right: number[] = [];
  for (let i = 0; i < len; i++) {
    const t = i / len;
    const beat = Math.pow(Math.abs(Math.sin((i + seed) * 0.45)), 0.7);
    const env = 0.25 + 0.72 * beat * (0.65 + 0.35 * Math.sin(t * 14 + seed));
    left.push(Number(Math.min(0.98, env).toFixed(3)));
    right.push(Number(Math.min(0.98, env * (0.88 + 0.16 * Math.cos(i * 0.3))).toFixed(3)));
  }
  return { left, right };
}

export function buildInitialMockState(): StudioState {
  return {
    project: {
      name: 'world-execute-demo',
      path: 'e:/Vmotion/v2/projects/world-execute-demo',
      entryFile: 'video.tsx',
      kind: 'tsx',
      width: 1920,
      height: 1080,
      fps: 60,
      durationSec: 24,
    },
    workspace: 'edit',
    transport: {
      playing: false,
      loop: true,
      frame: 142,
      totalFrames: 1440,
      fps: 60,
      seconds: 142 / 60,
      bpm: 132,
      beat: (142 / 60) * (132 / 60),
      previewScale: '1/1',
      agentOnHold: false,
      canUndo: true,
      canRedo: false,
      undoLabel: '调整主标题字号',
      redoLabel: null,
      peakL: 0,
      peakR: 0,
    },
    trust: {
      trusted: false,
      workspacePath: 'e:/Vmotion/v2/projects/world-execute-demo',
      allowPythonLayer: false,
      allowWebLayer: false,
      reason: 'Project declares <PythonLayer> and <WebLayer>; approve trust to activate escape hatches.',
    },
    timeline: {
      tracks: [
        { id: 'v2', name: 'V2 · Overlay', kind: 'video', muted: false, solo: false, locked: false, visible: true },
        { id: 'v1', name: 'V1 · Main Cam', kind: 'video', muted: false, solo: false, locked: false, visible: true },
        { id: 'adj1', name: 'ADJ · Film Grade', kind: 'adjustment', muted: false, solo: false, locked: false, visible: true },
        { id: 'mot1', name: 'MOT · video.tsx', kind: 'motion', muted: false, solo: false, locked: false, visible: true },
        { id: 'sub1', name: 'SUB · Lyrics', kind: 'subtitle', muted: false, solo: false, locked: false, visible: true },
        { id: 'a1', name: 'A1 · Master Stem', kind: 'audio', muted: false, solo: false, locked: false, visible: true },
      ],
      clips: [
        { id: 'c1', trackId: 'v1', label: 'A001_NeonCity.mp4', startSec: 0, durationSec: 7.5, sourceInSec: 1.2, color: '#2563eb' },
        { id: 'c2', trackId: 'v1', label: 'A002_StudioKey.mp4', startSec: 7.5, durationSec: 8.0, sourceInSec: 0.4, color: '#0284c7', transitionIn: 'WhipPan' },
        { id: 'c3', trackId: 'v1', label: 'A003_CyberClose.mp4', startSec: 15.5, durationSec: 8.5, sourceInSec: 0, color: '#0ea5e9', transitionIn: 'HdrFlash' },
        { id: 'c4', trackId: 'v2', label: 'HUD_GridMatte.mov', startSec: 3.0, durationSec: 9.2, sourceInSec: 0, color: '#7c3aed' },
        { id: 'c5', trackId: 'adj1', label: 'Kodak2383 + Halation', startSec: 0, durationSec: 24, sourceInSec: 0, color: '#d97706' },
        { id: 'c6', trackId: 'mot1', label: '<CardRing> + <Canvas>', startSec: 0, durationSec: 16.5, sourceInSec: 0, color: '#e11d48', hasOverride: true },
        { id: 'c7', trackId: 'sub1', label: 'world.execute(me);', startSec: 1.5, durationSec: 12.0, sourceInSec: 0, color: '#059669' },
        { id: 'c8', trackId: 'a1', label: 'CyberPulse_132bpm.wav', startSec: 0, durationSec: 24, sourceInSec: 0, color: '#14b8a6', waveform: makeWaveform(160, 1) },
      ],
      markers: [
        { id: 'm1', timeSec: 0, label: '01 · Boot', color: '#38bdf8' },
        { id: 'm2', timeSec: 7.27, label: '02 · Drop', color: '#e11d48' },
        { id: 'm3', timeSec: 14.55, label: '03 · Bridge', color: '#a855f7' },
      ],
      mediaPool: [
        { id: 'mp-1', name: 'A001_NeonCity.mp4', kind: 'video', path: 'assets/A001_NeonCity.mp4', durationSec: 12.0, width: 1920, height: 1080, hasAudio: true },
        { id: 'mp-2', name: 'A002_StudioKey.mp4', kind: 'video', path: 'assets/A002_StudioKey.mp4', durationSec: 9.5, width: 1920, height: 1080, hasAudio: true },
        { id: 'mp-3', name: 'A003_CyberClose.mp4', kind: 'video', path: 'assets/A003_CyberClose.mp4', durationSec: 8.5, width: 1920, height: 1080, hasAudio: false },
        { id: 'mp-4', name: 'HUD_GridMatte.mov', kind: 'image', path: 'assets/HUD_GridMatte.mov', durationSec: 6.0, width: 1920, height: 1080, hasAudio: false },
        { id: 'mp-5', name: 'CyberPulse_132bpm.wav', kind: 'audio', path: 'assets/CyberPulse_132bpm.wav', durationSec: 24.0, hasAudio: true },
      ],
      selectedClipId: 'c1',
      inSec: 0,
      outSec: 24,
    },
    editInspector: {
      transform: { x: 0, y: 0, scale: 1, rotationDeg: 0, opacity: 1, cropLeft: 0, cropRight: 0, cropTop: 0, cropBottom: 0, speed: 1 },
      grade: { lift: [0, 0, 0], gamma: [1, 1, 1], gain: [1, 1, 1], contrast: 1.06, saturation: 1.08, temperature: 0.04, tint: -0.02 },
      curves: {
        luma: [{ x: 0, y: 0 }, { x: 0.3, y: 0.27 }, { x: 0.72, y: 0.76 }, { x: 1, y: 1 }],
        r: [{ x: 0, y: 0 }, { x: 0.5, y: 0.52 }, { x: 1, y: 1 }],
        g: [{ x: 0, y: 0 }, { x: 0.5, y: 0.5 }, { x: 1, y: 1 }],
        b: [{ x: 0, y: 0 }, { x: 0.5, y: 0.54 }, { x: 1, y: 1 }],
      },
      chromaKey: { enabled: false, keyColor: '#00c853', similarity: 0.32, smoothness: 0.14, spillSuppress: 0.6 },
      vectorMask: { shape: 'none', featherPx: 18, invert: false, cx: 0.5, cy: 0.5, rx: 0.36, ry: 0.36 },
      scopes: {
        lumaMean: 0.46, rMean: 0.49, gMean: 0.45, bMean: 0.52,
        blackClipPct: 0.4, whiteClipPct: 1.2, skinDeviationDeg: 2.1,
        histogramLuma: [4, 10, 18, 28, 42, 65, 84, 92, 76, 58, 44, 35, 29, 20, 14, 8],
      },
      clipStartSec: 0,
      clipDurationSec: 7.5,
      blendMode: 'alpha',
      keyframes: {
        scale: [
          { timeSec: 0, value: 1.0, easing: 'ease_in_out' },
          { timeSec: 3.5, value: 1.12, easing: 'ease_out' },
        ],
      },
      aeLayers: [
        {
          id: 'ae-title-1',
          kind: 'text',
          name: '角标字幕',
          enabled: true,
          startSec: 0,
          endSec: 16,
          x: 960,
          y: 170,
          width: 480,
          height: 68,
          rotationDeg: 0,
          color: '#9fc8ef',
          accentColor: '#4c86c4',
          blend: 'alpha',
          text: 'EP.01 · CYBER PULSE',
          fontSize: 40,
          keyframes: {},
        },
      ],
      postFx: {
        bloomIntensity: 0.35,
        chromaticAberrationPx: 0.6,
        vignette: 0.22,
        scanlines: 0.08,
        filmGrain: 0.05,
        halationStrength: 0.18,
        radialBlurStrength: 0,
        halftoneStrength: 0,
        quadtreeStrength: 0,
        exposure: 1.0,
      },
    },
    motionNodes: [
      { id: 'hero/title', label: 'HeroTitle', kind: 'Text', depth: 0, sourceFile: 'video.tsx', sourceLine: 48, hasOverride: true, props: { fontSize: 56, opacity: 1, y: 180, color: '#EEF2F8' } },
      { id: 'hero/ring', label: 'CardRing3D', kind: 'CardRing', depth: 0, sourceFile: 'video.tsx', sourceLine: 72, hasOverride: true, props: { radius: 3.4, speed: 1.25, tiltDeg: 14, glow: 0.85 } },
      { id: 'hud/terminal', label: 'LyricTerminal', kind: 'Canvas', depth: 1, sourceFile: 'video.tsx', sourceLine: 109, hasOverride: false, props: { opacity: 0.92, scanlines: 0.18, accent: '#38BDF8' } },
      { id: 'post/bloom', label: 'HdrBloom', kind: 'PostFX', depth: 0, sourceFile: 'video.tsx', sourceLine: 146, hasOverride: false, props: { threshold: 0.92, intensity: 0.85, vignette: 0.28 } },
    ],
    selectedMotionNodeId: 'hero/title',
    overrides: [
      { nodeId: 'hero/title', prop: 'fontSize', value: 56, originalValue: 48, dynamic: false },
      { nodeId: 'hero/ring', prop: 'radius', value: 3.4, originalValue: 2.8, dynamic: false },
      { nodeId: 'hero/ring', prop: 'speed', value: 1.25, originalValue: 1.0, dynamic: true },
    ],
    music: {
      bpm: 132,
      scaleLock: 'C Minor',
      stepCount: 16,
      activePatternId: 'pat-1',
      patterns: [
        { id: 'pat-1', name: 'Pat 1 · Intro Pulse', bars: 1 },
        { id: 'pat-2', name: 'Pat 2 · Main Drop', bars: 2 },
        { id: 'pat-3', name: 'Pat 3 · Piano Break', bars: 2 },
      ],
      channels: [
        { id: 'ch-kick', name: '808 Kick', engine: 'drum', color: '#e11d48', steps: [true,false,false,false,true,false,false,false,true,false,false,false,true,false,true,false], muted: false, solo: false, cutoffHz: 4200, resonance: 0.2, attackMs: 2, releaseMs: 280, unison: 1, detune: 0, reverbSend: 0.05, delaySend: 0 },
        { id: 'ch-snare', name: '909 Snare', engine: 'drum', color: '#f59e0b', steps: [false,false,false,false,true,false,false,false,false,false,false,false,true,false,false,true], muted: false, solo: false, cutoffHz: 9600, resonance: 0.15, attackMs: 1, releaseMs: 190, unison: 1, detune: 0, reverbSend: 0.28, delaySend: 0.1 },
        { id: 'ch-hat', name: 'Cyber Hat', engine: 'drum', color: '#38bdf8', steps: [true,false,true,true,true,false,true,false,true,false,true,true,true,false,true,true], muted: false, solo: false, cutoffHz: 14500, resonance: 0.1, attackMs: 1, releaseMs: 65, unison: 1, detune: 0, reverbSend: 0.12, delaySend: 0.22 },
        { id: 'ch-bass', name: '4-Op FM Bass', engine: 'fm4', color: '#a855f7', steps: [true,false,false,true,false,false,true,false,true,false,false,true,false,true,false,false], muted: false, solo: false, cutoffHz: 1850, resonance: 0.42, attackMs: 6, releaseMs: 220, unison: 3, detune: 0.18, reverbSend: 0.08, delaySend: 0.14 },
        { id: 'ch-lead', name: 'Grand SF2 / Lead', engine: 'sf2', color: '#22c55e', steps: [true,false,true,false,false,true,false,false,true,false,false,true,false,false,true,false], muted: false, solo: false, cutoffHz: 7800, resonance: 0.25, attackMs: 12, releaseMs: 410, unison: 5, detune: 0.24, reverbSend: 0.42, delaySend: 0.35, sf2Preset: 'Acoustic Grand Piano' },
      ],
      selectedChannelId: 'ch-lead',
      notes: [
        { id: 'n1', channelId: 'ch-lead', pitch: 60, startStep: 0, durationSteps: 2, velocity: 0.9 },
        { id: 'n2', channelId: 'ch-lead', pitch: 63, startStep: 2, durationSteps: 2, velocity: 0.82 },
        { id: 'n3', channelId: 'ch-lead', pitch: 67, startStep: 4, durationSteps: 3, velocity: 0.94 },
        { id: 'n4', channelId: 'ch-lead', pitch: 72, startStep: 8, durationSteps: 4, velocity: 0.96 },
        { id: 'n5', channelId: 'ch-lead', pitch: 70, startStep: 12, durationSteps: 2, velocity: 0.85 },
        { id: 'n6', channelId: 'ch-lead', pitch: 67, startStep: 14, durationSteps: 2, velocity: 0.8 },
      ],
      mixer: [
        { id: 'mx-1', name: 'Drums', gainDb: -1.2, pan: 0, muted: false, solo: false, sidechainSource: null, sidechainActive: false, peakL: 0.82, peakR: 0.79 },
        { id: 'mx-2', name: 'FM Bass', gainDb: -2.4, pan: 0, muted: false, solo: false, sidechainSource: '808 Kick', sidechainActive: true, peakL: 0.71, peakR: 0.71 },
        { id: 'mx-3', name: 'SF2 Lead', gainDb: -3.0, pan: 0.14, muted: false, solo: false, sidechainSource: '808 Kick', sidechainActive: true, peakL: 0.62, peakR: 0.68 },
        { id: 'mx-4', name: 'FX Bus', gainDb: -6.5, pan: -0.1, muted: false, solo: false, sidechainSource: null, sidechainActive: false, peakL: 0.44, peakR: 0.49 },
      ],
      masterLufs: -14.0,
      masterPeakDb: -1.1,
    },
    forge3d: {
      nodes: [
        { id: 'mech-root', name: 'MechaRig_Root', opKind: 'group', depth: 0, materialId: 'mat-armor' },
        { id: 'torso-sdf', name: 'Torso_SmoothSDF', opKind: 'sdf_union', depth: 1, materialId: 'mat-armor' },
        { id: 'visor-sub', name: 'Visor_Carve', opKind: 'sdf_subtract', depth: 2, materialId: 'mat-visor' },
        { id: 'pauldron-ex', name: 'Pauldron_BevelExtrude', opKind: 'extrude', depth: 1, materialId: 'mat-armor' },
        { id: 'thruster-lathe', name: 'Thruster_Lathe', opKind: 'lathe', depth: 1, materialId: 'mat-chrome' },
      ],
      selectedNodeId: 'torso-sdf',
      materials: [
        { id: 'mat-armor', name: 'Obsidian Armor', baseColor: '#1f2937', metallic: 0.82, roughness: 0.28, emissive: 0.05, transmission: 0, ior: 1.5 },
        { id: 'mat-visor', name: 'Crimson Glass', baseColor: '#e11d48', metallic: 0.1, roughness: 0.08, emissive: 1.6, transmission: 0.72, ior: 1.52 },
        { id: 'mat-chrome', name: 'Brushed Titanium', baseColor: '#cbd5e1', metallic: 0.96, roughness: 0.18, emissive: 0, transmission: 0, ior: 1.5 },
      ],
      skeletonJoints: [
        { id: 'j-pelvis', name: 'pelvis', parent: null },
        { id: 'j-spine', name: 'spine_01', parent: 'j-pelvis' },
        { id: 'j-arm-l', name: 'arm_L (2-Bone IK)', parent: 'j-spine', ikTarget: 'ik_hand_L' },
        { id: 'j-arm-r', name: 'arm_R (2-Bone IK)', parent: 'j-spine', ikTarget: 'ik_hand_R' },
        { id: 'j-antenna', name: 'antenna_spring', parent: 'j-spine' },
      ],
      animations: [
        { id: 'anim-walk', name: 'WalkCycle_132BPM', durationSec: 1.82, beatSync: true },
        { id: 'anim-wave', name: 'HeroWave_IK', durationSec: 2.4, beatSync: false },
        { id: 'anim-idle', name: 'HoverIdle_Spring', durationSec: 3.6, beatSync: true },
      ],
      activeAnimationId: 'anim-walk',
      vertexCount: 18420,
      triangleCount: 34910,
      lastGlbPath: null,
    },
    perf: {
      frame: 142,
      totalMicros: 2180,
      fps: 458.7,
      vramMb: 312,
      drawCalls: 42,
      drawCommands: 186,
      ribbonVertices: 12480,
      particleCount: 24000,
      wireframeEdges: 6400,
      passes: [
        { name: 'Script/QuickJS', micros: 340 },
        { name: 'Mesh3D+Skin+Shadow', micros: 680 },
        { name: 'Geom2D+Canvas', micros: 410 },
        { name: 'NLE Key+Mask+Grade', micros: 290 },
        { name: 'Kawase HDR Bloom', micros: 260 },
        { name: 'ToneMap+Present', micros: 200 },
      ],
    },
    inbox: [
      {
        id: 'req-101',
        status: 'question',
        prompt: '右上角终端文字和发丝有轻微重叠，请把终端右移并加一点玻璃背板模糊',
        frame: 142,
        seconds: 2.367,
        hitNodeId: 'hud/terminal',
        sourceRef: 'video.tsx:109',
        maskKind: 'brush',
        createdAt: '2m ago',
        question: {
          id: 'q-1',
          prompt: '确认终端玻璃面板样式偏好？(AI Agent asking)',
          options: [
            { id: 'opt-a', label: 'A. 磨砂深蓝玻璃 + 细青色描边 (推荐)' },
            { id: 'opt-b', label: 'B. 纯黑半透明 75% 无模糊' },
            { id: 'opt-c', label: 'C. 仅右移 48px，保持原样式' },
          ],
        },
      },
      {
        id: 'req-100',
        status: 'done',
        prompt: '把主标题字体放大到 56 并提高进场对比度',
        frame: 36,
        seconds: 0.6,
        hitNodeId: 'hero/title',
        sourceRef: 'video.tsx:48',
        maskKind: 'box',
        createdAt: '11m ago',
        summary: '已更新 hero/title fontSize=56 并通过 visual_audit 零裁切检查。',
      },
    ],
    diagnostics: {
      hotReloadError: null,
      auditWarnings: [
        { id: 'w1', severity: 'info', code: 'DETERMINISM_OK', message: 'Dual-render verification passed: determinism_max_diff = 0' },
        { id: 'w2', severity: 'warn', code: 'LUFS_PEAK', message: 'Section 02 transient reaches -0.8 dBTP (target <= -1.0 dBTP)', frame: 440 },
      ],
      lastDeterminismDiff: 0,
    },
  };
}

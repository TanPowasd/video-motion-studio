/** @jsxImportSource @vmotion/sdk */
import {
  Video,
  Section,
  Text,
  Scene3D,
  PointCloud,
  Wireframe,
  CardRing,
  CardTexture,
  Canvas,
  PostFX,
  GlassPanel,
  PythonLayer,
  WebLayer,
  hdrBloom,
  waterReflection,
  crtScanlines,
  pvStylize,
  ease,
  hdr,
  hex,
  mixColor,
  beat,
  formatTimecode,
  type VideoConfig,
  type PrepareContext,
  type Clock,
  type AudioFrame,
} from "@vmotion/sdk";

export const config: VideoConfig = {
  title: "world.execute(me); // Code-First Cyber PV",
  width: 1920,
  height: 1080,
  fps: 60,
  duration: 8.0,
  bpm: 144,
  seed: 20260417,
  audio: "./bgm.vmmusic.json",
  lyrics: "./lyrics.lrc",
  background: "#04070F",
  parameters: {
    ringRadius: {
      type: "number",
      default: 3.25,
      min: 2.4,
      max: 5.2,
      step: 0.05,
      label: "Memory Ring Radius",
    },
    bloomGain: {
      type: "number",
      default: 0.58,
      min: 0.15,
      max: 1.6,
      step: 0.05,
      label: "HDR Bloom Gain",
    },
    enableEscapeHatches: {
      type: "boolean",
      default: false,
      label: "Enable Python SHM & WebView2 Layers (Trusted Workspace)",
    },
  },
};

const HAIR_STRANDS = 1200;
const HAIR_PTS = 8;

/**
 * Deterministic pre-simulation cached by content hash in `.vmotion/cache/`:
 * - 8,400-point 3D cyber-idol humanoid + orbital data halo (cyan & crimson HDR palettes)
 * - 1,200-anchor flowing hair spline rest geometry & harmonic flow parameters
 * - 3D astrolabe wireframe cage edges
 */
export function prepare(ctx: PrepareContext) {
  const rng = ctx.rng("world-execute-sim");

  const particleCount = 8400;
  const humanoidCyan = new Float32Array(particleCount * 8);
  const humanoidCrimson = new Float32Array(particleCount * 8);

  const writeParticle = (
    idx: number,
    x: number,
    y: number,
    z: number,
    size: number,
    cCyan: readonly [number, number, number, number],
    cCrim: readonly [number, number, number, number],
  ) => {
    const o = idx * 8;
    humanoidCyan[o] = x;
    humanoidCyan[o + 1] = y;
    humanoidCyan[o + 2] = z;
    humanoidCyan[o + 3] = size;
    humanoidCyan[o + 4] = cCyan[0];
    humanoidCyan[o + 5] = cCyan[1];
    humanoidCyan[o + 6] = cCyan[2];
    humanoidCyan[o + 7] = cCyan[3];

    humanoidCrimson[o] = x;
    humanoidCrimson[o + 1] = y;
    humanoidCrimson[o + 2] = z;
    humanoidCrimson[o + 3] = size;
    humanoidCrimson[o + 4] = cCrim[0];
    humanoidCrimson[o + 5] = cCrim[1];
    humanoidCrimson[o + 6] = cCrim[2];
    humanoidCrimson[o + 7] = cCrim[3];
  };

  let cursor = 0;

  // 1. Sculpted head & luminous visor crown (1,100 pts)
  for (let i = 0; i < 1100; i++) {
    const u = rng.range(-1, 1);
    const theta = rng.range(0, Math.PI * 2);
    const rShell = Math.sqrt(Math.max(0, 1 - u * u));
    const rx = 0.25 * rShell * Math.cos(theta);
    const ry = 0.29 * u + 1.24;
    const rz = 0.27 * rShell * Math.sin(theta);
    const isVisor = Math.abs(u - 0.08) < 0.14 && rz > 0.14;
    const sz = isVisor ? 0.025 : rng.range(0.013, 0.021);
    writeParticle(
      cursor++,
      rx,
      ry,
      rz,
      sz,
      isVisor ? [1.25, 2.1, 2.6, 0.96] : [0.14, 0.85, 1.48, 0.80],
      isVisor ? [2.5, 0.72, 1.08, 0.96] : [1.60, 0.14, 0.42, 0.80],
    );
  }

  // 2. Sculpted neck, shoulders & hourglass cyber torso (1,900 pts)
  for (let i = 0; i < 1900; i++) {
    const h = rng.range(0, 1); // 0 = waist, 1 = shoulder/neck
    const y = 0.14 + h * 0.84;
    const waistProfile =
      h < 0.35
        ? 0.24 + (0.35 - h) * 0.22
        : h < 0.85
          ? 0.24 + (h - 0.35) * 0.44
          : 0.13 + (1.0 - h) * 1.4;
    const theta = rng.range(0, Math.PI * 2);
    const rx = waistProfile * 0.86 * Math.cos(theta);
    const rz = waistProfile * 0.56 * Math.sin(theta);
    const isCore = Math.hypot(rx, y - 0.68, rz - 0.14) < 0.14;
    writeParticle(
      cursor++,
      rx,
      y,
      rz,
      isCore ? 0.028 : rng.range(0.013, 0.021),
      isCore ? [1.25, 2.05, 2.45, 0.95] : [0.12, 0.75, 1.38, 0.76],
      isCore ? [2.35, 0.85, 1.15, 0.95] : [1.45, 0.14, 0.38, 0.76],
    );
  }

  // 3. Outstretched expressive cyber-idol arms (1,100 pts)
  for (let i = 0; i < 1100; i++) {
    const side = i % 2 === 0 ? 1 : -1;
    const t = rng.range(0, 1);
    const ax = side * (0.34 + t * 0.82);
    const ay = 0.82 - t * 0.24 + Math.sin(t * Math.PI) * 0.12;
    const az = 0.06 + t * 0.28 * side;
    const rad = 0.075 * (1.0 - t * 0.35);
    const phi = rng.range(0, Math.PI * 2);
    const isCuff = t > 0.86;
    writeParticle(
      cursor++,
      ax + Math.cos(phi) * rad * 0.4,
      ay + Math.sin(phi) * rad,
      az + Math.cos(phi) * rad,
      isCuff ? 0.025 : 0.015,
      isCuff ? [0.95, 1.75, 2.2, 0.90] : [0.16, 0.82, 1.42, 0.72],
      isCuff ? [2.2, 0.68, 1.0, 0.90] : [1.52, 0.18, 0.42, 0.72],
    );
  }

  // 4. Flowing digital skirt & draped ribbon lattice (2,100 pts)
  for (let i = 0; i < 2100; i++) {
    const v = rng.range(0, 1); // 0 = waist, 1 = hem
    const theta = rng.range(0, Math.PI * 2);
    const pleat = 1.0 + 0.12 * Math.sin(theta * 12.0 + v * 3.0);
    const r = (0.26 + v * 0.82) * pleat;
    const y = 0.14 - v * 1.12;
    const x = Math.cos(theta) * r;
    const z = Math.sin(theta) * r * 0.86;
    const isHem = v > 0.88;
    writeParticle(
      cursor++,
      x,
      y,
      z,
      isHem ? 0.026 : rng.range(0.013, 0.021),
      isHem ? [0.85, 1.85, 2.35, 0.92] : [0.10 + v * 0.24, 0.70 + v * 0.52, 1.52, 0.72],
      isHem ? [2.35, 0.65, 1.05, 0.92] : [1.48 + v * 0.65, 0.12 + v * 0.22, 0.38 + v * 0.22, 0.72],
    );
  }

  // 5. Orbital data halo & starfield (remaining 2,200 pts)
  while (cursor < particleCount) {
    const isHalo = cursor < 7300;
    if (isHalo) {
      const ang = rng.range(0, Math.PI * 2);
      const rad = rng.range(1.48, 2.55);
      const y = 0.52 + rng.gaussian() * 0.18 + Math.sin(ang * 3.0) * 0.22;
      writeParticle(
        cursor++,
        Math.cos(ang) * rad,
        y,
        Math.sin(ang) * rad,
        rng.range(0.013, 0.024),
        [0.32, 1.25, 1.95, 0.78],
        [1.95, 0.24, 0.62, 0.78],
      );
    } else {
      const ang = rng.range(0, Math.PI * 2);
      const rad = rng.range(4.2, 9.5);
      const y = rng.range(-1.6, 4.2);
      writeParticle(
        cursor++,
        Math.cos(ang) * rad,
        y,
        Math.sin(ang) * rad,
        rng.range(0.018, 0.036),
        [0.28, 1.05, 1.75, 0.65],
        [1.75, 0.22, 0.55, 0.65],
      );
    }
  }

  // 6. 1,200-anchor flowing hair splines radiating from the cyber-idol head anchor (960, 290)
  const hairAnchors = new Float32Array(HAIR_STRANDS * 2);
  const hairMeta = new Float32Array(HAIR_STRANDS * 4); // [length, baseAngle, phase, speed]
  for (let s = 0; s < HAIR_STRANDS; s++) {
    const side = s % 2 === 0 ? 1 : -1;
    const u = s / HAIR_STRANDS;
    const crownAng = -Math.PI * 0.5 + side * (0.12 + rng.range(0, 1.38));
    const ax = 960 + Math.cos(crownAng) * rng.range(26, 68);
    const ay = 286 + Math.sin(crownAng) * rng.range(18, 52);
    hairAnchors[s * 2] = ax;
    hairAnchors[s * 2 + 1] = ay;

    const flowLen = rng.range(160, 520) * (0.65 + 0.35 * Math.sin(u * Math.PI));
    const flowDir = Math.PI * 0.5 + side * rng.range(0.28, 1.18);
    hairMeta[s * 4] = flowLen;
    hairMeta[s * 4 + 1] = flowDir;
    hairMeta[s * 4 + 2] = rng.range(0, Math.PI * 2);
    hairMeta[s * 4 + 3] = rng.range(1.6, 3.8);
  }

  // 7. 3D orbital wireframe cage (3 tilted rings + 8 meridian ribs)
  const edgeCoords: number[] = [];
  const pushRing = (rad: number, segs: number, tiltX: number, tiltZ: number, yOff: number) => {
    const cx = Math.cos(tiltX),
      sx = Math.sin(tiltX);
    const cz = Math.cos(tiltZ),
      sz = Math.sin(tiltZ);
    const rot = (x: number, y: number, z: number): [number, number, number] => {
      const y1 = y * cx - z * sx;
      const z1 = y * sx + z * cx;
      return [x * cz - y1 * sz, x * sz + y1 * cz + yOff, z1];
    };
    for (let i = 0; i < segs; i++) {
      const a0 = (i / segs) * Math.PI * 2;
      const a1 = ((i + 1) / segs) * Math.PI * 2;
      const p0 = rot(Math.cos(a0) * rad, 0, Math.sin(a0) * rad);
      const p1 = rot(Math.cos(a1) * rad, 0, Math.sin(a1) * rad);
      edgeCoords.push(p0[0], p0[1], p0[2], p1[0], p1[1], p1[2]);
    }
  };
  pushRing(2.15, 48, 0.32, 0.14, 0.38);
  pushRing(2.58, 56, -0.45, 0.28, 0.38);
  pushRing(3.05, 64, 0.16, -0.36, 0.22);

  // Add vertical octahedral diamond ribs around the core
  const ribTop: [number, number, number] = [0, 2.35, 0];
  const ribBot: [number, number, number] = [0, -1.25, 0];
  for (let i = 0; i < 8; i++) {
    const a = (i / 8) * Math.PI * 2;
    const m: [number, number, number] = [Math.cos(a) * 1.95, 0.45, Math.sin(a) * 1.95];
    edgeCoords.push(ribTop[0], ribTop[1], ribTop[2], m[0], m[1], m[2]);
    edgeCoords.push(m[0], m[1], m[2], ribBot[0], ribBot[1], ribBot[2]);
  }

  return {
    humanoidCyan,
    humanoidCrimson,
    hairAnchors,
    hairMeta,
    cageEdges: new Float32Array(edgeCoords),
    flipSec: beat(8, 144), // Exact beat 8 drop = 3.3333s
  };
}

function drawMemoryCard(
  ctx: any,
  cardIndex: number,
  t: number,
  audio: AudioFrame,
  isCrimson: boolean,
) {
  const w = 480;
  const h = 270;
  const primary = isCrimson ? "#FF2A55" : "#22D3EE";
  const secondary = isCrimson ? "#FDA4AF" : "#A5F3FC";
  const bg = isCrimson ? "#12060D" : "#06111F";

  ctx.clear(bg);
  ctx.drawGrid(18, 18, w - 36, h - 36, 8, 4, 1.0, isCrimson ? "#FF2A5533" : "#22D3EE33");
  ctx.drawBracketBox(12, 12, w - 24, h - 24, 16, 2.0, primary);

  const cx = w * 0.5;
  const cy = h * 0.52;
  const pulse = audio.beat.pulse;

  if (cardIndex % 3 === 0) {
    // Live miniature waveform + radial pulse
    ctx.setBlendMode("Additive");
    ctx.radialGlow(cx, cy, 8, 96 + pulse * 30, primary, 2.2);
    const pts = new Float32Array(96 * 2);
    for (let i = 0; i < 96; i++) {
      const sample = audio.waveform[(i * 5) % audio.waveform.length] || 0;
      pts[i * 2] = 28 + (i / 95) * (w - 56);
      pts[i * 2 + 1] = cy + sample * 72 + Math.sin(i * 0.25 + t * 7.0 + cardIndex) * 14;
    }
    ctx.drawPolylines(pts, { pointsPerLine: 96, width: 2.6, feather: 1.1, color: primary, endColor: secondary, blend: "Additive" });
  } else if (cardIndex % 3 === 1) {
    // Rotating polar spectrum radar
    ctx.drawRadialRays(cx, cy, 48, {
      innerRadius: 24,
      outerRadius: 96 + pulse * 26,
      startAngle: t * 1.4 + cardIndex,
      weights: audio.spectrum,
      width: 2.2,
      color: primary,
      endColor: secondary,
      blend: "Additive",
    });
    ctx.setBlendMode("Alpha");
    ctx.roundedRect(cx - 24, cy - 24, 48, 48, 24, bg, secondary, 2.0);
  } else {
    // Lissajous harmonic core memory trace
    const pts = new Float32Array(120 * 2);
    for (let i = 0; i < 120; i++) {
      const u = (i / 119) * Math.PI * 2;
      pts[i * 2] = cx + Math.sin(u * 3 + t * 2.4 + cardIndex) * 150;
      pts[i * 2 + 1] = cy + Math.sin(u * 2 + t * 1.7) * 82;
    }
    ctx.drawPolylines(pts, { pointsPerLine: 120, width: 2.4, feather: 1.0, color: secondary, endColor: primary, blend: "Additive" });
    ctx.drawCrosshair(cx, cy, 28, 1.5, primary);
  }

  // Header status bar & sector pips (rendered directly via DrawStream RoundedRect2D)
  ctx.setBlendMode("Alpha");
  ctx.roundedRect(22, 20, w - 44, 18, 3, isCrimson ? "#FF2A5528" : "#22D3EE28", primary, 1.0);
  for (let p = 0; p < 6; p++) {
    ctx.roundedRect(30 + p * 18, 25, 10, 8, 2, p === cardIndex ? secondary : primary);
  }
  ctx.roundedRect(w - 110, 25, 80 * (0.35 + pulse * 0.65), 8, 2, secondary);
}

function drawPvCanvas(
  ctx: any,
  clock: Clock,
  audio: AudioFrame,
  prepared: ReturnType<typeof prepare>,
  isCrimson: boolean,
) {
  const t = clock.globalSeconds;
  const pulse = Math.max(audio.beat.pulse, audio.musicTriggers?.kick ?? 0);
  const bass = audio.bands.bass;

  const primary = isCrimson ? hdr(1.85, 0.16, 0.42, 0.95) : hdr(0.14, 1.35, 1.95, 0.95);
  const accent = isCrimson ? hdr(2.2, 0.65, 0.92, 0.95) : hdr(0.62, 1.85, 2.35, 0.95);
  const dimGrid = isCrimson ? "#FF1E4D24" : "#22D3EE24";
  const brightInk = isCrimson ? "#FF2A55" : "#38BDF8";

  // 1. Swiss architectural viewport grid + targeting brackets
  ctx.setBlendMode("Alpha");
  ctx.drawGrid(64, 44, 1792, 992, 12, 6, 1.0, dimGrid);
  ctx.drawBracketBox(52, 36, 1816, 1008, 28, 2.0, brightInk);
  ctx.drawCrosshair(960, 425, 24 + pulse * 10, 1.5, brightInk);

  // 2. Central radial energy halo & spectrum burst behind the 3D humanoid
  ctx.setBlendMode("Additive");
  ctx.radialGlow(960, 415, 26, 300 + pulse * 95 + bass * 80, isCrimson ? "#FF1E4D2C" : "#22D3EE2C", 2.5);
  ctx.drawRadialRays(960, 415, 96, {
    innerRadius: 175,
    outerRadius: 380 + pulse * 68,
    startAngle: t * (isCrimson ? -0.65 : 0.42),
    weights: audio.spectrum,
    width: 1.5,
    feather: 0.9,
    color: isCrimson ? hdr(1.35, 0.12, 0.34, 0.65) : hdr(0.12, 0.95, 1.55, 0.65),
    endColor: accent,
    blend: "Additive",
  });

  // 3. 1,200 flowing cyber hair splines (deformed smoothly by wind harmonics + audio bass)
  const hairVerts = new Float32Array(HAIR_STRANDS * HAIR_PTS * 2);
  const anchors = prepared.hairAnchors;
  const meta = prepared.hairMeta;
  const gust = 1.0 + bass * 0.85 + pulse * 0.55;
  const swirlSign = isCrimson ? -1.0 : 1.0;

  for (let s = 0; s < HAIR_STRANDS; s++) {
    const ax = anchors[s * 2];
    const ay = anchors[s * 2 + 1];
    const len = meta[s * 4];
    const dir = meta[s * 4 + 1];
    const phase = meta[s * 4 + 2];
    const speed = meta[s * 4 + 3];
    const cosD = Math.cos(dir);
    const sinD = Math.sin(dir);
    const perpX = -sinD;
    const perpY = cosD;

    const baseOut = s * HAIR_PTS * 2;
    for (let k = 0; k < HAIR_PTS; k++) {
      const f = k / (HAIR_PTS - 1);
      const wave =
        Math.sin(f * 5.2 - t * speed * 1.45 + phase) * 26.0 * f * f * gust +
        Math.cos(f * 9.0 + t * speed * 0.9 * swirlSign + phase * 1.7) * 11.0 * f;
      const lift = -Math.pow(f, 1.5) * (isCrimson ? 64.0 : 28.0) * (0.5 + 0.5 * pulse);
      hairVerts[baseOut + k * 2] = ax + cosD * len * f + perpX * wave;
      hairVerts[baseOut + k * 2 + 1] = ay + sinD * len * f + perpY * wave + lift;
    }
  }
  ctx.drawPolylines(hairVerts, {
    pointsPerLine: HAIR_PTS,
    width: 0.95,
    feather: 0.8,
    color: isCrimson ? hdr(1.35, 0.12, 0.34, 0.16) : hdr(0.10, 0.95, 1.55, 0.16),
    endColor: isCrimson ? hdr(2.0, 0.48, 0.82, 0.04) : hdr(0.45, 1.45, 2.1, 0.04),
    blend: "Additive",
  });

  // 4. Dual mirrored FFT spectrum bars on left & right flanks (64 bars per side)
  const bars = 48;
  const topY = 200;
  const barStep = 13.5;
  for (let i = 0; i < bars; i++) {
    const bin = Math.min(127, Math.floor((i / bars) * 96));
    const energy = Math.min(1.0, (audio.spectrum[bin] || 0) * 1.35 + 0.05);
    const barW = 14 + energy * 150;
    const y = topY + i * barStep;
    const col = i % 6 === 0 ? accent : primary;
    ctx.rect(76, y, barW, 6.5, col);
    ctx.rect(1844 - barW, y, barW, 6.5, col);
  }

  // 5. Crisp HDR Oscilloscope Waveform spanning the horizon (y = 835)
  const waveSamples = 256;
  const wavePts = new Float32Array(waveSamples * 2);
  const waveEcho = new Float32Array(waveSamples * 2);
  for (let i = 0; i < waveSamples; i++) {
    const x = 110 + (i / (waveSamples - 1)) * 1700;
    const sIdx = Math.min(511, i * 2);
    const amp = (audio.waveform[sIdx] || 0) * (95 + pulse * 45);
    const carrier = Math.sin(i * 0.18 + t * 14.0) * (6.0 + bass * 14.0);
    wavePts[i * 2] = x;
    wavePts[i * 2 + 1] = 835 + amp + carrier;
    waveEcho[i * 2] = x;
    waveEcho[i * 2 + 1] = 835 - (amp + carrier) * 0.45;
  }
  ctx.drawPolylines(waveEcho, {
    pointsPerLine: waveSamples,
    width: 1.6,
    feather: 1.2,
    color: isCrimson ? "#FB718555" : "#38BDF855",
    endColor: isCrimson ? "#FF1E4D55" : "#22D3EE55",
    blend: "Additive",
  });
  ctx.drawPolylines(wavePts, {
    pointsPerLine: waveSamples,
    width: 3.0,
    feather: 1.2,
    color: primary,
    endColor: accent,
    blend: "Additive",
  });

  // 6. Bottom beat timeline progress bar
  ctx.setBlendMode("Alpha");
  ctx.rect(120, 1024, 1680, 6, "#1E293B");
  ctx.rect(120, 1024, Math.max(8, 1680 * clock.progress), 6, brightInk);
}

export default function WorldExecutePV(
  clock: Clock,
  audio: AudioFrame,
  prepared: ReturnType<typeof prepare>,
  params: Record<string, any>,
) {
  const t = clock.globalSeconds;
  const flipSec = prepared.flipSec; // Exact beat 8 (3.3333s)
  const isCrimson = t >= flipSec;
  const pulse = Math.max(audio.beat.pulse, audio.musicTriggers?.kick ?? 0);
  const ringRadius = Number(params?.ringRadius ?? 3.25);
  const bloomGain = Number(params?.bloomGain ?? 0.58);
  const enableEscape = Boolean(params?.enableEscapeHatches);

  // Smooth cinematic orbital camera with subtle beat-synced zoom punch
  const orbitAngle = t * 0.46 - 0.35;
  const camDist = (isCrimson ? 6.35 : 6.75) - pulse * 0.22;
  const camEye: [number, number, number] = [
    Math.sin(orbitAngle) * camDist,
    0.92 + Math.sin(t * 0.7) * 0.24,
    Math.cos(orbitAngle) * camDist,
  ];
  const camRoll = isCrimson ? Math.sin(t * 2.4) * 0.036 : Math.sin(t * 0.9) * 0.012;

  const paletteColor = isCrimson ? "#FF1E4D" : "#22D3EE";
  const ringBorder = isCrimson ? hdr(2.1, 0.20, 0.48, 1.0) : hdr(0.18, 1.45, 2.15, 1.0);
  const cardIndices = [0, 1, 2, 3, 4, 5];
  const lyricLine = audio.lyrics?.text ?? "world.execute(me);";
  const statusStr = `ACT ${isCrimson ? "02 // EXEC" : "01 // INIT"}  |  BEAT ${String(audio.beat.index + 1).padStart(2, "0")}  |  ${formatTimecode(t, 60)}`;

  return (
    <Video id="world-execute-root" background={isCrimson ? "#09030B" : "#04070F"}>
      <PostFX
        id="pv-postfx"
        clearColor={isCrimson ? "#09030B" : "#04070F"}
        passes={[
          hdrBloom({
            threshold: 1.05,
            softKnee: 0.45,
            intensity: bloomGain + pulse * 0.24,
            mipLevels: 4,
          }),
          waterReflection({
            horizon: 0.79,
            rippleStrength: 0.007 + pulse * 0.003,
            rippleFrequency: 44.0,
            reflectivity: 0.48,
          }),
          crtScanlines({
            opacity: 0.055,
            chromaticAberrationPx: 0.55 + pulse * 1.1,
            vignette: 0.22,
          }),
          pvStylize({
            film_grain: 0.012,
            halation_strength: isCrimson ? 0.22 : 0.14,
          }),
        ]}
      >
        <Scene3D
          id="cyber-stage-3d"
          camera={{
            eye: camEye,
            target: [0, 0.32, 0],
            fovYDeg: 44,
            rollRad: camRoll,
          }}
        >
          <PointCloud
            id="humanoid-cloud"
            data={isCrimson ? prepared.humanoidCrimson : prepared.humanoidCyan}
            stride={8}
            additive
            rotation={[0, t * (isCrimson ? 0.62 : 0.36), 0]}
            position={[0, 0.22 + Math.sin(t * 2.2) * 0.07, 0]}
          />

          <Wireframe
            id="orbital-cage"
            edges={prepared.cageEdges}
            stride={6}
            color={paletteColor}
            glow={1.15 + pulse * 0.45}
            widthPx={1.25}
            featherPx={0.85}
            rotation={[t * 0.18, -t * 0.34, t * 0.12]}
          />

          <CardRing
            id="memory-ring"
            radius={ringRadius}
            cardWidth={1.48}
            cardHeight={0.84}
            rotationY={t * (isCrimson ? -0.55 : 0.40)}
            tiltX={isCrimson ? 0.08 : -0.05}
            yOffset={0.42}
            borderColor={ringBorder}
            borderWidth={0.022}
            cornerRadius={0.05}
          >
            {cardIndices.map((idx) => (
              <CardTexture
                key={idx}
                id={`memory-card-${idx}`}
                width={480}
                height={270}
                clearColor={isCrimson ? "#12060D" : "#06111F"}
                opacity={0.92}
              >
                <Canvas
                  width={480}
                  height={270}
                  draw={(cCtx: any) => drawMemoryCard(cCtx, idx, t, audio, isCrimson)}
                />
              </CardTexture>
            ))}
          </CardRing>
        </Scene3D>

        <Canvas
          id="pv-binary-stream"
          width={1920}
          height={1080}
          draw={(ctx: any, c: Clock, a: AudioFrame) => drawPvCanvas(ctx, c, a, prepared, isCrimson)}
        />

        {/* Escape Hatches (enabled cleanly via Studio param when workspace is trusted) */}
        <PythonLayer
          id="py-fractal-accent"
          src="./sim.py"
          x={1524}
          y={148}
          width={320}
          height={180}
          opacity={0.86}
          blend="Additive"
          enabled={enableEscape}
          params={{ mode: isCrimson ? "crimson" : "cyan", beat: pulse }}
        />

        <WebLayer
          id="web-telemetry-hud"
          src="./hud.html"
          x={76}
          y={612}
          width={420}
          height={200}
          opacity={0.92}
          transparent={true}
          enabled={enableEscape}
          params={{ act: isCrimson ? 2 : 1, accent: paletteColor }}
        />

        {/* Bottom Frosted Terminal Glass Dock */}
        <GlassPanel
          id="terminal-dock"
          cx={960}
          cy={952}
          width={1680}
          height={116}
          cornerRadius={8}
          blurRadiusPx={14}
          refractionPx={3}
          tint={isCrimson ? "#14040DDD" : "#040A18DD"}
          borderColor={paletteColor}
          borderWidth={1.6}
        />

        {/* Act I: Cold-Cyan Initialization (static literal props ready for Studio Overrides & oxc AST Write-Back) */}
        <Section id="act-cyan-init" start={0} duration={flipSec}>
          <Text
            id="hero-title"
            x={96}
            y={56}
            width={920}
            height={68}
            fontSize={42}
            weight={900}
            family="mono"
            align="left"
            color="#38BDF8"
            glowRadius={2.0}
          >
            ping User // world.execute(me);
          </Text>
          <Text
            id="hero-subtitle"
            x={96}
            y={114}
            width={820}
            height={36}
            fontSize={18}
            weight={600}
            family="mono"
            align="left"
            color="#94A3B8"
          >
            INIT.SYS // 144 BPM · 8,400 PT CLOUD · 1,200 HAIR SPLINES · RTT RING
          </Text>
        </Section>

        {/* Act II: Beat-Synced Surgical Crimson Palette Flip */}
        <Section id="act-crimson-exec" start={flipSec} duration={8.0 - flipSec}>
          <Text
            id="exec-title"
            x={96}
            y={56}
            width={960}
            height={68}
            fontSize={42}
            weight={900}
            family="mono"
            align="left"
            color="#FF2A55"
            glowRadius={2.4}
          >
            EXECUTION // world.execute(me);
          </Text>
          <Text
            id="exec-subtitle"
            x={96}
            y={114}
            width={820}
            height={36}
            fontSize={18}
            weight={600}
            family="mono"
            align="left"
            color="#FDA4AF"
          >
            OVERDRIVE // BEAT-SYNCED CRIMSON FLIP · 6X SUB-SCENE RTT CARDS
          </Text>
        </Section>

        <Text
          id="status-readout"
          x={1220}
          y={58}
          width={604}
          height={42}
          fontSize={20}
          weight={700}
          family="mono"
          align="right"
          color="#E2E8F0"
        >
          {statusStr}
        </Text>

        <Text
          id="lyric-terminal"
          x={148}
          y={908}
          width={1624}
          height={64}
          fontSize={38}
          weight={800}
          family="mono"
          align="center"
          color="#F8FAFC"
          glowRadius={1.6}
        >
          {`> ${lyricLine}`}
        </Text>

        <Text
          id="footer-meta"
          x={148}
          y={968}
          width={1624}
          height={34}
          fontSize={16}
          weight={600}
          family="mono"
          align="center"
          color={isCrimson ? "#FDA4AF" : "#7DD3FC"}
        >
          {`VMOTION V2 TSX ENGINE // OXC + QUICKJS-NG · BINARY CANVAS STREAM · DETERMINISTIC SEED ${config.seed}`}
        </Text>
      </PostFX>
    </Video>
  );
}

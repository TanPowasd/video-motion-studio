---
name: vmotion
description: Author, edit, audit, and export programmable PV motion graphics, multi-track AI NLE edits (PR/DaVinci + FCPXML/OTIO), AI music (FL Studio patterns/synths/SF2 + MIDI/Stems), and AI 3D models/rigs (Parametric/SDF -> Blender .glb) with Vmotion v2. Use whenever creating or modifying video.tsx, .vmotion.json, .vmmusic.json, .vm3d.json, .fcpxml, or .otio projects. Follow Files First -> CLI Second -> Compact 15-Tool MCP Last.
---

# Vmotion v2 Agent Skill

Vmotion v2 is a native Rust + C++20 GPU audio-visual workstation (`vmotion` CLI + `vmotion-studio` desktop app). **Vmotion never calls AI models** — you author local project files directly, and Studio, CLI, and MCP share one project service, validation pipeline, atomic write journal, and `Ctrl+Z` undo stack.

---

## 1. Golden Workflow: Files First -> CLI Second -> Compact MCP Last

| Priority | Channel | When to use |
|---|---|---|
| **1 (Default)** | **Edit project files directly** (`video.tsx`, `.vmotion.json`, `.vmmusic.json`, `.vm3d.json`, `.wgsl`, `.py`) | 95% of authoring. Plain Git diffs, zero schema bloat, `< 50ms` Studio hot-reload (invalid edits keep the last good frame and report file:line diagnostics). |
| **2 (Verify & Build)** | **`vmotion` native CLI** (`< 30ms` startup) | `doctor`, `init`, `validate`, `inspect`, `probe`, `sample`, `snapshot`, `audit`, `diff`, `writeback`, `inbox`, `render`, `export`, `schema`. |
| **3 (Live Co-Edit)** | **`vmotion mcp`** (15 orthogonal tools, `< 4KB` catalog) | Live Studio Canvas Inbox requests, playhead/selection context, atomic NLE/project patches, or MCP-only clients. |

### CLI Quick Reference

```text
vmotion doctor                                                        # Check GPU, FFmpeg, HW encoders, fonts
vmotion init <path> --template tsx-pv|nle-edit|music-pv|model3d|geometry|antibody|glass
vmotion validate <project>                                            # Static + asset check (exit 2 on errors)
vmotion inspect <project>                                             # Structure, tracks, sections, diagnostics
vmotion probe <media> [--cuts] [--beats]                              # Video/audio/image/glTF/MIDI/SF2 metadata
vmotion schema [--topic overview|tsx|nle|music|model3d]               # Compact on-demand IR reference (<3KB)
vmotion sample <project> --every-section --cols 4 -o .vmotion/sheet.png
vmotion snapshot <project> --time 2.5 -o .vmotion/hero.png            # Full-res single frame (--frame N also ok)
vmotion audit <project>                                               # Black frames, clipping, scopes, LUFS, determinism
vmotion diff <project> --frame 90 -o .vmotion/diff.png                # Side-by-side + heatmap diff vs baseline
vmotion writeback <project> [--apply]                                 # oxc AST literal write-back from overrides.json
vmotion inbox list|get|reply <project>                                # Handle GPU Canvas Inbox brush/box requests
vmotion render <project> -o out.mp4 [--codec h264|hevc|av1] [--speed fast|balanced|quality] [--bitrate 18M] [--range 0..6] [--width W --height H]
vmotion export <project> --format mp4|glb|blender-py|midi|stems|wav|fcpxml|otio -o <out>
vmotion studio <project>                                              # Launch hybrid native Studio (Edit|Motion|Music|3D Forge)
```

### Compact 15-Tool MCP Surface (`vmotion mcp`)

Never dump Base64 images into tool text — image tools return local file paths so you inspect them with your file-reading tool.

| Group | Tools (15 total) |
|---|---|
| **Context & Schema** | `project_context`, `schema_reference(topic="overview\|tsx\|nle\|music\|model3d")`, `probe_media` |
| **Authoring & Co-Edit** | `project_init`, `project_validate`, `project_edit`, `project_undo`, `project_writeback` |
| **Visual Loop & Perf** | `frame_sample`, `visual_audit`, `perf_profile` |
| **Canvas Inbox** | `inbox_list`, `inbox_get`, `inbox_reply` |
| **Unified Export** | `export_artifact` (`mp4`, `glb`, `blender-py`, `midi`, `stems`, `wav`, `fcpxml`, `otio`) |

### Co-Editing & Safety Rules

- **Respect `AGENT_ON_HOLD`**: If the human enables hold lock in Studio, `project_edit` returns `AGENT_ON_HOLD` and hot-reload pauses. Wait for the user — never work around it.
- **Stable IDs**: Give key retained JSX elements stable `id="..."` props. Human Studio tweaks are saved to `.vmotion/overrides.json` by ID without touching your code; fold literals back cleanly with `vmotion writeback --apply` / `project_writeback`.
- **Workspace Trust**: `<PythonLayer>` (SHM worker) and `<WebLayer>` (offscreen WebView2) run only in explicitly trusted workspaces; untrusted projects open in Safe Preview.
- **Zero-Registration Assets**: Place media under `assets/` and reference by relative path (`assets/song.flac`, `./fx.wgsl`). Never hand-edit `.vmotion/` caches or `.vmotion/journal.json`.
- **Strict Determinism**: Never use `Math.random()` or `Date.now()`. Derive everything from `clock`, `audio`, and `seedRandom(clock.seed)` so random seeking and double-render determinism (`determinism_max_diff == 0`) always hold. Put stateful physics/hair/particle simulations in `prepare(ctx)` (content-hashed in `.vmotion/cache/`).

---

## 2. Quick Recipes Across All 4 Domains

Full TypeScript declarations live in `sdk/index.d.ts` (`@vmotion/sdk`).

### Domain 1 · PV & Motion Graphics (`video.tsx` or `.vmotion.json`)

Use `video.tsx` (embedded `oxc` + `QuickJS-NG`, zero Node.js dependency) for high-freedom procedural PVs, `<Canvas>` binary draw streams (100,000+ lines/particles/wires, no node ceiling), `<Scene3D>` + `<CardRing>`/`<CardTexture>` RTT, inline `<Shader>` WGSL, and `<PostFX>`:

```tsx
/** @jsxImportSource @vmotion/sdk */
import { Video, Section, Audio, Canvas, Scene3D, PointCloud, CardRing, CardTexture,
  Text, PostFX, hdrBloom, waterReflection, beat, type VideoConfig, type PrepareContext,
  type Clock, type AudioFrame } from '@vmotion/sdk';

export const config: VideoConfig = {
  title: 'Cyber PV', width: 1920, height: 1080, fps: 60, duration: '00:16.0',
  bpm: 132, seed: 2026, audio: 'assets/track.flac', lyrics: 'assets/lyrics.lrc',
};

export function prepare(ctx: PrepareContext) {
  const rng = ctx.rng('stars');
  const particles = new Float32Array(2000 * 8); // [x,y,z, size, r,g,b,a] HDR > 1.0 blooms
  for (let i = 0; i < 2000; i++) {
    particles.set([rng.range(-5, 5), rng.range(-3, 3), rng.range(-5, 5), 0.04, 0.4, 1.8, 3.2, 1], i * 8);
  }
  return { particles };
}

export default function PV({ clock, audio, prepared }: { clock: Clock; audio: AudioFrame; prepared: ReturnType<typeof prepare> }) {
  const pulse = audio.musicTriggers?.kick ?? audio.beat.pulse;
  return (
    <Video background="#0B0D12">
      <Section id="act-intro" start={0} duration={beat(16, 132)}>
        <Audio src="assets/sfx/impact.wav" at={beat(4, 132)} gain={0.85} />
        <PostFX passes={[hdrBloom({ threshold: 1.0, intensity: 1.2 + pulse * 0.5 }), waterReflection({ horizon: 0.78 })]}>
          <Scene3D camera={{ eye: [0, 1.2, 5.5], target: [0, 0, 0], fovYDeg: 45 }}>
            <PointCloud id="starfield" data={prepared.particles} additive />
            <CardRing id="memories" radius={3.6} rotationY={clock.seconds * 0.45}>
              <CardTexture key="c0" width={640} height={360}>
                <Text id="card-title" x={40} y={140} width={560} height={80} fontSize={48} color="#38BDF8">MEMORY 01</Text>
              </CardTexture>
            </CardRing>
          </Scene3D>
          <Canvas id="osc" draw={(ctx, _c, a) => {
            ctx.drawRadialRays(960, 540, 128, { weights: a.spectrum, innerRadius: 120, outerRadius: 420, color: '#E11D48' });
          }} />
          <Text id="lyric" x={120} y={930} width={1680} height={80} fontSize={44} align="center" mode="karaoke" color="#F8FAFC">
            {audio.lyrics?.text ?? ''}
          </Text>
        </PostFX>
      </Section>
    </Video>
  );
}
```

- **Declarative `.vmotion.json`** (`schema_reference(topic="overview")`): 2D coordinates use `1920x1080` reference pixels (auto-scaled to 720p..4K), colors take `#RRGGBB[AA]` or linear HDR `[r,g,b,a]`, scalars accept `number | {keys:[{t,v,ease}]} | {base,ramp,sin_amp,sin_freq,beat,bass,mid}`.
- **Escape hatches** (trusted workspace): `<PythonLayer src="./sim.py" />` (NumPy/PyTorch/Pillow over `memmap2` SHM) and `<WebLayer src="./stage.html" />` (Three.js/HTML+CSS3D/ECharts over deterministic offscreen WebView2).

### Domain 2 · AI NLE Editing (`NleTimelineSpec` -> Premiere Pro / DaVinci Resolve)

Use atomic NLE ops instead of hand-calculating timeline ripple offsets:
- **Atomic ops** (`project_edit` with `op: "nle_op"`): `razor_cut`, `ripple_delete`, `ripple_trim`, `roll_edit`, `slip_edit`, `slide_edit`, `split_av_jl_cut` (cinematic J-Cut/L-Cut audio lead/lag), `nest_compound_clip`, `auto_silence_cut` (RMS silence removal), `auto_beat_assembly`.
- **GPU Composite & Grading (`nle_composite.wgsl`)**: Chroma Key (`key_color`, `similarity`, `smoothness`, `spill_suppress`, `edge_choke`), keyframeable Vector Mask (`rect` / `ellipse` / `polygon` + `feather` + `invert` + Track Matte), DaVinci 3-Way Wheels (`lift`/`gamma`/`gain`), 256-pt RGB/Luma Curves, HSL Qualifier, and `.cube` 3D LUTs.
- **Bidirectional Interchange**: `vmotion export edit.vmotion.json --format fcpxml -o timeline.fcpxml` or `--format otio -o timeline.otio` (and open `.fcpxml` / `.otio` directly in Vmotion).

### Domain 3 · AI Music Composition (`.vmmusic.json` / `<Music>` -> MIDI + Stems)

Declarative FL Studio-style IR rendered 100% deterministically in pure Rust (`vmotion-music`) — also streams sample-accurate `audio.musicTriggers` (`kick`, `snare`, `hat`, `channels[id].gate`, `activeNotes`, `sidechain`) straight to your visuals:

```json
{
  "version": 1, "title": "Neon Drive", "bpm": 128,
  "scale_lock": { "root": "A", "mode": "minor" },
  "channels": [
    { "id": "kick", "instrument": { "kind": "drum_synth", "voice": "kick", "punch": 0.9 }, "bus": "drums" },
    { "id": "bass", "instrument": { "kind": "fm4", "algorithm": 2, "operators": [
      { "ratio": 1, "level": 1.0, "adsr": { "attack_sec": 0.005, "decay_sec": 0.18, "sustain": 0.5, "release_sec": 0.08 } },
      { "ratio": 2, "level": 1.6, "adsr": { "attack_sec": 0.002, "decay_sec": 0.12, "sustain": 0.2, "release_sec": 0.05 } },
      { "ratio": 1, "level": 0.4, "adsr": { "attack_sec": 0.01, "decay_sec": 0.2, "sustain": 0.4, "release_sec": 0.08 } },
      { "ratio": 0.5, "level": 0.3, "adsr": { "attack_sec": 0.01, "decay_sec": 0.2, "sustain": 0.4, "release_sec": 0.08 } }
    ] }, "bus": "bass_bus" },
    { "id": "piano", "instrument": { "kind": "soundfont", "sf2_path": "assets/gm.sf2", "preset": 0 }, "bus": "music" }
  ],
  "patterns": {
    "groove": {
      "length_beats": 4,
      "drum_steps": { "kick": { "euclidean": { "pulses": 4, "steps": 16 } } },
      "chords": [{ "channel_id": "piano", "symbol": "Am9", "start_beat": 0, "duration_beats": 4, "arp_mode": "up" }]
    }
  },
  "playlist": [{ "pattern_id": "groove", "start_beat": 0, "repeats": 8 }],
  "mixer": {
    "buses": [
      { "id": "drums" },
      { "id": "bass_bus", "inserts": [{ "kind": "compressor", "threshold_db": -18, "ratio": 4, "sidechain_source": "kick" }] },
      { "id": "music", "inserts": [{ "kind": "fdn_reverb", "decay_sec": 2.0, "mix": 0.25 }] }
    ],
    "master": { "target_lufs": -14.0, "limiter_ceiling_dbtp": -1.0 }
  }
}
```

- Export: `vmotion export song.vmmusic.json --format midi -o song.mid`, `--format stems -o stems/`, `--format wav -o master.wav`.

### Domain 4 · AI 3D Modeling & Rigging (`.vm3d.json` / `<Model3D>` -> Blender `.glb`)

Never hand-author raw triangle indices or UVs. Combine **Parametric hard-surface ops** (`extrude_2d`, `lathe`, `loft_sweep`, `subdivide`, `mirror`, `polar_array`, `crease`, `auto_uv`) with **Smooth SDF Sculpting** (`smooth_union(k)`, `smooth_subtract(k)`, `twist`, `onion_shell` -> Surface Nets watertight mesh) plus **Auto-Skin Skeleton + 2-Bone IK + Spring Chain + Morph Targets**:

```json
{
  "version": 1, "name": "SentinelBot",
  "materials": {
    "chassis": { "base_color": "#E2E8F0", "metallic": 0.25, "roughness": 0.35 },
    "visor": { "base_color": "#E11D48", "emissive": "#E11D48", "emissive_strength": 3.5 }
  },
  "nodes": [
    {
      "id": "body", "material": "chassis",
      "sdf": { "resolution": 64, "tree": {
        "op": "smooth_union", "k": 0.1,
        "children": [
          { "op": "round_box", "half": [0.38, 0.48, 0.24], "radius": 0.07 },
          { "op": "sphere", "radius": 0.26, "center": [0, 0.68, 0] }
        ]
      } }
    },
    {
      "id": "fin", "material": "visor",
      "parametric": { "kind": "extrude_2d", "svg_d": "M -0.15 0 L 0 0.28 L 0.15 0 Z", "depth": 0.06, "bevel_size": 0.01 },
      "modifiers": [{ "kind": "mirror", "axis": "x" }, { "kind": "auto_uv", "projection": "triplanar" }]
    }
  ],
  "skeleton": {
    "bones": [
      { "id": "root", "head": [0, 0, 0], "tail": [0, 0.5, 0] },
      { "id": "head", "parent": "root", "head": [0, 0.5, 0], "tail": [0, 0.9, 0] }
    ],
    "auto_skin": { "method": "capsule_heat", "max_influences": 4 }
  },
  "animations": [{ "name": "idle_nod", "duration_sec": 2.0, "loop": true, "tracks": [
    { "target": "bone:head.rotation", "keys": [{ "t": 0, "value": [0,0,0] }, { "t": 1, "value": [0.18,0,0], "ease": "ease_in_out_cubic" }, { "t": 2, "value": [0,0,0] }] }
  ] }]
}
```

- Export lossless glTF 2.0 for Blender (`File -> Import -> glTF 2.0`):
  - `vmotion export bot.vm3d.json --format glb -o bot.glb`
  - `vmotion export bot.vm3d.json --format blender-py -o import_to_blender.py` (sets up Cycles/Eevee lighting, HDRI & camera in Blender).

---

## 3. Mandatory Visual & Technical Self-Check Protocol

**Never declare a video, edit, track, or 3D asset done after `validate` alone** (`validate` does not render pixels or check framing/audio). Always run this closed loop:

1. **Validate**: `vmotion validate <project>` (or `project_validate`) -> fix every error.
2. **Contact Sheet**: `vmotion sample <project> --every-section --cols 4 -o .vmotion/review-sheet.png` (or `frame_sample`) -> **open and visually inspect the PNG** for pacing, palette shifts, framing, and legibility.
3. **Hero Frames**: `vmotion snapshot <project> --time <key_sec> -o .vmotion/hero.png` on entrance, climax/beat-drop, 3D model angle, or chroma-key edge -> **visually inspect full-res PNG** (check for clipped text, overlaps, matte spill, broken normals).
4. **Automated Audit**: `vmotion audit <project>` (or `visual_audit`) and verify:
   - **Zero black/blank frames** and zero unexpected text truncation/out-of-bounds.
   - **Video Scopes**: `black_clip_ratio`, `highlight_clip_ratio`, `rgb_means`, `exposure_ev_offset`, and `skin_tone_deviation_deg` are intentional and balanced.
   - **Audio Loudness**: integrated loudness near `-14 LUFS` (unless intentionally overridden) and `true_peak <= -1.0 dBTP`.
   - **Determinism**: `determinism_max_diff == 0` across dual renders.
5. **Diff & Perf on Edits**: After targeted fixes, run `vmotion diff` to confirm only intended regions changed, and `perf_profile` if frame time regresses.
6. **Final Export Verification**: Render/export (`vmotion render` / `vmotion export` / `export_artifact`) and confirm output integrity via `vmotion probe` (and `.glb` / `.mid` / `.fcpxml` / `.otio` roundtrip check).

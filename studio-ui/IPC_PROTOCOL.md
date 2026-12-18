# Vmotion Studio UI ↔ Rust Host IPC Protocol (`v0.1.0-pre.1`)

Canonical TypeScript types live in [`src/ipc/types.ts`](./src/ipc/types.ts).
Frontend bridge implementation lives in [`src/ipc/bridge.ts`](./src/ipc/bridge.ts).

## 1. Transport Layer (`wry` WebView2)

- **UI → Rust Host**: `window.ipc.postMessage(JSON.stringify(req))`
  ```json
  { "id": 1, "method": "transport_seek", "params": { "frame": 142 } }
  ```
- **Rust Host → UI**: Evaluate JS invoking `window.__VMOTION_STUDIO_EVENT__(event)` (accepts either a parsed JS object or a JSON string):
  - **RPC Response**:
    ```json
    { "type": "rpc_response", "payload": { "id": 1, "ok": true, "result": { "ok": true } } }
    ```
  - **Streaming Host Events**:
    ```json
    { "type": "transport_tick", "payload": { "playing": true, "frame": 143, "...": "..." } }
    ```
- **Standalone Browser Fallback**: When `window.ipc?.postMessage` is absent, `src/ipc/bridge.ts` automatically mounts `src/ipc/mockHost.ts` for offline UI preview.

## 2. Viewport Cutout Contract (`viewport_bounds`)

- `#viewport-slot` keeps `background: transparent` in native host mode so the zero-copy `wgpu` surface underneath (or positioned child surface) is unobstructed.
- On mount and every `ResizeObserver` / `window.resize` update, the UI emits physical pixel bounds (`CSS rect * window.devicePixelRatio`):
  ```json
  {
    "method": "viewport_bounds",
    "params": { "x": 0, "y": 44, "width": 1220, "height": 680, "dpr": 1.25, "cssWidth": 976, "cssHeight": 544 }
  }
  ```
- Edge HUD overlays (`.vp-hud-*`) live only on the borders of `#viewport-slot`.
- Pointer interactions inside `#viewport-slot` use normalized `[0..1]` coordinates (`nx`, `ny`) via `viewport_pointer` (`kind: "click" | "orbit"`).

## 3. JSON-RPC Commands (`UI → Rust`)

| Domain | Method | Params Summary | Result |
|---|---|---|---|
| **Session** | `get_state` | `{}` | `StudioState` (full initial hydration) |
| | `open_project` | `{ template?: string }` | `StudioState` (opens native `rfd` picker or initializes template) |
| | `set_workspace` | `{ workspace: "edit" \| "motion" \| "music" \| "forge3d" }` | `{ ok: boolean }` |
| **Viewport** | `viewport_bounds` | `ViewportBounds` (`x, y, width, height, dpr, cssWidth, cssHeight`) | `{ ok: boolean }` |
| | `viewport_pointer` | `{ kind: "click" \| "orbit", nx, ny, dx?, dy?, wheel? }` | `{ hitNodeId?: string \| null }` |
| **Transport** | `transport_play` | `{ playing: boolean }` | `{ ok: boolean }` |
| | `transport_loop` | `{ loop: boolean }` | `{ ok: boolean }` |
| | `transport_seek` | `{ frame: number }` | `{ ok: boolean }` |
| | `transport_step` | `{ delta: number }` | `{ ok: boolean }` |
| | `set_preview_scale` | `{ scale: "1/1" \| "1/2" \| "1/4" }` | `{ ok: boolean }` |
| **Co-Edit** | `set_agent_hold` | `{ hold: boolean }` | `{ ok: boolean }` (`AGENT_ON_HOLD` write lock) |
| | `undo` / `redo` | `{}` | `{ ok: boolean }` (shared `.vmotion/journal.json`) |
| | `set_trust` | `{ trusted, allowPythonLayer?, allowWebLayer? }` | `WorkspaceTrustState` |
| **NLE Edit** | `nle_op` | Discriminated `NleOp`: `razor_cut`, `ripple_delete`, `ripple_trim`, `slip_edit`, `move_clip`, `split_av_jl_cut`, `auto_silence_cut`, `auto_beat_assembly`, `update_clip_effect` | `{ ok: boolean }` |
| | `track_toggle` | `{ trackId, field: "muted" \| "solo" \| "locked" \| "visible" }` | `{ ok: boolean }` |
| | `select_clip` | `{ clipId: string \| null }` | `{ ok: boolean }` |
| **Motion** | `select_motion_node` | `{ nodeId: string \| null }` | `{ ok: boolean }` |
| | `set_override` | `{ nodeId, prop, value }` | `{ ok: boolean }` |
| | `clear_override` | `{ nodeId, prop? }` | `{ ok: boolean }` |
| | `writeback_plan` | `{}` | `WritebackPlan` (`items[]`, `unifiedDiff`) |
| | `writeback_apply` | `{ itemIds: string[] }` | `{ applied: number, skipped: number }` |
| **Music FL** | `music_select_pattern` | `{ patternId: string }` | `{ ok: boolean }` |
| | `music_set_step_count` | `{ stepCount: 16 \| 32 }` | `{ ok: boolean }` |
| | `music_toggle_step` | `{ channelId, stepIndex }` | `{ ok: boolean }` |
| | `music_edit_note` | `{ action: "add" \| "delete" \| "resize", note }` | `{ ok: boolean }` |
| | `music_update_channel` | `{ channelId, patch: Partial<MusicChannel> }` | `{ ok: boolean }` |
| | `music_set_mixer` | `{ stripId, patch: Partial<MixerStrip> }` | `{ ok: boolean }` |
| **3D Forge** | `forge3d_select_node` | `{ nodeId: string }` | `{ ok: boolean }` |
| | `forge3d_update_material` | `{ materialId, patch: Partial<Forge3DMaterial> }` | `{ ok: boolean }` |
| | `forge3d_select_animation` | `{ animationId: string }` | `{ ok: boolean }` |
| | `forge3d_export_blender` | `{ generatePy: boolean }` | `{ glbPath: string, pyPath?: string }` |
| **Inbox** | `inbox_create` | `{ prompt, maskKind: "box" \| "brush", boxNorm?, brushStrokesNorm? }` | `InboxRequest` |
| | `inbox_answer` | `{ requestId, questionId, answer }` | `{ ok: boolean }` |
| | `inbox_resolve` | `{ requestId: string }` | `{ ok: boolean }` |
| **Audit / Export** | `run_visual_audit` | `{}` | `DiagnosticsState` |
| | `export_start` | `ExportJobConfig` (`mp4` / `glb` / `music` / `nle`) | `{ jobId: string }` |

## 4. Streaming Host Events (`Rust → UI`)

| Event `type` | Payload Type | Purpose |
|---|---|---|
| `rpc_response` | `IpcResponse` | Resolves/rejects a pending `ipcBridge.call(...)` |
| `state_snapshot` | `StudioState` | Authoritative state update after structural edits, undo/redo, or hot-reload |
| `transport_tick` | `TransportState` | High-frequency playhead / AudioMasterClock updates (~30–60Hz during playback) |
| `perf_frame` | `FrameProfileState` | Latest GPU `FrameProfile` (`passes[]`, `totalMicros`, `fps`, `vramMb`, `drawCalls`) |
| `scopes_update` | `VideoScopes` | Live AI-readable video scopes (Luma/RGB means, clip %, skin deviation) |
| `hot_reload_error` | `HotReloadError \| null` | Shows/clears the viewport Last-Good-Frame error banner |
| `inbox_updated` | `InboxRequest[]` | Pushes external MCP agent claim/question/done updates live |
| `export_progress` | `ExportProgressEvent` | Streams encoding progress, hardware encoder used, and `determinismMaxDiff` |
| `toast` | `{ level, message }` | Non-blocking workstation notifications (`info` / `warn` / `error`) |

## 5. Embedding Notes (`rust-embed`)

Build output is emitted to `e:\Vmotion\v2\studio-ui\dist\` with relative asset paths (`base: './'`):
- `dist/index.html`
- `dist/assets/studio.js`
- `dist/assets/style.css`

`vmotion-studio` embeds `dist/` via `#[derive(RustEmbed)] #[folder = "../../studio-ui/dist"]` and serves it over a custom `wry` protocol (`vmotion://localhost/`), requiring zero local HTTP port.

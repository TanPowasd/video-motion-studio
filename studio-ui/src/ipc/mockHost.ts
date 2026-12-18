// Standalone browser dev-preview IPC responder.
// Only mounted when window.ipc is absent; in vmotion-studio.exe all commands run in Rust.
import type { ExportJobConfig, HostEvent, IpcRequest, NleOp, StudioState, WritebackPlan } from './types';
import { buildInitialMockState } from './mockSeed';

export function createMockHost(emit: (event: HostEvent) => void): (req: IpcRequest) => void {
  const state: StudioState = buildInitialMockState();
  let playTimer: number | null = null;

  const reply = (id: number, result: unknown, ok = true, error?: string) => {
    window.setTimeout(() => emit({ type: 'rpc_response', payload: { id, ok, result, error } }), 10);
  };
  const pushSnapshot = () => emit({ type: 'state_snapshot', payload: structuredClone(state) });
  const pushTransport = () => emit({ type: 'transport_tick', payload: { ...state.transport } });

  const setFrame = (frame: number) => {
    const f = Math.max(0, Math.min(state.transport.totalFrames - 1, Math.round(frame)));
    state.transport.frame = f;
    state.transport.seconds = f / state.transport.fps;
    state.transport.beat = state.transport.seconds * (state.transport.bpm / 60);
    pushTransport();
  };

  const setPlaying = (playing: boolean) => {
    state.transport.playing = playing;
    if (playTimer !== null) {
      window.clearInterval(playTimer);
      playTimer = null;
    }
    if (playing) {
      playTimer = window.setInterval(() => {
        const next = state.transport.frame + 1;
        setFrame(next >= state.transport.totalFrames ? (state.transport.loop ? 0 : state.transport.totalFrames - 1) : next);
      }, 33);
    }
    pushTransport();
  };

  const applyMockNle = (op: NleOp) => {
    if (op.op === 'razor_cut') {
      const idx = state.timeline.clips.findIndex(
        (c) => c.trackId === op.trackId && op.timeSec > c.startSec + 0.1 && op.timeSec < c.startSec + c.durationSec - 0.1,
      );
      if (idx >= 0) {
        const c = state.timeline.clips[idx];
        const left = Number((op.timeSec - c.startSec).toFixed(3));
        const right = Number((c.durationSec - left).toFixed(3));
        c.durationSec = left;
        state.timeline.clips.splice(idx + 1, 0, {
          ...c,
          id: `${c.id}_b${Date.now() % 1000}`,
          startSec: Number(op.timeSec.toFixed(3)),
          durationSec: right,
          sourceInSec: Number((c.sourceInSec + left).toFixed(3)),
        });
      }
    } else if (op.op === 'ripple_delete') {
      const t = state.timeline.clips.find((c) => c.id === op.clipId);
      if (t) {
        state.timeline.clips = state.timeline.clips.filter((c) => c.id !== op.clipId);
        state.timeline.clips.forEach((c) => {
          if (c.trackId === t.trackId && c.startSec > t.startSec) c.startSec = Math.max(0, Number((c.startSec - t.durationSec).toFixed(3)));
        });
      }
    } else if (op.op === 'move_clip') {
      const c = state.timeline.clips.find((x) => x.id === op.clipId);
      if (c) { c.trackId = op.trackId; c.startSec = Math.max(0, Number(op.newStartSec.toFixed(3))); }
    } else if (op.op === 'ripple_trim') {
      const c = state.timeline.clips.find((x) => x.id === op.clipId);
      if (c && op.edge === 'out') c.durationSec = Math.max(0.25, Number((c.durationSec + op.deltaSec).toFixed(3)));
      else if (c) {
        const d = Math.min(c.durationSec - 0.25, op.deltaSec);
        c.startSec = Math.max(0, Number((c.startSec + d).toFixed(3)));
        c.durationSec = Number((c.durationSec - d).toFixed(3));
      }
    } else if (op.op === 'update_clip_effect') {
      state.editInspector = {
        ...state.editInspector,
        ...op.patch,
        transform: { ...state.editInspector.transform, ...(op.patch.transform ?? {}) },
        grade: { ...state.editInspector.grade, ...(op.patch.grade ?? {}) },
        chromaKey: { ...state.editInspector.chromaKey, ...(op.patch.chromaKey ?? {}) },
        vectorMask: { ...state.editInspector.vectorMask, ...(op.patch.vectorMask ?? {}) },
      };
    }
    pushSnapshot();
  };

  return (req) => {
    const p = req.params as Record<string, unknown>;
    switch (req.method) {
      case 'get_state': return reply(req.id, structuredClone(state));
      case 'open_project': {
        const tpl = String(p.template ?? 'current');
        if (tpl === 'tsx-pv') {
          state.project = { ...state.project, name: 'world-execute-demo', entryFile: 'video.tsx', kind: 'tsx' };
          state.workspace = 'motion';
        } else if (tpl === 'geometry') {
          state.project = { ...state.project, name: 'monolith-2d3d-promo', entryFile: 'project.vmotion.json', kind: 'vmotion-json' };
          state.workspace = 'motion';
        } else if (tpl === 'nle-edit') {
          state.project = { ...state.project, name: 'ai-nle-montage', entryFile: 'project.vmotion.json', kind: 'nle' };
          state.workspace = 'edit';
        } else if (tpl === 'music-pv') {
          state.project = { ...state.project, name: 'ai-music-daw', entryFile: 'project.vmotion.json', kind: 'music' };
          state.workspace = 'music';
        } else if (tpl === 'model3d') {
          state.project = { ...state.project, name: 'aegis-mecha-3d', entryFile: 'project.vmotion.json', kind: 'model3d' };
          state.workspace = 'forge3d';
        }
        pushSnapshot();
        emit({ type: 'toast', payload: { level: 'info', message: `Loaded project (${state.project.name})` } });
        return reply(req.id, structuredClone(state));
      }
      case 'set_workspace': state.workspace = p.workspace as StudioState['workspace']; pushSnapshot(); return reply(req.id, { ok: true });
      case 'viewport_bounds':
      case 'viewport_pointer': return reply(req.id, { ok: true, hitNodeId: state.selectedMotionNodeId });
      case 'transport_play': setPlaying(Boolean(p.playing)); return reply(req.id, { ok: true });
      case 'transport_loop': state.transport.loop = Boolean(p.loop); pushTransport(); return reply(req.id, { ok: true });
      case 'transport_seek': setFrame(Number(p.frame)); return reply(req.id, { ok: true });
      case 'transport_step': setFrame(state.transport.frame + Number(p.delta)); return reply(req.id, { ok: true });
      case 'transport_set_volume': return reply(req.id, { ok: true });
      case 'set_preview_scale': state.transport.previewScale = p.scale as StudioState['transport']['previewScale']; pushTransport(); return reply(req.id, { ok: true });
      case 'set_agent_hold':
        state.transport.agentOnHold = Boolean(p.hold);
        pushTransport();
        emit({ type: 'toast', payload: { level: state.transport.agentOnHold ? 'warn' : 'info', message: state.transport.agentOnHold ? 'AGENT_ON_HOLD active' : 'AGENT_ON_HOLD released' } });
        return reply(req.id, { ok: true });
      case 'undo':
      case 'redo': emit({ type: 'toast', payload: { level: 'info', message: `Executed shared ${req.method}` } }); return reply(req.id, { ok: true });
      case 'set_trust':
        state.trust = { ...state.trust, trusted: Boolean(p.trusted), allowPythonLayer: Boolean(p.allowPythonLayer ?? p.trusted), allowWebLayer: Boolean(p.allowWebLayer ?? p.trusted) };
        pushSnapshot();
        return reply(req.id, state.trust);
      case 'nle_op': applyMockNle(req.params as NleOp); return reply(req.id, { ok: true });
      case 'track_toggle': {
        const t = state.timeline.tracks.find((tr) => tr.id === p.trackId);
        if (t) { const f = p.field as 'muted' | 'solo' | 'locked' | 'visible'; t[f] = !t[f]; }
        pushSnapshot();
        return reply(req.id, { ok: true });
      }
      case 'select_clip': state.timeline.selectedClipId = (p.clipId as string | null) ?? null; pushSnapshot(); return reply(req.id, { ok: true });
      case 'select_motion_node': state.selectedMotionNodeId = (p.nodeId as string | null) ?? null; pushSnapshot(); return reply(req.id, { ok: true });
      case 'set_override': {
        const { nodeId, prop, value } = p as { nodeId: string; prop: string; value: number | string | boolean };
        const node = state.motionNodes.find((n) => n.id === nodeId);
        if (node) { node.props[prop] = value; node.hasOverride = true; }
        const ex = state.overrides.find((o) => o.nodeId === nodeId && o.prop === prop);
        if (ex) ex.value = value; else state.overrides.push({ nodeId, prop, value, dynamic: false });
        pushSnapshot();
        return reply(req.id, { ok: true });
      }
      case 'clear_override': {
        const { nodeId, prop } = p as { nodeId: string; prop?: string };
        state.overrides = state.overrides.filter((o) => o.nodeId !== nodeId || (prop ? o.prop !== prop : false));
        const node = state.motionNodes.find((n) => n.id === nodeId);
        if (node) node.hasOverride = state.overrides.some((o) => o.nodeId === nodeId);
        pushSnapshot();
        return reply(req.id, { ok: true });
      }
      case 'writeback_plan': {
        const plan: WritebackPlan = {
          items: state.overrides.map((o, idx) => ({
            id: `wb-${idx}`, nodeId: o.nodeId, prop: o.prop, file: 'video.tsx', line: o.nodeId === 'hero/title' ? 48 : 72,
            status: o.dynamic ? 'skip_dynamic' : 'apply',
            reason: o.dynamic ? 'Expression-driven prop; kept safely in overrides.json' : undefined,
            oldExpr: String(o.originalValue ?? 'default'), newLiteral: String(o.value),
          })),
          unifiedDiff: '--- a/video.tsx\n+++ b/video.tsx\n@@ -47,4 +47,4 @@\n <Text id="hero/title"\n-  fontSize={48}\n+  fontSize={56}\n   color="#EEF2F8" />\n@@ -71,3 +71,3 @@\n <CardRing id="hero/ring"\n-  radius={2.8}\n+  radius={3.4} />',
        };
        return reply(req.id, plan);
      }
      case 'writeback_apply': {
        const ids = (p.itemIds as string[]) ?? [];
        state.overrides = state.overrides.filter((o) => o.dynamic);
        pushSnapshot();
        emit({ type: 'toast', payload: { level: 'info', message: `Applied ${ids.length} AST literal edits` } });
        return reply(req.id, { applied: ids.length, skipped: state.overrides.length });
      }
      case 'music_select_pattern': state.music.activePatternId = String(p.patternId); pushSnapshot(); return reply(req.id, { ok: true });
      case 'music_set_step_count': {
        const sc = (p.stepCount === 32 ? 32 : 16) as 16 | 32;
        state.music.stepCount = sc;
        state.music.channels.forEach((ch) => { while (ch.steps.length < sc) ch.steps.push(false); ch.steps = ch.steps.slice(0, sc); });
        pushSnapshot();
        return reply(req.id, { ok: true });
      }
      case 'music_toggle_step': {
        const ch = state.music.channels.find((c) => c.id === p.channelId);
        const i = Number(p.stepIndex);
        if (ch && i >= 0 && i < ch.steps.length) ch.steps[i] = !ch.steps[i];
        pushSnapshot();
        return reply(req.id, { ok: true });
      }
      case 'music_edit_note': {
        const act = p.action as 'add' | 'delete' | 'resize';
        const n = p.note as { id?: string; channelId: string; pitch?: number; startStep?: number; durationSteps?: number; velocity?: number };
        if (act === 'add') state.music.notes.push({ id: `n-${Date.now() % 99999}`, channelId: n.channelId, pitch: n.pitch ?? 60, startStep: n.startStep ?? 0, durationSteps: n.durationSteps ?? 2, velocity: n.velocity ?? 0.85 });
        else if (act === 'delete' && n.id) state.music.notes = state.music.notes.filter((x) => x.id !== n.id);
        else if (act === 'resize' && n.id) { const t = state.music.notes.find((x) => x.id === n.id); if (t && n.durationSteps) t.durationSteps = Math.max(1, n.durationSteps); }
        pushSnapshot();
        return reply(req.id, { ok: true });
      }
      case 'music_update_channel': {
        const ch = state.music.channels.find((c) => c.id === p.channelId);
        if (ch) Object.assign(ch, p.patch);
        state.music.selectedChannelId = String(p.channelId);
        pushSnapshot();
        return reply(req.id, { ok: true });
      }
      case 'music_set_mixer': {
        const st = state.music.mixer.find((m) => m.id === p.stripId);
        if (st) Object.assign(st, p.patch);
        pushSnapshot();
        return reply(req.id, { ok: true });
      }
      case 'forge3d_select_node': state.forge3d.selectedNodeId = String(p.nodeId); pushSnapshot(); return reply(req.id, { ok: true });
      case 'forge3d_update_material': { const m = state.forge3d.materials.find((x) => x.id === p.materialId); if (m) Object.assign(m, p.patch); pushSnapshot(); return reply(req.id, { ok: true }); }
      case 'forge3d_select_animation': state.forge3d.activeAnimationId = String(p.animationId); pushSnapshot(); return reply(req.id, { ok: true });
      case 'forge3d_export_blender': {
        const glbPath = 'out/mecha_rig.glb';
        const pyPath = p.generatePy ? 'out/import_to_blender.py' : undefined;
        state.forge3d.lastGlbPath = glbPath;
        pushSnapshot();
        emit({ type: 'toast', payload: { level: 'info', message: pyPath ? `Exported ${glbPath} + ${pyPath}` : `Exported ${glbPath}` } });
        return reply(req.id, { glbPath, pyPath });
      }
      case 'inbox_create': {
        const item = {
          id: `req-${102 + state.inbox.length}`, status: 'pending' as const, prompt: String(p.prompt),
          frame: state.transport.frame, seconds: Number(state.transport.seconds.toFixed(3)),
          hitNodeId: state.selectedMotionNodeId, sourceRef: 'video.tsx:48', maskKind: (p.maskKind as 'box' | 'brush') ?? 'box', createdAt: 'just now',
        };
        state.inbox = [item, ...state.inbox];
        emit({ type: 'inbox_updated', payload: state.inbox });
        return reply(req.id, item);
      }
      case 'inbox_answer': {
        const item = state.inbox.find((r) => r.id === p.requestId);
        if (item) { item.status = 'claimed'; item.question = null; item.summary = `User selected: ${String(p.answer)}`; }
        emit({ type: 'inbox_updated', payload: state.inbox });
        return reply(req.id, { ok: true });
      }
      case 'inbox_resolve': {
        const item = state.inbox.find((r) => r.id === p.requestId);
        if (item) item.status = 'done';
        emit({ type: 'inbox_updated', payload: state.inbox });
        return reply(req.id, { ok: true });
      }
      case 'run_visual_audit': emit({ type: 'toast', payload: { level: 'info', message: 'Visual Audit complete · determinism_max_diff = 0' } }); return reply(req.id, state.diagnostics);
      case 'export_start': {
        const cfg = req.params as ExportJobConfig;
        const jobId = `job-${Date.now() % 10000}`;
        let pct = 0;
        const iv = window.setInterval(() => {
          pct += 25;
          const done = pct >= 100;
          if (done) window.clearInterval(iv);
          emit({
            type: 'export_progress',
            payload: {
              jobId, status: done ? 'done' : 'running', progress: Math.min(1, pct / 100),
              encoderUsed: cfg.target === 'mp4' ? (cfg.codec ?? 'h264_nvenc') : cfg.target.toUpperCase(),
              message: done ? 'Export complete & verified bit-exact' : `Encoding ${cfg.outputPath} (${pct}%)…`,
              outputPath: done ? cfg.outputPath : undefined, determinismMaxDiff: done ? 0 : undefined,
            },
          });
        }, 240);
        return reply(req.id, { jobId });
      }
      default: return reply(req.id, null, false, `Unknown IPC method: ${String(req.method)}`);
    }
  };
}

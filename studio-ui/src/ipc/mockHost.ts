// Standalone browser dev-preview IPC responder.
// Only mounted when window.ipc is absent; in vmotion-studio.exe all commands run in Rust.
import type {
  AeLayerItem,
  ExportJobConfig,
  HostEvent,
  IpcRequest,
  KeyframeItem,
  NleOp,
  StudioState,
  WritebackPlan,
} from './types';
import { buildInitialMockState } from './mockSeed';

function recomputeScopes(state: StudioState): void {
  const { grade } = state.editInspector;
  const rMean = Math.max(0.05, Math.min(0.95, 0.45 * grade.gain[0] * grade.contrast + grade.lift[0] + grade.temperature * 0.18));
  const gMean = Math.max(0.05, Math.min(0.95, 0.44 * grade.gamma[1] * grade.contrast - grade.tint * 0.12));
  const bMean = Math.max(0.05, Math.min(0.95, 0.48 * grade.gain[2] * grade.contrast + grade.lift[2] - grade.temperature * 0.18));
  const lumaMean = Number((0.2126 * rMean + 0.7152 * gMean + 0.0722 * bMean).toFixed(2));
  const center = Math.round(lumaMean * 14);
  const hist = Array.from({ length: 16 }, (_, i) => {
    const dist = Math.abs(i - center);
    return Math.max(3, Math.round(92 * Math.exp(-(dist * dist) / (12 / Math.max(0.5, grade.contrast)))));
  });
  state.editInspector.scopes = {
    lumaMean,
    rMean: Number(rMean.toFixed(2)),
    gMean: Number(gMean.toFixed(2)),
    bMean: Number(bMean.toFixed(2)),
    blackClipPct: Number(Math.max(0, (grade.contrast - 1) * 3.5 - grade.lift[0] * 12).toFixed(1)),
    whiteClipPct: Number(Math.max(0, (grade.gain[0] - 0.95) * 14 + (grade.contrast - 1) * 4).toFixed(1)),
    skinDeviationDeg: Number(Math.max(0.2, Math.abs(grade.temperature * 12) + Math.abs(grade.tint * 14) + 1.1).toFixed(1)),
    histogramLuma: hist,
  };
}

export function createMockHost(emit: (event: HostEvent) => void): (req: IpcRequest) => void {
  let state: StudioState = buildInitialMockState();
  let playTimer: number | null = null;
  const undoStack: Array<{ label: string; key?: string; ts: number; snap: StudioState }> = [];
  const redoStack: Array<{ label: string; snap: StudioState }> = [];

  const syncUndoFlags = () => {
    state.transport.canUndo = undoStack.length > 0;
    state.transport.canRedo = redoStack.length > 0;
    state.transport.undoLabel = undoStack[undoStack.length - 1]?.label ?? null;
    state.transport.redoLabel = redoStack[redoStack.length - 1]?.label ?? null;
  };

  const recordUndo = (label: string, coalesceKey?: string) => {
    const now = Date.now();
    const top = undoStack[undoStack.length - 1];
    if (coalesceKey && top && top.key === coalesceKey && now - top.ts <= 1500) {
      top.ts = now;
      top.label = label;
    } else {
      undoStack.push({ label, key: coalesceKey, ts: now, snap: structuredClone(state) });
      if (undoStack.length > 30) undoStack.shift();
    }
    redoStack.length = 0;
    syncUndoFlags();
  };

  syncUndoFlags();

  const reply = (id: number, result: unknown, ok = true, error?: string) => {
    window.setTimeout(() => emit({ type: 'rpc_response', payload: { id, ok, result, error } }), 10);
  };
  const pushSnapshot = () => emit({ type: 'state_snapshot', payload: structuredClone(state) });
  const pushTransport = () => emit({ type: 'transport_tick', payload: { ...state.transport } });

  const sampleAudioPeak = (sec: number): [number, number] => {
    if (!state.transport.playing) return [0, 0];
    const audioClip = state.timeline.clips.find((c) => c.waveform && c.waveform.left.length > 0);
    if (!audioClip?.waveform) return [0.32, 0.3];
    const ratio = ((sec - audioClip.startSec) / Math.max(0.1, audioClip.durationSec)) % 1;
    const idx = Math.max(0, Math.min(audioClip.waveform.left.length - 1, Math.floor(Math.abs(ratio) * audioClip.waveform.left.length)));
    return [audioClip.waveform.left[idx] ?? 0.3, audioClip.waveform.right[idx] ?? 0.3];
  };

  const setFrame = (frame: number) => {
    const f = Math.max(0, Math.min(state.transport.totalFrames - 1, Math.round(frame)));
    state.transport.frame = f;
    state.transport.seconds = f / state.transport.fps;
    state.transport.beat = state.transport.seconds * (state.transport.bpm / 60);
    const [peakL, peakR] = sampleAudioPeak(state.transport.seconds);
    state.transport.peakL = peakL;
    state.transport.peakR = peakR;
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
        const next = state.transport.frame + 2;
        setFrame(next >= state.transport.totalFrames ? (state.transport.loop ? 0 : state.transport.totalFrames - 1) : next);
      }, 33);
    } else {
      state.transport.peakL = 0;
      state.transport.peakR = 0;
    }
    pushTransport();
  };

  const upsertKeyframe = (map: Record<string, KeyframeItem[]>, ch: string, kf: KeyframeItem) => {
    const list = [...(map[ch] ?? [])].filter((k) => Math.abs(k.timeSec - kf.timeSec) > 0.04);
    list.push(kf);
    list.sort((a, b) => a.timeSec - b.timeSec);
    map[ch] = list;
  };

  const applyMockNle = (op: NleOp) => {
    const cKey = 'coalesceKey' in op ? op.coalesceKey : undefined;
    recordUndo(`编辑：${op.op}`, cKey);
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
          if (c.trackId === t.trackId && c.startSec > t.startSec) {
            c.startSec = Math.max(0, Number((c.startSec - t.durationSec).toFixed(3)));
          }
        });
        if (state.timeline.selectedClipId === op.clipId) {
          state.timeline.selectedClipId = state.timeline.clips[0]?.id ?? null;
        }
      }
    } else if (op.op === 'move_clip') {
      const c = state.timeline.clips.find((x) => x.id === op.clipId);
      if (c) {
        c.trackId = op.trackId;
        c.startSec = Math.max(0, Number(op.newStartSec.toFixed(3)));
      }
    } else if (op.op === 'ripple_trim') {
      const c = state.timeline.clips.find((x) => x.id === op.clipId);
      if (c && op.edge === 'out') c.durationSec = Math.max(0.25, Number((c.durationSec + op.deltaSec).toFixed(3)));
      else if (c) {
        const d = Math.min(c.durationSec - 0.25, op.deltaSec);
        c.startSec = Math.max(0, Number((c.startSec + d).toFixed(3)));
        c.durationSec = Number((c.durationSec - d).toFixed(3));
      }
    } else if (op.op === 'import_media') {
      const pool = state.timeline.mediaPool ?? [];
      const names = op.paths?.length ? op.paths : [`Clip_${pool.length + 1}.mp4`];
      for (const raw of names) {
        const name = raw.split(/[\\/]/).pop() || raw;
        const isAudio = /\.(wav|mp3|ogg|flac)$/i.test(name);
        const item = {
          id: `mp-${Date.now() % 100000}-${pool.length}`,
          name,
          kind: (isAudio ? 'audio' : 'video') as 'audio' | 'video',
          path: raw,
          durationSec: 6.0,
          width: isAudio ? undefined : 1920,
          height: isAudio ? undefined : 1080,
          hasAudio: true,
        };
        pool.push(item);
        if (op.autoAppend) {
          const trackId = isAudio ? 'a1' : 'v1';
          const end = state.timeline.clips
            .filter((c) => c.trackId === trackId)
            .reduce((m, c) => Math.max(m, c.startSec + c.durationSec), 0);
          state.timeline.clips.push({
            id: `c-${Date.now() % 100000}`,
            trackId,
            label: item.name,
            startSec: Number(end.toFixed(2)),
            durationSec: item.durationSec,
            sourceInSec: 0,
            color: isAudio ? '#14b8a6' : '#2563eb',
          });
        }
      }
      state.timeline.mediaPool = pool;
      emit({ type: 'toast', payload: { level: 'info', message: `已导入 ${names.length} 个素材到媒体池` } });
    } else if (op.op === 'append_clip') {
      const item = (state.timeline.mediaPool ?? []).find((m) => m.id === op.mediaId);
      if (item) {
        const trackId = op.trackId ?? (item.kind === 'audio' ? 'a1' : 'v1');
        const end = state.timeline.clips
          .filter((c) => c.trackId === trackId)
          .reduce((m, c) => Math.max(m, c.startSec + c.durationSec), 0);
        const startSec = op.startSec !== undefined ? Math.max(0, op.startSec) : end;
        const newId = `c-${Date.now() % 100000}`;
        state.timeline.clips.push({
          id: newId,
          trackId,
          label: item.name,
          startSec: Number(startSec.toFixed(2)),
          durationSec: item.durationSec ?? 5.0,
          sourceInSec: 0,
          color: item.kind === 'audio' ? '#14b8a6' : item.kind === 'image' ? '#7c3aed' : '#2563eb',
        });
        state.timeline.selectedClipId = newId;
        emit({ type: 'toast', payload: { level: 'info', message: `已将「${item.name}」加入轨道 ${trackId.toUpperCase()}` } });
      }
    } else if (op.op === 'add_subtitle') {
      const newId = `sub-${Date.now() % 100000}`;
      state.timeline.clips.push({
        id: newId,
        trackId: 'sub1',
        label: op.text,
        startSec: Number((op.startSec ?? state.transport.seconds).toFixed(2)),
        durationSec: op.durationSec ?? 3.0,
        sourceInSec: 0,
        color: '#059669',
      });
      state.timeline.selectedClipId = newId;
    } else if (op.op === 'add_adjustment') {
      const newId = `adj-${Date.now() % 100000}`;
      state.timeline.clips.push({
        id: newId,
        trackId: 'adj1',
        label: op.label ?? '调色调整层',
        startSec: Number((op.startSec ?? state.transport.seconds).toFixed(2)),
        durationSec: op.durationSec ?? 4.0,
        sourceInSec: 0,
        color: '#d97706',
      });
      state.timeline.selectedClipId = newId;
    } else if (op.op === 'set_clip_transition') {
      const c = state.timeline.clips.find((x) => x.id === op.clipId);
      if (c) {
        c.transitionIn = op.kind === 'none' ? undefined : op.kind;
        state.editInspector.transitionIn = op.kind === 'none' ? null : { kind: op.kind, durationSec: op.durationSec ?? 0.45 };
      }
    } else if (op.op === 'set_clip_blend') {
      state.editInspector.blendMode = op.blend;
    } else if (op.op === 'add_ae_layer') {
      const layers = [...(state.editInspector.aeLayers ?? [])];
      const idx = layers.length + 1;
      const startSec = Number((op.startSec ?? state.transport.seconds).toFixed(2));
      const newLayer: AeLayerItem = {
        id: `ae-${op.kind}-${Date.now() % 100000}`,
        kind: op.kind,
        name: op.kind === 'text' ? (op.text || `文字层 ${idx}`) : op.kind === 'glass' ? `毛玻璃层 ${idx}` : `几何形状 ${idx}`,
        enabled: true,
        startSec,
        endSec: Number((startSec + (op.durationSec ?? 4.0)).toFixed(2)),
        x: 960,
        y: 540,
        width: op.kind === 'text' ? 560 : 320,
        height: op.kind === 'text' ? 100 : 220,
        rotationDeg: 0,
        color: op.kind === 'shape' ? '#7db0e3' : '#f2f4f8',
        accentColor: '#4c86c4',
        blend: 'alpha',
        text: op.text ?? 'AE 动态标题',
        fontSize: 64,
        shape: op.shape ?? 'ring',
        blurRadius: 24,
        keyframes: {},
      };
      layers.push(newLayer);
      state.editInspector.aeLayers = layers;
      emit({ type: 'toast', payload: { level: 'info', message: `已新建 AE 图层：${newLayer.name}` } });
    } else if (op.op === 'update_ae_layer') {
      state.editInspector.aeLayers = (state.editInspector.aeLayers ?? []).map((l) =>
        l.id === op.layerId ? { ...l, ...op.patch } : l,
      );
    } else if (op.op === 'delete_ae_layer') {
      state.editInspector.aeLayers = (state.editInspector.aeLayers ?? []).filter((l) => l.id !== op.layerId);
    } else if (op.op === 'set_ae_layer_keyframe') {
      state.editInspector.aeLayers = (state.editInspector.aeLayers ?? []).map((l) => {
        if (l.id !== op.layerId) return l;
        const kfs = { ...(l.keyframes ?? {}) };
        upsertKeyframe(kfs, op.channel, { timeSec: op.timeSec, value: op.value, easing: op.easing ?? 'ease_in_out' });
        return { ...l, keyframes: kfs };
      });
    } else if (op.op === 'delete_ae_layer_keyframe') {
      state.editInspector.aeLayers = (state.editInspector.aeLayers ?? []).map((l) => {
        if (l.id !== op.layerId) return l;
        const kfs = { ...(l.keyframes ?? {}) };
        kfs[op.channel] = (kfs[op.channel] ?? []).filter((k) => Math.abs(k.timeSec - op.timeSec) > 0.05);
        return { ...l, keyframes: kfs };
      });
    } else if (op.op === 'apply_ae_layer_preset') {
      state.editInspector.aeLayers = (state.editInspector.aeLayers ?? []).map((l) => {
        if (l.id !== op.layerId) return l;
        const dur = Math.max(1, l.endSec - l.startSec);
        return {
          ...l,
          keyframes: {
            ...(l.keyframes ?? {}),
            y: [
              { timeSec: 0, value: l.y + 80, easing: 'ease_out' },
              { timeSec: Number((dur * 0.35).toFixed(2)), value: l.y, easing: 'ease_in_out' },
            ],
          },
        };
      });
    } else if (op.op === 'set_keyframe') {
      const kfs = { ...(state.editInspector.keyframes ?? {}) };
      upsertKeyframe(kfs, op.channel, { timeSec: op.timeSec, value: op.value, easing: op.easing ?? 'ease_in_out' });
      state.editInspector.keyframes = kfs;
    } else if (op.op === 'delete_keyframe') {
      const kfs = { ...(state.editInspector.keyframes ?? {}) };
      kfs[op.channel] = (kfs[op.channel] ?? []).filter((k) => Math.abs(k.timeSec - op.timeSec) > 0.05);
      state.editInspector.keyframes = kfs;
    } else if (op.op === 'clear_keyframes') {
      const kfs = { ...(state.editInspector.keyframes ?? {}) };
      kfs[op.channel] = [];
      state.editInspector.keyframes = kfs;
    } else if (op.op === 'apply_motion_preset') {
      const dur = state.editInspector.clipDurationSec ?? 6;
      state.editInspector.keyframes = {
        ...(state.editInspector.keyframes ?? {}),
        scale: [
          { timeSec: 0, value: 1.0, easing: 'ease_in_out' },
          { timeSec: Number((dur * 0.5).toFixed(2)), value: 1.18, easing: 'ease_out' },
          { timeSec: Number(dur.toFixed(2)), value: 1.04, easing: 'linear' },
        ],
      };
    } else if (op.op === 'update_post_fx') {
      state.editInspector.postFx = {
        ...(state.editInspector.postFx ?? {
          bloomIntensity: 0,
          chromaticAberrationPx: 0,
          vignette: 0,
          scanlines: 0,
          filmGrain: 0,
          halationStrength: 0,
          radialBlurStrength: 0,
          halftoneStrength: 0,
          quadtreeStrength: 0,
          exposure: 1,
        }),
        ...op.patch,
      };
    } else if (op.op === 'update_clip_effect') {
      state.editInspector = {
        ...state.editInspector,
        ...op.patch,
        transform: { ...state.editInspector.transform, ...(op.patch.transform ?? {}) },
        grade: { ...state.editInspector.grade, ...(op.patch.grade ?? {}) },
        chromaKey: { ...state.editInspector.chromaKey, ...(op.patch.chromaKey ?? {}) },
        vectorMask: { ...state.editInspector.vectorMask, ...(op.patch.vectorMask ?? {}) },
      };
      if (op.patch.grade) recomputeScopes(state);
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
        } else if (tpl === 'nle-empty') {
          state.project = { ...state.project, name: 'untitled-cut', entryFile: 'project.vmotion.json', kind: 'nle' };
          state.workspace = 'edit';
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
        emit({ type: 'toast', payload: { level: 'info', message: `已加载工程：${state.project.name}` } });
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
        emit({ type: 'toast', payload: { level: state.transport.agentOnHold ? 'warn' : 'info', message: state.transport.agentOnHold ? '已开启 AI 写保护锁 (AGENT_ON_HOLD)' : '已解除 AI 写保护锁' } });
        return reply(req.id, { ok: true });
      case 'undo': {
        const entry = undoStack.pop();
        if (entry) {
          redoStack.push({ label: entry.label, snap: structuredClone(state) });
          state = entry.snap;
          syncUndoFlags();
          pushSnapshot();
          emit({ type: 'toast', payload: { level: 'info', message: `已撤销：${entry.label}` } });
        }
        return reply(req.id, { ok: true });
      }
      case 'redo': {
        const entry = redoStack.pop();
        if (entry) {
          undoStack.push({ label: entry.label, ts: Date.now(), snap: structuredClone(state) });
          state = entry.snap;
          syncUndoFlags();
          pushSnapshot();
          emit({ type: 'toast', payload: { level: 'info', message: `已重做：${entry.label}` } });
        }
        return reply(req.id, { ok: true });
      }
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
      case 'select_clip': {
        const clipId = (p.clipId as string | null) ?? null;
        state.timeline.selectedClipId = clipId;
        const clip = state.timeline.clips.find((c) => c.id === clipId);
        if (clip) {
          state.editInspector.clipStartSec = clip.startSec;
          state.editInspector.clipDurationSec = clip.durationSec;
        }
        pushSnapshot();
        return reply(req.id, { ok: true });
      }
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
            reason: o.dynamic ? '表达式驱动属性，将安全保留在 overrides.json 中' : undefined,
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
        emit({ type: 'toast', payload: { level: 'info', message: `已将 ${ids.length} 处微调写回源码` } });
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
        emit({ type: 'toast', payload: { level: 'info', message: pyPath ? `已导出 ${glbPath} 与 ${pyPath}` : `已导出 ${glbPath}` } });
        return reply(req.id, { glbPath, pyPath });
      }
      case 'inbox_create': {
        const item = {
          id: `req-${102 + state.inbox.length}`, status: 'pending' as const, prompt: String(p.prompt),
          frame: state.transport.frame, seconds: Number(state.transport.seconds.toFixed(3)),
          hitNodeId: state.selectedMotionNodeId, sourceRef: 'video.tsx:48', maskKind: (p.maskKind as 'box' | 'brush') ?? 'box', createdAt: '刚刚',
        };
        state.inbox = [item, ...state.inbox];
        emit({ type: 'inbox_updated', payload: state.inbox });
        return reply(req.id, item);
      }
      case 'inbox_answer': {
        const item = state.inbox.find((r) => r.id === p.requestId);
        if (item) { item.status = 'claimed'; item.question = null; item.summary = `已回复偏好：${String(p.answer)}`; }
        emit({ type: 'inbox_updated', payload: state.inbox });
        return reply(req.id, { ok: true });
      }
      case 'inbox_resolve': {
        const item = state.inbox.find((r) => r.id === p.requestId);
        if (item) item.status = 'done';
        emit({ type: 'inbox_updated', payload: state.inbox });
        return reply(req.id, { ok: true });
      }
      case 'run_visual_audit': emit({ type: 'toast', payload: { level: 'info', message: '视觉与确定性体检完成 · determinism_max_diff = 0' } }); return reply(req.id, state.diagnostics);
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
              jobId,
              status: done ? 'done' : 'running',
              progress: pct / 100,
              encoderUsed: cfg.target === 'mp4' ? 'h264_nvenc (GPU 硬件加速)' : undefined,
              message: done ? `导出完成：${cfg.outputPath}` : `正在渲染导出 (${pct}%)…`,
              outputPath: done ? cfg.outputPath : undefined,
              determinismMaxDiff: done ? 0 : undefined,
            },
          });
        }, 280);
        return reply(req.id, { jobId });
      }
      default: return reply(req.id, null, false, `未知 IPC 方法：${req.method}`);
    }
  };
}

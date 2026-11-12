import type { FlowNode } from '../../../core/flow-schema.js';

export interface FlowOutlineNodeItem {
  id: string;
  role: 'spine' | 'overlay' | 'draft';
  type: 'shot' | 'transcript-cut' | 'beat-cut' | 'broll-overlay';
  name: string;
  enabled: boolean;
  chapter?: string;
  file: string;
  startSeconds?: number;
  endSeconds?: number;
  startFrame?: number;
  durationFrames?: number;
  contentHash: string;
  unbaked: { visual: boolean; voice: boolean };
  summary: string;
}

export interface FlowOutlineView {
  revision: string;
  flowPath: string;
  flowId: string;
  name: string;
  split: boolean;
  nodesDir: string;
  mountedSequences: string[];
  durationFrames: number;
  durationSeconds: number;
  counts: {
    total: number;
    spine: number;
    overlays: number;
    drafts: number;
    unbakedVisual: number;
    unbakedVoice: number;
  };
  soundBed?: {
    assetId: string;
    volume: number;
    ducking: boolean;
  };
  variables?: Record<string, unknown>;
  items: FlowOutlineNodeItem[];
}

/** Pure helper: discovers all Flow manifest paths (`kind: "flow"`) in `snapshot.files`. */
export function discoverFlowFiles(files: Record<string, string>): string[] {
  const found: string[] = [];
  for (const [file, text] of Object.entries(files)) {
    if (!file.startsWith('components/') || !file.endsWith('.json')) continue;
    if (file.includes('/nodes/') || file.endsWith('.workflow.json')) continue;
    try {
      const parsed = JSON.parse(text);
      if (parsed?.kind === 'flow') found.push(file);
    } catch {
      // Ignore malformed JSON files here; surfaced via diagnostics.
    }
  }
  return found.sort((a, b) => a.localeCompare(b, 'en'));
}

/** Pure helper: finds the active Flow node ID covering `frame` on the timeline playhead. */
export function findActiveFlowNodeAtFrame(
  items: readonly FlowOutlineNodeItem[],
  frame: number,
): string | undefined {
  const covering = items.filter(
    (it) =>
      it.enabled &&
      typeof it.startFrame === 'number' &&
      typeof it.durationFrames === 'number' &&
      frame >= it.startFrame &&
      frame < it.startFrame + it.durationFrames,
  );
  const overlayHit = covering.find((it) => it.role === 'overlay');
  if (overlayHit) return overlayHit.id;
  const spineHit = covering.find((it) => it.role === 'spine');
  return spineHit?.id;
}

/** Pure helper: formats a concise human-readable timing badge for a Flow capsule. */
export function formatFlowTimingBadge(
  node:
    | Partial<Extract<FlowNode, { type: 'shot' }>>
    | Partial<Extract<FlowNode, { type: 'transcript-cut' }>>
    | Partial<Extract<FlowNode, { type: 'beat-cut' }>>
    | Partial<Extract<FlowNode, { type: 'broll-overlay' }>>
    | undefined,
): string {
  if (!node || !node.type) return '未知时长';
  if (node.type === 'transcript-cut') {
    const segs = node.segments ?? [];
    const kept = segs.filter((s) => s.keep !== false).length;
    return `粗剪 ${kept}/${segs.length} 句`;
  }
  if (node.type === 'beat-cut') {
    return `踩点 ${node.bpm ?? 120} BPM`;
  }
  if (node.type === 'broll-overlay') {
    const off = node.anchor?.offsetSeconds ?? 0;
    return `锚定 +${off}s`;
  }
  if (node.type !== 'shot') return '固定时长';
  const t = node.timing;
  if (!t) return '固定时长';
  if (t.mode === 'follow-voice') return '跟随配音';
  if (t.mode === 'follow-visual') return '跟随素材';
  if (t.mode === 'bars') return `${t.bars ?? 2} 小节`;
  if (typeof t.seconds === 'number') return `固定 ${t.seconds}s`;
  if (typeof t.frames === 'number') return `固定 ${t.frames} 帧`;
  return '固定时长';
}

export function shortCapsuleFile(file: string): string {
  const parts = file.split('/');
  return parts.length >= 2 ? parts.slice(-2).join('/') : file;
}

export function createStarterNode(
  kind: FlowNode['type'],
  index: number,
  defaultSceneId: string,
  defaultAudioAssetId: string,
  anchorSpineId: string,
): Record<string, unknown> {
  const suffix = String(index + 1).padStart(2, '0');
  if (kind === 'transcript-cut') {
    return {
      kind: 'flow-node',
      version: 1,
      id: `talk-${suffix}`,
      type: 'transcript-cut',
      name: `口播粗剪 ${index + 1}`,
      enabled: true,
      assetId: defaultAudioAssetId || 'voice-raw',
      padStart: 0.05,
      padEnd: 0.08,
      jCutSeconds: 0,
      lCutSeconds: 0,
      volume: 1,
      subtitle: { mode: 'from-voice' },
      segments: [
        { id: 's1', start: 0, end: 2.4, text: '第一句口播内容，取消勾选即可无损剔除', keep: true },
        { id: 's2', start: 2.5, end: 4.8, text: '第二句口播内容，后续镜头自动波纹前移', keep: true },
      ],
    };
  }
  if (kind === 'beat-cut') {
    return {
      kind: 'flow-node',
      version: 1,
      id: `beat-${suffix}`,
      type: 'beat-cut',
      name: `踩点快剪 ${index + 1}`,
      enabled: true,
      ...(defaultAudioAssetId ? { soundAssetId: defaultAudioAssetId } : {}),
      bpm: 120,
      beatsPerCut: 2,
      items: [
        {
          id: 'cut-1',
          kind: 'scene',
          refId: defaultSceneId,
          beats: 2,
          sourceIn: 0,
        },
      ],
    };
  }
  if (kind === 'broll-overlay') {
    return {
      kind: 'flow-node',
      version: 1,
      id: `broll-${suffix}`,
      type: 'broll-overlay',
      name: `B-Roll 空镜 ${index + 1}`,
      enabled: true,
      anchor: {
        nodeId: anchorSpineId,
        offsetSeconds: 0.5,
        durationSeconds: 2,
      },
      visual: {
        kind: 'scene',
        sceneId: defaultSceneId,
        sourceIn: 0,
        speed: 1,
      },
    };
  }
  return {
    kind: 'flow-node',
    version: 1,
    id: `shot-${suffix}`,
    type: 'shot',
    name: `镜头 ${index + 1}`,
    enabled: true,
    visual: {
      kind: 'scene',
      sceneId: defaultSceneId,
      sourceIn: 0,
      speed: 1,
    },
    timing: {
      mode: 'fixed',
      seconds: 3,
      beatsPerBar: 4,
      padStart: 0,
      padEnd: 0,
    },
    overlays: [],
  };
}

import { describe, expect, it } from 'vitest';
import {
  collapseNodesToMacro,
  compileBlueprint,
  createStarterTimelineBlueprint,
} from '../src/core/blueprint/index.js';
import { sceneSchema } from '../src/core/model.js';
import {
  bezierWirePath,
  buildBlueprintContextActions,
  commentToneVar,
  fallbackPinWorldPos,
  headerToneClass,
  pinColorVar,
  pinTypeLabel,
  spliceNodeAfterInGraph,
} from '../src/editor/blueprint/ui-model.js';

describe('UE Timeline Blueprint Editor UI Model, Context Palette & Wire Splicer', () => {
  it('maps UE pin colors, AI header tones, comment tones, and Bezier wire splines deterministically', () => {
    expect(pinColorVar('exec')).toBe('var(--vm-bp-pin-exec)');
    expect(pinColorVar('clip')).toBe('var(--vm-bp-pin-clip)');
    expect(commentToneVar('emerald')).toBe('var(--vm-bp-cmt-emerald)');
    expect(commentToneVar('unknown')).toBe('var(--vm-bp-cmt-slate)');
    expect(headerToneClass('event')).toBe('bp-hdr-event');
    expect(headerToneClass('ai')).toBe('bp-hdr-ai');
    expect(pinTypeLabel('clip')).toContain('Clip');
    expect(pinTypeLabel('string', true)).toContain('数组');

    const forward = bezierWirePath(100, 120, 420, 200);
    expect(forward.startsWith('M 100.0 120.0 C ')).toBe(true);
    const backward = bezierWirePath(500, 200, 120, 260);
    expect(backward.startsWith('M 500.0 200.0 C ')).toBe(true);
  });

  it('computes fallback pin coordinates and filters context-sensitive actions by dragged pin, scenes, and TSX overlays', () => {
    const doc = createStarterTimelineBlueprint('episode-bp', '分段动效蓝图', ['intro']);
    const snapshotFiles: Record<string, string> = {
      'components/MetricBadge.tsx': 'export default function MetricBadge() { return null; }',
      'components/transitions/wipe.tsx': 'export default function Wipe() { return null; }',
    };
    const scenes = [
      sceneSchema.parse({
        id: 'intro',
        name: '开场主视觉',
        duration: 90,
        width: 1920,
        height: 1080,
        nodes: [],
      }),
    ];

    const graph = doc.graphs[0];
    const aiNode = graph.nodes.find((n) => n.id === 'n-ai-req')!;
    const outPos = fallbackPinWorldPos(aiNode, doc, 'out', 'clip');
    expect(outPos.x).toBe(aiNode.x + 286 - 14);
    expect(outPos.y).toBeGreaterThan(aiNode.y);

    // Dragging out of a `clip` pin offers AI Requirement, Motion, Split, Transition, and TSX Overlay with autoConnectPin
    const fromClip = buildBlueprintContextActions(doc, graph, snapshotFiles, {
      contextSensitive: true,
      scenes,
      fromPin: {
        nodeId: 'n-seg1',
        pinName: 'clip',
        direction: 'out',
        pinType: 'clip',
      },
    });
    expect(fromClip.find((a) => a.id === 'builtin:ai.requirement')?.autoConnectPin).toBe(
      'inputClip',
    );
    expect(fromClip.find((a) => a.id === 'builtin:motion.applyPreset')?.autoConnectPin).toBe('clip');
    expect(fromClip.find((a) => a.id === 'builtin:fx.transition')?.autoConnectPin).toBe('fromClip');
    expect(
      fromClip.find((a) => a.id === 'tsx-ov:components/MetricBadge.tsx')?.autoConnectPin,
    ).toBe('baseClip');
    expect(fromClip.some((a) => a.id.includes('transitions/wipe.tsx'))).toBe(false);
    expect(fromClip.some((a) => a.id === 'builtin:math.op')).toBe(false);

    // Unfiltered canvas right-click surfaces project scene segment quick-pickers
    const allActions = buildBlueprintContextActions(doc, graph, snapshotFiles, {
      contextSensitive: false,
      scenes,
    });
    expect(allActions.some((a) => a.id === 'scene-seg:intro')).toBe(true);
  });

  it('splices a node mid-chain (rewiring both exec & clip wires) and surfaces collapsed Macros in palette', () => {
    const doc = createStarterTimelineBlueprint('splice-bp', '串接测试', ['intro']);
    const splicedGraph = spliceNodeAfterInGraph(doc, doc.graphs[0], 'n-seg1', {
      id: 'n-mid-ai',
      type: 'ai.requirement',
      x: 0,
      y: 0,
      pinDefaults: {
        requirement: '在开场段落加入粒子流光边框',
        deliverable: 'modify-scene',
        durationFrames: 90,
      },
      aiTask: { status: 'pending', deliverable: 'modify-scene' },
    });

    const nextDoc = { ...doc, graphs: [splicedGraph] };
    expect(compileBlueprint(nextDoc).ok).toBe(true);
    expect(
      splicedGraph.links.some(
        (l) => l.fromNodeId === 'n-seg1' && l.fromPin === 'clip' && l.toNodeId === 'n-mid-ai' && l.toPin === 'inputClip',
      ),
    ).toBe(true);
    expect(
      splicedGraph.links.some(
        (l) => l.fromNodeId === 'n-mid-ai' && l.fromPin === 'clip' && l.toNodeId === 'n-seg1-pop' && l.toPin === 'clip',
      ),
    ).toBe(true);

    const collapsed = collapseNodesToMacro(
      nextDoc,
      'event-graph',
      ['n-mid-ai', 'n-seg1-pop'],
      '开场包装宏',
    );
    const actions = buildBlueprintContextActions(
      collapsed.document,
      collapsed.document.graphs[0],
      {},
      { query: '开场包装宏' },
    );
    expect(actions.some((a) => a.id === `macro:${collapsed.macroGraphId}`)).toBe(true);
  });
});

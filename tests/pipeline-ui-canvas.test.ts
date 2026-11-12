import { describe, expect, it } from 'vitest';
import { flowNodeSchema } from '../src/core/flow-schema.js';
import {
  PIPELINE_NODE_CATALOG,
  createStarterNode,
  findActiveFlowNodeAtFrame,
  findCompatibleNodesForWireDrop,
  formatFlowTimingBadge,
  pipelineCategoryColorVar,
  pipelinePortColorVar,
  type FlowOutlineNodeItem,
} from '../src/editor/studio/flow/flow-helpers.js';

describe('2D Freeform Pipeline Canvas UI Helpers & Starter Node Validity (Stage P4)', () => {
  it('generates schema-valid FlowNode payloads for every single catalog & legacy node type', () => {
    const allTypes = [
      ...PIPELINE_NODE_CATALOG.map((e) => e.type),
      'shot',
      'transcript-cut',
      'beat-cut',
      'broll-overlay',
    ] as const;

    for (let i = 0; i < allTypes.length; i++) {
      const kind = allTypes[i];
      const raw = createStarterNode(
        kind,
        i,
        'intro-scene',
        'voice-sample-01',
        'shot-01',
        [240 + i * 40, 180],
        'visual-01',
      );
      const parsed = flowNodeSchema.parse(raw);
      expect(parsed.type).toBe(kind);
      expect(parsed.pos).toEqual([240 + i * 40, 180]);
      expect(formatFlowTimingBadge(parsed).length).toBeGreaterThan(0);
    }
  });

  it('maps semantic port & category colors strictly to --vm-* design tokens and filters wire-drop quick-create targets', () => {
    for (const pt of [
      'SHOT_SPEC',
      'STYLE',
      'VOICE_STYLE',
      'BRAND',
      'AUDIO_BED',
      'VISUAL',
      'AUDIO',
      'CLIP_STREAM',
    ] as const) {
      expect(pipelinePortColorVar(pt)).toMatch(/^var\(--vm-[a-z0-9-]+\)$/);
    }
    for (const cat of [
      'episode-input',
      'style-lock',
      'generative',
      'programmable',
      'output',
    ] as const) {
      expect(pipelineCategoryColorVar(cat)).toMatch(/^var\(--vm-[a-z0-9-]+\)$/);
    }

    // Dragging `SHOT_SPEC` out of `script-sheet` offers `gen-image`, `gen-video`, `gen-tts`, `shot-compose`
    const fromSpecs = findCompatibleNodesForWireDrop('from-output', 'SHOT_SPEC');
    expect(fromSpecs.map((m) => m.entry.type)).toEqual(
      expect.arrayContaining(['gen-image', 'gen-video', 'gen-tts', 'shot-compose']),
    );
    expect(fromSpecs.map((m) => m.entry.type)).not.toContain('sound-bed');

    // Dragging `CLIP_STREAM` into `sequence-out.seg_1` from input side offers `shot-compose` & `scene-render`
    const intoSeg = findCompatibleNodesForWireDrop('from-input', 'CLIP_STREAM');
    expect(intoSeg.map((m) => m.entry.type)).toEqual(
      expect.arrayContaining(['shot-compose', 'scene-render']),
    );
  });

  it('resolves playhead highlight across batch itemSpans on freeform graph nodes', () => {
    const items: FlowOutlineNodeItem[] = [
      {
        id: 'compose-body',
        role: 'graph',
        type: 'shot-compose',
        name: '正文合成',
        enabled: true,
        file: 'components/flows/main/nodes/compose-body.json',
        itemSpans: [
          { itemId: 's01', startFrame: 60, endFrame: 150, startSeconds: 2, endSeconds: 5 },
          { itemId: 's02', startFrame: 150, endFrame: 240, startSeconds: 5, endSeconds: 8 },
        ],
        contentHash: 'abc',
        unbaked: { visual: false, voice: false },
        summary: '2 镜',
      },
    ];
    expect(findActiveFlowNodeAtFrame(items, 10)).toBeUndefined();
    expect(findActiveFlowNodeAtFrame(items, 95)).toBe('compose-body');
    expect(findActiveFlowNodeAtFrame(items, 180)).toBe('compose-body');
  });
});

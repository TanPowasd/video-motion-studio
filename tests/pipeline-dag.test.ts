import { describe, expect, it } from 'vitest';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { initProject } from '../src/service/template.js';
import { ProjectService } from '../src/service/service.js';
import { json, validateSnapshot } from '../src/service/project.js';
import { Renderer } from '../src/core/renderer.js';
import { resolveAgentPlan } from '../src/service/agent-plans.js';
import { flowFocus, flowOutline, flowPlan, flowPreviewNode } from '../src/service/flow.js';
import type { BuiltinPluginHost } from '../src/plugins/types.js';

async function createPipelineTestProject() {
  const root = await mkdtemp(path.join(os.tmpdir(), 'vmotion-pipeline-dag-'));
  await initProject(root);
  await mkdir(path.join(root, 'assets'), { recursive: true });

  // 1s 48kHz mono 16-bit PCM WAV fixture
  const wav = Buffer.alloc(44 + 48000 * 2);
  wav.write('RIFF', 0);
  wav.writeUInt32LE(36 + 48000 * 2, 4);
  wav.write('WAVEfmt ', 8);
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20);
  wav.writeUInt16LE(1, 22);
  wav.writeUInt32LE(48000, 24);
  wav.writeUInt32LE(96000, 28);
  wav.writeUInt16LE(2, 32);
  wav.writeUInt16LE(16, 34);
  wav.write('data', 36);
  wav.writeUInt32LE(48000 * 2, 40);
  await writeFile(path.join(root, 'assets/bgm.wav'), wav);

  const manifest = JSON.parse(await readFile(path.join(root, 'project.vmotion.json'), 'utf8'));
  manifest.scenes = ['scenes/intro-card.json', 'scenes/custom-branch.json'];
  manifest.assets.push({
    id: 'bgm-main',
    name: 'Series Bed',
    path: 'assets/bgm.wav',
    type: 'audio',
    managed: true,
    metadata: { duration: 60, bpm: 120 },
  });
  await writeFile(path.join(root, 'project.vmotion.json'), json(manifest));

  await writeFile(
    path.join(root, 'scenes/intro-card.json'),
    json({
      id: 'intro-card',
      name: '栏目片头',
      duration: 60,
      background: '#101828',
      nodes: [
        {
          id: 'bar',
          type: 'rect',
          name: '色块',
          x: 60,
          y: 60,
          width: 300,
          height: 120,
          fill: '#2ee59d',
        },
      ],
    }),
  );
  await writeFile(
    path.join(root, 'scenes/custom-branch.json'),
    json({
      id: 'custom-branch',
      name: '定制片尾分支',
      duration: 90,
      background: '#1e1630',
      nodes: [
        {
          id: 'dot',
          type: 'ellipse',
          name: '圆标',
          x: 160,
          y: 100,
          width: 200,
          height: 200,
          fill: '#ff8a5b',
        },
      ],
    }),
  );

  await writeFile(
    path.join(root, 'sequences/main.json'),
    json({
      id: 'main',
      name: '主时间线',
      duration: 60,
      tracks: [
        {
          id: 'v1',
          name: '视频轨',
          type: 'video',
          muted: false,
          clips: [
            {
              id: 'c1',
              sceneId: 'intro-card',
              start: 0,
              duration: 60,
            },
          ],
        },
      ],
      markers: [],
    }),
  );

  const service = new ProjectService(root);
  await service.open(false);
  return { root, service };
}

async function applyFlowPlan(service: ProjectService, root: string, req: unknown) {
  const plan = await flowPlan(root, structuredClone(service.snapshot), req);
  const stored = await resolveAgentPlan(root, plan.candidate);
  await service.transact(stored.operations, service.snapshot.revision);
  return plan;
}

describe('Freeform 2D Pipeline DAG & Batch List Stream Compiler (P1)', () => {
  it('initializes series-pipeline preset, compiles batch N-shot stream + multi-branch sequence-out, and isolates single-item edits', async () => {
    const { root, service } = await createPipelineTestProject();
    try {
      await applyFlowPlan(service, root, {
        action: {
          op: 'init',
          flowId: 'series-ep1',
          name: '科技科普第一期',
          preset: 'series-pipeline',
          mountSequenceId: 'main',
        },
      });

      const outline1 = flowOutline(service.snapshot, {});
      if (!('isGraph' in outline1)) throw new Error('Expected active flow outline');
      expect(outline1.isGraph).toBe(true);
      expect(outline1.counts.edges).toBeGreaterThanOrEqual(10);
      expect(outline1.episodeInputs?.map((e) => e.key)).toEqual(['episodeScript']);

      // Feed a 10-shot episode script into `episodeScript`
      const tenItems = Array.from({ length: 10 }, (_, idx) => ({
        id: `s${String(idx + 1).padStart(2, '0')}`,
        label: `分镜 ${idx + 1}`,
        prompt: `futuristic hardware closeup angle ${idx + 1}`,
        voiceText: `这是第${idx + 1}个镜头的解说词，测试批量列表流自动排版与字幕对齐。`,
      }));

      const t0 = performance.now();
      await applyFlowPlan(service, root, {
        action: {
          op: 'fillEpisode',
          values: { episodeScript: tenItems },
        },
      });
      const elapsedMs = performance.now() - t0;
      expect(elapsedMs).toBeLessThan(150);

      // Modify ONLY shot #5's voiceText & prompt and verify pinpoint item-level diff!
      const editedItems = structuredClone(tenItems);
      editedItems[4] = {
        ...editedItems[4],
        prompt: 'macro lens glowing silicon wafer with golden sparks',
        voiceText: '第五个镜头被单独加长了配音内容，后面第六到第十镜应当只发生无损时间平移而不标脏！',
      };

      const pinpointPlan = await applyFlowPlan(service, root, {
        action: {
          op: 'patchNode',
          nodeId: 'ep-script',
          patch: { items: editedItems },
        },
      });

      expect(pinpointPlan.diff.dirtyNodes).toEqual(['compose-body__s05']);
      expect(pinpointPlan.diff.shiftedNodes).toEqual([
        'compose-body__s06',
        'compose-body__s07',
        'compose-body__s08',
        'compose-body__s09',
        'compose-body__s10',
      ]);

      // Add a freeform programmable `scene-render` outro branch wired to `seq-out.seg_2`
      await applyFlowPlan(service, root, {
        action: {
          op: 'upsertNode',
          node: {
            id: 'outro-branch',
            type: 'scene-render',
            name: '定制动态片尾',
            pos: [820, 480],
            target: { kind: 'scene', sceneId: 'custom-branch' },
            durationSeconds: 2.5,
          },
        },
      });
      await applyFlowPlan(service, root, {
        action: {
          op: 'connect',
          fromNode: 'outro-branch',
          fromPort: 'stream',
          toNode: 'seq-out',
          toPort: 'seg_2',
        },
      });

      const outline2 = flowOutline(service.snapshot, {});
      if (!('isGraph' in outline2)) throw new Error('Expected active flow outline');
      expect(outline2.durationSeconds).toBeGreaterThan(25);

      // Focus by frame inside shot #5 and verify activeItemId resolution
      const composeOutlineItem = outline2.items.find((it) => it.id === 'compose-body');
      const s05Span = composeOutlineItem?.itemSpans?.find((sp) => sp.itemId === 's05');
      expect(s05Span).toBeTruthy();
      const focused = flowFocus(service.snapshot, {
        atFrame: s05Span!.startFrame + 2,
      });
      expect(focused.nodeId).toBe('compose-body');
      expect(focused.activeItemId).toBe('s05');

      // Validate pack <-> split lossless round-trip on graph topologies
      await applyFlowPlan(service, root, { action: { op: 'pack' } });
      await applyFlowPlan(service, root, { action: { op: 'split' } });
      const diags = await validateSnapshot(root, service.snapshot);
      expect(diags.filter((d) => d.severity === 'error')).toEqual([]);

      // Isolated single-item preview on `gen-visual` (s05) and `style-main` card
      const renderer = new Renderer(root);
      const previewHost = {
        root,
        get snapshot() {
          return service.snapshot;
        },
        renderer,
        withMediaTask: <T>(fn: () => Promise<T>) => fn(),
      } as unknown as BuiltinPluginHost;

      const shotPreview = await flowPreviewNode(previewHost, {
        nodeId: 'gen-visual',
        itemId: 's05',
        width: 240,
      });
      expect(shotPreview.width).toBe(240);
      expect(shotPreview.data?.length).toBeGreaterThan(64);

      const styleCardPreview = await flowPreviewNode(previewHost, {
        nodeId: 'style-main',
        width: 240,
      });
      expect(styleCardPreview.width).toBe(240);
      (renderer as { dispose?: () => void }).dispose?.();
    } finally {
      await service.close();
      await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
    }
  });

  it('rejects incompatible port types and graph cycles during connect', async () => {
    const { root, service } = await createPipelineTestProject();
    try {
      await applyFlowPlan(service, root, {
        action: {
          op: 'init',
          flowId: 'guard-test',
          preset: 'series-pipeline',
          mountSequenceId: 'main',
        },
      });

      // Port type mismatch: STYLE cannot plug into AUDIO port
      await expect(
        flowPlan(root, service.snapshot, {
          action: {
            op: 'connect',
            fromNode: 'style-main',
            fromPort: 'style',
            toNode: 'compose-body',
            toPort: 'audio',
          },
        }),
      ).rejects.toMatchObject({ code: 'FLOW_PORT_TYPE_MISMATCH' });

      // Cycle guard: add a second gen-image node and try to wire a cycle A -> B -> A
      await applyFlowPlan(service, root, {
        action: {
          op: 'upsertNode',
          node: {
            id: 'gen-pass2',
            type: 'gen-image',
            name: '二次细化生图',
          },
        },
      });
      await applyFlowPlan(service, root, {
        action: {
          op: 'connect',
          fromNode: 'gen-visual',
          fromPort: 'visual',
          toNode: 'gen-pass2',
          toPort: 'refVisual',
        },
      });
      await expect(
        flowPlan(root, service.snapshot, {
          action: {
            op: 'connect',
            fromNode: 'gen-pass2',
            fromPort: 'visual',
            toNode: 'gen-visual',
            toPort: 'refVisual',
          },
        }),
      ).rejects.toMatchObject({ code: 'FLOW_CYCLE' });
    } finally {
      await service.close();
      await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
    }
  });
});

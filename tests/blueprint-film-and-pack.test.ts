import { createCanvas } from '@napi-rs/canvas';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { Application } from '../src/service/application.js';
import { initProject } from '../src/service/template.js';

describe('UE Timeline Blueprint Decomposition, Runner, MCP AI Tasks & .vmbp Packs', () => {
  it('runs a Timeline Blueprint, decomposes the resulting Sequence round-trip, splices AI/motion nodes, and supports 1-step undo', async () => {
    const dir = await mkdtemp(path.join(os.tmpdir(), 'vmotion-bp-timeline-'));
    const app = new Application(dir);
    try {
      await initProject(dir, 'Blueprint Timeline Sync Test');
      await app.open(false);

      // 1. Create & run the Starter Timeline Blueprint (tests 1->2 split, presets, cameraMove, visualFilter, smart-chained transitions & captions)
      const starterFile = 'components/blueprints/starter-timeline.bp.json';
      const starterPlan: any = await app.dispatch('blueprintPlan', {
        file: starterFile,
        actions: [{ type: 'createStarter', name: '全套分段与动效验证蓝图' }],
      });
      expect(starterPlan.compile.ok).toBe(true);
      await app.dispatch('projectApply', {
        planId: starterPlan.plan.planId,
        expectedCandidateRevision: starterPlan.candidateRevision,
        visual: false,
      });

      const revBeforeRun = app.service.state().snapshot.revision;
      const runRes: any = await app.dispatch('blueprintRun', {
        file: starterFile,
        mode: 'apply',
      });
      expect(runRes.committed).toBe(true);
      // 3 main segments (seg1 + split first + split second) + 2 sceneTransition bridges + 3 caption clips = 8 clips (zero duplicated chain clips!)
      expect(runRes.blueprint.placedClips).toBe(8);
      expect(runRes.blueprint.transitionsCreated).toBe(2);
      expect(runRes.blueprint.pendingAiTasks).toHaveLength(1);

      // Single-step undo restores exact revision before blueprintRun, then re-run to test round-trip decomposition
      const undone = await app.service.undo();
      expect(undone.snapshot.revision).toBe(revBeforeRun);

      await app.dispatch('blueprintRun', {
        file: starterFile,
        mode: 'apply',
      });
      const seq = app.service.snapshot.sequences[0];
      await app.service.transact([
        {
          type: 'updateSequence',
          sequenceId: seq.id,
          patch: {
            markers: [{ id: 'mk-beat', frame: 75, label: '转场卡点', kind: 'beat' }],
          },
        },
      ]);

      // 2. Decompose the populated multi-track Sequence back into a connected UE Blueprint
      const decomposedFile = 'components/blueprints/decomposed-main.bp.json';
      const decPlan: any = await app.dispatch('blueprintPlan', {
        file: decomposedFile,
        actions: [{ type: 'decomposeTimeline', sequenceId: seq.id, name: '拆解自当前时间线' }],
      });
      expect(decPlan.compile.ok).toBe(true);
      await app.dispatch('projectApply', {
        planId: decPlan.plan.planId,
        expectedCandidateRevision: decPlan.candidateRevision,
        visual: false,
      });

      const inspectedDec: any = await app.dispatch('blueprintInspect', {
        file: decomposedFile,
        includeDocument: true,
      });
      const decNodes = inspectedDec.document.graphs[0].nodes;
      const segNodes = decNodes.filter((n: any) => n.type === 'timeline.sceneSegment');
      expect(segNodes.length).toBeGreaterThanOrEqual(3);
      expect(decNodes.some((n: any) => n.type === 'fx.transition')).toBe(true);
      expect(decNodes.some((n: any) => n.type === 'timeline.addMarker')).toBe(true);

      // 3. Splice an MCP AI Requirement node and a Spring Curve node right after the first decomposed segment
      const splicePlan: any = await app.dispatch('blueprintPlan', {
        file: decomposedFile,
        actions: [
          {
            type: 'insertAfterNode',
            afterNodeId: segNodes[0].id,
            node: {
              id: 'n-spliced-ai',
              type: 'ai.requirement',
              x: 0,
              y: 0,
              pinDefaults: {
                requirement: '为第一幕开场添加玻璃拟态角标与右侧关键指标动效',
                deliverable: 'tsx-component',
                durationFrames: 90,
                styleNotes: '科技感冷色系，右上角对齐',
              },
              aiTask: { status: 'pending', deliverable: 'tsx-component' },
            },
          },
          {
            type: 'insertAfterNode',
            afterNodeId: 'n-spliced-ai',
            node: {
              id: 'n-spliced-spring',
              type: 'motion.springCurve',
              x: 0,
              y: 0,
              pinDefaults: {
                property: 'scale',
                fromValue: 0.9,
                toValue: 1,
                easing: 'overshoot',
                startOffset: 0,
                durationFrames: 24,
              },
            },
          },
        ],
      });
      expect(splicePlan.compile.ok).toBe(true);
      await app.dispatch('projectApply', {
        planId: splicePlan.plan.planId,
        expectedCandidateRevision: splicePlan.candidateRevision,
        visual: false,
      });
    } finally {
      await app.close();
      await rm(dir, { recursive: true, force: true });
    }
  });

  it('tracks MCP AI Requirement lifecycle (dispatch -> InboxStore -> claim -> complete -> TSX mount -> stale detection) and exports clean .vmbp packs', async () => {
    const srcDir = await mkdtemp(path.join(os.tmpdir(), 'vmotion-bp-mcp-src-'));
    const dstDir = await mkdtemp(path.join(os.tmpdir(), 'vmotion-bp-mcp-dst-'));
    const srcApp = new Application(srcDir);
    const dstApp = new Application(dstDir);

    try {
      await initProject(srcDir, 'MCP AI Requirement Source');
      await initProject(dstDir, 'MCP AI Requirement Target');
      await srcApp.open(false);
      await dstApp.open(false);

      // Import a locked reference visual asset
      const refPng = path.join(srcDir, 'hud-ref.png');
      await writeFile(refPng, createCanvas(160, 90).toBuffer('image/png'));
      const imported = await srcApp.service.importAsset(refPng, 'image', true, {
        label: 'HUD 风格参考图',
      });
      const refAssetId = imported.importedAsset!.id;

      // Author starter Timeline Blueprint
      const bpFile = 'components/blueprints/episode-master.bp.json';
      const created: any = await srcApp.dispatch('blueprintPlan', {
        file: bpFile,
        actions: [
          { type: 'createStarter', name: '栏目分段与 MCP 协作母版' },
          {
            type: 'updateNode',
            nodeId: 'n-ai-req',
            patch: {
              pinDefaults: {
                referenceAsset: refAssetId,
                requirement: '',
                deliverable: 'tsx-component',
                durationFrames: 75,
                styleNotes: '霓虹蓝细线边框 + 等宽数字跳动',
              },
            },
          },
        ],
      });
      await srcApp.dispatch('projectApply', {
        planId: created.plan.planId,
        expectedCandidateRevision: created.candidateRevision,
        visual: false,
      });

      // Lock the reference asset on the Blueprint document for .vmbp packaging
      const docJson = JSON.parse(srcApp.service.snapshot.files[bpFile]);
      docJson.lockedAssetIds = [refAssetId];
      const lockPlan: any = await srcApp.dispatch('blueprintPlan', {
        file: bpFile,
        actions: [{ type: 'replaceDocument', document: docJson }],
      });
      await srcApp.dispatch('projectApply', {
        planId: lockPlan.plan.planId,
        expectedCandidateRevision: lockPlan.candidateRevision,
        visual: false,
      });

      // 1. Dispatch AI Requirement node to `.vmotion/requests/` InboxStore
      const dispatched: any = await srcApp.dispatch('blueprintAiTask', {
        file: bpFile,
        action: 'dispatch',
        nodeId: 'n-ai-req',
        captureFrame: false,
      });
      expect(dispatched.committed).toBe(true);
      expect(dispatched.updatedCount).toBe(1);
      const inboxId = dispatched.tasks[0].inboxRequestId;
      expect(typeof inboxId).toBe('string');

      const inboxPayload = JSON.parse(
        await readFile(path.join(srcDir, '.vmotion/requests', `${inboxId}.json`), 'utf8'),
      );
      expect(inboxPayload.text).toContain('[蓝图 AI 要求节点]');
      expect(inboxPayload.text).toContain('firstClip');
      expect(inboxPayload.text).toContain(refAssetId);

      // 2. External MCP agent claims the task, writes a TSX component, and marks complete!
      await srcApp.dispatch('blueprintAiTask', {
        file: bpFile,
        action: 'claim',
        nodeId: 'n-ai-req',
      });

      const aiCompPath = 'components/AiMetricsOverlay.tsx';
      await srcApp.service.transact([
        {
          type: 'editFiles',
          edits: [
            {
              path: aiCompPath,
              type: 'replace',
              expectedHash: null,
              content: `import { defineComponent, remap } from '@vmotion/sdk';
export default defineComponent({
  name: 'AiMetricsOverlay',
  parameters: {},
  render(ctx) {
    const opacity = remap(ctx.frame, [0, 18], [0, 1], { clamp: true });
    return (
      <group id="hud" x={1360} y={120} opacity={opacity}>
        <rect id="bg" width={460} height={96} radius={16} fill="#0f172a" stroke="#38bdf8" strokeWidth={2} />
        <text id="label" x={28} y={30} fontSize={32} fontWeight={700} fill="#f8fafc">MCP AI BOUND HUD</text>
      </group>
    );
  },
});
`,
            },
          ],
        },
      ]);

      const completed: any = await srcApp.dispatch('blueprintAiTask', {
        file: bpFile,
        action: 'complete',
        nodeId: 'n-ai-req',
        boundComponentPath: aiCompPath,
        summary: '已完成右侧科技感指标 HUD 组件并绑定至中段前分支',
      });
      expect(completed.committed).toBe(true);
      expect(completed.tasks[0].status).toBe('done');
      expect(completed.tasks[0].boundComponentPath).toBe(aiCompPath);

      const inspectedDone: any = await srcApp.dispatch('blueprintInspect', { file: bpFile });
      expect(inspectedDone.aiTasks[0].status).toBe('done');
      expect(inspectedDone.aiTasks[0].stale).toBe(false);

      // 3. Sync Blueprint to Timeline -> verify AI-bound TSX component was mounted onto the generated segment scene!
      const synced: any = await srcApp.dispatch('blueprintRun', {
        file: bpFile,
        mode: 'apply',
      });
      expect(synced.blueprint.pendingAiTasks).toHaveLength(0);
      const hasMountedAiHud = srcApp.service.snapshot.scenes.some((scn) =>
        JSON.stringify(scn.nodes).includes(aiCompPath),
      );
      expect(hasMountedAiHud).toBe(true);

      // 4. Export portable .vmbp archive -> verify AI component + locked asset are bundled and ephemeral inboxRequestId is stripped
      const packPath = path.join(srcDir, 'exports/episode-master.vmbp');
      const exported: any = await srcApp.dispatch('blueprintPackExport', {
        file: bpFile,
        outputPath: packPath,
      });
      expect(exported.pack.files).toBe(2); // Blueprint + AiMetricsOverlay.tsx
      expect(exported.pack.lockedAssets).toBe(1);

      const importedPack: any = await dstApp.dispatch('blueprintPackImport', {
        archivePath: packPath,
      });
      await dstApp.dispatch('projectApply', {
        planId: importedPack.plan.planId,
        expectedCandidateRevision: importedPack.candidateRevision,
        visual: false,
      });

      const dstBpText = dstApp.service.snapshot.files[bpFile];
      expect(dstBpText).toBeTruthy();
      expect(dstBpText).not.toContain(inboxId);
      expect(dstApp.service.snapshot.files[aiCompPath]).toBeTruthy();
      expect(dstApp.service.snapshot.project.assets.some((a) => a.id === refAssetId)).toBe(true);

      // 5. Mutate public prompt variable in srcApp -> verify promptHash staleness detection triggers!
      const promptPlan: any = await srcApp.dispatch('blueprintPlan', {
        file: bpFile,
        actions: [
          {
            type: 'setInstanceValues',
            values: { coreAiPrompt: '全新需求：改为底部双栏实时波形对比条' },
          },
        ],
      });
      await srcApp.dispatch('projectApply', {
        planId: promptPlan.plan.planId,
        expectedCandidateRevision: promptPlan.candidateRevision,
        visual: false,
      });
      const afterMutate: any = await srcApp.dispatch('blueprintInspect', {
        file: bpFile,
      });
      expect(afterMutate.aiTasks[0].status).toBe('done');
      expect(afterMutate.aiTasks[0].stale).toBe(true);
    } finally {
      await srcApp.close();
      await dstApp.close();
      await rm(srcDir, { recursive: true, force: true });
      await rm(dstDir, { recursive: true, force: true });
    }
  });
});

import { createCanvas } from '@napi-rs/canvas';
import { createServer } from 'node:http';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { Application } from '../src/service/application.js';
import { initProject } from '../src/service/template.js';

describe('UE Film Blueprint Runner, Content-Hash Cache, Local Workflow JSON & .vmbp Packs', () => {
  it('executes Film Blueprints with content-hash caching, updates node previews, and supports 1-step undo', async () => {
    const dir = await mkdtemp(path.join(os.tmpdir(), 'vmotion-bp-film-'));
    const app = new Application(dir);
    try {
      await initProject(dir, 'Blueprint Film Test');
      await app.open(false);

      const filmFile = 'components/blueprints/series-main.bp.json';
      const planRes: any = await app.dispatch('blueprintPlan', {
        file: filmFile,
        actions: [{ type: 'createStarter', scope: 'film', name: '科技周刊母版蓝图' }],
      });
      expect(planRes.compile.ok).toBe(true);
      await app.dispatch('projectApply', {
        planId: planRes.plan.planId,
        expectedCandidateRevision: planRes.candidateRevision,
        visual: false,
      });

      const revBeforeRun = app.service.state().snapshot.revision;

      // 1st Run: 3 lines -> 3 images + 3 TTS audio clips, 0 cache hits
      const run1: any = await app.dispatch('blueprintRun', {
        file: filmFile,
        mode: 'apply',
      });
      expect(run1.blueprint.clipCount).toBe(9); // 3 video + 3 voice + 3 subtitle clips
      expect(run1.blueprint.cacheHits).toBe(0);
      expect(run1.blueprint.generatedAssets).toHaveLength(6);

      // Verify inline preview metadata was written onto gen.image and gen.speech nodes
      const inspected: any = await app.dispatch('blueprintInspect', {
        file: filmFile,
        includeDocument: true,
      });
      const imgNode = inspected.document.graphs[0].nodes.find((n: any) => n.id === 'n-img');
      const ttsNode = inspected.document.graphs[0].nodes.find((n: any) => n.id === 'n-tts');
      expect(imgNode.preview?.mediaType).toBe('image');
      expect(ttsNode.preview?.mediaType).toBe('audio');

      // 2nd Run: keep Shots 1 & 2 identical, change only Shot 3 -> 4 cache hits (2 img + 2 tts)!
      const run2: any = await app.dispatch('blueprintRun', {
        file: filmFile,
        mode: 'apply',
        instanceOverrides: {
          narrationScript:
            '第一镜：确定统一视觉母版与公开变量，后续每期只换文案。\n第二镜：执行流驱动 ForEachLoop 循环生成配图与口播音频。\n第三镜（已更新）：全新结尾总结，仅重算改动镜头！',
        },
      });
      expect(run2.blueprint.cacheHits).toBe(4);
      expect(run2.blueprint.clipCount).toBe(9);

      // Undo run2, then undo run1 -> back to revBeforeRun cleanly!
      await app.service.undo();
      const afterUndoBoth = await app.service.undo();
      expect(afterUndoBoth.snapshot.revision).toBe(revBeforeRun);
    } finally {
      await app.close();
      await rm(dir, { recursive: true, force: true });
    }
  });

  it('injects Blueprint pins into custom workflow JSON templates over local HTTP and exports/imports clean .vmbp packs', async () => {
    const srcDir = await mkdtemp(path.join(os.tmpdir(), 'vmotion-bp-pack-src-'));
    const dstDir = await mkdtemp(path.join(os.tmpdir(), 'vmotion-bp-pack-dst-'));

    let capturedBody: any = null;
    const tinyPngB64 = createCanvas(320, 180).toBuffer('image/png').toString('base64');
    const server = createServer((req, res) => {
      const chunks: Buffer[] = [];
      req.on('data', (c) => chunks.push(c));
      req.on('end', () => {
        capturedBody = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ images: [tinyPngB64] }));
      });
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    const port = (server.address() as { port: number }).port;

    const srcApp = new Application(srcDir);
    const dstApp = new Application(dstDir);
    try {
      await initProject(srcDir, 'Source Series Master');
      await initProject(dstDir, 'Episode 02 Workspace');
      await srcApp.open(false);
      await dstApp.open(false);

      // Configure private local endpoint in .vmotion/providers.local.json
      await srcApp.dispatch('blueprintProviders', {
        providers: [
          {
            id: 'local-sd-box',
            name: 'Local Image Box',
            kind: 'workflow',
            baseUrl: `http://127.0.0.1:${port}/sdapi/v1/txt2img`,
            apiKey: 'local-secret-never-exported',
          },
        ],
      });

      // Import a locked brand logo asset in srcApp
      const logoDiskPath = path.join(srcDir, 'brand-logo.png');
      await writeFile(logoDiskPath, createCanvas(128, 128).toBuffer('image/png'));
      const importedLogo = await srcApp.service.importAsset(logoDiskPath, 'image', true, {
        label: '栏目固定台标',
      });
      const logoAssetId = importedLogo.importedAsset!.id;

      // Author Component Blueprint + Film Blueprint referencing it & locked logo
      const compFile = 'components/blueprints/brand-badge.bp.json';
      const compPlan: any = await srcApp.dispatch('blueprintPlan', {
        file: compFile,
        actions: [{ type: 'createStarter', scope: 'component', name: '栏目固定角标蓝图' }],
      });
      await srcApp.dispatch('projectApply', {
        planId: compPlan.plan.planId,
        expectedCandidateRevision: compPlan.candidateRevision,
        visual: false,
      });

      const filmFile = 'components/blueprints/master-episode.bp.json';
      const filmPlan: any = await srcApp.dispatch('blueprintPlan', {
        file: filmFile,
        actions: [
          { type: 'createStarter', scope: 'film', name: '系列母版全片蓝图' },
          {
            type: 'updateNode',
            nodeId: 'n-img',
            patch: {
              backend: {
                mode: 'workflow-json',
                providerId: 'local-sd-box',
                workflowTemplate: {
                  '3': { class_type: 'KSampler', inputs: { seed: 0 } },
                  '6': { class_type: 'CLIPTextEncode', inputs: { text: '' } },
                },
                pinBindings: {
                  prompt: '/6/inputs/text',
                  seed: '/3/inputs/seed',
                },
              },
            },
          },
        ],
      });
      await srcApp.dispatch('projectApply', {
        planId: filmPlan.plan.planId,
        expectedCandidateRevision: filmPlan.candidateRevision,
        visual: false,
      });

      // Lock brand logo + reference Component Blueprint in Film Blueprint
      const rawDoc = JSON.parse(srcApp.service.snapshot.files[filmFile]);
      rawDoc.lockedAssetIds = [logoAssetId];
      rawDoc.graphs[0].nodes.push({
        id: 'n-unused-ref',
        type: 'film.spawnComponentScene',
        x: 360,
        y: 520,
        pinDefaults: {
          sceneName: '角标包装',
          componentPath: compFile,
          backgroundMedia: '',
          durationSec: 3,
          params: {},
        },
      });
      await srcApp.service.transact([
        { type: 'writeSource', path: filmFile, content: JSON.stringify(rawDoc, null, 2) + '\n' },
      ]);

      // Run against local workflow HTTP server
      await srcApp.dispatch('blueprintRun', {
        file: filmFile,
        mode: 'apply',
        instanceOverrides: { narrationScript: '单句工作流映射测试' },
      });
      expect(capturedBody?.['6']?.inputs?.text).toContain('单句工作流映射测试');
      expect(capturedBody?.['3']?.inputs?.seed).toBe(1024);

      // Export portable .vmbp archive
      const packPath = path.join(srcDir, 'exports/series-master.vmbp');
      const exported: any = await srcApp.dispatch('blueprintPackExport', {
        file: filmFile,
        outputPath: packPath,
      });
      expect(exported.pack.files).toBe(2); // Film Blueprint + referenced Component Blueprint!
      expect(exported.pack.lockedAssets).toBe(1);

      // Import .vmbp into clean dstApp, verify providerId & secret never leaked
      const importPlan: any = await dstApp.dispatch('blueprintPackImport', {
        archivePath: packPath,
      });
      await dstApp.dispatch('projectApply', {
        planId: importPlan.plan.planId,
        expectedCandidateRevision: importPlan.candidateRevision,
        visual: false,
      });

      const importedFilmText = dstApp.service.snapshot.files[filmFile];
      expect(importedFilmText).toBeTruthy();
      expect(importedFilmText).not.toContain('local-secret-never-exported');
      expect(importedFilmText).not.toContain('local-sd-box');
      expect(dstApp.service.snapshot.files[compFile]).toBeTruthy();
      expect(dstApp.service.snapshot.project.assets.some((a) => a.id === logoAssetId)).toBe(true);

      // Run Episode 02 in dstApp offline via Instance Overrides!
      const ep2Run: any = await dstApp.dispatch('blueprintRun', {
        file: filmFile,
        mode: 'apply',
        instanceOverrides: {
          episodeTitle: '第 02 期：跨工程母版一键换稿出片',
          narrationScript: '第一镜：导入 vmbp 蓝图母版。\n第二镜：实例填参一键生成全片序列。',
        },
      });
      expect(ep2Run.blueprint.clipCount).toBe(6);
    } finally {
      server.close();
      await srcApp.close();
      await dstApp.close();
      await rm(srcDir, { recursive: true, force: true });
    }
  });
});

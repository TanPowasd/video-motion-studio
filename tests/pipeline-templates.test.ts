import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { createCanvas } from '@napi-rs/canvas';
import { strFromU8, unzipSync } from 'fflate';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { Application } from '../src/service/application.js';
import { initProject } from '../src/service/template.js';

function makeTinyWav(durationSeconds = 1.0, sampleRate = 24000): Buffer {
  const numSamples = Math.round(durationSeconds * sampleRate);
  const dataSize = numSamples * 2;
  const buf = Buffer.alloc(44 + dataSize);
  buf.write('RIFF', 0, 'ascii');
  buf.writeUInt32LE(36 + dataSize, 4);
  buf.write('WAVE', 8, 'ascii');
  buf.write('fmt ', 12, 'ascii');
  buf.writeUInt32LE(16, 16);
  buf.writeUInt16LE(1, 20);
  buf.writeUInt16LE(1, 22);
  buf.writeUInt32LE(sampleRate, 24);
  buf.writeUInt32LE(sampleRate * 2, 28);
  buf.writeUInt16LE(2, 32);
  buf.writeUInt16LE(16, 34);
  buf.write('data', 36, 'ascii');
  buf.writeUInt32LE(dataSize, 40);
  return buf;
}

describe('Portable Series Style Templates (.vmpack) & Local Template Library (Stage P3)', () => {
  let prevLibEnv: string | undefined;
  let tempLibDir = '';
  let samplePng: Buffer;
  let sampleWav: Buffer;

  beforeAll(async () => {
    prevLibEnv = process.env.VMOTION_TEMPLATE_LIBRARY_DIR;
    tempLibDir = await mkdtemp(path.join(os.tmpdir(), 'vmotion-tpl-lib-'));
    process.env.VMOTION_TEMPLATE_LIBRARY_DIR = tempLibDir;

    const canvas = createCanvas(160, 90);
    const ctx = canvas.getContext('2d');
    ctx.fillStyle = '#ff8a5b';
    ctx.fillRect(0, 0, 160, 90);
    samplePng = await canvas.encode('png');
    sampleWav = makeTinyWav(1.5);
  });

  afterAll(async () => {
    if (prevLibEnv === undefined) delete process.env.VMOTION_TEMPLATE_LIBRARY_DIR;
    else process.env.VMOTION_TEMPLATE_LIBRARY_DIR = prevLibEnv;
    if (tempLibDir) {
      await rm(tempLibDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
    }
  });

  it('exports deterministic sanitized .vmpack from Episode 1 and imports into Episode 2 with modelRemap, locked assets & 1-step undo', async () => {
    const ep1Root = await mkdtemp(path.join(os.tmpdir(), 'vmotion-ep1-'));
    const ep2Root = await mkdtemp(path.join(os.tmpdir(), 'vmotion-ep2-'));
    const packOutPath = path.join(tempLibDir, 'exported-direct.vmpack');

    await initProject(ep1Root, 'Cyber Weekly Ep1');
    await initProject(ep2Root, 'Cyber Weekly Ep2');

    const app1 = new Application(ep1Root);
    const app2 = new Application(ep2Root);
    await app1.open(false);
    await app2.open(false);

    try {
      // Configure a private LAN URL in Ep1 to verify it NEVER leaks into `.vmpack`
      await app1.dispatch('workflowProviders', {
        action: 'configure',
        comfyui: { baseUrl: 'http://192.168.50.88:8188' },
      });

      // Write locked style ref PNG, locked voice ref WAV, locked BGM WAV, and unlocked Ep1 shot PNG
      await mkdir(path.join(ep1Root, 'assets/brand'), { recursive: true });
      await writeFile(path.join(ep1Root, 'assets/brand/style_ref.png'), samplePng);
      await writeFile(path.join(ep1Root, 'assets/brand/voice_ref.wav'), sampleWav);
      await writeFile(path.join(ep1Root, 'assets/brand/bgm_theme.wav'), sampleWav);
      await mkdir(path.join(ep1Root, '.vmotion/ep1-drop'), { recursive: true });
      await writeFile(path.join(ep1Root, '.vmotion/ep1-drop/ep1_s01.png'), samplePng);

      // Register the 3 locked brand assets + a custom TSX intro component in Ep1
      const shaPng = createHash('sha256').update(samplePng).digest('hex');
      const shaWav = createHash('sha256').update(sampleWav).digest('hex');

      await app1.service.transact([
        {
          type: 'addAsset',
          asset: {
            id: 'style_ref_01',
            name: 'Style Reference Card',
            path: 'assets/brand/style_ref.png',
            type: 'image',
            managed: true,
            fingerprint: shaPng,
            metadata: { width: 160, height: 90 },
          },
        },
        {
          type: 'addAsset',
          asset: {
            id: 'voice_ref_01',
            name: 'Host Voice Sample',
            path: 'assets/brand/voice_ref.wav',
            type: 'audio',
            managed: true,
            fingerprint: shaWav,
            metadata: { duration: 1.5, sampleRate: 24000 },
          },
        },
        {
          type: 'addAsset',
          asset: {
            id: 'bgm_theme_01',
            name: 'Series Theme BGM',
            path: 'assets/brand/bgm_theme.wav',
            type: 'audio',
            managed: true,
            fingerprint: shaWav,
            metadata: { duration: 1.5, sampleRate: 24000 },
          },
        },
        {
          type: 'writeSource',
          path: 'components/SeriesBumper.tsx',
          content: `import { defineComponent, rect, text } from '@vmotion/sdk';
export default defineComponent({
  name: 'SeriesBumper',
  parameters: {},
  render: () => [
    rect('bg', { x: 0, y: 0, width: 1920, height: 1080, fill: '#111622' }),
    text('logo', 'CYBER WEEKLY', { x: 120, y: 480, fontSize: 84, fill: '#7be0c3' }),
  ],
});
`,
        },
      ]);

      // Initialize series-pipeline in Ep1
      const initPlan = (await app1.dispatch('flowPlan', {
        action: {
          op: 'init',
          flowId: 'cyber-weekly',
          name: '赛博周刊固定风格母版',
          preset: 'series-pipeline',
          mountSequenceId: 'main',
        },
        inline: true,
      })) as any;
      await app1.dispatch('projectApply', initPlan.apply);
      const ep1FlowPath = initPlan.flowPath as string;

      // Wire locked assets (`style-main`, `voice-main`, `bgm-lock`) + custom JSX bumper branch!
      for (const action of [
        {
          op: 'patchNode',
          nodeId: 'style-main',
          patch: {
            referenceAssetIds: ['style_ref_01'],
            seedBase: 8800,
          },
        },
        {
          op: 'patchNode',
          nodeId: 'voice-main',
          patch: {
            voiceRefAssetId: 'voice_ref_01',
          },
        },
        {
          op: 'patchNode',
          nodeId: 'bgm-lock',
          patch: {
            bed: {
              assetId: 'bgm_theme_01',
              volume: 0.4,
              sourceIn: 0,
              fadeInSeconds: 0.3,
              fadeOutSeconds: 1.0,
              ducking: {
                enabled: true,
                reductionDb: -10,
                thresholdDb: -28,
                attackMs: 25,
                releaseMs: 280,
              },
            },
          },
        },
        {
          op: 'upsertNode',
          role: 'graph',
          node: {
            id: 'intro-bumper',
            type: 'scene-render',
            name: '固定片头组件',
            locked: true,
            pos: [640, 40],
            target: { kind: 'component', source: 'components/SeriesBumper.tsx' },
            durationSeconds: 1.5,
          },
        },
        {
          op: 'connect',
          fromNode: 'intro-bumper',
          fromPort: 'stream',
          toNode: 'seq-out',
          toPort: 'seg_1',
        },
        {
          op: 'connect',
          fromNode: 'compose-body',
          fromPort: 'stream',
          toNode: 'seq-out',
          toPort: 'seg_2',
        },
      ]) {
        const p = (await app1.dispatch('flowPlan', {
          flowPath: ep1FlowPath,
          action,
          inline: true,
        })) as any;
        await app1.dispatch('projectApply', p.apply);
      }

      // Bind a ComfyUI recipe referencing `flux1-dev.safetensors` to `gen-visual`
      const wfPlan = (await app1.dispatch('workflowPlan', {
        action: {
          op: 'importJson',
          id: 'kf-recipe',
          name: 'Cyber Keyframe Recipe',
          modality: 'image',
          workflowJson: {
            '1': {
              class_type: 'CheckpointLoaderSimple',
              inputs: { ckpt_name: 'flux1-dev.safetensors' },
            },
            '6': {
              class_type: 'CLIPTextEncode',
              inputs: { text: 'init', clip: ['1', 1] },
            },
            '3': {
              class_type: 'KSampler',
              inputs: { seed: 1, model: ['1', 0], positive: ['6', 0] },
            },
            '9': {
              class_type: 'SaveImage',
              inputs: { filename_prefix: 'out', images: ['3', 0] },
            },
          },
          bindToNode: { flowPath: ep1FlowPath, nodeId: 'gen-visual' },
        },
        inline: true,
      })) as any;
      await app1.dispatch('projectApply', wfPlan.apply);

      // Bake an Episode-1 image onto `gen-visual` (`s01`) — should be STRIPPED when exporting template!
      const bakeEp1 = (await app1.dispatch('workflowAccept', {
        sourceFile: '.vmotion/ep1-drop/ep1_s01.png',
        modality: 'image',
        flowPath: ep1FlowPath,
        nodeId: 'gen-visual',
        itemId: 's01',
        inline: true,
      })) as any;
      await app1.dispatch('projectApply', bakeEp1.apply);

      // Export `.vmpack` twice to verify byte-identical determinism + library registration
      const exp1 = (await app1.dispatch('flowTemplateExport', {
        flowPath: ep1FlowPath,
        version: '1.2.0',
        description: '每周科技深潜栏目固定画风与配音母版',
        tags: ['cyber', 'weekly'],
        output: packOutPath,
        saveToLibrary: true,
      })) as any;
      expect(exp1.exported).toBe(true);
      expect(exp1.lockedAssetCount).toBe(3);
      expect(exp1.requiredModels).toHaveLength(1);
      expect(exp1.requiredModels[0].filename).toBe('flux1-dev.safetensors');

      const bytes1 = await readFile(packOutPath);
      const exp2 = (await app1.dispatch('flowTemplateExport', {
        flowPath: ep1FlowPath,
        version: '1.2.0',
        description: '每周科技深潜栏目固定画风与配音母版',
        tags: ['cyber', 'weekly'],
        saveToLibrary: false,
        base64: true,
      })) as any;
      const bytes2 = Buffer.from(exp2.base64, 'base64');
      expect(Buffer.compare(bytes1, bytes2)).toBe(0);

      // Verify `.vmpack` never leaks private LAN URLs and strips Ep1's unlocked `bakedItems`
      const unzipped = unzipSync(new Uint8Array(bytes1));
      for (const [entryName, entryBytes] of Object.entries(unzipped)) {
        if (entryName.endsWith('.json') || entryName.endsWith('.tsx')) {
          expect(strFromU8(entryBytes)).not.toContain('192.168.50.88');
        }
      }
      const packedGenVis = JSON.parse(
        strFromU8(unzipped['files/components/flows/cyber-weekly/nodes/gen-visual.json']),
      );
      expect(packedGenVis.bakedItems).toEqual({});

      // Inspect Local Template Library from clean Project 2!
      const libList = (await app2.dispatch('flowTemplateInspect', {})) as any;
      expect(libList.templates.map((t: any) => t.id)).toContain('cyber-weekly');

      const detail = (await app2.dispatch('flowTemplateInspect', {
        templateId: 'cyber-weekly',
      })) as any;
      expect(detail.manifest.version).toBe('1.2.0');
      expect(detail.bundledAssets).toHaveLength(3);

      // Import template into Project 2 with `modelRemap` + Episode-2 `episodeValues` + mount to `main`!
      const revBeforeImport = app2.service.snapshot.revision;
      const importPlan = (await app2.dispatch('flowTemplatePlan', {
        action: {
          op: 'import',
          templateId: 'cyber-weekly',
          flowId: 'ep02-main',
          name: '赛博周刊 第 02 期',
          mountSequenceId: 'main',
          modelRemap: {
            'flux1-dev.safetensors': 'juggernaut_xl_v9.safetensors',
          },
          episodeValues: {
            episodeScript: [
              {
                id: 'e2_01',
                label: '第2期开场',
                prompt: 'futuristic quantum server rack under cold blue mist',
                voiceText: '欢迎来到赛博周刊第二期，今天我们聚焦本地多模态工作流。',
              },
              {
                id: 'e2_02',
                label: '第2期对比',
                prompt: 'split screen comparison of messy wires vs clean semantic blocks',
                voiceText: '固定母版之后，做新一期视频只需要填入三行新文案。',
              },
              {
                id: 'e2_03',
                label: '第2期收尾',
                prompt: 'warm sunrise over modular creative workstation',
                voiceText: '下期见！',
              },
            ],
          },
        },
        inline: true,
      })) as any;
      expect(importPlan.remappedModelsCount).toBe(1);
      expect(importPlan.appliedEpisodeKeys).toEqual(['episodeScript']);
      await app2.dispatch('projectApply', importPlan.apply);

      // Project 2 validates cleanly with 0 errors!
      const val2 = (await app2.dispatch('validate', {})) as any;
      expect(val2.valid).toBe(true);
      expect(val2.diagnostics.filter((d: any) => d.severity === 'error')).toEqual([]);

      // Verify remapped checkpoint inside Project 2's imported `.workflow.json`
      const importedWf = JSON.parse(
        app2.service.snapshot.files['components/workflows/kf-recipe.workflow.json'],
      );
      expect(importedWf.nodes['1'].inputs.ckpt_name).toBe('juggernaut_xl_v9.safetensors');

      // Verify Episode 2 outline has `templateOrigin`, 3 unbaked items with locked style promptPrefix, and mounted `main`
      const ep2Outline = (await app2.dispatch('flowOutline', {
        flowPath: importPlan.flowPath,
      })) as any;
      expect(ep2Outline.mountedSequences).toEqual(['main']);
      expect(ep2Outline.templateOrigin).toMatchObject({
        id: 'cyber-weekly',
        version: '1.2.0',
      });
      const ep2GenVis = ep2Outline.items.find((it: any) => it.id === 'gen-visual');
      expect(ep2GenVis.bakeSummary.totalItems).toBe(3);
      expect(ep2GenVis.bakeSummary.items[0].composedPrompt).toContain(
        'editorial stylized illustration',
      );
      expect(ep2GenVis.bakeSummary.items[0].composedPrompt).toContain('quantum server rack');

      // Test `fillEpisode` for a quick script update
      const fillPlan = (await app2.dispatch('flowTemplatePlan', {
        action: {
          op: 'fillEpisode',
          flowPath: importPlan.flowPath,
          episodeValues: {
            episodeScript: [
              {
                id: 'e3_01',
                label: '第3期单镜速报',
                prompt: 'minimalist robotic arm painting a canvas',
                voiceText: '这是一条单镜快讯测试。',
              },
            ],
          },
        },
        inline: true,
      })) as any;
      await app2.dispatch('projectApply', fillPlan.apply);

      const ep3Outline = (await app2.dispatch('flowOutline', {
        flowPath: importPlan.flowPath,
      })) as any;
      expect(
        ep3Outline.items.find((it: any) => it.id === 'gen-visual').bakeSummary.totalItems,
      ).toBe(1);

      // Two 1-step undos restore Project 2 all the way back before import!
      await app2.dispatch('undo', {});
      await app2.dispatch('undo', {});
      expect(app2.service.snapshot.revision).toBe(revBeforeImport);
    } finally {
      await app1.close();
      await app2.close();
      await rm(ep1Root, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
      await rm(ep2Root, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
    }
  });
});

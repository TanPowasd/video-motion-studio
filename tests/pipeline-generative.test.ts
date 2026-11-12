import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { createCanvas } from '@napi-rs/canvas';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import {
  applyRecipeSlotValues,
  importAnyWorkflowJson,
  inferRecipeSlotMap,
  inspectRecipeDependencies,
  remapRecipeModels,
} from '../src/core/workflow-convert.js';
import { Application } from '../src/service/application.js';
import { initProject } from '../src/service/template.js';

function makeMinimalMp4Header(durationSeconds: number, timescale = 1000): Buffer {
  const durationUnits = Math.round(durationSeconds * timescale);
  const ftyp = Buffer.alloc(20);
  ftyp.writeUInt32BE(20, 0);
  ftyp.write('ftyp', 4, 'ascii');
  ftyp.write('isom', 8, 'ascii');
  ftyp.writeUInt32BE(0x200, 12);
  ftyp.write('isom', 16, 'ascii');

  const mvhd = Buffer.alloc(108);
  mvhd.writeUInt32BE(108, 0);
  mvhd.write('mvhd', 4, 'ascii');
  mvhd[8] = 0;
  mvhd.writeUInt32BE(timescale, 8 + 12);
  mvhd.writeUInt32BE(durationUnits, 8 + 16);
  mvhd.writeUInt32BE(0x00010000, 8 + 20);
  mvhd.writeUInt16BE(0x0100, 8 + 24);

  const moov = Buffer.alloc(8 + mvhd.length);
  moov.writeUInt32BE(8 + mvhd.length, 0);
  moov.write('moov', 4, 'ascii');
  mvhd.copy(moov, 8);

  return Buffer.concat([ftyp, moov]);
}

function makePcmWav(durationSeconds: number, sampleRate = 48000): Buffer {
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
  for (let i = 0; i < numSamples; i++) {
    const sample = Math.round(Math.sin((2 * Math.PI * 220 * i) / sampleRate) * 4000);
    buf.writeInt16LE(sample, 44 + i * 2);
  }
  return buf;
}

function sendWsTextFrame(socket: import('node:stream').Duplex, text: string) {
  const payload = Buffer.from(text, 'utf8');
  const header =
    payload.length < 126
      ? Buffer.from([0x81, payload.length])
      : (() => {
          const b = Buffer.alloc(4);
          b[0] = 0x81;
          b[1] = 126;
          b.writeUInt16BE(payload.length, 2);
          return b;
        })();
  socket.write(Buffer.concat([header, payload]));
}

describe('Pipeline Generative Model Nodes & ComfyUI Recipe Slot Mapper (Stage P2)', () => {
  let comfyServer: http.Server;
  let comfyBaseUrl = '';
  let ttsServer: http.Server;
  let ttsEndpoint = '';

  const uploadedNames: string[] = [];
  const submittedPrompts: Array<Record<string, any>> = [];
  const ttsBodies: Array<Record<string, any>> = [];
  const wsClients = new Map<string, import('node:stream').Duplex>();
  const historyStore = new Map<string, unknown>();
  let generatedPngBytes: Buffer;
  let generatedMp4Bytes: Buffer;
  let generatedWavBytes: Buffer;

  beforeAll(async () => {
    const outCanvas = createCanvas(320, 180);
    const octx = outCanvas.getContext('2d');
    octx.fillStyle = '#3867d6';
    octx.fillRect(0, 0, 320, 180);
    generatedPngBytes = await outCanvas.encode('png');
    generatedMp4Bytes = makeMinimalMp4Header(4.0, 1000);
    generatedWavBytes = makePcmWav(4.2, 48000);

    comfyServer = http.createServer(async (req, res) => {
      const u = new URL(req.url ?? '/', 'http://127.0.0.1');
      if (req.method === 'GET' && u.pathname === '/system_stats') {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ system: { comfyui_version: '0.3.14' } }));
        return;
      }
      if (req.method === 'GET' && u.pathname === '/object_info') {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({}));
        return;
      }
      if (req.method === 'POST' && u.pathname === '/upload/image') {
        const chunks: Buffer[] = [];
        for await (const c of req) chunks.push(Buffer.from(c));
        const rawBody = Buffer.concat(chunks).toString('latin1');
        const m = rawBody.match(/filename="([^"]+)"/);
        const name = m ? m[1] : `upload_${uploadedNames.length}.png`;
        uploadedNames.push(name);
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ name, subfolder: '', type: 'input' }));
        return;
      }
      if (req.method === 'POST' && u.pathname === '/prompt') {
        const chunks: Buffer[] = [];
        for await (const c of req) chunks.push(Buffer.from(c));
        const body = JSON.parse(Buffer.concat(chunks).toString('utf8')) as {
          client_id: string;
          prompt: Record<string, any>;
        };
        submittedPrompts.push(body.prompt);
        const promptId = `pid_p2_${submittedPrompts.length}`;
        const isVideo = Object.values(body.prompt).some(
          (n: any) =>
            n?.class_type === 'SaveVideo' ||
            n?.class_type === 'SaveWEBM' ||
            n?.class_type === 'VHS_VideoCombine',
        );
        const outNodeId =
          Object.keys(body.prompt).find(
            (k) =>
              body.prompt[k]?.class_type === 'SaveVideo' ||
              body.prompt[k]?.class_type === 'SaveWEBM' ||
              body.prompt[k]?.class_type === 'SaveImage',
          ) ?? '9';

        historyStore.set(promptId, {
          outputs: {
            [outNodeId]: isVideo
              ? { videos: [{ filename: `${promptId}.mp4`, subfolder: '', type: 'output' }] }
              : { images: [{ filename: `${promptId}.png`, subfolder: '', type: 'output' }] },
          },
        });

        setTimeout(() => {
          const sock = wsClients.get(body.client_id);
          if (sock && !sock.destroyed) {
            sendWsTextFrame(
              sock,
              JSON.stringify({ type: 'executing', data: { prompt_id: promptId, node: null } }),
            );
          }
        }, 12);

        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ prompt_id: promptId, number: submittedPrompts.length }));
        return;
      }
      if (req.method === 'GET' && u.pathname.startsWith('/history/')) {
        const pid = u.pathname.slice('/history/'.length);
        const entry = historyStore.get(pid);
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify(entry ? { [pid]: entry } : {}));
        return;
      }
      if (req.method === 'GET' && u.pathname === '/view') {
        const fn = u.searchParams.get('filename') ?? '';
        if (fn.endsWith('.mp4')) {
          res.writeHead(200, { 'content-type': 'video/mp4' });
          res.end(generatedMp4Bytes);
        } else {
          res.writeHead(200, { 'content-type': 'image/png' });
          res.end(generatedPngBytes);
        }
        return;
      }
      res.writeHead(404);
      res.end();
    });

    comfyServer.on('upgrade', (req, socket) => {
      const u = new URL(req.url ?? '/', 'http://127.0.0.1');
      const clientId = u.searchParams.get('clientId') ?? 'default';
      const key = req.headers['sec-websocket-key'];
      if (!key) {
        socket.destroy();
        return;
      }
      const accept = createHash('sha1')
        .update(key + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11')
        .digest('base64');
      socket.write(
        [
          'HTTP/1.1 101 Switching Protocols',
          'Upgrade: websocket',
          'Connection: Upgrade',
          `Sec-WebSocket-Accept: ${accept}`,
          '\r\n',
        ].join('\r\n'),
      );
      wsClients.set(clientId, socket);
    });

    await new Promise<void>((resolve) => comfyServer.listen(0, '127.0.0.1', resolve));
    const cAddr = comfyServer.address() as { port: number };
    comfyBaseUrl = `http://127.0.0.1:${cAddr.port}`;

    ttsServer = http.createServer(async (req, res) => {
      const chunks: Buffer[] = [];
      for await (const c of req) chunks.push(Buffer.from(c));
      try {
        ttsBodies.push(JSON.parse(Buffer.concat(chunks).toString('utf8')));
      } catch {}
      res.writeHead(200, { 'content-type': 'audio/wav' });
      res.end(generatedWavBytes);
    });
    await new Promise<void>((resolve) => ttsServer.listen(0, '127.0.0.1', resolve));
    const tAddr = ttsServer.address() as { port: number };
    ttsEndpoint = `http://127.0.0.1:${tAddr.port}/tts`;
  });

  afterAll(async () => {
    for (const sock of wsClients.values()) {
      try {
        sock.destroy();
      } catch {}
    }
    await new Promise<void>((r) => comfyServer.close(() => r()));
    await new Promise<void>((r) => ttsServer.close(() => r()));
  });

  it('auto-infers semantic slot maps, detects model weights, and remaps checkpoint names cleanly', () => {
    const rawComfyApi = {
      '1': {
        class_type: 'CheckpointLoaderSimple',
        inputs: { ckpt_name: 'flux1-dev-fp8.safetensors' },
      },
      '2': {
        class_type: 'LoraLoader',
        inputs: {
          lora_name: 'editorial-cinema-v2.safetensors',
          strength_model: 0.8,
          model: ['1', 0],
          clip: ['1', 1],
        },
      },
      '6': {
        class_type: 'CLIPTextEncode',
        inputs: { text: 'initial positive prompt', clip: ['2', 1] },
      },
      '7': {
        class_type: 'CLIPTextEncode',
        inputs: { text: 'blurry, lowres', clip: ['2', 1] },
      },
      '10': {
        class_type: 'LoadImage',
        inputs: { image: 'placeholder.png' },
      },
      '11': {
        class_type: 'WanImageToVideo',
        inputs: {
          positive: ['6', 0],
          negative: ['7', 0],
          start_image: ['10', 0],
          width: 1280,
          height: 720,
          length: 49,
        },
      },
      '3': {
        class_type: 'KSampler',
        inputs: {
          seed: 42,
          steps: 24,
          cfg: 3.5,
          sampler_name: 'euler',
          scheduler: 'normal',
          denoise: 1,
          model: ['2', 0],
          positive: ['11', 0],
          negative: ['11', 1],
          latent_image: ['11', 2],
        },
      },
      '9': {
        class_type: 'SaveVideo',
        inputs: { filename_prefix: 'wan_out', images: ['3', 0] },
      },
    };

    const wf = importAnyWorkflowJson(rawComfyApi, {
      id: 'wan-i2v-recipe',
      name: 'Wan I2V Recipe',
      modality: 'video',
    });

    const slots = inferRecipeSlotMap(wf);
    expect(slots).toMatchObject({
      prompt: { nodeId: '6', inputName: 'text' },
      negativePrompt: { nodeId: '7', inputName: 'text' },
      refImage: { nodeId: '10', inputName: 'image' },
      seed: { nodeId: '3', inputName: 'seed' },
      width: { nodeId: '11', inputName: 'width' },
      height: { nodeId: '11', inputName: 'height' },
      frames: { nodeId: '11', inputName: 'length' },
    });

    const deps = inspectRecipeDependencies(wf);
    expect(deps.models.map((m) => m.filename)).toEqual([
      'flux1-dev-fp8.safetensors',
      'editorial-cinema-v2.safetensors',
    ]);

    const { workflow: remapped, replacedCount } = remapRecipeModels(wf, {
      'flux1-dev-fp8.safetensors': 'sdxl_juggernaut_v9.safetensors',
    });
    expect(replacedCount).toBe(1);
    expect(remapped.nodes['1'].inputs.ckpt_name).toBe('sdxl_juggernaut_v9.safetensors');
    expect(remapped.nodes['2'].inputs.lora_name).toBe('editorial-cinema-v2.safetensors');

    const hydrated = applyRecipeSlotValues(remapped, slots, {
      prompt: '赛博霓虹街道，雨夜航拍',
      negativePrompt: 'watermark, ugly',
      refImage: 'vmotion_pipe_gen_1.png',
      seed: 1088,
      width: 1920,
      height: 1080,
      frames: 81,
    });
    expect(hydrated.nodes['6'].inputs.text).toBe('赛博霓虹街道，雨夜航拍');
    expect(hydrated.nodes['7'].inputs.text).toBe('watermark, ugly');
    expect(hydrated.nodes['10'].inputs.image).toBe('vmotion_pipe_gen_1.png');
    expect(hydrated.nodes['3'].inputs.seed).toBe(1088);
    expect(hydrated.nodes['11'].inputs.width).toBe(1920);
    expect(hydrated.nodes['11'].inputs.height).toBe(1080);
    expect(hydrated.nodes['11'].inputs.length).toBe(81);
  });

  it('executes gen-image -> gen-video (I2V refVisual) -> gen-tts (follow-voice ripple) -> agent-inbox with 1-step undo', async () => {
    const root = await mkdtemp(path.join(os.tmpdir(), 'vmotion-pipe-gen-'));
    await initProject(root, 'Pipeline Gen Test');
    const app = new Application(root);
    await app.open(false);

    try {
      // Configure local ComfyUI & CosyVoice HTTP endpoints
      await app.dispatch('workflowProviders', {
        action: 'configure',
        comfyui: { baseUrl: comfyBaseUrl },
        httpLocal: {
          cosyvoice: { preset: 'cosyvoice', endpoint: ttsEndpoint, method: 'POST' },
        },
      });

      // 1. Initialize series-pipeline 2D graph & set deterministic seedBase on style-main
      const initPlan = (await app.dispatch('flowPlan', {
        action: {
          op: 'init',
          flowId: 'series-ep1',
          preset: 'series-pipeline',
          mountSequenceId: 'main',
        },
        inline: true,
      })) as any;
      await app.dispatch('projectApply', initPlan.apply);
      const flowPath = initPlan.flowPath as string;

      const seedPatchPlan = (await app.dispatch('flowPlan', {
        flowPath,
        action: {
          op: 'patchNode',
          nodeId: 'style-main',
          patch: { seedBase: 202601 },
        },
        inline: true,
      })) as any;
      await app.dispatch('projectApply', seedPatchPlan.apply);

      // 2. Import native ComfyUI txt2img API JSON and bind directly to `gen-visual` in 1 candidate!
      const rawTxt2Img = {
        '1': {
          class_type: 'CheckpointLoaderSimple',
          inputs: { ckpt_name: 'sdxl_cinema.safetensors' },
        },
        '2': {
          class_type: 'EmptyLatentImage',
          inputs: { width: 1024, height: 1024, batch_size: 1 },
        },
        '6': {
          class_type: 'CLIPTextEncode',
          inputs: { text: 'raw prompt', clip: ['1', 1] },
        },
        '7': {
          class_type: 'CLIPTextEncode',
          inputs: { text: 'raw neg', clip: ['1', 1] },
        },
        '3': {
          class_type: 'KSampler',
          inputs: {
            seed: 1,
            steps: 20,
            cfg: 7,
            model: ['1', 0],
            positive: ['6', 0],
            negative: ['7', 0],
            latent_image: ['2', 0],
          },
        },
        '9': {
          class_type: 'SaveImage',
          inputs: { filename_prefix: 'kf', images: ['3', 0] },
        },
      };
      const importImgPlan = (await app.dispatch('workflowPlan', {
        action: {
          op: 'importJson',
          id: 'kf-txt2img',
          name: 'Keyframe Recipe',
          modality: 'image',
          workflowJson: rawTxt2Img,
          bindToNode: { flowPath, nodeId: 'gen-visual' },
        },
        inline: true,
      })) as any;
      await app.dispatch('projectApply', importImgPlan.apply);

      // 3. Run `gen-visual` on item `s01` -> verify style-card prompt composition & seedBase!
      submittedPrompts.length = 0;
      const runImg = (await app.dispatch('workflowRun', {
        flowPath,
        nodeId: 'gen-visual',
        itemId: 's01',
      })) as any;
      expect(runImg.status).toBe('completed');
      expect(runImg.itemId).toBe('s01');
      expect(runImg.takes).toHaveLength(1);
      expect(runImg.takes[0].itemId).toBe('s01');

      const submittedImgPrompt = submittedPrompts[0];
      expect(String(submittedImgPrompt['6'].inputs.text)).toContain('editorial stylized illustration');
      expect(String(submittedImgPrompt['6'].inputs.text)).toContain('glowing studio desk');
      expect(String(submittedImgPrompt['6'].inputs.text)).toContain('35mm film grain');
      expect(String(submittedImgPrompt['7'].inputs.text)).toContain('watermark');
      // `style-main` has seedBase = 202601 -> item index 0 => seed 202601
      expect(submittedImgPrompt['3'].inputs.seed).toBe(202601);

      // Accept s01 keyframe into `gen-visual.bakedItems.s01`
      const acceptImgPlan = (await app.dispatch('workflowAccept', {
        takeId: runImg.takes[0].takeId,
        flowPath,
        nodeId: 'gen-visual',
        inline: true,
      })) as any;
      expect(acceptImgPlan.itemId).toBe('s01');
      await app.dispatch('projectApply', acceptImgPlan.apply);

      // Verify `gen-visual` bakedCount rose from 0 -> 1 (`s01` is clean, `s02` remains unbaked!)
      const outlineAfterImg = (await app.dispatch('flowOutline', { flowPath })) as any;
      const kfReport = outlineAfterImg.items.find((it: any) => it.id === 'gen-visual').bakeSummary;
      expect(kfReport.bakedCount).toBe(1);
      expect(kfReport.unbakedItemIds).toEqual(['s02']);
      expect(kfReport.items.find((i: any) => i.itemId === 's01').isBaked).toBe(true);

      // 4. Insert `motion-gen` (`gen-video`) receiving `gen-visual.visual -> motion-gen.refVisual` -> `compose-body.visual`!
      const addMotionNode = (await app.dispatch('flowPlan', {
        flowPath,
        action: {
          op: 'upsertNode',
          role: 'graph',
          node: {
            id: 'motion-gen',
            type: 'gen-video',
            name: 'I2V 动态镜头模型',
            pos: [640, 140],
            engine: { backend: 'comfyui-recipe' },
          },
        },
        inline: true,
      })) as any;
      await app.dispatch('projectApply', addMotionNode.apply);

      for (const wireAction of [
        { op: 'connect', fromNode: 'ep-script', fromPort: 'specs', toNode: 'motion-gen', toPort: 'spec' },
        { op: 'connect', fromNode: 'style-main', fromPort: 'style', toNode: 'motion-gen', toPort: 'style' },
        { op: 'connect', fromNode: 'gen-visual', fromPort: 'visual', toNode: 'motion-gen', toPort: 'refVisual' },
        { op: 'connect', fromNode: 'motion-gen', fromPort: 'visual', toNode: 'compose-body', toPort: 'visual' },
      ]) {
        const p = (await app.dispatch('flowPlan', { flowPath, action: wireAction, inline: true })) as any;
        await app.dispatch('projectApply', p.apply);
      }

      const rawI2v = {
        '10': {
          class_type: 'LoadImage',
          inputs: { image: 'init.png' },
        },
        '11': {
          class_type: 'WanImageToVideo',
          inputs: {
            start_image: ['10', 0],
            width: 1280,
            height: 720,
            length: 49,
          },
        },
        '6': {
          class_type: 'CLIPTextEncode',
          inputs: { text: 'motion prompt' },
        },
        '3': {
          class_type: 'KSampler',
          inputs: {
            seed: 1,
            positive: ['6', 0],
            latent_image: ['11', 0],
          },
        },
        '9': {
          class_type: 'SaveVideo',
          inputs: { filename_prefix: 'vid_out', images: ['3', 0] },
        },
      };
      const importVidPlan = (await app.dispatch('workflowPlan', {
        action: {
          op: 'importJson',
          id: 'shot-i2v',
          name: 'Shot I2V Recipe',
          modality: 'video',
          workflowJson: rawI2v,
          bindToNode: { flowPath, nodeId: 'motion-gen' },
        },
        inline: true,
      })) as any;
      await app.dispatch('projectApply', importVidPlan.apply);

      uploadedNames.length = 0;
      submittedPrompts.length = 0;
      const runVid = (await app.dispatch('workflowRun', {
        flowPath,
        nodeId: 'motion-gen',
        itemId: 's01',
      })) as any;
      expect(runVid.status).toBe('completed');
      expect(uploadedNames.length).toBeGreaterThanOrEqual(1);
      // Verify LoadImage received the uploaded baked PNG from `gen-visual`!
      expect(submittedPrompts[0]['10'].inputs.image).toBe(uploadedNames[0]);
      // Verify 4n+1 latent frames alignment
      expect((submittedPrompts[0]['11'].inputs.length - 1) % 4).toBe(0);

      const acceptVidPlan = (await app.dispatch('workflowAccept', {
        takeId: runVid.takes[0].takeId,
        flowPath,
        nodeId: 'motion-gen',
        inline: true,
      })) as any;
      await app.dispatch('projectApply', acceptVidPlan.apply);

      // 5. Batch TTS execution (`allUnbaked: true`) on `gen-voice` (`http-local` CosyVoice)
      ttsBodies.length = 0;
      const runBatchTts = (await app.dispatch('workflowRun', {
        flowPath,
        nodeId: 'gen-voice',
        allUnbaked: true,
      })) as any;
      expect(runBatchTts.status).toBe('completed');
      expect(runBatchTts.takes).toHaveLength(2);
      expect(ttsBodies).toHaveLength(2);
      expect(ttsBodies.map((b) => b.text)).toEqual([
        '欢迎回到本期视频，今天我们用统一风格快速拆解核心主题。',
        '只要锁定画风、音色与字幕包装，每一期只需要替换左边的分镜文案。',
      ]);

      // Measure `s01` shot duration BEFORE accepting 4.2s TTS audio
      const outlineBeforeTts = (await app.dispatch('flowOutline', { flowPath })) as any;
      const composeBefore = outlineBeforeTts.items.find((it: any) => it.id === 'compose-body');
      const s01BeforeSpan = composeBefore.itemSpans.find((sp: any) => sp.itemId === 's01');
      const beforeFrames = s01BeforeSpan.endFrame - s01BeforeSpan.startFrame;

      // Accept s01 TTS take (4.2s WAV + padStart 0.1 + padEnd 0.22 = 4.52s => ~136 frames @ 30fps!)
      const acceptTtsPlan = (await app.dispatch('workflowAccept', {
        takeId: runBatchTts.takes[0].takeId,
        flowPath,
        nodeId: 'gen-voice',
        inline: true,
      })) as any;
      await app.dispatch('projectApply', acceptTtsPlan.apply);

      const outlineAfterTts = (await app.dispatch('flowOutline', { flowPath })) as any;
      const composeAfter = outlineAfterTts.items.find((it: any) => it.id === 'compose-body');
      const s01AfterSpan = composeAfter.itemSpans.find((sp: any) => sp.itemId === 's01');
      const afterFrames = s01AfterSpan.endFrame - s01AfterSpan.startFrame;
      expect(afterFrames).not.toBe(beforeFrames);
      expect(afterFrames).toBe(136);

      // 6. Agent-Inbox delegation on item `s02` (zero GPU / zero cloud API keys) + external sourceFile accept + 1-step undo
      const bindInboxPlan = (await app.dispatch('workflowPlan', {
        action: {
          op: 'create',
          id: 'kf-inbox',
          template: 'inbox-gen',
          modality: 'image',
          bindToNode: { flowPath, nodeId: 'gen-visual' },
        },
        inline: true,
      })) as any;
      await app.dispatch('projectApply', bindInboxPlan.apply);

      const runInbox = (await app.dispatch('workflowRun', {
        flowPath,
        nodeId: 'gen-visual',
        itemId: 's02',
      })) as any;
      expect(runInbox.status).toBe('queued-inbox');
      expect(runInbox.inboxRequestId).toBeTruthy();

      const ticket = (await app.dispatch('inboxGet', { id: runInbox.inboxRequestId })) as any;
      expect(ticket.request.context.flowNode.nodeId).toBe('gen-visual');
      expect(ticket.request.context.flowNode.itemId).toBe('s02');
      expect(ticket.request.text).toContain('technical diagram');

      // External agent drops a PNG file and calls workflowAccept with `itemId: 's02'`
      await mkdir(path.join(root, '.vmotion/agent-drop'), { recursive: true });
      await writeFile(path.join(root, '.vmotion/agent-drop/s02.png'), generatedPngBytes);
      const revBeforeExternalAccept = app.service.snapshot.revision;

      const extAcceptPlan = (await app.dispatch('workflowAccept', {
        sourceFile: '.vmotion/agent-drop/s02.png',
        modality: 'image',
        flowPath,
        nodeId: 'gen-visual',
        itemId: 's02',
        inline: true,
      })) as any;
      await app.dispatch('projectApply', extAcceptPlan.apply);

      // Changing `gen-visual`'s recipe invalidates `s01`'s old `itemHash` (`bakedCount` -> 0), then accepting `s02` bakes `s02` (`bakedCount` -> 1)
      const outlineAfterS02 = (await app.dispatch('flowOutline', { flowPath })) as any;
      const summaryAfterS02 = outlineAfterS02.items.find((it: any) => it.id === 'gen-visual').bakeSummary;
      expect(summaryAfterS02.bakedCount).toBe(1);
      expect(summaryAfterS02.unbakedItemIds).toEqual(['s01']);

      // 1-step Undo cleanly reverts s02 bake & asset addition
      await app.dispatch('undo', {});
      expect(app.service.snapshot.revision).toBe(revBeforeExternalAccept);
      const outlineUndone = (await app.dispatch('flowOutline', { flowPath })) as any;
      expect(
        outlineUndone.items.find((it: any) => it.id === 'gen-visual').bakeSummary.bakedCount,
      ).toBe(0);
    } finally {
      await app.close();
      await rm(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
    }
  });
});

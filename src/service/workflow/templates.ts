import {
  generativeWorkflowSchema,
  VMOTION_BRIDGE_SPECS,
  type GenerativeWorkflow,
  type WorkflowModality,
} from '../../core/workflow-schema.js';
import { autoLayoutWorkflowNodes } from '../../core/workflow-convert.js';

export function buildStarterWorkflow(
  template:
    | 'empty'
    | 'comfy-txt2img'
    | 'comfy-inpaint-canvas'
    | 'comfy-i2v-4n1'
    | 'local-tts'
    | 'inbox-gen',
  id: string,
  name: string,
  modality?: WorkflowModality,
): GenerativeWorkflow {
  if (template === 'local-tts') {
    return generativeWorkflowSchema.parse({
      kind: 'generative-workflow',
      version: 1,
      id,
      name,
      modality: 'tts',
      provider: 'http-local',
      pinnedInputs: {
        preset: {
          nodeId: 'tts_model',
          inputName: 'preset',
          label: '本地 TTS 引擎',
          type: 'combo',
          options: ['cosyvoice', 'gpt-sovits', 'indextts', 'fish-speech', 'custom'],
          default: 'cosyvoice',
        },
        voice: {
          nodeId: 'tts_model',
          inputName: 'voice',
          label: '音色 / 说话人',
          type: 'string',
          default: 'narrator',
        },
        speed: {
          nodeId: 'tts_model',
          inputName: 'speed',
          label: '语速倍率',
          type: 'number',
          min: 0.4,
          max: 2.5,
          default: 1.0,
        },
      },
      nodes: autoLayoutWorkflowNodes({
        script_in: {
          classType: 'vmotion.ScriptText',
          title: '胶囊台词输入',
          bypass: false,
          mute: false,
          inputs: { source: 'voice', fallbackText: '' },
        },
        tts_model: {
          classType: 'http.LocalModel',
          title: '本地语音合成 (HTTP)',
          bypass: false,
          mute: false,
          inputs: {
            preset: 'cosyvoice',
            endpoint: '',
            text: { $link: ['script_in', 0] },
            voice: 'narrator',
            speed: 1.0,
          },
        },
        speech_out: {
          classType: 'vmotion.SpeechOut',
          title: '烘焙配音与字幕输出',
          bypass: false,
          mute: false,
          inputs: { audio: { $link: ['tts_model', 0] }, alignCues: true },
        },
      }),
      portSignatures: {
        'vmotion.ScriptText': VMOTION_BRIDGE_SPECS['vmotion.ScriptText'],
        'http.LocalModel': VMOTION_BRIDGE_SPECS['http.LocalModel'],
        'vmotion.SpeechOut': VMOTION_BRIDGE_SPECS['vmotion.SpeechOut'],
      },
    });
  }

  if (template === 'inbox-gen') {
    const mod = modality ?? 'image';
    return generativeWorkflowSchema.parse({
      kind: 'generative-workflow',
      version: 1,
      id,
      name,
      modality: mod,
      provider: 'agent-inbox',
      pinnedInputs: {
        prompt: {
          nodeId: 'agent_gen',
          inputName: 'prompt',
          label: '生成提示词',
          type: 'string',
          default: '',
        },
      },
      nodes: autoLayoutWorkflowNodes({
        canvas_ref: {
          classType: 'vmotion.CanvasFrame',
          title: '当前画布参考帧',
          bypass: false,
          mute: false,
          inputs: { sceneId: '', localSeconds: 0 },
        },
        agent_gen: {
          classType: 'inbox.AgentGen',
          title: '外部 Agent 委托生成',
          bypass: false,
          mute: false,
          inputs: {
            prompt: '',
            modality: mod,
            referenceImage: { $link: ['canvas_ref', 0] },
          },
        },
      }),
      portSignatures: {
        'vmotion.CanvasFrame': VMOTION_BRIDGE_SPECS['vmotion.CanvasFrame'],
        'inbox.AgentGen': VMOTION_BRIDGE_SPECS['inbox.AgentGen'],
      },
    });
  }

  if (template === 'comfy-inpaint-canvas') {
    return generativeWorkflowSchema.parse({
      kind: 'generative-workflow',
      version: 1,
      id,
      name,
      modality: 'image',
      provider: 'comfyui',
      pinnedInputs: {
        prompt: {
          nodeId: 'pos_prompt',
          inputName: 'text',
          label: '局部重绘提示词',
          type: 'string',
          default: 'clean cinematic studio background, high detail',
        },
        denoise: {
          nodeId: 'sampler',
          inputName: 'denoise',
          label: '重绘幅度 (Denoise)',
          type: 'number',
          min: 0,
          max: 1,
          default: 0.75,
        },
        seed: {
          nodeId: 'sampler',
          inputName: 'seed',
          label: '随机种子 (Seed)',
          type: 'seed',
          default: 42,
        },
      },
      nodes: autoLayoutWorkflowNodes({
        ckpt: {
          classType: 'CheckpointLoaderSimple',
          title: '加载大模型',
          bypass: false,
          mute: false,
          inputs: { ckpt_name: 'v1-5-pruned-emaonly.safetensors' },
        },
        canvas_frame: {
          classType: 'vmotion.CanvasFrame',
          title: '画布当前帧',
          bypass: false,
          mute: false,
          inputs: { sceneId: '', localSeconds: 0 },
        },
        inpaint_mask: {
          classType: 'vmotion.InpaintMask',
          title: '画布涂抹遮罩',
          bypass: false,
          mute: false,
          inputs: { inboxRequestId: '', invert: false },
        },
        encode_inpaint: {
          classType: 'VAEEncodeForInpaint',
          title: '遮罩潜空间编码',
          bypass: false,
          mute: false,
          inputs: {
            pixels: { $link: ['canvas_frame', 0] },
            vae: { $link: ['ckpt', 2] },
            mask: { $link: ['inpaint_mask', 0] },
            grow_mask_by: 6,
          },
        },
        pos_prompt: {
          classType: 'CLIPTextEncode',
          title: '正向提示词',
          bypass: false,
          mute: false,
          inputs: {
            text: 'clean cinematic studio background, high detail',
            clip: { $link: ['ckpt', 1] },
          },
        },
        neg_prompt: {
          classType: 'CLIPTextEncode',
          title: '反向提示词',
          bypass: false,
          mute: false,
          inputs: { text: 'blurry, artifacts, watermark', clip: { $link: ['ckpt', 1] } },
        },
        sampler: {
          classType: 'KSampler',
          title: '采样器',
          bypass: false,
          mute: false,
          inputs: {
            model: { $link: ['ckpt', 0] },
            positive: { $link: ['pos_prompt', 0] },
            negative: { $link: ['neg_prompt', 0] },
            latent_image: { $link: ['encode_inpaint', 0] },
            seed: 42,
            steps: 20,
            cfg: 7.0,
            sampler_name: 'euler',
            scheduler: 'normal',
            denoise: 0.75,
          },
        },
        decode: {
          classType: 'VAEDecode',
          title: 'VAE 解码',
          bypass: false,
          mute: false,
          inputs: { samples: { $link: ['sampler', 0] }, vae: { $link: ['ckpt', 2] } },
        },
        img_out: {
          classType: 'vmotion.ImageOut',
          title: '烘焙图片输出',
          bypass: false,
          mute: false,
          inputs: { images: { $link: ['decode', 0] }, prefix: 'vmotion_inpaint' },
        },
      }),
      portSignatures: {
        'vmotion.CanvasFrame': VMOTION_BRIDGE_SPECS['vmotion.CanvasFrame'],
        'vmotion.InpaintMask': VMOTION_BRIDGE_SPECS['vmotion.InpaintMask'],
        'vmotion.ImageOut': VMOTION_BRIDGE_SPECS['vmotion.ImageOut'],
      },
    });
  }

  if (template === 'comfy-i2v-4n1') {
    return generativeWorkflowSchema.parse({
      kind: 'generative-workflow',
      version: 1,
      id,
      name,
      modality: 'video',
      provider: 'comfyui',
      pinnedInputs: {
        prompt: {
          nodeId: 'pos_prompt',
          inputName: 'text',
          label: '运动与镜头提示词',
          type: 'string',
          default: 'smooth cinematic camera push-in, subtle lighting motion',
        },
        seed: {
          nodeId: 'sampler',
          inputName: 'seed',
          label: '随机种子 (Seed)',
          type: 'seed',
          default: 1024,
        },
      },
      nodes: autoLayoutWorkflowNodes({
        shot_ctx: {
          classType: 'vmotion.ShotContext',
          title: '镜头上下文 (4n+1 帧长)',
          bypass: false,
          mute: false,
          inputs: { nodeId: '' },
        },
        canvas_first: {
          classType: 'vmotion.CanvasFrame',
          title: '首帧参考画面',
          bypass: false,
          mute: false,
          inputs: { sceneId: '', localSeconds: 0 },
        },
        ckpt: {
          classType: 'CheckpointLoaderSimple',
          title: '视频模型加载',
          bypass: false,
          mute: false,
          inputs: { ckpt_name: 'wan2.1_i2v_480p.safetensors' },
        },
        pos_prompt: {
          classType: 'CLIPTextEncode',
          title: '正向运动描述',
          bypass: false,
          mute: false,
          inputs: {
            text: 'smooth cinematic camera push-in, subtle lighting motion',
            clip: { $link: ['ckpt', 1] },
          },
        },
        neg_prompt: {
          classType: 'CLIPTextEncode',
          title: '反向提示词',
          bypass: false,
          mute: false,
          inputs: { text: 'flicker, warping, low quality', clip: { $link: ['ckpt', 1] } },
        },
        i2v_latent: {
          classType: 'WanImageToVideo',
          title: '图生视频潜空间 (4n+1)',
          bypass: false,
          mute: false,
          inputs: {
            positive: { $link: ['pos_prompt', 0] },
            negative: { $link: ['neg_prompt', 0] },
            vae: { $link: ['ckpt', 2] },
            start_image: { $link: ['canvas_first', 0] },
            width: { $link: ['shot_ctx', 4] },
            height: { $link: ['shot_ctx', 5] },
            length: { $link: ['shot_ctx', 2] },
            batch_size: 1,
          },
        },
        sampler: {
          classType: 'KSampler',
          title: '视频采样器',
          bypass: false,
          mute: false,
          inputs: {
            model: { $link: ['ckpt', 0] },
            positive: { $link: ['i2v_latent', 0] },
            negative: { $link: ['i2v_latent', 1] },
            latent_image: { $link: ['i2v_latent', 2] },
            seed: 1024,
            steps: 20,
            cfg: 6.0,
            sampler_name: 'uni_pc',
            scheduler: 'simple',
            denoise: 1.0,
          },
        },
        decode: {
          classType: 'VAEDecode',
          title: 'VAE 解码帧序列',
          bypass: false,
          mute: false,
          inputs: { samples: { $link: ['sampler', 0] }, vae: { $link: ['ckpt', 2] } },
        },
        vid_out: {
          classType: 'vmotion.VideoOut',
          title: '烘焙视频输出',
          bypass: false,
          mute: false,
          inputs: { images: { $link: ['decode', 0] }, fps: 24 },
        },
      }),
      portSignatures: {
        'vmotion.ShotContext': VMOTION_BRIDGE_SPECS['vmotion.ShotContext'],
        'vmotion.CanvasFrame': VMOTION_BRIDGE_SPECS['vmotion.CanvasFrame'],
        'vmotion.VideoOut': VMOTION_BRIDGE_SPECS['vmotion.VideoOut'],
      },
    });
  }

  if (template === 'comfy-txt2img') {
    return generativeWorkflowSchema.parse({
      kind: 'generative-workflow',
      version: 1,
      id,
      name,
      modality: 'image',
      provider: 'comfyui',
      pinnedInputs: {
        prompt: {
          nodeId: 'pos_prompt',
          inputName: 'text',
          label: '画面提示词 (Prompt)',
          type: 'string',
          default: 'cinematic keyframe illustration, dramatic rim lighting',
        },
        negativePrompt: {
          nodeId: 'neg_prompt',
          inputName: 'text',
          label: '反向提示词 (Negative)',
          type: 'string',
          default: 'blurry, deformed, watermark, text',
        },
        seed: {
          nodeId: 'sampler',
          inputName: 'seed',
          label: '随机种子 (Seed)',
          type: 'seed',
          default: 42,
        },
        steps: {
          nodeId: 'sampler',
          inputName: 'steps',
          label: '采样步数 (Steps)',
          type: 'number',
          min: 1,
          max: 100,
          default: 20,
        },
      },
      nodes: autoLayoutWorkflowNodes({
        proj_spec: {
          classType: 'vmotion.ProjectSpec',
          title: '工程画幅规格',
          bypass: false,
          mute: false,
          inputs: {},
        },
        ckpt: {
          classType: 'CheckpointLoaderSimple',
          title: '加载大模型',
          bypass: false,
          mute: false,
          inputs: { ckpt_name: 'v1-5-pruned-emaonly.safetensors' },
        },
        empty_latent: {
          classType: 'EmptyLatentImage',
          title: '潜空间画幅',
          bypass: false,
          mute: false,
          inputs: {
            width: { $link: ['proj_spec', 0] },
            height: { $link: ['proj_spec', 1] },
            batch_size: 1,
          },
        },
        pos_prompt: {
          classType: 'CLIPTextEncode',
          title: '正向提示词',
          bypass: false,
          mute: false,
          inputs: {
            text: 'cinematic keyframe illustration, dramatic rim lighting',
            clip: { $link: ['ckpt', 1] },
          },
        },
        neg_prompt: {
          classType: 'CLIPTextEncode',
          title: '反向提示词',
          bypass: false,
          mute: false,
          inputs: { text: 'blurry, deformed, watermark, text', clip: { $link: ['ckpt', 1] } },
        },
        sampler: {
          classType: 'KSampler',
          title: '采样器',
          bypass: false,
          mute: false,
          inputs: {
            model: { $link: ['ckpt', 0] },
            positive: { $link: ['pos_prompt', 0] },
            negative: { $link: ['neg_prompt', 0] },
            latent_image: { $link: ['empty_latent', 0] },
            seed: 42,
            steps: 20,
            cfg: 7.5,
            sampler_name: 'euler',
            scheduler: 'normal',
            denoise: 1.0,
          },
        },
        decode: {
          classType: 'VAEDecode',
          title: 'VAE 解码',
          bypass: false,
          mute: false,
          inputs: { samples: { $link: ['sampler', 0] }, vae: { $link: ['ckpt', 2] } },
        },
        img_out: {
          classType: 'vmotion.ImageOut',
          title: '烘焙图片输出',
          bypass: false,
          mute: false,
          inputs: { images: { $link: ['decode', 0] }, prefix: 'vmotion_shot' },
        },
      }),
      portSignatures: {
        'vmotion.ProjectSpec': VMOTION_BRIDGE_SPECS['vmotion.ProjectSpec'],
        'vmotion.ImageOut': VMOTION_BRIDGE_SPECS['vmotion.ImageOut'],
      },
    });
  }

  return generativeWorkflowSchema.parse({
    kind: 'generative-workflow',
    version: 1,
    id,
    name,
    modality: modality ?? 'image',
    provider: 'comfyui',
    pinnedInputs: {},
    nodes: {},
    portSignatures: {},
  });
}

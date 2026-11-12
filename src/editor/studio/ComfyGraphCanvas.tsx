import React, { useCallback, useEffect, useMemo, useState } from 'react';
import type { StudioContext } from './types.js';
import { CandidateActions, NumberControl, SelectControl } from './Controls.js';
import type { FlowNode, PipelineSlotMap } from '../../core/flow-schema.js';
import {
  isWorkflowLink,
  VMOTION_BRIDGE_SPECS,
  type GenerativeWorkflow,
  type WorkflowGraphNode,
  type WorkflowModality,
  type WorkflowNodeSignature,
  type WorkflowPortSpec,
} from '../../core/workflow-schema.js';
import {
  inferRecipeSlotMap,
  inspectRecipeDependencies,
  remapRecipeModels,
} from '../../core/recipe-slots.js';

/** Maps ComfyUI / Vmotion port types exclusively to `--vm-*` design system colour variables. */
export function socketColorVar(portType: string): string {
  const upper = portType.toUpperCase();
  if (upper === 'MODEL') return 'var(--vm-purple)';
  if (upper === 'CLIP' || upper === 'CONDITIONING') return 'var(--vm-gold)';
  if (upper === 'VAE') return 'var(--vm-danger)';
  if (upper === 'LATENT') return 'var(--vm-coral)';
  if (upper === 'IMAGE') return 'var(--vm-ai)';
  if (upper === 'MASK') return 'var(--vm-text-1)';
  if (upper === 'AUDIO') return 'var(--vm-success)';
  if (upper === 'INT' || upper === 'FLOAT') return 'var(--vm-orange)';
  return 'var(--vm-text-3)';
}

/** Computes a smooth horizontal cubic Bezier SVG path between output socket `(x1,y1)` and input `(x2,y2)`. */
export function computeWireBezierPath(x1: number, y1: number, x2: number, y2: number): string {
  const dx = Math.max(48, Math.abs(x2 - x1) * 0.48);
  return `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
}

/** Synthesizes effective input/output socket definitions for a node even when ComfyUI is offline. */
export function buildPortMapForNode(
  node: WorkflowGraphNode,
  allNodes: Record<string, WorkflowGraphNode>,
  nodeId: string,
  signatures: Record<string, WorkflowNodeSignature>,
): {
  inputs: WorkflowPortSpec[];
  outputs: Array<{ name: string; type: string }>;
} {
  const sig = signatures[node.classType] ?? VMOTION_BRIDGE_SPECS[node.classType];
  const inputsByName = new Map<string, WorkflowPortSpec>();

  for (const p of sig?.inputs ?? []) {
    inputsByName.set(p.name, p);
  }
  for (const [inName, val] of Object.entries(node.inputs)) {
    if (!inputsByName.has(inName)) {
      inputsByName.set(inName, {
        name: inName,
        type: isWorkflowLink(val)
          ? 'ANY'
          : typeof val === 'number'
            ? Number.isInteger(val)
              ? 'INT'
              : 'FLOAT'
            : typeof val === 'boolean'
              ? 'BOOLEAN'
              : 'STRING',
        optional: false,
      });
    }
  }

  let outputs = (sig?.outputs ?? []).map((o) => ({ name: o.name, type: o.type }));
  let maxOutSlot = outputs.length - 1;
  for (const other of Object.values(allNodes)) {
    for (const v of Object.values(other.inputs)) {
      if (isWorkflowLink(v) && v.$link[0] === nodeId) {
        maxOutSlot = Math.max(maxOutSlot, v.$link[1]);
      }
    }
  }
  if (maxOutSlot >= outputs.length) {
    outputs = [
      ...outputs,
      ...Array.from({ length: maxOutSlot + 1 - outputs.length }, (_, idx) => ({
        name: `out_${outputs.length + idx}`,
        type: 'ANY',
      })),
    ];
  }

  return { inputs: [...inputsByName.values()], outputs };
}

interface StagedTakeSummary {
  takeId: string;
  scope: string;
  modality: WorkflowModality;
  provider: string;
  workflowPath?: string;
  nodeId?: string;
  itemId?: string;
  seed?: number;
  file: string;
  ext: string;
  bytes: number;
  width?: number;
  height?: number;
  durationSeconds?: number;
  cuesCount?: number;
  createdAt: string;
}

interface ActiveRunSummary {
  runId: string;
  provider: string;
  workflowId: string;
  scope: string;
  status: string;
  currentNode?: string;
  step?: number;
  maxSteps?: number;
}

export interface ComfyGraphCanvasProps {
  context: StudioContext;
  initialWorkflowPath?: string;
  flowPath?: string;
  flowNodeId?: string;
  flowItemId?: string;
  slot?: 'visual' | 'voice';
  onBack?: () => void;
  onAccepted?: () => void;
}

const SEMANTIC_SLOT_DEFS: Array<{
  key: keyof PipelineSlotMap;
  label: string;
  hint: string;
  preferredTypes: Array<'string' | 'number' | 'boolean' | 'image' | 'audio'>;
}> = [
  {
    key: 'prompt',
    label: '正向提示词 / 台词 (prompt)',
    hint: '接收风格卡前后缀拼接后的提示词或配音文本',
    preferredTypes: ['string'],
  },
  {
    key: 'negativePrompt',
    label: '反向提示词 (negativePrompt)',
    hint: '接收风格卡全局禁止词',
    preferredTypes: ['string'],
  },
  {
    key: 'refImage',
    label: '主参考画面 / 首帧 (refImage)',
    hint: '生视频 I2V 接收上游生图节点或参考图文件名',
    preferredTypes: ['image', 'string'],
  },
  {
    key: 'styleRefImage',
    label: '风格参考图 (styleRefImage)',
    hint: '接收锁定风格卡中的 IPAdapter/垫图参考资产',
    preferredTypes: ['image', 'string'],
  },
  {
    key: 'voiceRefAudio',
    label: '音色参考音频 (voiceRefAudio)',
    hint: '零样本克隆接收锁定音色卡的干声样本',
    preferredTypes: ['audio', 'string'],
  },
  {
    key: 'seed',
    label: '随机种子 (seed)',
    hint: '接收风格卡基准种子 + 镜号偏移',
    preferredTypes: ['number'],
  },
  {
    key: 'width',
    label: '画幅宽度 (width)',
    hint: '自动同步工程或风格卡画幅宽 (8px 对齐)',
    preferredTypes: ['number'],
  },
  {
    key: 'height',
    label: '画幅高度 (height)',
    hint: '自动同步工程或风格卡画幅高 (8px 对齐)',
    preferredTypes: ['number'],
  },
  {
    key: 'frames',
    label: '视频帧数 4n+1 (frames)',
    hint: '生视频按镜头秒数自动换算 4n+1 潜空间帧数',
    preferredTypes: ['number'],
  },
];

function encodeSlotTarget(target: { nodeId: string; inputName: string } | undefined): string {
  return target ? `${target.nodeId}::${target.inputName}` : '';
}

function decodeSlotTarget(raw: string): { nodeId: string; inputName: string } | undefined {
  if (!raw) return undefined;
  const sep = raw.indexOf('::');
  if (sep <= 0) return undefined;
  return { nodeId: raw.slice(0, sep), inputName: raw.slice(sep + 2) };
}

export function ComfyGraphCanvas({
  context,
  initialWorkflowPath,
  flowPath,
  flowNodeId,
  flowItemId,
  slot = 'visual',
  onBack,
  onAccepted,
}: ComfyGraphCanvasProps) {
  const workflowFiles = useMemo(
    () =>
      Object.keys(context.snapshot.files)
        .filter((f) => f.endsWith('.workflow.json'))
        .sort(),
    [context.snapshot.files],
  );

  const [workflowPath, setWorkflowPath] = useState<string>(
    () => initialWorkflowPath ?? workflowFiles[0] ?? '',
  );
  const [draft, setDraft] = useState<GenerativeWorkflow | null>(null);
  const [slotMap, setSlotMap] = useState<PipelineSlotMap>({});
  const [pasteDrawerOpen, setPasteDrawerOpen] = useState(false);
  const [pasteJsonText, setPasteJsonText] = useState('');
  const [providerDrawerOpen, setProviderDrawerOpen] = useState(false);
  const [comfyBaseUrl, setComfyBaseUrl] = useState('http://127.0.0.1:8188');
  const [ttsEndpoint, setTtsEndpoint] = useState('http://127.0.0.1:9880/tts');
  const [probeSummary, setProbeSummary] = useState('');

  const [takesCount, setTakesCount] = useState(1);
  const [seedOverride, setSeedOverride] = useState('');
  const [fitPolicy, setFitPolicy] = useState<'trim' | 'fit-speed' | 'extend-shot'>('trim');
  const [stagedTakes, setStagedTakes] = useState<StagedTakeSummary[]>([]);
  const [activeRuns, setActiveRuns] = useState<ActiveRunSummary[]>([]);
  const [runningNow, setRunningNow] = useState(false);
  const [busyMsg, setBusyMsg] = useState('');
  const [errorMsg, setErrorMsg] = useState('');

  // Load workflow JSON and any existing slotMap on the target flow node
  useEffect(() => {
    if (!workflowPath) {
      setDraft(null);
      setSlotMap({});
      return;
    }
    const text = context.snapshot.files[workflowPath];
    if (!text) {
      setDraft(null);
      return;
    }
    try {
      const parsed = JSON.parse(text) as GenerativeWorkflow;
      if (parsed?.kind === 'generative-workflow') {
        const cloned = structuredClone(parsed);
        setDraft(cloned);
        setSlotMap(inferRecipeSlotMap(cloned));
      }
    } catch (e) {
      setErrorMsg(`解析配方失败: ${(e as Error).message}`);
    }
  }, [workflowPath, context.snapshot.files]);

  useEffect(() => {
    if (!flowPath || !flowNodeId) return;
    let cancelled = false;
    void (async () => {
      try {
        const focused = (await context.run('flowFocus', {
          flowPath,
          nodeId: flowNodeId,
          neighbors: 0,
        })) as { node?: FlowNode };
        if (cancelled || !focused?.node) return;
        const n = focused.node;
        if (
          (n.type === 'gen-image' || n.type === 'gen-video' || n.type === 'gen-tts') &&
          n.engine.workflow === workflowPath &&
          Object.keys(n.engine.slotMap).length > 0
        ) {
          setSlotMap((prev) => ({ ...prev, ...n.engine.slotMap }));
        }
      } catch {}
    })();
    return () => {
      cancelled = true;
    };
  }, [flowPath, flowNodeId, workflowPath, context]);

  const deps = useMemo(() => (draft ? inspectRecipeDependencies(draft) : null), [draft]);

  const refreshTakes = useCallback(async () => {
    try {
      const scope = flowNodeId ?? draft?.id;
      const res = await context.run('workflowTakes', {
        action: 'list',
        ...(scope ? { scope } : {}),
        limit: 16,
      });
      setStagedTakes((res.takes ?? []) as StagedTakeSummary[]);
      setActiveRuns((res.activeRuns ?? []) as ActiveRunSummary[]);
    } catch {}
  }, [context, flowNodeId, draft?.id]);

  useEffect(() => {
    void refreshTakes();
  }, [refreshTakes, context.snapshot.revision]);

  useEffect(() => {
    if (!runningNow && activeRuns.length === 0) return;
    const timer = window.setInterval(() => {
      void refreshTakes();
    }, 900);
    return () => window.clearInterval(timer);
  }, [runningNow, activeRuns.length, refreshTakes]);

  const applyPlanDirect = async (label: string, req: Record<string, unknown>) => {
    setBusyMsg(label);
    setErrorMsg('');
    try {
      const plan = await context.run('workflowPlan', req);
      await context.run('projectApply', plan.apply);
      if (plan.workflowPath) setWorkflowPath(plan.workflowPath);
      return plan;
    } catch (e) {
      setErrorMsg((e as Error).message);
      return null;
    } finally {
      setBusyMsg('');
    }
  };

  const handleCreateTemplate = async (
    template: 'comfy-txt2img' | 'comfy-i2v-4n1' | 'comfy-inpaint-canvas' | 'local-tts' | 'inbox-gen',
  ) => {
    const baseId = (flowNodeId ?? template)
      .toLowerCase()
      .replace(/[^a-z0-9_-]/g, '-')
      .replace(/^-+/, 'wf-');
    const id = `${baseId}-${template.replace(/^comfy-/, '')}`.slice(0, 64);
    await applyPlanDirect('正在创建生成配方…', {
      action: {
        op: 'create',
        id,
        name: `${flowNodeId ? `${flowNodeId} · ` : ''}${template}`,
        template,
        ...(flowPath && flowNodeId ? { bindToNode: { flowPath, nodeId: flowNodeId } } : {}),
      },
    });
  };

  const handleImportFile = async (file: File) => {
    setBusyMsg(`正在导入 ${file.name}…`);
    setErrorMsg('');
    try {
      const stem = file.name
        .replace(/\.(workflow\.json|json|png)$/i, '')
        .toLowerCase()
        .replace(/[^a-z0-9_-]/g, '-')
        .replace(/^-+/, 'wf-')
        .slice(0, 64);
      const bindToNode =
        flowPath && flowNodeId ? { flowPath, nodeId: flowNodeId } : undefined;

      if (file.name.toLowerCase().endsWith('.png')) {
        const buf = new Uint8Array(await file.arrayBuffer());
        let bin = '';
        for (let i = 0; i < buf.length; i += 0x8000) {
          bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
        }
        const plan = await context.run('workflowPlan', {
          action: {
            op: 'importPng',
            id: stem || 'comfy-png',
            name: file.name,
            pngBase64: btoa(bin),
            ...(bindToNode ? { bindToNode } : {}),
          },
        });
        await context.run('projectApply', plan.apply);
        setWorkflowPath(plan.workflowPath);
      } else {
        const rawJson = JSON.parse(await file.text()) as Record<string, unknown>;
        const plan = await context.run('workflowPlan', {
          action: {
            op: 'importJson',
            id: stem || 'comfy-json',
            name: file.name,
            workflowJson: rawJson,
            ...(bindToNode ? { bindToNode } : {}),
          },
        });
        await context.run('projectApply', plan.apply);
        setWorkflowPath(plan.workflowPath);
      }
    } catch (e) {
      setErrorMsg((e as Error).message);
    } finally {
      setBusyMsg('');
    }
  };

  const handleImportPastedJson = async () => {
    if (!pasteJsonText.trim()) return;
    try {
      const rawJson = JSON.parse(pasteJsonText) as Record<string, unknown>;
      const plan = await applyPlanDirect('正在导入粘贴的 JSON 配方…', {
        action: {
          op: 'importJson',
          id: `${flowNodeId ?? 'recipe'}-custom`.replace(/[^a-zA-Z0-9_-]/g, '-').slice(0, 64),
          name: `${flowNodeId ?? '自定义'} ComfyUI 配方`,
          workflowJson: rawJson,
          ...(flowPath && flowNodeId ? { bindToNode: { flowPath, nodeId: flowNodeId } } : {}),
        },
      });
      if (plan) {
        setPasteJsonText('');
        setPasteDrawerOpen(false);
      }
    } catch (e) {
      setErrorMsg(`JSON 格式错误: ${(e as Error).message}`);
    }
  };

  const handleBindRecipeToNode = async () => {
    if (!flowPath || !flowNodeId || !workflowPath || !draft) return;
    await applyPlanDirect('正在绑定配方与语义槽位…', {
      workflowPath,
      action: {
        op: 'bindToFlowNode',
        flowPath,
        nodeId: flowNodeId,
        slot,
        slotMap,
        fitPolicy,
      },
    });
  };

  const handleRunWorkflow = async (allUnbaked = false) => {
    if (!draft) return;
    setRunningNow(true);
    setErrorMsg('');
    try {
      await context.run('workflowRun', {
        ...(workflowPath ? { workflowPath } : {}),
        workflow: draft,
        ...(flowPath ? { flowPath } : {}),
        ...(flowNodeId ? { nodeId: flowNodeId } : {}),
        ...(flowItemId && !allUnbaked ? { itemId: flowItemId } : {}),
        allUnbaked,
        ...(seedOverride.trim() !== '' && Number.isFinite(Number(seedOverride))
          ? { seed: Math.max(0, Math.round(Number(seedOverride))) }
          : {}),
        takes: takesCount,
      });
      await refreshTakes();
    } catch (e) {
      setErrorMsg((e as Error).message);
    } finally {
      setRunningNow(false);
    }
  };

  const handleAcceptTake = async (t: StagedTakeSummary) => {
    setBusyMsg('正在烘焙资产…');
    setErrorMsg('');
    try {
      const plan = await context.run('workflowAccept', {
        takeId: t.takeId,
        ...(flowPath ? { flowPath } : {}),
        ...(flowNodeId ? { nodeId: flowNodeId } : {}),
        ...(t.itemId ?? flowItemId ? { itemId: t.itemId ?? flowItemId } : {}),
        slot,
        fitPolicy,
      });
      await context.run('projectApply', plan.apply);
      await refreshTakes();
      if (onAccepted) onAccepted();
    } catch (e) {
      setErrorMsg((e as Error).message);
    } finally {
      setBusyMsg('');
    }
  };

  const mappedKeysSet = useMemo(() => {
    const s = new Set<string>();
    for (const v of Object.values(slotMap)) {
      if (v) s.add(`${v.nodeId}::${v.inputName}`);
    }
    return s;
  }, [slotMap]);

  const unmappedScalarInputs = useMemo(() => {
    if (!deps) return [];
    return deps.candidateSlots
      .filter(
        (c) =>
          !mappedKeysSet.has(`${c.nodeId}::${c.inputName}`) &&
          c.valueType !== 'image' &&
          c.valueType !== 'audio' &&
          !/\.(safetensors|ckpt|pt|pth|bin|gguf|onnx)$/i.test(String(c.currentValue ?? '')),
      )
      .slice(0, 18);
  }, [deps, mappedKeysSet]);

  return (
    <div
      className="comfy-workbench"
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault();
        const f = e.dataTransfer.files?.[0];
        if (f) void handleImportFile(f);
      }}
    >
      <div className="comfy-topbar">
        {onBack && (
          <button type="button" className="secondary" onClick={onBack}>
            ← 返回全片流水线
          </button>
        )}
        {flowNodeId && (
          <span className="flow-chip mounted">
            目标节点：{flowNodeId}
            {flowItemId ? ` [${flowItemId}]` : ''}
          </span>
        )}
        {workflowFiles.length > 0 && (
          <SelectControl
            label="当前配方"
            value={workflowPath}
            options={workflowFiles.map(
              (f) => [f, f.replace(/^components\/workflows\//, '')] as [string, string],
            )}
            onChange={setWorkflowPath}
          />
        )}
        <div className="comfy-topbar-actions">
          <label className="secondary comfy-upload-btn">
            导入 ComfyUI JSON / PNG
            <input
              type="file"
              accept=".json,.png"
              hidden
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) void handleImportFile(f);
                e.currentTarget.value = '';
              }}
            />
          </label>
          <button
            type="button"
            className="secondary"
            onClick={() => setPasteDrawerOpen((v) => !v)}
          >
            粘贴 API JSON
          </button>
          <button
            type="button"
            className="secondary"
            onClick={async () => {
              const next = !providerDrawerOpen;
              setProviderDrawerOpen(next);
              if (next) {
                try {
                  const p = await context.run('workflowProviders', { action: 'inspect' });
                  if (p?.comfyui?.baseUrl) setComfyBaseUrl(p.comfyui.baseUrl);
                  if (p?.httpLocal?.cosyvoice?.endpoint) {
                    setTtsEndpoint(p.httpLocal.cosyvoice.endpoint);
                  }
                } catch {}
              }
            }}
          >
            本地引擎连接
          </button>
        </div>
      </div>

      {pasteDrawerOpen && (
        <div className="comfy-provider-bar">
          <label className="studio-field" style={{ flex: 1 }}>
            <span>粘贴 ComfyUI Save (API Format) 或 Web 工作流 JSON（自动推断槽位并绑定）</span>
            <textarea
              rows={4}
              placeholder='{"3": {"class_type": "KSampler", "inputs": {...}}}'
              value={pasteJsonText}
              onChange={(e) => setPasteJsonText(e.target.value)}
            />
          </label>
          <button
            type="button"
            className="primary"
            disabled={!pasteJsonText.trim() || Boolean(busyMsg)}
            onClick={() => void handleImportPastedJson()}
          >
            解析并导入配方
          </button>
        </div>
      )}

      {providerDrawerOpen && (
        <div className="comfy-provider-bar">
          <label className="studio-field">
            <span>本地 / 局域网 ComfyUI 地址 (仅存本机 .vmotion，零云端 Key)</span>
            <input value={comfyBaseUrl} onChange={(e) => setComfyBaseUrl(e.target.value)} />
          </label>
          <label className="studio-field">
            <span>本地 HTTP TTS 地址 (CosyVoice / GPT-SoVITS / IndexTTS)</span>
            <input value={ttsEndpoint} onChange={(e) => setTtsEndpoint(e.target.value)} />
          </label>
          <button
            type="button"
            className="primary"
            onClick={async () => {
              setProbeSummary('正在探测…');
              try {
                const res = await context.run('workflowProviders', {
                  action: 'configure',
                  probe: true,
                  comfyui: { baseUrl: comfyBaseUrl.trim() },
                  httpLocal: {
                    cosyvoice: {
                      preset: 'cosyvoice',
                      endpoint: ttsEndpoint.trim(),
                      method: 'POST',
                    },
                  },
                });
                const cOk = res?.comfyui?.probe?.reachable;
                const tOk = res?.httpLocal?.cosyvoice?.probe?.reachable;
                setProbeSummary(
                  `ComfyUI: ${cOk ? '在线' : '离线'} · 本地 TTS: ${tOk ? '在线' : '离线'}`,
                );
              } catch (e) {
                setProbeSummary(`配置失败: ${(e as Error).message}`);
              }
            }}
          >
            保存并探测
          </button>
          {probeSummary && <span className="flow-chip">{probeSummary}</span>}
        </div>
      )}

      {errorMsg && (
        <p className="studio-error" role="alert">
          {errorMsg}
        </p>
      )}

      {!draft ? (
        <div className="comfy-starter-grid">
          <button
            type="button"
            className="flow-empty-card"
            disabled={Boolean(busyMsg)}
            onClick={() => void handleCreateTemplate('comfy-txt2img')}
          >
            <strong>生图标准配方 (ComfyUI 文生图)</strong>
            <p>也可直接把你在 ComfyUI 调好的 .json 或生成的 .png 拖进此面板自动识别槽位。</p>
          </button>
          <button
            type="button"
            className="flow-empty-card"
            disabled={Boolean(busyMsg)}
            onClick={() => void handleCreateTemplate('comfy-i2v-4n1')}
          >
            <strong>生视频标准配方 (4n+1 图生视频 I2V)</strong>
            <p>自动接收上游生图节点的关键帧资产并对齐 4n+1 潜空间帧数。</p>
          </button>
          <button
            type="button"
            className="flow-empty-card"
            disabled={Boolean(busyMsg)}
            onClick={() => void handleCreateTemplate('local-tts')}
          >
            <strong>本地 HTTP 配音配方 (TTS)</strong>
            <p>对接本地 CosyVoice / GPT-SoVITS / IndexTTS，烘焙后自动驱动镜头时长对齐。</p>
          </button>
          <button
            type="button"
            className="flow-empty-card"
            disabled={Boolean(busyMsg)}
            onClick={() => void handleCreateTemplate('inbox-gen')}
          >
            <strong>外部 Agent 生成委托配方</strong>
            <p>无本地显卡或零云端 Key 时，把组合后的风格提示词与参考图一键派发到画布指令队列。</p>
          </button>
        </div>
      ) : (
        <div className="recipe-mapper-body">
          {/* 1. Recipe Summary & Model Dependencies */}
          <section className="studio-card">
            <div className="flow-row-between">
              <div>
                <strong>{draft.name}</strong>{' '}
                <span className="flow-chip">{draft.modality.toUpperCase()}</span>{' '}
                <span className="flow-chip">{draft.provider}</span>{' '}
                <span className="flow-chip">内部 {Object.keys(draft.nodes).length} 个算子已折叠封装</span>
              </div>
              <div className="flow-inline-actions">
                <button
                  type="button"
                  className="secondary"
                  onClick={() => setSlotMap(inferRecipeSlotMap(draft))}
                >
                  ✨ 重新自动识别槽位
                </button>
                {flowPath && flowNodeId && (
                  <button
                    type="button"
                    className="primary"
                    disabled={Boolean(busyMsg)}
                    onClick={() => void handleBindRecipeToNode()}
                  >
                    ✓ 绑定配方与槽位到 {flowNodeId}
                  </button>
                )}
              </div>
            </div>

            {deps && deps.models.length > 0 && (
              <div className="recipe-models-box">
                <span className="studio-muted">
                  检测到的模型权重文件（跨电脑导入模板不匹配时可直接在此替换文件名）：
                </span>
                <div className="recipe-slot-grid">
                  {deps.models.map((m) => (
                    <label key={`${m.nodeId}:${m.inputName}`} className="studio-field">
                      <span>
                        #{m.nodeId} {m.classType} · {m.inputName}
                      </span>
                      <input
                        value={m.filename}
                        onChange={(e) => {
                          const nextVal = e.target.value;
                          setDraft((prev) =>
                            prev ? remapRecipeModels(prev, { [m.filename]: nextVal }).workflow : prev,
                          );
                        }}
                      />
                    </label>
                  ))}
                </div>
              </div>
            )}
          </section>

          {/* 2. Semantic Slot Mapper */}
          <section className="studio-card">
            <h4>全片流水线语义槽位映射 (Slot Map)</h4>
            <p className="studio-muted">
              无需在 Vmotion 里手工连 KSampler/VAE 线——只需指定全片流水线的「风格提示词、参考图、音色、画幅、种子」注入该配方的哪个节点参数即可。
            </p>
            <div className="recipe-slot-grid">
              {SEMANTIC_SLOT_DEFS.map((def) => {
                const current = encodeSlotTarget(slotMap[def.key]);
                const options = (deps?.candidateSlots ?? []).filter((c) =>
                  def.preferredTypes.includes(c.valueType),
                );
                return (
                  <label key={def.key} className="studio-field">
                    <span title={def.hint}>{def.label}</span>
                    <select
                      value={current}
                      onChange={(e) => {
                        const decoded = decodeSlotTarget(e.target.value);
                        setSlotMap((prev) => {
                          const next = { ...prev };
                          if (decoded) next[def.key] = decoded;
                          else delete next[def.key];
                          return next;
                        });
                      }}
                    >
                      <option value="">— 不注入 (保持配方默认值) —</option>
                      {options.map((opt) => {
                        const val = `${opt.nodeId}::${opt.inputName}`;
                        const preview = String(opt.currentValue ?? '').slice(0, 36);
                        return (
                          <option key={val} value={val}>
                            [#{opt.nodeId} {opt.title}] {opt.inputName} = {preview}
                          </option>
                        );
                      })}
                    </select>
                  </label>
                );
              })}
            </div>
          </section>

          {/* 3. Fixed Recipe Scalar Parameters */}
          {unmappedScalarInputs.length > 0 && (
            <section className="studio-card">
              <h4>固定配方参数微调 (采样步数 / CFG / 采样器等)</h4>
              <div className="recipe-slot-grid">
                {unmappedScalarInputs.map((item) => {
                  const rawVal = draft.nodes[item.nodeId]?.inputs[item.inputName];
                  return (
                    <label key={`${item.nodeId}:${item.inputName}`} className="studio-field">
                      <span>
                        [#{item.nodeId} {item.title}] {item.inputName}
                      </span>
                      {typeof rawVal === 'boolean' ? (
                        <input
                          type="checkbox"
                          checked={rawVal}
                          onChange={(e) => {
                            const v = e.target.checked;
                            setDraft((prev) =>
                              prev
                                ? {
                                    ...prev,
                                    nodes: {
                                      ...prev.nodes,
                                      [item.nodeId]: {
                                        ...prev.nodes[item.nodeId],
                                        inputs: {
                                          ...prev.nodes[item.nodeId].inputs,
                                          [item.inputName]: v,
                                        },
                                      },
                                    },
                                  }
                                : prev,
                            );
                          }}
                        />
                      ) : typeof rawVal === 'number' ? (
                        <input
                          type="number"
                          step={Number.isInteger(rawVal) ? 1 : 0.05}
                          value={rawVal}
                          onChange={(e) => {
                            const num = Number(e.target.value);
                            if (!Number.isFinite(num)) return;
                            setDraft((prev) =>
                              prev
                                ? {
                                    ...prev,
                                    nodes: {
                                      ...prev.nodes,
                                      [item.nodeId]: {
                                        ...prev.nodes[item.nodeId],
                                        inputs: {
                                          ...prev.nodes[item.nodeId].inputs,
                                          [item.inputName]: num,
                                        },
                                      },
                                    },
                                  }
                                : prev,
                            );
                          }}
                        />
                      ) : (
                        <input
                          value={String(rawVal ?? '')}
                          onChange={(e) => {
                            const v = e.target.value;
                            setDraft((prev) =>
                              prev
                                ? {
                                    ...prev,
                                    nodes: {
                                      ...prev.nodes,
                                      [item.nodeId]: {
                                        ...prev.nodes[item.nodeId],
                                        inputs: {
                                          ...prev.nodes[item.nodeId].inputs,
                                          [item.inputName]: v,
                                        },
                                      },
                                    },
                                  }
                                : prev,
                            );
                          }}
                        />
                      )}
                    </label>
                  );
                })}
              </div>
            </section>
          )}

          {/* 4. Run & Multi-Take Bake Footer */}
          <div className="comfy-footer">
            <div className="comfy-run-bar">
              <NumberControl
                label="抽卡数 (Takes)"
                value={takesCount}
                min={1}
                max={4}
                step={1}
                onChange={(n) => setTakesCount(Math.max(1, Math.min(4, Math.round(n))))}
              />
              <label className="studio-field">
                <span>临时种子覆盖</span>
                <input
                  placeholder="留空按风格卡基准种子"
                  value={seedOverride}
                  onChange={(e) => setSeedOverride(e.target.value)}
                />
              </label>
              {draft.modality === 'video' && (
                <SelectControl
                  label="生视频烘焙适配"
                  value={fitPolicy}
                  options={[
                    ['trim', '裁切对齐 (trim)'],
                    ['fit-speed', '变速适配 (fit-speed)'],
                    ['extend-shot', '撑开镜头波纹 (extend-shot)'],
                  ]}
                  onChange={(p) => setFitPolicy(p as 'trim' | 'fit-speed' | 'extend-shot')}
                />
              )}
              <button
                type="button"
                className="primary"
                disabled={runningNow || Boolean(busyMsg)}
                onClick={() => void handleRunWorkflow(false)}
              >
                {runningNow
                  ? '正在推理生成…'
                  : `▶ 生成${flowItemId ? ` [${flowItemId}]` : '当前项'} (${draft.modality.toUpperCase()})`}
              </button>
              {flowNodeId && (
                <button
                  type="button"
                  className="secondary"
                  disabled={runningNow || Boolean(busyMsg)}
                  onClick={() => void handleRunWorkflow(true)}
                >
                  ⚡ 批量生成全部未烘焙项
                </button>
              )}
              {activeRuns.map((r) => (
                <div key={r.runId} className="comfy-progress-pill">
                  <span>
                    运行中 {r.currentNode ? `[${r.currentNode}]` : ''}{' '}
                    {r.step !== undefined && r.maxSteps ? `${r.step}/${r.maxSteps}` : ''}
                  </span>
                  <button
                    type="button"
                    className="secondary"
                    onClick={() =>
                      void context
                        .run('workflowTakes', { action: 'cancel', runId: r.runId })
                        .then(() => refreshTakes())
                    }
                  >
                    中断
                  </button>
                </div>
              ))}
            </div>

            {stagedTakes.length > 0 && (
              <div className="comfy-takes-strip">
                {stagedTakes.map((t) => (
                  <div key={t.takeId} className="comfy-take-card">
                    <div className="comfy-take-meta">
                      <strong>
                        {t.modality.toUpperCase()}
                        {t.itemId ? ` [${t.itemId}]` : ''} · {t.ext}
                      </strong>
                      <span>
                        {t.width && t.height ? `${t.width}×${t.height} · ` : ''}
                        {t.durationSeconds !== undefined ? `${t.durationSeconds.toFixed(2)}s · ` : ''}
                        {t.cuesCount !== undefined ? `${t.cuesCount} 句字幕 · ` : ''}
                        {t.seed !== undefined ? `Seed ${t.seed}` : t.provider}
                      </span>
                    </div>
                    <button
                      type="button"
                      className="primary"
                      disabled={Boolean(busyMsg)}
                      onClick={() => void handleAcceptTake(t)}
                    >
                      ✓ 采纳并烘焙
                    </button>
                  </div>
                ))}
              </div>
            )}

            {workflowPath && (
              <CandidateActions
                context={context}
                changeKey={JSON.stringify(draft)}
                prepare={() =>
                  context.run('workflowPlan', {
                    workflowPath,
                    action: { op: 'replaceGraph', workflow: draft },
                    inline: true,
                  })
                }
              />
            )}
          </div>
        </div>
      )}
    </div>
  );
}

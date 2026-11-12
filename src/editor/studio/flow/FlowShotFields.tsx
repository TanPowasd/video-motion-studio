import React from 'react';
import type { Asset, Scene } from '../../../core/model.js';
import type { FlowNode } from '../../../core/flow-schema.js';
import type { GenerativeWorkflow } from '../../../core/workflow-schema.js';
import { NumberControl, SelectControl, Toggle } from '../Controls.js';

export interface FlowShotFieldsProps {
  draftNode: Extract<FlowNode, { type: 'shot' }>;
  setDraftNode: React.Dispatch<React.SetStateAction<FlowNode | null>>;
  fallbackSceneId: string;
  fps: { num: number; den: number };
  baseScenes: Scene[];
  componentFiles: string[];
  workflowFiles: string[];
  visualAssets: Asset[];
  audioAssets: Asset[];
  boundVisualWorkflow: GenerativeWorkflow | null;
  workflowDrawerOpen: boolean;
  setWorkflowDrawerOpen: React.Dispatch<React.SetStateAction<boolean>>;
  onOpenWorkflowModal: (workflowPath: string | undefined, slot: 'visual' | 'voice') => void;
}

export function FlowShotFields({
  draftNode,
  setDraftNode,
  fallbackSceneId,
  fps,
  baseScenes,
  componentFiles,
  workflowFiles,
  visualAssets,
  audioAssets,
  boundVisualWorkflow,
  workflowDrawerOpen,
  setWorkflowDrawerOpen,
  onOpenWorkflowModal,
}: FlowShotFieldsProps) {
  return (
    <>
      <h4>画面来源 (Visual)</h4>
      <div className="studio-grid">
        <SelectControl
          label="画面模式"
          value={draftNode.visual.kind}
          options={[
            ['scene', '标准场景 (scenes/*.json)'],
            ['component', 'TSX 动效组件 (components/*.tsx)'],
            ['asset', '视频 / 图片素材 (Asset)'],
            ['workflow', 'ComfyUI 生成节点图 (.workflow.json)'],
          ]}
          onChange={(kind) => {
            setDraftNode((n) => {
              if (!n || n.type !== 'shot') return n;
              if (kind === 'component') {
                return {
                  ...n,
                  visual: {
                    kind: 'component',
                    source: componentFiles[0] ?? 'components/Title.tsx',
                    params: {},
                    background: n.visual.kind === 'component' ? n.visual.background : '',
                  } as any,
                };
              }
              if (kind === 'asset') {
                return {
                  ...n,
                  visual: {
                    kind: 'asset',
                    assetId: visualAssets[0]?.id ?? 'asset-1',
                    sourceIn: 0,
                    speed: 1,
                    audioEnabled: false,
                    volume: 1,
                  },
                };
              }
              if (kind === 'workflow') {
                return {
                  ...n,
                  visual: {
                    kind: 'workflow',
                    workflow: workflowFiles[0] ?? 'components/workflows/txt2img.workflow.json',
                    modality: 'image',
                    params: {},
                    fitPolicy: 'trim',
                    fallbackColor: 'black',
                  },
                };
              }
              return {
                ...n,
                visual: {
                  kind: 'scene',
                  sceneId: baseScenes[0]?.id ?? fallbackSceneId,
                  sourceIn: 0,
                  speed: 1,
                },
              };
            });
          }}
        />

        {draftNode.visual.kind === 'scene' && (
          <SelectControl
            label="绑定场景"
            value={draftNode.visual.sceneId}
            options={baseScenes.map((s) => [s.id, `${s.name} (${s.id})`] as [string, string])}
            onChange={(sceneId) =>
              setDraftNode((n) =>
                n && n.type === 'shot' && n.visual.kind === 'scene'
                  ? { ...n, visual: { ...n.visual, sceneId } }
                  : n,
              )
            }
          />
        )}

        {draftNode.visual.kind === 'component' && (
          <label className="studio-field">
            <span>组件源码路径</span>
            <input
              value={draftNode.visual.source}
              list="flow-component-files"
              onChange={(e) =>
                setDraftNode((n) =>
                  n && n.type === 'shot' && n.visual.kind === 'component'
                    ? {
                        ...n,
                        visual: {
                          ...n.visual,
                          source: e.target.value,
                          background: n.visual.background || 'black',
                        },
                      }
                    : n,
                )
              }
            />
            <datalist id="flow-component-files">
              {componentFiles.map((f) => (
                <option key={f} value={f} />
              ))}
            </datalist>
          </label>
        )}

        {draftNode.visual.kind === 'asset' && (
          <SelectControl
            label="媒体素材"
            value={draftNode.visual.assetId}
            options={[
              [draftNode.visual.assetId, draftNode.visual.assetId],
              ...visualAssets.map((a) => [a.id, `${a.name} (${a.type})`] as [string, string]),
            ]}
            onChange={(assetId) =>
              setDraftNode((n) =>
                n && n.type === 'shot' && n.visual.kind === 'asset'
                  ? { ...n, visual: { ...n.visual, assetId } }
                  : n,
              )
            }
          />
        )}

        {draftNode.visual.kind === 'workflow' && (
          <>
            <label className="studio-field">
              <span>ComfyUI 工作流文件 (.workflow.json)</span>
              <input
                value={draftNode.visual.workflow}
                list="flow-workflow-files"
                onChange={(e) =>
                  setDraftNode((n) =>
                    n && n.type === 'shot' && n.visual.kind === 'workflow'
                      ? { ...n, visual: { ...n.visual, workflow: e.target.value } }
                      : n,
                  )
                }
              />
              <datalist id="flow-workflow-files">
                {workflowFiles.map((f) => (
                  <option key={f} value={f} />
                ))}
              </datalist>
            </label>
            <SelectControl
              label="生成模态"
              value={draftNode.visual.modality}
              options={[
                ['image', '生图 (Image)'],
                ['video', '生视频 (Video)'],
              ]}
              onChange={(modality) =>
                setDraftNode((n) =>
                  n && n.type === 'shot' && n.visual.kind === 'workflow'
                    ? {
                        ...n,
                        visual: {
                          ...n.visual,
                          modality: modality as 'image' | 'video',
                        },
                      }
                    : n,
                )
              }
            />
            <SelectControl
              label="生视频时长回填策略"
              value={draftNode.visual.fitPolicy}
              options={[
                ['trim', '裁切对齐镜头时长 (trim)'],
                ['fit-speed', '变速适配镜头时长 (fit-speed)'],
                ['extend-shot', '自动撑开镜头时长 (extend-shot)'],
              ]}
              onChange={(fitPolicy) =>
                setDraftNode((n) =>
                  n && n.type === 'shot' && n.visual.kind === 'workflow'
                    ? {
                        ...n,
                        visual: {
                          ...n.visual,
                          fitPolicy: fitPolicy as 'trim' | 'fit-speed' | 'extend-shot',
                        },
                      }
                    : n,
                )
              }
            />
          </>
        )}
      </div>

      {draftNode.visual.kind === 'workflow' && (
        <>
          <div className="flow-workflow-callout">
            <span>
              {draftNode.visual.bakedAssetId
                ? `已烘焙资产：${draftNode.visual.bakedAssetId}`
                : '未烘焙（当前以占位或兜底场景实时参与剪辑，随时可异步出图/生视频）'}
            </span>
            <button
              type="button"
              className="primary"
              onClick={() =>
                onOpenWorkflowModal(
                  draftNode.visual.kind === 'workflow' ? draftNode.visual.workflow : undefined,
                  'visual',
                )
              }
            >
              打开 ComfyUI 节点子图 & 抽卡
            </button>
            <button
              type="button"
              className="secondary"
              onClick={() => setWorkflowDrawerOpen((v) => !v)}
            >
              {workflowDrawerOpen ? '收起工作流详情' : '查看工作流绑定'}
            </button>
            {workflowDrawerOpen && (
              <p className="flow-hint">
                工作流路径：<code>{draftNode.visual.workflow}</code> · 支持连接本地 ComfyUI
                (127.0.0.1:8188) 或外部 Agent 异步生成并在抽卡确认后一键回填到此胶囊。
              </p>
            )}
          </div>

          {boundVisualWorkflow && Object.keys(boundVisualWorkflow.pinnedInputs ?? {}).length > 0 && (
            <div className="flow-pinned-params">
              <div className="flow-pinned-params-head">
                <strong>工作流暴露参数 (Pinned Inputs → visual.params)</strong>
                <code>{boundVisualWorkflow.name}</code>
              </div>
              <div className="studio-grid">
                {Object.entries(boundVisualWorkflow.pinnedInputs).map(([pinKey, pin]) => {
                  const pinLabel = pin.label ?? pinKey;
                  const curVal =
                    draftNode.visual.kind === 'workflow'
                      ? (draftNode.visual.params?.[pinKey] ?? pin.default ?? '')
                      : '';
                  const setParamVal = (val: unknown) =>
                    setDraftNode((n) => {
                      if (!n || n.type !== 'shot' || n.visual.kind !== 'workflow') {
                        return n;
                      }
                      return {
                        ...n,
                        visual: {
                          ...n.visual,
                          params: { ...(n.visual.params ?? {}), [pinKey]: val },
                        },
                      };
                    });
                  if (pin.type === 'combo' && pin.options) {
                    return (
                      <SelectControl
                        key={pinKey}
                        label={pinLabel}
                        value={String(curVal)}
                        options={pin.options.map((o) => [o, o] as [string, string])}
                        onChange={setParamVal}
                      />
                    );
                  }
                  if (pin.type === 'boolean') {
                    return (
                      <Toggle
                        key={pinKey}
                        label={pinLabel}
                        value={Boolean(curVal)}
                        onChange={setParamVal}
                      />
                    );
                  }
                  if (pin.type === 'number' || pin.type === 'seed') {
                    return (
                      <NumberControl
                        key={pinKey}
                        label={pinLabel}
                        value={Number(curVal || 0)}
                        step={pin.type === 'seed' ? 1 : 0.05}
                        onChange={setParamVal}
                      />
                    );
                  }
                  return (
                    <label key={pinKey} className="studio-field flow-span-full">
                      <span>{pinLabel}</span>
                      <input
                        value={String(curVal)}
                        onChange={(e) => setParamVal(e.target.value)}
                      />
                    </label>
                  );
                })}
              </div>
            </div>
          )}
        </>
      )}

      <h4>时长弹性与转场 (Timing & Transition)</h4>
      <div className="studio-grid">
        <SelectControl
          label="时长驱动模式"
          value={draftNode.timing.mode}
          options={[
            ['fixed', '固定时长 (Fixed)'],
            ['follow-voice', '跟随配音 / TTS 自动伸缩 (Follow Voice)'],
            ['follow-visual', '跟随素材自然长度 (Follow Visual)'],
            ['bars', '按音乐小节对齐 (Musical Bars)'],
          ]}
          onChange={(mode) =>
            setDraftNode((n) => {
              if (!n || n.type !== 'shot') return n;
              return {
                ...n,
                timing: {
                  ...n.timing,
                  mode: mode as any,
                  ...(mode === 'fixed' && !n.timing.seconds && !n.timing.frames
                    ? { seconds: 3 }
                    : {}),
                  ...(mode === 'bars' && !n.timing.bars
                    ? { bars: 2, bpm: 120, beatsPerBar: 4 }
                    : {}),
                },
              };
            })
          }
        />
        {draftNode.timing.mode === 'fixed' && (
          <NumberControl
            label="镜头秒数 (s)"
            value={
              draftNode.timing.seconds ??
              Number((((draftNode.timing.frames ?? 90) * fps.den) / fps.num).toFixed(2))
            }
            min={0.1}
            max={600}
            step={0.1}
            onChange={(seconds) =>
              setDraftNode((n) => {
                if (!n || n.type !== 'shot') return n;
                const nextTiming = { ...n.timing, mode: 'fixed' as const, seconds };
                delete (nextTiming as Record<string, unknown>).frames;
                return { ...n, timing: nextTiming };
              })
            }
          />
        )}
        {draftNode.timing.mode === 'bars' && (
          <>
            <NumberControl
              label="小节数 (Bars)"
              value={draftNode.timing.bars ?? 2}
              min={0.25}
              max={64}
              step={0.5}
              onChange={(bars) =>
                setDraftNode((n) =>
                  n && n.type === 'shot' ? { ...n, timing: { ...n.timing, bars } } : n,
                )
              }
            />
            <NumberControl
              label="BPM"
              value={typeof draftNode.timing.bpm === 'number' ? draftNode.timing.bpm : 120}
              min={20}
              max={320}
              step={1}
              onChange={(bpm) =>
                setDraftNode((n) =>
                  n && n.type === 'shot' ? { ...n, timing: { ...n.timing, bpm } } : n,
                )
              }
            />
          </>
        )}
        <SelectControl
          label="入场转场"
          value={draftNode.transitionIn?.type ?? 'cut'}
          options={[
            ['cut', '硬切 (Cut)'],
            ['dissolve', '叠化溶解 (Dissolve · 自动双轨交叠)'],
            ['fade', '淡入过渡 (Fade)'],
          ]}
          onChange={(tType) =>
            setDraftNode((n) => {
              if (!n || n.type !== 'shot') return n;
              if (tType === 'cut') {
                const copy = { ...n };
                delete copy.transitionIn;
                return copy;
              }
              return {
                ...n,
                transitionIn: {
                  type: tType as 'dissolve' | 'fade',
                  seconds: n.transitionIn?.seconds || 0.4,
                },
              };
            })
          }
        />
      </div>

      <h4>配音 / TTS 与流绑定字幕 (Voice & Subtitle)</h4>
      <div className="studio-grid">
        <SelectControl
          label="配音模式"
          value={draftNode.voice?.kind ?? 'none'}
          options={[
            ['none', '无配音'],
            ['tts', '文稿 / 本地 TTS (未生成前自动估算口播时长)'],
            ['asset', '已有录音素材 (Audio Asset)'],
          ]}
          onChange={(vKind) =>
            setDraftNode((n) => {
              if (!n || n.type !== 'shot') return n;
              if (vKind === 'none') {
                const copy = { ...n };
                delete copy.voice;
                return copy;
              }
              if (vKind === 'asset') {
                return {
                  ...n,
                  voice: {
                    kind: 'asset',
                    assetId: audioAssets[0]?.id ?? 'voice-1',
                    sourceIn: 0,
                    volume: 1,
                    fadeIn: 0,
                    fadeOut: 0,
                  },
                };
              }
              return {
                ...n,
                voice: {
                  kind: 'tts',
                  text: '在这里输入本镜头的旁白台词，配合跟随配音模式可自动撑开镜头与字幕。',
                  provider: 'http-local',
                  speed: 1,
                  volume: 1,
                },
                timing: {
                  ...n.timing,
                  mode: 'follow-voice',
                },
                subtitle:
                  n.subtitle ??
                  ({
                    mode: 'from-voice',
                  } as any),
              };
            })
          }
        />

        {draftNode.voice?.kind === 'tts' && (
          <>
            <SelectControl
              label="TTS 提供方"
              value={draftNode.voice.provider}
              options={[
                ['http-local', '本地语音服务 (CosyVoice / GPT-SoVITS / IndexTTS)'],
                ['comfyui', 'ComfyUI 语音节点流'],
                ['agent-inbox', '外部 Agent 生成队列'],
              ]}
              onChange={(provider) =>
                setDraftNode((n) =>
                  n && n.type === 'shot' && n.voice?.kind === 'tts'
                    ? { ...n, voice: { ...n.voice, provider } }
                    : n,
                )
              }
            />
            <label className="studio-field flow-span-full">
              <span>旁白文稿 (修改字数会立即重算估算时长并联动字幕)</span>
              <textarea
                rows={2}
                value={draftNode.voice.text}
                onChange={(e) =>
                  setDraftNode((n) =>
                    n && n.type === 'shot' && n.voice?.kind === 'tts'
                      ? { ...n, voice: { ...n.voice, text: e.target.value } }
                      : n,
                  )
                }
              />
            </label>
            <div className="flow-workflow-callout flow-span-full">
              <span>
                {draftNode.voice.bakedAssetId
                  ? `已烘焙配音：${draftNode.voice.bakedAssetId}${
                      draftNode.voice.cues?.length
                        ? ` (${draftNode.voice.cues.length} 句对齐字幕)`
                        : ''
                    }`
                  : '未烘焙语音（当前使用口播字数估算时长驱动时间轴，点击右侧可试听合成并精确回填）'}
              </span>
              <button
                type="button"
                className="primary"
                onClick={() =>
                  onOpenWorkflowModal(
                    draftNode.voice?.kind === 'tts' ? draftNode.voice.workflow : undefined,
                    'voice',
                  )
                }
              >
                打开 TTS 配音工作流 & 试听烘焙
              </button>
            </div>
          </>
        )}

        {draftNode.voice?.kind === 'asset' && (
          <SelectControl
            label="配音音频素材"
            value={draftNode.voice.assetId}
            options={[
              [draftNode.voice.assetId, draftNode.voice.assetId],
              ...audioAssets.map((a) => [a.id, a.name] as [string, string]),
            ]}
            onChange={(assetId) =>
              setDraftNode((n) =>
                n && n.type === 'shot' && n.voice?.kind === 'asset'
                  ? { ...n, voice: { ...n.voice, assetId } }
                  : n,
              )
            }
          />
        )}

        <SelectControl
          label="镜头绑定字幕"
          value={draftNode.subtitle?.mode ?? 'none'}
          options={[
            ['none', '不生成字幕'],
            ['from-voice', '自动同步配音文稿 / 时间轴词级 Cues'],
            ['custom', '自定义字幕文本'],
          ]}
          onChange={(subMode) =>
            setDraftNode((n) => {
              if (!n || n.type !== 'shot') return n;
              if (subMode === 'none') {
                const copy = { ...n };
                delete copy.subtitle;
                return copy;
              }
              return {
                ...n,
                subtitle: {
                  ...(n.subtitle ?? {}),
                  mode: subMode as 'from-voice' | 'custom',
                  ...(subMode === 'custom' ? { text: n.subtitle?.text ?? n.name ?? '' } : {}),
                } as any,
              };
            })
          }
        />
      </div>
    </>
  );
}

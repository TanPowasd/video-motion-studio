import React from 'react';
import type { Asset, Scene } from '../../../core/model.js';
import type { FlowNode, PipelineGenEngine } from '../../../core/flow-schema.js';
import { NumberControl, SelectControl, Toggle } from '../Controls.js';
import type { FlowOutlineNodeItem } from './flow-helpers.js';

export interface FlowPipelineFieldsProps {
  draftNode: FlowNode;
  setDraftNode: React.Dispatch<React.SetStateAction<FlowNode | null>>;
  outlineItem?: FlowOutlineNodeItem;
  fallbackSceneId: string;
  baseScenes: Scene[];
  componentFiles: string[];
  workflowFiles: string[];
  visualAssets: Asset[];
  audioAssets: Asset[];
  busyMsg: string;
  onOpenRecipeMapper: (workflowPath: string | undefined, itemId?: string) => void;
  onExecuteGenJob: (options: { itemId?: string; allUnbaked?: boolean }) => void;
}

export function FlowPipelineFields({
  draftNode,
  setDraftNode,
  outlineItem,
  fallbackSceneId,
  baseScenes,
  componentFiles,
  workflowFiles,
  visualAssets,
  audioAssets,
  busyMsg,
  onOpenRecipeMapper,
  onExecuteGenJob,
}: FlowPipelineFieldsProps) {
  const updateEngine = (patch: Partial<PipelineGenEngine>) => {
    setDraftNode((prev) => {
      if (!prev || (prev.type !== 'gen-image' && prev.type !== 'gen-video' && prev.type !== 'gen-tts')) {
        return prev;
      }
      return {
        ...prev,
        engine: {
          ...prev.engine,
          ...patch,
        },
      };
    });
  };

  if (draftNode.type === 'script-sheet') {
    const items = draftNode.items ?? [];
    return (
      <div className="flow-pipeline-fields">
        <div className="flow-row-between">
          <h4>本期分镜脚本与配音台词表 ({items.length} 镜)</h4>
          <button
            type="button"
            className="secondary"
            onClick={() => {
              const nextNum = items.length + 1;
              const suffix = String(nextNum).padStart(2, '0');
              let candidateId = `s${suffix}`;
              const used = new Set(items.map((it) => it.id));
              let k = nextNum;
              while (used.has(candidateId)) {
                k += 1;
                candidateId = `s${String(k).padStart(2, '0')}`;
              }
              setDraftNode((n) =>
                n && n.type === 'script-sheet'
                  ? {
                      ...n,
                      items: [
                        ...n.items,
                        {
                          id: candidateId,
                          label: `镜头 ${suffix}`,
                          prompt: '',
                          voiceText: '',
                        },
                      ],
                    }
                  : n,
              );
            }}
          >
            + 新增一镜
          </button>
        </div>
        <p className="flow-hint">
          下游生图、生视频、TTS 与镜头合成节点将自动对表中每一镜执行批处理，无需复制多套节点。
        </p>
        <div className="flow-script-table">
          {items.map((row, idx) => (
            <div key={row.id} className="flow-script-row">
              <div className="flow-row-between">
                <div className="flow-inline-actions">
                  <code>#{idx + 1} ({row.id})</code>
                  <input
                    aria-label={`分镜 ${idx + 1} 标题`}
                    placeholder="镜头标题"
                    value={row.label ?? ''}
                    onChange={(e) => {
                      const label = e.target.value;
                      setDraftNode((n) =>
                        n && n.type === 'script-sheet'
                          ? {
                              ...n,
                              items: n.items.map((it, i) =>
                                i === idx ? { ...it, label: label || undefined } : it,
                              ),
                            }
                          : n,
                      );
                    }}
                  />
                </div>
                <div className="flow-inline-actions">
                  <button
                    type="button"
                    className="secondary"
                    disabled={idx === 0}
                    onClick={() =>
                      setDraftNode((n) => {
                        if (!n || n.type !== 'script-sheet' || idx === 0) return n;
                        const next = [...n.items];
                        const [moved] = next.splice(idx, 1);
                        next.splice(idx - 1, 0, moved);
                        return { ...n, items: next };
                      })
                    }
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    className="secondary"
                    disabled={idx === items.length - 1}
                    onClick={() =>
                      setDraftNode((n) => {
                        if (!n || n.type !== 'script-sheet' || idx >= n.items.length - 1) return n;
                        const next = [...n.items];
                        const [moved] = next.splice(idx, 1);
                        next.splice(idx + 1, 0, moved);
                        return { ...n, items: next };
                      })
                    }
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    className="secondary"
                    disabled={items.length <= 1}
                    onClick={() =>
                      setDraftNode((n) =>
                        n && n.type === 'script-sheet' && n.items.length > 1
                          ? { ...n, items: n.items.filter((_, i) => i !== idx) }
                          : n,
                      )
                    }
                  >
                    删除
                  </button>
                </div>
              </div>

              <label className="studio-field">
                <span>画面主体提示词 (自动拼接上游画风锁前后缀)</span>
                <textarea
                  rows={2}
                  placeholder="例如：wide shot of sunlit minimalist workshop desk, robotic arm sketching"
                  value={row.prompt}
                  onChange={(e) => {
                    const prompt = e.target.value;
                    setDraftNode((n) =>
                      n && n.type === 'script-sheet'
                        ? {
                            ...n,
                            items: n.items.map((it, i) => (i === idx ? { ...it, prompt } : it)),
                          }
                        : n,
                    );
                  }}
                />
              </label>

              <label className="studio-field">
                <span>配音与花字台词 (驱动 TTS 合成与自动字幕对齐)</span>
                <textarea
                  rows={2}
                  placeholder="例如：这一期我们来看看如何把整条视频风格固定成可复用的母版。"
                  value={row.voiceText}
                  onChange={(e) => {
                    const voiceText = e.target.value;
                    setDraftNode((n) =>
                      n && n.type === 'script-sheet'
                        ? {
                            ...n,
                            items: n.items.map((it, i) => (i === idx ? { ...it, voiceText } : it)),
                          }
                        : n,
                    );
                  }}
                />
              </label>
            </div>
          ))}
        </div>
      </div>
    );
  }

  if (draftNode.type === 'media-source') {
    const pool = draftNode.mediaKind === 'audio' ? audioAssets : visualAssets;
    return (
      <div className="flow-pipeline-fields">
        <h4>媒体素材流配置</h4>
        <div className="studio-grid">
          <SelectControl
            label="媒体类型"
            value={draftNode.mediaKind}
            options={[
              ['visual', '视觉素材 (图片 / 视频)'],
              ['audio', '音频素材 (配音 / 音效)'],
            ]}
            onChange={(mediaKind) =>
              setDraftNode((n) =>
                n && n.type === 'media-source'
                  ? { ...n, mediaKind: mediaKind as 'visual' | 'audio' }
                  : n,
              )
            }
          />
          <NumberControl
            label="入点裁剪 (s)"
            value={draftNode.sourceIn}
            min={0}
            max={3600}
            step={0.1}
            onChange={(sourceIn) =>
              setDraftNode((n) => (n && n.type === 'media-source' ? { ...n, sourceIn } : n))
            }
          />
          <NumberControl
            label="播放倍速"
            value={draftNode.speed}
            min={0.1}
            max={16}
            step={0.05}
            onChange={(speed) =>
              setDraftNode((n) => (n && n.type === 'media-source' ? { ...n, speed } : n))
            }
          />
          <NumberControl
            label="音量"
            value={draftNode.volume}
            min={0}
            max={2}
            step={0.05}
            onChange={(volume) =>
              setDraftNode((n) => (n && n.type === 'media-source' ? { ...n, volume } : n))
            }
          />
        </div>
        <div className="flow-asset-checklist">
          <span className="flow-hint">勾选按序输出的工程资产（可多选组成列表流）：</span>
          {pool.length === 0 ? (
            <p className="flow-hint">当前工程暂无此类资产，请先在媒体库导入。</p>
          ) : (
            pool.map((asset) => {
              const checked = draftNode.assetIds.includes(asset.id);
              return (
                <label key={asset.id} className="flow-check-row">
                  <input
                    type="checkbox"
                    checked={checked}
                    onChange={(e) => {
                      const on = e.target.checked;
                      setDraftNode((n) => {
                        if (!n || n.type !== 'media-source') return n;
                        const nextIds = on
                          ? [...n.assetIds, asset.id]
                          : n.assetIds.filter((id) => id !== asset.id);
                        return { ...n, assetIds: nextIds };
                      });
                    }}
                  />
                  <span>
                    {asset.name} <code>({asset.id})</code>
                  </span>
                </label>
              );
            })
          )}
        </div>
      </div>
    );
  }

  if (draftNode.type === 'style-card') {
    return (
      <div className="flow-pipeline-fields">
        <h4>画风与视觉锁（导出 .vmpack 时自动随包固化）</h4>
        <Toggle
          label="跨期锁定（导出系列模板时完整保留提示词锁与参考垫图资产）"
          value={draftNode.locked !== false}
          onChange={(locked) =>
            setDraftNode((n) => (n && n.type === 'style-card' ? { ...n, locked } : n))
          }
        />
        <label className="studio-field">
          <span>全局画风前缀 (Prompt Prefix)</span>
          <textarea
            rows={2}
            value={draftNode.promptPrefix}
            onChange={(e) =>
              setDraftNode((n) =>
                n && n.type === 'style-card' ? { ...n, promptPrefix: e.target.value } : n,
              )
            }
          />
        </label>
        <label className="studio-field">
          <span>全局画风后缀 (Prompt Suffix)</span>
          <textarea
            rows={2}
            value={draftNode.promptSuffix}
            onChange={(e) =>
              setDraftNode((n) =>
                n && n.type === 'style-card' ? { ...n, promptSuffix: e.target.value } : n,
              )
            }
          />
        </label>
        <label className="studio-field">
          <span>全局反向禁止词 (Negative Prompt)</span>
          <textarea
            rows={2}
            value={draftNode.negativePrompt}
            onChange={(e) =>
              setDraftNode((n) =>
                n && n.type === 'style-card' ? { ...n, negativePrompt: e.target.value } : n,
              )
            }
          />
        </label>
        <div className="studio-grid">
          <SelectControl
            label="画幅比例策略"
            value={draftNode.aspectPolicy}
            options={[
              ['project', '跟随工程画布比例'],
              ['16:9', '横屏 16:9'],
              ['9:16', '竖屏 9:16'],
              ['1:1', '方屏 1:1'],
            ]}
            onChange={(aspectPolicy) =>
              setDraftNode((n) =>
                n && n.type === 'style-card'
                  ? { ...n, aspectPolicy: aspectPolicy as 'project' | '16:9' | '9:16' | '1:1' }
                  : n,
              )
            }
          />
          <NumberControl
            label="基准随机种子 (Seed Base)"
            value={draftNode.seedBase ?? 4200}
            min={0}
            max={2147483647}
            step={1}
            onChange={(seedBase) =>
              setDraftNode((n) =>
                n && n.type === 'style-card' ? { ...n, seedBase: Math.round(seedBase) } : n,
              )
            }
          />
        </div>
        <div className="flow-asset-checklist">
          <span className="flow-hint">锁定风格参考垫图 (自动注入下游配方的 styleRefImage 槽位)：</span>
          {visualAssets.filter((a) => a.type === 'image').map((asset) => {
            const checked = draftNode.referenceAssetIds.includes(asset.id);
            return (
              <label key={asset.id} className="flow-check-row">
                <input
                  type="checkbox"
                  checked={checked}
                  onChange={(e) => {
                    const on = e.target.checked;
                    setDraftNode((n) => {
                      if (!n || n.type !== 'style-card') return n;
                      const referenceAssetIds = on
                        ? [...n.referenceAssetIds, asset.id]
                        : n.referenceAssetIds.filter((id) => id !== asset.id);
                      return { ...n, referenceAssetIds };
                    });
                  }}
                />
                <span>
                  {asset.name} <code>({asset.id})</code>
                </span>
              </label>
            );
          })}
        </div>
      </div>
    );
  }

  if (draftNode.type === 'voice-profile') {
    return (
      <div className="flow-pipeline-fields">
        <h4>音色与克隆配音锁</h4>
        <Toggle
          label="跨期锁定（导出系列母版时连同参考干声 WAV 一并打包）"
          value={draftNode.locked !== false}
          onChange={(locked) =>
            setDraftNode((n) => (n && n.type === 'voice-profile' ? { ...n, locked } : n))
          }
        />
        <div className="studio-grid">
          <SelectControl
            label="配音引擎预设"
            value={draftNode.provider}
            options={[
              ['cosyvoice', 'CosyVoice (本地 HTTP)'],
              ['gpt-sovits', 'GPT-SoVITS (本地 HTTP)'],
              ['indextts', 'IndexTTS (本地 HTTP)'],
              ['fish-speech', 'Fish-Speech (本地 HTTP)'],
              ['comfyui', 'ComfyUI 音频配方'],
              ['agent-inbox', '外部 Agent 生成'],
              ['custom', '自定义本地服务'],
            ]}
            onChange={(provider) =>
              setDraftNode((n) =>
                n && n.type === 'voice-profile'
                  ? { ...n, provider: provider as typeof draftNode.provider }
                  : n,
              )
            }
          />
          <label className="studio-field">
            <span>音色标识 / 角色名 (Voice Preset)</span>
            <input
              value={draftNode.voicePreset}
              onChange={(e) =>
                setDraftNode((n) =>
                  n && n.type === 'voice-profile' ? { ...n, voicePreset: e.target.value } : n,
                )
              }
            />
          </label>
          <SelectControl
            label="零样本克隆参考干声 (WAV/MP3)"
            value={draftNode.voiceRefAssetId ?? ''}
            options={[
              ['', '（不使用参考音频）'],
              ...audioAssets.map((a) => [a.id, `${a.name} (${a.id})`] as [string, string]),
            ]}
            onChange={(voiceRefAssetId) =>
              setDraftNode((n) =>
                n && n.type === 'voice-profile'
                  ? { ...n, voiceRefAssetId: voiceRefAssetId || undefined }
                  : n,
              )
            }
          />
          <NumberControl
            label="语速倍率"
            value={draftNode.speed}
            min={0.5}
            max={2.5}
            step={0.05}
            onChange={(speed) =>
              setDraftNode((n) => (n && n.type === 'voice-profile' ? { ...n, speed } : n))
            }
          />
        </div>
      </div>
    );
  }

  if (draftNode.type === 'brand-pack') {
    const sceneOpts: Array<[string, string]> = [
      ['', '（无）'],
      ...baseScenes.map((s) => [s.id, `${s.name} (${s.id})`] as [string, string]),
    ];
    return (
      <div className="flow-pipeline-fields">
        <h4>栏目花字、转场与片头片尾锁</h4>
        <Toggle
          label="跨期锁定（导出母版时自动打包关联的片头/片尾/角标 Scene 与 TSX）"
          value={draftNode.locked !== false}
          onChange={(locked) =>
            setDraftNode((n) => (n && n.type === 'brand-pack' ? { ...n, locked } : n))
          }
        />
        <div className="studio-grid">
          <SelectControl
            label="字幕生成模式"
            value={draftNode.subtitle.mode}
            options={[
              ['from-voice', '跟随配音台词自动出花字'],
              ['custom', '固定自定义文案'],
              ['none', '关闭自动字幕'],
            ]}
            onChange={(mode) =>
              setDraftNode((n) =>
                n && n.type === 'brand-pack'
                  ? { ...n, subtitle: { ...n.subtitle, mode: mode as any } }
                  : n,
              )
            }
          />
          <NumberControl
            label="字幕字号 (px)"
            value={draftNode.subtitle.fontSize ?? 44}
            min={16}
            max={140}
            step={2}
            onChange={(fontSize) =>
              setDraftNode((n) =>
                n && n.type === 'brand-pack'
                  ? { ...n, subtitle: { ...n.subtitle, fontSize } }
                  : n,
              )
            }
          />
          <SelectControl
            label="默认镜头节奏"
            value={draftNode.defaultTiming.mode}
            options={[
              ['follow-voice', '跟随 TTS 配音时长 (自动波纹对齐)'],
              ['follow-visual', '跟随视频素材时长'],
              ['fixed', '固定秒数'],
            ]}
            onChange={(mode) =>
              setDraftNode((n) =>
                n && n.type === 'brand-pack'
                  ? {
                      ...n,
                      defaultTiming: {
                        ...n.defaultTiming,
                        mode: mode as any,
                        ...(mode === 'fixed' ? { seconds: n.defaultTiming.seconds ?? 3 } : {}),
                      },
                    }
                  : n,
              )
            }
          />
          <SelectControl
            label="默认镜头转场"
            value={draftNode.defaultTransition.type}
            options={[
              ['cut', '硬切 (Cut)'],
              ['dissolve', '叠化 (Dissolve)'],
              ['wipe-left', '左划像 (Wipe)'],
              ['fade-black', '黑场过渡'],
            ]}
            onChange={(type) =>
              setDraftNode((n) =>
                n && n.type === 'brand-pack'
                  ? {
                      ...n,
                      defaultTransition: { ...n.defaultTransition, type: type as any },
                    }
                  : n,
              )
            }
          />
          <SelectControl
            label="固定片头场景 (Intro)"
            value={draftNode.introSceneId ?? ''}
            options={sceneOpts}
            onChange={(introSceneId) =>
              setDraftNode((n) =>
                n && n.type === 'brand-pack'
                  ? { ...n, introSceneId: introSceneId || undefined }
                  : n,
              )
            }
          />
          <SelectControl
            label="固定片尾场景 (Outro)"
            value={draftNode.outroSceneId ?? ''}
            options={sceneOpts}
            onChange={(outroSceneId) =>
              setDraftNode((n) =>
                n && n.type === 'brand-pack'
                  ? { ...n, outroSceneId: outroSceneId || undefined }
                  : n,
              )
            }
          />
          <SelectControl
            label="全程悬浮角标场景 (Watermark)"
            value={draftNode.watermarkSceneId ?? ''}
            options={sceneOpts}
            onChange={(watermarkSceneId) =>
              setDraftNode((n) =>
                n && n.type === 'brand-pack'
                  ? { ...n, watermarkSceneId: watermarkSceneId || undefined }
                  : n,
              )
            }
          />
        </div>
      </div>
    );
  }

  if (draftNode.type === 'sound-bed') {
    return (
      <div className="flow-pipeline-fields">
        <h4>固定 BGM 与人声自动闪避锁</h4>
        <Toggle
          label="跨期锁定（导出系列母版时自动携带 BGM 音频资产）"
          value={draftNode.locked !== false}
          onChange={(locked) =>
            setDraftNode((n) => (n && n.type === 'sound-bed' ? { ...n, locked } : n))
          }
        />
        <div className="studio-grid">
          <SelectControl
            label="背景音乐资产"
            value={draftNode.bed.assetId}
            options={[
              [draftNode.bed.assetId, draftNode.bed.assetId],
              ...audioAssets.map((a) => [a.id, `${a.name} (${a.id})`] as [string, string]),
            ]}
            onChange={(assetId) =>
              setDraftNode((n) =>
                n && n.type === 'sound-bed' ? { ...n, bed: { ...n.bed, assetId } } : n,
              )
            }
          />
          <NumberControl
            label="基础音量"
            value={draftNode.bed.volume}
            min={0}
            max={1.5}
            step={0.05}
            onChange={(volume) =>
              setDraftNode((n) =>
                n && n.type === 'sound-bed' ? { ...n, bed: { ...n.bed, volume } } : n,
              )
            }
          />
        </div>
        <Toggle
          label="启用配音时段自动人声闪避 (Auto-Ducking)"
          value={draftNode.bed.ducking?.enabled ?? true}
          onChange={(enabled) =>
            setDraftNode((n) =>
              n && n.type === 'sound-bed'
                ? {
                    ...n,
                    bed: {
                      ...n.bed,
                      ducking: {
                        enabled,
                        reductionDb: n.bed.ducking?.reductionDb ?? -10,
                        thresholdDb: n.bed.ducking?.thresholdDb ?? -28,
                        attackMs: n.bed.ducking?.attackMs ?? 25,
                        releaseMs: n.bed.ducking?.releaseMs ?? 280,
                      },
                    },
                  }
                : n,
            )
          }
        />
      </div>
    );
  }

  if (
    draftNode.type === 'gen-image' ||
    draftNode.type === 'gen-video' ||
    draftNode.type === 'gen-tts'
  ) {
    const bake = outlineItem?.bakeSummary;
    const mappedSlotCount = Object.keys(draftNode.engine.slotMap ?? {}).length;

    return (
      <div className="flow-pipeline-fields">
        <h4>生成模型引擎与配方绑定（零云端 API Key）</h4>
        <div className="studio-grid">
          <SelectControl
            label="执行后端 (Backend)"
            value={draftNode.engine.backend}
            options={[
              ['comfyui-recipe', 'ComfyUI 配方槽位映射 (本机/局域网)'],
              ['http-local', '本地 HTTP 服务 (CosyVoice / GPT-SoVITS / 自定义)'],
              ['agent-inbox', '派发外部 Agent 生成并回填'],
            ]}
            onChange={(backend) =>
              updateEngine({ backend: backend as PipelineGenEngine['backend'] })
            }
          />
          <SelectControl
            label="绑定工作流配方 (.workflow.json)"
            value={draftNode.engine.workflow ?? ''}
            options={[
              ['', '（点击下方按钮导入或新建配方）'],
              ...workflowFiles.map(
                (f) => [f, f.replace(/^components\/workflows\//, '')] as [string, string],
              ),
            ]}
            onChange={(workflow) => updateEngine({ workflow: workflow || undefined })}
          />
        </div>

        <div className="flow-workflow-callout">
          <span>
            已映射语义槽位：<strong>{mappedSlotCount}</strong> 项
            {draftNode.engine.workflow ? ` · ${draftNode.engine.workflow}` : ' · 尚未绑定配方文件'}
          </span>
          <button
            type="button"
            className="primary"
            onClick={() =>
              onOpenRecipeMapper(
                draftNode.engine.workflow,
                bake?.items[0]?.itemId,
              )
            }
          >
            ⚙ 打开配方导入与语义槽位映射
          </button>
        </div>

        {draftNode.type === 'gen-video' && (
          <div className="studio-grid">
            <NumberControl
              label="默认生成秒数 (自动对齐 4n+1 帧)"
              value={draftNode.defaultSeconds}
              min={1}
              max={30}
              step={0.5}
              onChange={(defaultSeconds) =>
                setDraftNode((n) =>
                  n && n.type === 'gen-video' ? { ...n, defaultSeconds } : n,
                )
              }
            />
            <SelectControl
              label="与配音时长对齐策略"
              value={draftNode.fitPolicy}
              options={[
                ['trim', '裁剪多余尾部 (Trim)'],
                ['fit-speed', '自动变速贴合配音时长 (Fit-Speed)'],
                ['extend-shot', '按生成视频实际长度撑开镜头'],
              ]}
              onChange={(fitPolicy) =>
                setDraftNode((n) =>
                  n && n.type === 'gen-video'
                    ? { ...n, fitPolicy: fitPolicy as 'trim' | 'fit-speed' | 'extend-shot' }
                    : n,
                )
              }
            />
          </div>
        )}

        {(draftNode.type === 'gen-image' || draftNode.type === 'gen-video') && (
          <label className="studio-field">
            <span>独立兜底提示词 (未接上游分镜表时使用)</span>
            <input
              value={draftNode.promptFallback}
              onChange={(e) =>
                setDraftNode((n) =>
                  n && (n.type === 'gen-image' || n.type === 'gen-video')
                    ? { ...n, promptFallback: e.target.value }
                    : n,
                )
              }
            />
          </label>
        )}

        {draftNode.type === 'gen-tts' && (
          <label className="studio-field">
            <span>独立兜底配音文案 (未接上游分镜表时使用)</span>
            <input
              value={draftNode.textFallback}
              onChange={(e) =>
                setDraftNode((n) =>
                  n && n.type === 'gen-tts' ? { ...n, textFallback: e.target.value } : n,
                )
              }
            />
          </label>
        )}

        {bake && (
          <div className="flow-bake-ledger">
            <div className="flow-row-between">
              <strong>
                批处理生成账本：已烘焙 {bake.bakedCount} / {bake.totalItems} 镜
              </strong>
              {bake.unbakedItemIds.length > 0 && (
                <button
                  type="button"
                  className="primary"
                  disabled={Boolean(busyMsg)}
                  onClick={() => onExecuteGenJob({ allUnbaked: true })}
                >
                  ⚡ 批量生成全部未烘焙 ({bake.unbakedItemIds.length})
                </button>
              )}
            </div>
            <div className="flow-bake-item-list">
              {bake.items.map((it) => (
                <div key={it.itemId} className="flow-bake-item-row">
                  <div>
                    <strong>{it.label}</strong> <code>({it.itemId})</code>{' '}
                    <span className={`flow-chip ${it.isBaked ? 'mounted' : 'unbaked'}`}>
                      {it.isBaked ? `✓ ${it.bakedAssetId}` : '待生成'}
                    </span>
                    <div className="flow-hint">{it.composedPrompt}</div>
                  </div>
                  <button
                    type="button"
                    className="secondary"
                    disabled={Boolean(busyMsg)}
                    onClick={() => onExecuteGenJob({ itemId: it.itemId })}
                  >
                    {it.isBaked ? '↻ 重抽' : '▶ 生成'}
                  </button>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
    );
  }

  if (draftNode.type === 'scene-render') {
    return (
      <div className="flow-pipeline-fields">
        <h4>可编程场景 / TSX 组件节点</h4>
        <Toggle
          label="跨期锁定（作为固定栏目片头/转场卡随 .vmpack 打包）"
          value={draftNode.locked === true}
          onChange={(locked) =>
            setDraftNode((n) => (n && n.type === 'scene-render' ? { ...n, locked } : n))
          }
        />
        <div className="studio-grid">
          <SelectControl
            label="渲染源类型"
            value={draftNode.target.kind}
            options={[
              ['scene', '工程可视化场景 (Scene JSON)'],
              ['component', '可编程 JSX/TSX 组件'],
            ]}
            onChange={(kind) =>
              setDraftNode((n) => {
                if (!n || n.type !== 'scene-render') return n;
                if (kind === 'component') {
                  return {
                    ...n,
                    target: {
                      kind: 'component',
                      source: componentFiles[0] ?? 'components/TitleCard.tsx',
                      background: '#101525',
                    },
                  };
                }
                return {
                  ...n,
                  target: { kind: 'scene', sceneId: baseScenes[0]?.id ?? fallbackSceneId },
                };
              })
            }
          />
          {draftNode.target.kind === 'scene' ? (
            <SelectControl
              label="选择场景"
              value={draftNode.target.sceneId}
              options={baseScenes.map((s) => [s.id, `${s.name} (${s.id})`] as [string, string])}
              onChange={(sceneId) =>
                setDraftNode((n) =>
                  n && n.type === 'scene-render' ? { ...n, target: { kind: 'scene', sceneId } } : n,
                )
              }
            />
          ) : (
            <SelectControl
              label="选择 TSX 组件"
              value={draftNode.target.source}
              options={[
                [draftNode.target.source, draftNode.target.source],
                ...componentFiles.map((f) => [f, f] as [string, string]),
              ]}
              onChange={(source) =>
                setDraftNode((n) =>
                  n && n.type === 'scene-render' && n.target.kind === 'component'
                    ? { ...n, target: { ...n.target, source } }
                    : n,
                )
              }
            />
          )}
          <NumberControl
            label="持续时长 (s)"
            value={draftNode.durationSeconds}
            min={0.2}
            max={600}
            step={0.1}
            onChange={(durationSeconds) =>
              setDraftNode((n) =>
                n && n.type === 'scene-render' ? { ...n, durationSeconds } : n,
              )
            }
          />
          <NumberControl
            label="播放倍速"
            value={draftNode.speed}
            min={0.1}
            max={16}
            step={0.05}
            onChange={(speed) =>
              setDraftNode((n) => (n && n.type === 'scene-render' ? { ...n, speed } : n))
            }
          />
        </div>
      </div>
    );
  }

  if (draftNode.type === 'shot-compose') {
    return (
      <div className="flow-pipeline-fields">
        <h4>镜头与字幕合成器</h4>
        <p className="flow-hint">
          自动按镜对齐上游画面流 (VISUAL)、配音流 (AUDIO)、脚本台词与栏目包装锁，输出可拼接的成片片段流 (CLIP_STREAM)。若未设局部覆盖，默认继承「栏目花字与包装锁」参数。
        </p>
        <div className="studio-grid">
          <SelectControl
            label="局部节奏覆盖"
            value={draftNode.timing?.mode ?? '__inherit__'}
            options={[
              ['__inherit__', '继承上游栏目包装锁'],
              ['follow-voice', '强制跟随配音时长'],
              ['follow-visual', '强制跟随画面时长'],
              ['fixed', '强制固定秒数'],
            ]}
            onChange={(mode) =>
              setDraftNode((n) => {
                if (!n || n.type !== 'shot-compose') return n;
                if (mode === '__inherit__') {
                  const copy = { ...n };
                  delete copy.timing;
                  return copy;
                }
                return {
                  ...n,
                  timing: {
                    mode: mode as any,
                    ...(mode === 'fixed' ? { seconds: 3 } : {}),
                    padStart: 0.08,
                    padEnd: 0.18,
                    beatsPerBar: 4,
                  },
                };
              })
            }
          />
        </div>
      </div>
    );
  }

  if (draftNode.type === 'sequence-out') {
    return (
      <div className="flow-pipeline-fields">
        <h4>成片序列输出节点 (实时编译至底部多轨时间轴)</h4>
        <p className="flow-hint">
          将片头分支、正批处理合成流、独立 JSX 演示卡、片尾分支依次接入 <code>seg_1 .. seg_N</code> 即可自由拼装整部成片。
        </p>
        <NumberControl
          label="分段输入槽数量 (seg_1 .. seg_N)"
          value={draftNode.segmentCount}
          min={1}
          max={12}
          step={1}
          onChange={(segmentCount) =>
            setDraftNode((n) =>
              n && n.type === 'sequence-out'
                ? { ...n, segmentCount: Math.max(1, Math.min(12, Math.round(segmentCount))) }
                : n,
            )
          }
        />
      </div>
    );
  }

  return null;
}

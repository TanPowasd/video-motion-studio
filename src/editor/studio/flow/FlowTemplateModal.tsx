import React, { useCallback, useEffect, useState } from 'react';
import type { ScriptSheetItem } from '../../../core/flow-schema.js';
import type { StudioContext } from '../types.js';
import { Toggle } from '../Controls.js';

interface TemplateLibraryEntry {
  id: string;
  name: string;
  version: string;
  description?: string;
  tags: string[];
  lockedAssetCount: number;
  requiredModelCount: number;
  contentHash: string;
}

interface InspectedPackDetail {
  manifest: {
    id: string;
    name: string;
    version: string;
    description?: string;
    tags: string[];
    contentHash: string;
    requiredModels: Array<{
      workflowFile: string;
      nodeId: string;
      classType: string;
      inputName: string;
      filename: string;
    }>;
    episodeInputs: Array<{
      key: string;
      nodeId: string;
      label: string;
      kind: string;
    }>;
  };
  bundledAssets: Array<{ id: string; name: string; type: string }>;
}

export interface FlowTemplateModalProps {
  context: StudioContext;
  initialTab: 'library' | 'import' | 'export';
  activeFlowPath?: string;
  activeFlowId?: string;
  activeFlowName?: string;
  activeSeqId?: string;
  onClose: () => void;
  onImported: (flowPath: string) => void;
}

function uint8ToBase64(bytes: Uint8Array): string {
  let binary = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function base64ToUint8(b64: string): Uint8Array<ArrayBuffer> {
  const binary = atob(b64);
  const out = new Uint8Array(new ArrayBuffer(binary.length));
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

export function FlowTemplateModal({
  context,
  initialTab,
  activeFlowPath,
  activeFlowId,
  activeFlowName,
  activeSeqId,
  onClose,
  onImported,
}: FlowTemplateModalProps) {
  const [tab, setTab] = useState<'library' | 'import' | 'export'>(initialTab);
  const [busy, setBusy] = useState<string>('');
  const [error, setError] = useState<string>('');
  const [statusNote, setStatusNote] = useState<string>('');

  // Library state
  const [libraryItems, setLibraryItems] = useState<TemplateLibraryEntry[]>([]);
  const [libraryDir, setLibraryDir] = useState<string>('');

  // Import state
  const [selectedTemplateId, setSelectedTemplateId] = useState<string>('');
  const [uploadedBase64, setUploadedBase64] = useState<string>('');
  const [uploadedFileName, setUploadedFileName] = useState<string>('');
  const [detail, setDetail] = useState<InspectedPackDetail | null>(null);
  const [targetFlowId, setTargetFlowId] = useState<string>('ep-new');
  const [targetFlowName, setTargetFlowName] = useState<string>('新一期视频流水线');
  const [mountToActiveSeq, setMountToActiveSeq] = useState<boolean>(true);
  const [modelRemap, setModelRemap] = useState<Record<string, string>>({});
  const [episodeBulkLines, setEpisodeBulkLines] = useState<string>('');

  // Export state
  const [expId, setExpId] = useState<string>(activeFlowId || 'series-master');
  const [expName, setExpName] = useState<string>(activeFlowName || '栏目固定风格母版');
  const [expVersion, setExpVersion] = useState<string>('1.0.0');
  const [expDesc, setExpDesc] = useState<string>('锁定画风前后缀、垫图、克隆音色、花字包装与固定 BGM');
  const [expTags, setExpTags] = useState<string>('series, style-locked');
  const [expSaveLibrary, setExpSaveLibrary] = useState<boolean>(true);
  const [expClearScript, setExpClearScript] = useState<boolean>(false);

  const refreshLibrary = useCallback(async () => {
    try {
      const res = await context.run('flowTemplateInspect', {});
      setLibraryDir(res?.libraryDir ?? '');
      setLibraryItems(
        (res?.templates ?? []).map((t: any) => ({
          id: t.id,
          name: t.name,
          version: t.version,
          description: t.description,
          tags: t.tags ?? [],
          lockedAssetCount: t.lockedAssetCount ?? (t.bundledAssets?.length ?? 0),
          requiredModelCount: t.requiredModelCount ?? (t.requiredModels?.length ?? 0),
          contentHash: t.contentHash ?? '',
        })),
      );
    } catch (e) {
      setError((e as Error).message);
    }
  }, [context]);

  useEffect(() => {
    void refreshLibrary();
  }, [refreshLibrary]);

  const inspectSource = async (opts: { templateId?: string; packBase64?: string; fileLabel?: string }) => {
    setBusy('正在解析母版清单…');
    setError('');
    try {
      const res = (await context.run('flowTemplateInspect', {
        ...(opts.templateId ? { templateId: opts.templateId } : {}),
        ...(opts.packBase64 ? { packBase64: opts.packBase64 } : {}),
      })) as InspectedPackDetail;
      setDetail(res);
      setSelectedTemplateId(opts.templateId ?? '');
      setUploadedBase64(opts.packBase64 ?? '');
      setUploadedFileName(opts.fileLabel ?? '');
      setTargetFlowId(`${res.manifest.id}-ep`);
      setTargetFlowName(`${res.manifest.name} · 新一期`);
      const nextRemap: Record<string, string> = {};
      for (const m of res.manifest.requiredModels ?? []) {
        nextRemap[m.filename] = m.filename;
      }
      setModelRemap(nextRemap);
      setTab('import');
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy('');
    }
  };

  const handleUploadPack = async (file: File) => {
    const buf = new Uint8Array(await file.arrayBuffer());
    const b64 = uint8ToBase64(buf);
    await inspectSource({ packBase64: b64, fileLabel: file.name });
  };

  const handleImportExecute = async () => {
    if (!detail) return;
    setBusy('正在解包锁死资产并实例化本期流水线…');
    setError('');
    try {
      const cleanRemap: Record<string, string> = {};
      for (const [orig, target] of Object.entries(modelRemap)) {
        if (target.trim() && target.trim() !== orig) {
          cleanRemap[orig] = target.trim();
        }
      }

      const episodeValues: Record<string, unknown> = {};
      const scriptSlot = detail.manifest.episodeInputs.find((s) => s.kind === 'script-items');
      if (scriptSlot && episodeBulkLines.trim()) {
        const rows: ScriptSheetItem[] = episodeBulkLines
          .split(/\r?\n/)
          .map((l) => l.trim())
          .filter(Boolean)
          .map((line, i) => {
            const [pPart, ...vParts] = line.split('|');
            const suffix = String(i + 1).padStart(2, '0');
            return {
              id: `s${suffix}`,
              label: `镜头 ${suffix}`,
              prompt: (pPart ?? '').trim(),
              voiceText: vParts.join('|').trim() || (pPart ?? '').trim(),
            };
          });
        if (rows.length > 0) {
          episodeValues[scriptSlot.key] = rows;
        }
      }

      const plan = await context.run('flowTemplatePlan', {
        action: {
          op: 'import',
          ...(selectedTemplateId ? { templateId: selectedTemplateId } : {}),
          ...(uploadedBase64 ? { packBase64: uploadedBase64 } : {}),
          flowId: targetFlowId.trim() || 'main',
          name: targetFlowName.trim() || detail.manifest.name,
          ...(mountToActiveSeq && activeSeqId ? { mountSequenceId: activeSeqId } : {}),
          modelRemap: cleanRemap,
          episodeValues,
        },
        inline: true,
      });
      await context.run('projectApply', plan.apply);
      onImported(plan.flowPath);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy('');
    }
  };

  const handleExportExecute = async () => {
    if (!activeFlowPath) return;
    setBusy('正在清洗当期缓存并封装 .vmpack 母版…');
    setError('');
    setStatusNote('');
    try {
      const tags = expTags
        .split(',')
        .map((t) => t.trim())
        .filter(Boolean);
      const res = await context.run('flowTemplateExport', {
        flowPath: activeFlowPath,
        templateId: expId.trim() || undefined,
        name: expName.trim() || undefined,
        version: expVersion.trim() || '1.0.0',
        description: expDesc.trim() || undefined,
        tags,
        saveToLibrary: expSaveLibrary,
        clearScriptText: expClearScript,
        base64: true,
      });

      if (res?.base64) {
        const bytes = base64ToUint8(res.base64);
        const blob = new Blob([bytes], { type: 'application/octet-stream' });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = `${res.templateId ?? 'series'}-v${res.version ?? '1.0.0'}.vmpack`;
        document.body.appendChild(a);
        a.click();
        a.remove();
        URL.revokeObjectURL(url);
      }

      await refreshLibrary();
      setStatusNote(
        `已导出 ${res.templateId} v${res.version}（包含 ${res.lockedAssetCount} 个锁定风格/音色/BGM 资产，自动剔除当期临时生成物与局域网私网地址）。`,
      );
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy('');
    }
  };

  const uniqueModels = Array.from(
    new Set((detail?.manifest.requiredModels ?? []).map((m) => m.filename)),
  );

  return (
    <div className="flow-tpl-backdrop" role="dialog" aria-modal="true" aria-label="系列风格模板库与 .vmpack 管理器">
      <div className="flow-tpl-modal">
        <div className="flow-row-between">
          <div>
            <strong>系列视频固定风格母版库 (.vmpack)</strong>
            <div className="flow-hint">
              一次调好画风、参考垫图、克隆音色、花字与片头片尾，跨期/跨工程一键复用
            </div>
          </div>
          <button type="button" className="secondary" onClick={onClose}>
            关闭
          </button>
        </div>

        <div className="studio-tools">
          <button
            type="button"
            className={tab === 'library' ? 'pressed' : ''}
            onClick={() => setTab('library')}
          >
            本机系列母版库 ({libraryItems.length})
          </button>
          <button
            type="button"
            className={tab === 'import' ? 'pressed' : ''}
            onClick={() => setTab('import')}
          >
            导入 .vmpack / 新建分集
          </button>
          {activeFlowPath && (
            <button
              type="button"
              className={tab === 'export' ? 'pressed' : ''}
              onClick={() => setTab('export')}
            >
              导出当前流水线为母版
            </button>
          )}
        </div>

        {error && (
          <p className="studio-error" role="alert">
            {error}
          </p>
        )}
        {statusNote && <p className="flow-workflow-callout">{statusNote}</p>}

        {tab === 'library' && (
          <div className="flow-tpl-section">
            {libraryDir && (
              <div className="flow-hint">
                本机母版目录：<code>{libraryDir}</code>
              </div>
            )}
            {libraryItems.length === 0 ? (
              <div className="flow-empty-card">
                <strong>本机系列母版库暂无模板</strong>
                <p>
                  你可以在画布中搭好第一期固定风格流水线后点击「导出当前流水线为母版」，或切换到「导入 .vmpack」直接加载外部模板包。
                </p>
              </div>
            ) : (
              <div className="flow-tpl-list">
                {libraryItems.map((item) => (
                  <div key={item.id} className="flow-tpl-card">
                    <div>
                      <strong>{item.name}</strong>{' '}
                      <span className="flow-chip">v{item.version}</span>{' '}
                      <span className="flow-chip">锁定资产 {item.lockedAssetCount}</span>{' '}
                      {item.requiredModelCount > 0 && (
                        <span className="flow-chip">模型依赖 {item.requiredModelCount}</span>
                      )}
                      {item.description && <p className="flow-hint">{item.description}</p>}
                    </div>
                    <button
                      type="button"
                      className="primary"
                      disabled={Boolean(busy)}
                      onClick={() => void inspectSource({ templateId: item.id })}
                    >
                      选用此母版新建分集 →
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {tab === 'import' && (
          <div className="flow-tpl-section">
            <div className="flow-row-between">
              <label className="secondary comfy-upload-btn">
                选择本地 .vmpack 文件…
                <input
                  type="file"
                  accept=".vmpack,.zip"
                  hidden
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) void handleUploadPack(f);
                    e.currentTarget.value = '';
                  }}
                />
              </label>
              {uploadedFileName && <span className="flow-chip">已载入文件：{uploadedFileName}</span>}
              {selectedTemplateId && <span className="flow-chip">来自母版库：{selectedTemplateId}</span>}
            </div>

            {!detail ? (
              <p className="flow-hint">
                请从上方选择 `.vmpack` 文件，或在「本机系列母版库」中点击任意模板以预检依赖并填入本期台词。
              </p>
            ) : (
              <div className="flow-capsule-editor">
                <div className="flow-file-banner">
                  <strong>{detail.manifest.name}</strong>
                  <span>v{detail.manifest.version}</span>
                  <span>随包锁定资产：{detail.bundledAssets.length} 个</span>
                </div>

                <div className="studio-grid">
                  <label className="studio-field">
                    <span>新流水线 ID (flowId)</span>
                    <input
                      value={targetFlowId}
                      onChange={(e) => setTargetFlowId(e.target.value)}
                    />
                  </label>
                  <label className="studio-field">
                    <span>本期视频标题</span>
                    <input
                      value={targetFlowName}
                      onChange={(e) => setTargetFlowName(e.target.value)}
                    />
                  </label>
                </div>

                {activeSeqId && (
                  <Toggle
                    label={`创建后立即实时挂载到当前时间轴 (${activeSeqId})`}
                    value={mountToActiveSeq}
                    onChange={setMountToActiveSeq}
                  />
                )}

                {uniqueModels.length > 0 && (
                  <div className="flow-pinned-params">
                    <div className="flow-pinned-params-head">
                      <strong>ComfyUI 模型文件名映射（换电脑/换本地模型名时可直接改写）</strong>
                    </div>
                    {uniqueModels.map((fn) => (
                      <label key={fn} className="studio-field">
                        <span>原配方依赖：{fn}</span>
                        <input
                          value={modelRemap[fn] ?? fn}
                          onChange={(e) =>
                            setModelRemap((prev) => ({ ...prev, [fn]: e.target.value }))
                          }
                        />
                      </label>
                    ))}
                  </div>
                )}

                {detail.manifest.episodeInputs.some((s) => s.kind === 'script-items') && (
                  <label className="studio-field">
                    <span>可选：导入时直接填入本期分镜文案（每行一镜：`画面主体词 | 配音台词`）</span>
                    <textarea
                      rows={4}
                      placeholder={
                        'futuristic server rack in blue mist | 欢迎收看第二期，画风与配音会自动继承第一期母版。\nclean studio desk closeup | 下方时间轴将在导入瞬间同步组装完成。'
                      }
                      value={episodeBulkLines}
                      onChange={(e) => setEpisodeBulkLines(e.target.value)}
                    />
                  </label>
                )}

                <button
                  type="button"
                  className="primary"
                  disabled={Boolean(busy)}
                  onClick={() => void handleImportExecute()}
                >
                  {busy || '✓ 一键实例化本期流水线'}
                </button>
              </div>
            )}
          </div>
        )}

        {tab === 'export' && activeFlowPath && (
          <div className="flow-tpl-section">
            <p className="flow-hint">
              系统将自动收集所有带锁节点（画风卡垫图、克隆参考干声、固定 BGM、片头/片尾/角标 Scene 与 TSX 组件），同时自动剥离当期已烘焙的临时分镜成片与局域网私网地址。
            </p>
            <div className="studio-grid">
              <label className="studio-field">
                <span>模板标识 (templateId)</span>
                <input value={expId} onChange={(e) => setExpId(e.target.value)} />
              </label>
              <label className="studio-field">
                <span>母版名称</span>
                <input value={expName} onChange={(e) => setExpName(e.target.value)} />
              </label>
              <label className="studio-field">
                <span>语义版本号 (SemVer)</span>
                <input value={expVersion} onChange={(e) => setExpVersion(e.target.value)} />
              </label>
              <label className="studio-field">
                <span>标签 (逗号分隔)</span>
                <input value={expTags} onChange={(e) => setExpTags(e.target.value)} />
              </label>
            </div>
            <label className="studio-field">
              <span>母版说明</span>
              <textarea
                rows={2}
                value={expDesc}
                onChange={(e) => setExpDesc(e.target.value)}
              />
            </label>
            <Toggle
              label="同时保存到本机系列母版库（新建其他工程时可直接一键选用）"
              value={expSaveLibrary}
              onChange={setExpSaveLibrary}
            />
            <Toggle
              label="清空分镜表中的本期示例文案（重置为单条占位提示）"
              value={expClearScript}
              onChange={setExpClearScript}
            />
            <button
              type="button"
              className="primary"
              disabled={Boolean(busy)}
              onClick={() => void handleExportExecute()}
            >
              {busy || '导出 .vmpack 并登记到母版库'}
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

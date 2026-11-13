import React, { useMemo, useState } from 'react';
import type { Snapshot } from '../../core/model.js';
import type { BlueprintDocument, BlueprintVariable } from '../../core/blueprint/index.js';
import { Icon } from '../Icons.js';
import type { LocalProviderSummary } from './BlueprintRightPane.js';
import { pinColorVar, pinTypeLabel } from './ui-model.js';

export interface BlueprintRunSummary {
  sequenceId: string;
  durationFrames: number;
  durationSec: number;
  clipCount: number;
  createdScenes: string[];
  generatedAssets: string[];
  executedNodes: number;
  cacheHits: number;
}

export interface BlueprintInstanceSheetProps {
  snapshot: Snapshot;
  doc: BlueprintDocument;
  busy: boolean;
  lastRun?: BlueprintRunSummary;
  onUpdateInstanceValues: (nextValues: Record<string, unknown>) => void;
  onRunWithOverrides: (overrides: Record<string, unknown>, bypassCache: boolean) => void;
  onJumpToEditTimeline: () => void;
  onSwitchToGraph: () => void;
}

export function BlueprintInstanceSheet({
  snapshot,
  doc,
  busy,
  lastRun,
  onUpdateInstanceValues,
  onRunWithOverrides,
  onJumpToEditTimeline,
  onSwitchToGraph,
}: BlueprintInstanceSheetProps) {
  const exposedVars = useMemo(
    () => doc.variables.filter((v) => v.instanceEditable),
    [doc.variables],
  );

  const grouped = useMemo(() => {
    const map = new Map<string, BlueprintVariable[]>();
    for (const v of exposedVars) {
      const g = v.category || '默认公开参数';
      if (!map.has(g)) map.set(g, []);
      map.get(g)!.push(v);
    }
    return [...map.entries()];
  }, [exposedVars]);

  const [bypassCache, setBypassCache] = useState(false);

  const effectiveVal = (v: BlueprintVariable) =>
    doc.instanceValues[v.name] !== undefined ? doc.instanceValues[v.name] : v.defaultValue;

  const setField = (name: string, value: unknown) => {
    onUpdateInstanceValues({
      ...doc.instanceValues,
      [name]: value,
    });
  };

  return (
    <div className="bp-instance-sheet">
      <div className="bp-instance-form-col">
        <header className="bp-instance-hdr">
          <div>
            <h2>{doc.name} · 系列分集实例填参单</h2>
            <p>
              仅展示在「我的蓝图」中点亮眼睛图标的公开变量。母版连线逻辑保持锁定，每期只需替换下方参数即可一键生成全片序列。
            </p>
          </div>
          <div className="bp-instance-hdr-actions">
            <button
              type="button"
              className="bp-btn"
              disabled={busy || Object.keys(doc.instanceValues).length === 0}
              onClick={() => onUpdateInstanceValues({})}
            >
              恢复母版默认值
            </button>
            <button type="button" className="bp-btn" onClick={onSwitchToGraph}>
              返回节点蓝图
            </button>
          </div>
        </header>

        {exposedVars.length === 0 ? (
          <div className="bp-instance-empty">
            <p>当前蓝图尚未公开任何实例可编辑变量。</p>
            <span>请在左侧「我的蓝图 → 变量」列表中点亮变量的眼睛图标。</span>
          </div>
        ) : (
          <div className="bp-instance-groups">
            {grouped.map(([groupName, vars]) => (
              <section key={groupName} className="bp-instance-card">
                <h3>{groupName}</h3>
                <div className="bp-form-stack">
                  {vars.map((v) => {
                    const val = effectiveVal(v);
                    const strVal = typeof val === 'string' ? val : String(val ?? '');
                    const isMultilineString =
                      v.type === 'string' &&
                      !v.isArray &&
                      (strVal.includes('\n') || v.name.toLowerCase().includes('script') || strVal.length > 48);
                    const lineCount = isMultilineString
                      ? strVal
                          .split(/\r?\n/)
                          .map((s) => s.trim())
                          .filter(Boolean).length
                      : 0;

                    return (
                      <div key={v.name} className="bp-field bp-instance-field">
                        <label>
                          <span className="bp-instance-label-left">
                            <i
                              className="bp-var-pill scalar"
                              style={{ '--bp-pill-color': pinColorVar(v.type) } as React.CSSProperties}
                            />
                            <strong>{v.label || v.name}</strong>
                            <code>{v.name}</code>
                          </span>
                          <small>
                            {isMultilineString
                              ? `共 ${lineCount} 条分镜行 · SHA-256 逐镜增量缓存`
                              : pinTypeLabel(v.type, v.isArray)}
                          </small>
                        </label>

                        {isMultilineString ? (
                          <textarea
                            rows={Math.max(4, Math.min(8, lineCount + 1))}
                            value={strVal}
                            onChange={(e) => setField(v.name, e.target.value)}
                          />
                        ) : v.type === 'boolean' ? (
                          <label className="bp-check-row">
                            <input
                              type="checkbox"
                              checked={Boolean(val)}
                              onChange={(e) => setField(v.name, e.target.checked)}
                            />
                            <span>{Boolean(val) ? '已启用 (True)' : '已关闭 (False)'}</span>
                          </label>
                        ) : v.type === 'color' ? (
                          <div className="bp-color-combo">
                            <input
                              type="color"
                              value={/^#[0-9a-fA-F]{6}$/.test(strVal) ? strVal : '#38bdf8'}
                              onChange={(e) => setField(v.name, e.target.value)}
                            />
                            <input
                              type="text"
                              value={strVal}
                              onChange={(e) => setField(v.name, e.target.value)}
                            />
                          </div>
                        ) : v.type === 'int' || v.type === 'float' ? (
                          <input
                            type="number"
                            step={v.type === 'int' ? 1 : 0.1}
                            value={Number(val) || 0}
                            onChange={(e) =>
                              setField(
                                v.name,
                                v.type === 'int'
                                  ? parseInt(e.target.value, 10) || 0
                                  : parseFloat(e.target.value) || 0,
                              )
                            }
                          />
                        ) : v.type === 'asset' ? (
                          <select value={strVal} onChange={(e) => setField(v.name, e.target.value)}>
                            <option value="">（无素材）</option>
                            {snapshot.project.assets.map((a) => (
                              <option key={a.id} value={a.id}>
                                {a.name} ({a.type})
                              </option>
                            ))}
                          </select>
                        ) : (
                          <input
                            type="text"
                            value={
                              typeof val === 'string'
                                ? val
                                : JSON.stringify(val ?? (v.isArray ? [] : ''))
                            }
                            onChange={(e) => {
                              if (v.isArray || v.type === 'struct') {
                                try {
                                  setField(v.name, JSON.parse(e.target.value));
                                } catch {}
                              } else {
                                setField(v.name, e.target.value);
                              }
                            }}
                          />
                        )}
                      </div>
                    );
                  })}
                </div>
              </section>
            ))}
          </div>
        )}

        {doc.scope === 'film' && (
          <footer className="bp-instance-runbar">
            <label className="bp-check-row">
              <input
                type="checkbox"
                checked={bypassCache}
                onChange={(e) => setBypassCache(e.target.checked)}
              />
              <span>跳过内容哈希缓存（强制全量重算）</span>
            </label>
            <button
              type="button"
              className="bp-btn bp-btn-run-lg"
              disabled={busy}
              onClick={() => onRunWithOverrides(doc.instanceValues, bypassCache)}
            >
              <Icon name="play" size={15} />
              <span>{busy ? '正在执行蓝图并组装成片…' : '按母版一键生成本期成片'}</span>
            </button>
          </footer>
        )}
      </div>

      {/* Right Summary Column */}
      <aside className="bp-instance-summary-col">
        <div className="bp-instance-card">
          <h3>本期构建摘要与产物预览</h3>
          {!lastRun ? (
            <div className="bp-empty-note">
              运行全片蓝图后，此处展示分镜资产缩略图、配音试听、缓存命中统计与剪辑台直达入口。
            </div>
          ) : (
            <div className="bp-run-stats-stack">
              <div className="bp-stat-grid">
                <div className="bp-stat-box">
                  <span>成片总时长</span>
                  <strong>{lastRun.durationSec}s</strong>
                </div>
                <div className="bp-stat-box">
                  <span>轨道总片段</span>
                  <strong>{lastRun.clipCount} 段</strong>
                </div>
                <div className="bp-stat-box">
                  <span>缓存秒级命中</span>
                  <strong>{lastRun.cacheHits} 次</strong>
                </div>
                <div className="bp-stat-box">
                  <span>执行节点数</span>
                  <strong>{lastRun.executedNodes} 个</strong>
                </div>
              </div>

              <button
                type="button"
                className="bp-btn bp-btn-primary"
                onClick={onJumpToEditTimeline}
              >
                <Icon name="film" size={14} />
                <span>进入剪辑多轨时间线精修 →</span>
              </button>

              <div className="bp-generated-list">
                {snapshot.project.assets
                  .filter((a) => a.path.includes('generated/bp-'))
                  .slice(-6)
                  .map((asset) => (
                    <div key={asset.id} className="bp-gen-item">
                      {asset.type === 'image' ? (
                        <img
                          src={`/api/asset-thumbnail?id=${encodeURIComponent(asset.id)}&width=240&height=135`}
                          alt={asset.name}
                        />
                      ) : asset.type === 'audio' ? (
                        <audio
                          controls
                          preload="metadata"
                          src={`/api/asset-media?id=${encodeURIComponent(asset.id)}`}
                        />
                      ) : null}
                      <span>{asset.name}</span>
                    </div>
                  ))}
              </div>
            </div>
          )}
        </div>
      </aside>
    </div>
  );
}

export function BlueprintPackAndProvidersModal({
  mode,
  activeFile,
  templates,
  providers,
  busy,
  onClose,
  onExportPack,
  onImportPack,
  onSaveProviders,
}: {
  mode: 'pack' | 'providers';
  activeFile: string;
  templates: string[];
  providers: LocalProviderSummary[];
  busy: boolean;
  onClose: () => void;
  onExportPack: (outputPath: string) => void;
  onImportPack: (archivePath: string, overwrite: boolean) => void;
  onSaveProviders: (next: Array<LocalProviderSummary & { apiKey?: string }>) => void;
}) {
  const defaultOut = `exports/${(activeFile.split('/').at(-1) ?? 'master').replace(/\.bp\.json$/i, '')}.vmbp`;
  const [exportPath, setExportPath] = useState(defaultOut);
  const [importPath, setImportPath] = useState(templates[0] ?? '');
  const [overwrite, setOverwrite] = useState(true);
  const [providerRows, setProviderRows] = useState<Array<LocalProviderSummary & { apiKey?: string }>>(
    providers.length > 0
      ? providers.map((p) => ({ ...p }))
      : [
          {
            id: 'local-gen-1',
            name: '本地图像/工作流服务',
            kind: 'workflow',
            baseUrl: 'http://127.0.0.1:7860/sdapi/v1/txt2img',
          },
        ],
  );

  return (
    <div className="vm-overlay" onPointerDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="vm-sheet bp-modal-sheet" role="dialog" aria-modal="true">
        <header className="bp-modal-hdr">
          <h3>
            {mode === 'pack'
              ? '蓝图母版包 (.vmbp) 导出与导入'
              : '本地生成端点配置 (.vmotion/providers.local.json)'}
          </h3>
          <button type="button" className="icon-button" aria-label="关闭窗口" onClick={onClose}>
            <Icon name="close" size={16} />
          </button>
        </header>

        {mode === 'pack' ? (
          <div className="bp-modal-body">
            <section className="bp-form-group">
              <div className="bp-group-title">导出当前蓝图为可移植 .vmbp 母版包</div>
              <p className="bp-modal-desc">
                自动收录当前蓝图、嵌套宏、引用的动态组件蓝图以及勾选的固定品牌素材；自动剥离本机缓存与私有接口密钥。
              </p>
              <div className="bp-inline-action-row">
                <input
                  type="text"
                  value={exportPath}
                  onChange={(e) => setExportPath(e.target.value)}
                  placeholder="exports/series-master.vmbp"
                />
                <button
                  type="button"
                  className="bp-btn bp-btn-primary"
                  disabled={busy || !exportPath.trim()}
                  onClick={() => onExportPack(exportPath.trim())}
                >
                  导出 .vmbp
                </button>
              </div>
            </section>

            <section className="bp-form-group">
              <div className="bp-group-title">从本地路径或模板库导入 .vmbp 母版包</div>
              {templates.length > 0 && (
                <div className="bp-field">
                  <label>工程模板库 (.vmotion/blueprint-templates/)</label>
                  <select value={importPath} onChange={(e) => setImportPath(e.target.value)}>
                    {templates.map((t) => (
                      <option key={t} value={t}>
                        {t}
                      </option>
                    ))}
                  </select>
                </div>
              )}
              <div className="bp-field">
                <label>归档文件路径 (.vmbp)</label>
                <input
                  type="text"
                  value={importPath}
                  onChange={(e) => setImportPath(e.target.value)}
                  placeholder="输入 .vmbp 相对或绝对路径…"
                />
              </div>
              <label className="bp-check-row">
                <input
                  type="checkbox"
                  checked={overwrite}
                  onChange={(e) => setOverwrite(e.target.checked)}
                />
                <span>覆盖同名蓝图文件（支持一键撤销）</span>
              </label>
              <button
                type="button"
                className="bp-btn bp-btn-primary"
                disabled={busy || !importPath.trim()}
                onClick={() => onImportPack(importPath.trim(), overwrite)}
              >
                校验并导入 .vmbp
              </button>
            </section>
          </div>
        ) : (
          <div className="bp-modal-body">
            <p className="bp-modal-desc">
              以下地址与密钥仅保存在本机 Git 忽略文件 <code>.vmotion/providers.local.json</code> 中，绝不写入蓝图源码或导出包。未配置时蓝图生成节点自动使用内置确定性离线合成器。
            </p>
            <div className="bp-form-stack">
              {providerRows.map((row, idx) => (
                <div key={idx} className="bp-provider-card">
                  <div className="bp-grid-2">
                    <div className="bp-field">
                      <label>端点 ID</label>
                      <input
                        type="text"
                        value={row.id}
                        onChange={(e) =>
                          setProviderRows((rs) =>
                            rs.map((r, i) => (i === idx ? { ...r, id: e.target.value } : r)),
                          )
                        }
                      />
                    </div>
                    <div className="bp-field">
                      <label>协议类型</label>
                      <select
                        value={row.kind}
                        onChange={(e) =>
                          setProviderRows((rs) =>
                            rs.map((r, i) =>
                              i === idx
                                ? { ...r, kind: e.target.value as LocalProviderSummary['kind'] }
                                : r,
                            ),
                          )
                        }
                      >
                        <option value="http">标准 HTTP JSON 接口</option>
                        <option value="workflow">自定义工作流 JSON 引擎</option>
                        <option value="mcp-agent">MCP Agent 委托</option>
                      </select>
                    </div>
                  </div>
                  <div className="bp-field">
                    <label>名称</label>
                    <input
                      type="text"
                      value={row.name}
                      onChange={(e) =>
                        setProviderRows((rs) =>
                          rs.map((r, i) => (i === idx ? { ...r, name: e.target.value } : r)),
                        )
                      }
                    />
                  </div>
                  <div className="bp-field">
                    <label>接口 URL</label>
                    <input
                      type="text"
                      value={row.baseUrl ?? ''}
                      placeholder="http://127.0.0.1:8000/v1/..."
                      onChange={(e) =>
                        setProviderRows((rs) =>
                          rs.map((r, i) => (i === idx ? { ...r, baseUrl: e.target.value } : r)),
                        )
                      }
                    />
                  </div>
                </div>
              ))}
              <div className="bp-inline-action-row">
                <button
                  type="button"
                  className="bp-btn"
                  onClick={() =>
                    setProviderRows((rs) => [
                      ...rs,
                      {
                        id: `endpoint-${rs.length + 1}`,
                        name: `本地端点 ${rs.length + 1}`,
                        kind: 'http',
                        baseUrl: 'http://127.0.0.1:8080/api/generate',
                      },
                    ])
                  }
                >
                  + 新增本地端点
                </button>
                <button
                  type="button"
                  className="bp-btn bp-btn-primary"
                  disabled={busy}
                  onClick={() => onSaveProviders(providerRows)}
                >
                  保存到 .vmotion/providers.local.json
                </button>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

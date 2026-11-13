import React, { useMemo, useState } from 'react';
import type { Snapshot } from '../../core/model.js';
import type { BlueprintDocument, BlueprintVariable } from '../../core/blueprint/index.js';
import { Icon } from '../Icons.js';
import { pinColorVar, pinTypeLabel } from './ui-model.js';

export interface BlueprintRunSummary {
  sequenceId: string;
  durationFrames: number;
  durationSec: number;
  placedClips: number;
  transitionsCreated: number;
  createdScenes: string[];
  pendingAiCount: number;
}

export interface BlueprintInstanceSheetProps {
  snapshot: Snapshot;
  doc: BlueprintDocument;
  busy: boolean;
  lastRun?: BlueprintRunSummary;
  onUpdateInstanceValues: (nextValues: Record<string, unknown>) => void;
  onRunWithOverrides: (overrides: Record<string, unknown>) => void;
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
            <h2>{doc.name} · 实例公开参数填参页</h2>
            <p>
              仅展示在「我的蓝图」中点亮眼睛图标的公开变量。母版段落连线、动效与转场保持锁定，修改下方参数即可一键同步到时间线。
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
                      (strVal.includes('\n') ||
                        v.name.toLowerCase().includes('caption') ||
                        v.name.toLowerCase().includes('requirement') ||
                        strVal.length > 48);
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
                              ? `共 ${lineCount} 行文本`
                              : pinTypeLabel(v.type, v.isArray)}
                          </small>
                        </label>

                        {isMultilineString ? (
                          <textarea
                            rows={Math.max(3, Math.min(8, lineCount + 1))}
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
                              value={/^#[0-9a-fA-F]{6}$/.test(strVal) ? strVal : '#38bdf8'} // theme-ok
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
                            value={Number.isFinite(Number(val)) ? Number(val) : 0}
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

        <footer className="bp-instance-runbar">
          <span className="bp-modal-desc">
            修改公开变量后，将按母版节点连线重新编译动效、转场与字幕并同步至目标序列（支持一键撤销）。
          </span>
          <button
            type="button"
            className="bp-btn bp-btn-run-lg"
            disabled={busy}
            onClick={() => onRunWithOverrides(doc.instanceValues)}
          >
            <Icon name="play" size={15} />
            <span>{busy ? '正在同步到时间线…' : '应用参数并同步到时间线'}</span>
          </button>
        </footer>
      </div>

      {/* Right Summary Column */}
      <aside className="bp-instance-summary-col">
        <div className="bp-instance-card">
          <h3>时间线同步摘要</h3>
          {!lastRun ? (
            <div className="bp-empty-note">
              点击「应用到时间线」后，此处展示同步生成的轨道片段数、转场桥接、总时长与剪辑台直达入口。
            </div>
          ) : (
            <div className="bp-run-stats-stack">
              <div className="bp-stat-grid">
                <div className="bp-stat-box">
                  <span>时间线总时长</span>
                  <strong>{lastRun.durationSec}s</strong>
                </div>
                <div className="bp-stat-box">
                  <span>入轨总片段</span>
                  <strong>{lastRun.placedClips} 段</strong>
                </div>
                <div className="bp-stat-box">
                  <span>转场桥接</span>
                  <strong>{lastRun.transitionsCreated} 处</strong>
                </div>
                <div className="bp-stat-box">
                  <span>待办 AI 节点</span>
                  <strong>{lastRun.pendingAiCount} 个</strong>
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
            </div>
          )}
        </div>
      </aside>
    </div>
  );
}

export function BlueprintPackModal({
  activeFile,
  templates,
  busy,
  onClose,
  onExportPack,
  onImportPack,
}: {
  activeFile: string;
  templates: string[];
  busy: boolean;
  onClose: () => void;
  onExportPack: (outputPath: string) => void;
  onImportPack: (archivePath: string, overwrite: boolean) => void;
}) {
  const defaultOut = `exports/${(activeFile.split('/').at(-1) ?? 'timeline-master').replace(/\.bp\.json$/i, '')}.vmbp`;
  const [exportPath, setExportPath] = useState(defaultOut);
  const [importPath, setImportPath] = useState(templates[0] ?? '');
  const [overwrite, setOverwrite] = useState(true);

  return (
    <div className="vm-overlay" onPointerDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="vm-sheet bp-modal-sheet" role="dialog" aria-modal="true">
        <header className="bp-modal-hdr">
          <h3>时间线蓝图模板包 (.vmbp) 导出与导入</h3>
          <button type="button" className="icon-button" aria-label="关闭窗口" onClick={onClose}>
            <Icon name="close" size={16} />
          </button>
        </header>

        <div className="bp-modal-body">
          <section className="bp-form-group">
            <div className="bp-group-title">导出当前蓝图为可移植 .vmbp 模板包</div>
            <p className="bp-modal-desc">
              自动收录当前时间线蓝图、嵌套宏子图、引用的 TSX 叠加组件以及勾选的固定品牌素材，自动清理本机临时收件箱请求 ID。
            </p>
            <div className="bp-inline-action-row">
              <input
                type="text"
                value={exportPath}
                onChange={(e) => setExportPath(e.target.value)}
                placeholder="exports/timeline-master.vmbp"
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
            <div className="bp-group-title">从本地路径或模板库导入 .vmbp 模板包</div>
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
      </div>
    </div>
  );
}

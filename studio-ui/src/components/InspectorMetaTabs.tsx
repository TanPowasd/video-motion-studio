import React, { useState } from 'react';
import type { InboxRequest, StudioState, ViewportTool } from '../ipc/types';
import { CollapsibleCard } from './CollapsibleCard';
import { AlertIcon, BoxIcon, BrushIcon, CopyIcon, DiffIcon, ShieldIcon } from './Icons';
import { formatTimecode } from './ViewportHud';

interface InspectorMetaTabsProps {
  state: StudioState;
  onArmViewportTool: (tool: ViewportTool) => void;
  onSeekFrame: (frame: number) => void;
  onOpenMcp: () => void;
  onOpenWriteback: () => void;
  onAnswerInboxQuestion: (requestId: string, questionId: string, answer: string) => void;
  onResolveInbox: (requestId: string) => void;
  onRunAudit: () => void;
  onUpdateTrust: (trusted: boolean, allowPython: boolean, allowWeb: boolean) => void;
  onCopyPrompt: (text: string) => void;
}

const STATUS_LABEL: Record<string, string> = {
  pending: '待接单',
  claimed: '处理中',
  question: '待确认',
  done: '已完成',
};

const MASK_LABEL: Record<string, string> = {
  box: '框选',
  brush: '涂抹',
  point: '点选',
};

export const InspectorMetaTabs: React.FC<InspectorMetaTabsProps> = ({
  state,
  onArmViewportTool,
  onSeekFrame,
  onOpenMcp,
  onOpenWriteback,
  onAnswerInboxQuestion,
  onResolveInbox,
  onRunAudit,
  onUpdateTrust,
  onCopyPrompt,
}) => {
  const [customReplies, setCustomReplies] = useState<Record<string, string>>({});

  const pendingItems = state.inbox.filter((r) => r.status !== 'done');
  const doneItems = state.inbox.filter((r) => r.status === 'done');
  const hasHotErr = Boolean(state.diagnostics.hotReloadError);

  const buildStructuredPrompt = (req: InboxRequest): string => {
    const lines = [
      `[Vmotion Canvas Inbox ${req.id}]`,
      `工程路径: ${state.project.path} (${state.project.entryFile})`,
      `目标帧: F${req.frame} (${formatTimecode(req.frame, state.transport.fps)}, ${req.seconds.toFixed(3)}s)`,
      `命中节点: ${req.hitNodeId ?? '当前画布'} (${req.sourceRef ?? state.project.entryFile})`,
      `标注方式: ${req.maskKind}`,
      `修改要求: ${req.prompt}`,
    ];
    return lines.join('\n');
  };

  return (
    <>
      {/* 1. Quick Canvas Dispatch & MCP Connect */}
      <div className="card">
        <div className="card-title">
          <span>画布派单 · 指哪改哪</span>
          <button type="button" className="resolve-tl-tool" onClick={onOpenMcp}>
            MCP 配置
          </button>
        </div>
        <div className="field-grid-2">
          <button type="button" className="pill-btn cyan" style={{ justifyContent: 'center' }} onClick={() => onArmViewportTool('box')}>
            <BoxIcon size={11} /> 框选派单 (Q)
          </button>
          <button type="button" className="pill-btn" style={{ justifyContent: 'center' }} onClick={() => onArmViewportTool('brush')}>
            <BrushIcon size={11} /> 涂抹派单 (W)
          </button>
        </div>
        {state.overrides.length > 0 && (
          <div className="copilot-override-strip">
            <span className="card-sub" style={{ color: 'var(--text-primary)' }}>
              <strong>{state.overrides.length}</strong> 处可视化微调待写回
            </span>
            <button type="button" className="pill-btn primary" style={{ height: 21, padding: '0 7px', fontSize: 10 }} onClick={onOpenWriteback}>
              <DiffIcon size={10} /> 审阅写回
            </button>
          </div>
        )}
      </div>

      {/* 2. Hot-Reload Error (Auto-surfaced on top when broken) */}
      {hasHotErr && state.diagnostics.hotReloadError && (
        <div className="card copilot-error-card">
          <div className="card-title" style={{ color: '#f0b2b0' }}>
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
              <AlertIcon size={12} /> 热重载编译错误（已保留上一健康帧）
            </span>
          </div>
          <div className="mono" style={{ fontSize: 10.5, color: '#e28683' }}>
            {state.diagnostics.hotReloadError.file}:{state.diagnostics.hotReloadError.line}:{state.diagnostics.hotReloadError.col}
          </div>
          <div style={{ fontSize: 11, color: '#f5d0cf' }}>{state.diagnostics.hotReloadError.message}</div>
        </div>
      )}

      {/* 3. Active Inbox Queue */}
      <CollapsibleCard
        title={`协同批注队列 (${pendingItems.length})`}
        defaultOpen
        right={
          doneItems.length > 0 ? <span className="card-sub mono">已完成 {doneItems.length}</span> : undefined
        }
      >
        {state.inbox.length === 0 ? (
          <div className="card-sub" style={{ lineHeight: 1.5 }}>
            按 <span className="kbd">Q</span> 在画面框选问题区域，即可创建结构化批注交给外部 AI，或一键复制指令。
          </div>
        ) : (
          <div className="copilot-card-list">
            {state.inbox.map((req) => {
              const draft = customReplies[req.id] ?? '';
              const tc = formatTimecode(req.frame, state.transport.fps);
              const isDone = req.status === 'done';
              return (
                <article
                  key={req.id}
                  className={`copilot-card status-${req.status} ${isDone ? 'is-done' : ''}`}
                >
                  {/* Card Header: Timeline Badge + Status Dot & Timestamp */}
                  <div className="copilot-card-head">
                    <button
                      type="button"
                      className="copilot-tc-badge mono"
                      onClick={() => onSeekFrame(req.frame)}
                      title={`点击跳转到第 ${req.frame} 帧 (${tc})`}
                    >
                      <span className="copilot-tc-frame">F{req.frame}</span>
                      <span className="copilot-tc-sep">·</span>
                      <span>{tc}</span>
                    </button>

                    <div className="copilot-status-wrap">
                      <span className={`copilot-status-pill status-${req.status}`}>
                        <span className={`copilot-status-dot status-${req.status}`} />
                        {STATUS_LABEL[req.status] ?? req.status}
                      </span>
                      {req.createdAt && (
                        <span className="copilot-time mono">{req.createdAt}</span>
                      )}
                    </div>
                  </div>

                  {/* Prompt Body */}
                  <div className="copilot-prompt">{req.prompt}</div>

                  {/* Source & Node Metadata */}
                  <div className="copilot-source-row mono">
                    <span className="copilot-mask-chip">{MASK_LABEL[req.maskKind] ?? req.maskKind}</span>
                    <span className="copilot-source-path" title={`${req.hitNodeId ?? '当前视口'} · ${req.sourceRef ?? state.project.entryFile}`}>
                      {req.hitNodeId ?? '当前视口'} · {req.sourceRef ?? state.project.entryFile}
                    </span>
                  </div>

                  {/* Interactive Question Prompt */}
                  {req.question && (
                    <div className="inbox-question-box">
                      <div style={{ fontSize: 10.5, fontWeight: 500, color: '#ebc074' }}>
                        {req.question.prompt}
                      </div>
                      <div className="copilot-q-options">
                        {req.question.options.map((opt) => (
                          <button
                            key={opt.id}
                            type="button"
                            className="pill-btn copilot-q-opt"
                            onClick={() => onAnswerInboxQuestion(req.id, req.question!.id, opt.label)}
                          >
                            {opt.label}
                          </button>
                        ))}
                      </div>
                      <div style={{ display: 'flex', gap: 5 }}>
                        <input
                          type="text"
                          className="text-input"
                          placeholder="输入自定义补充回复…"
                          value={draft}
                          onChange={(e) => setCustomReplies((prev) => ({ ...prev, [req.id]: e.target.value }))}
                        />
                        <button
                          type="button"
                          className="pill-btn cyan"
                          disabled={!draft.trim()}
                          onClick={() => {
                            onAnswerInboxQuestion(req.id, req.question!.id, draft.trim());
                            setCustomReplies((prev) => ({ ...prev, [req.id]: '' }));
                          }}
                        >
                          回复
                        </button>
                      </div>
                    </div>
                  )}

                  {req.summary && (
                    <div className="copilot-summary">
                      {req.summary}
                    </div>
                  )}

                  {/* Clean Dedicated Action Bar */}
                  <div className="copilot-actions">
                    <button
                      type="button"
                      className="copilot-action-btn"
                      onClick={() => onCopyPrompt(buildStructuredPrompt(req))}
                      title="未连接 MCP 时可直接复制结构化指令贴给任意外部 AI"
                    >
                      <CopyIcon size={10} /> 复制指令
                    </button>
                    {!isDone ? (
                      <button
                        type="button"
                        className="copilot-action-btn resolve"
                        onClick={() => onResolveInbox(req.id)}
                      >
                        标记完成
                      </button>
                    ) : (
                      <span className="copilot-done-chip mono">#{req.id} 已归档</span>
                    )}
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </CollapsibleCard>

      {/* 4. Diagnostics, Visual Audit & Workspace Trust */}
      <CollapsibleCard
        title="视觉体检与目录信任"
        defaultOpen={hasHotErr || !state.trust.trusted}
        right={
          <button
            type="button"
            className="resolve-tl-tool"
            onClick={(e) => {
              e.stopPropagation();
              onRunAudit();
            }}
          >
            立即体检
          </button>
        }
      >
        <div className="field-row">
          <span className="card-sub" style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
            <span className={`copilot-audit-dot ${hasHotErr ? 'err' : 'ok'}`} />
            热重载守护 (&lt;50ms)
          </span>
          <span className={`tag ${hasHotErr ? 'crimson' : 'green'}`}>
            {hasHotErr ? '有错误' : '正常'}
          </span>
        </div>

        <div className="field-row">
          <span className="card-sub" style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
            <span className={`copilot-audit-dot ${state.diagnostics.lastDeterminismDiff === 0 ? 'ok' : 'idle'}`} />
            位级确定性校验
          </span>
          <span className={`tag mono ${state.diagnostics.lastDeterminismDiff === 0 ? 'green' : ''}`}>
            {state.diagnostics.lastDeterminismDiff === null
              ? '未运行'
              : `max_diff = ${state.diagnostics.lastDeterminismDiff}`}
          </span>
        </div>

        {state.diagnostics.auditWarnings.map((w) => (
          <div key={w.id} className="field-row" style={{ alignItems: 'flex-start' }}>
            <span className={`tag ${w.severity === 'error' ? 'crimson' : w.severity === 'warn' ? 'amber' : 'green'}`}>
              {w.code}
            </span>
            <span className="card-sub" style={{ flex: 1, lineHeight: 1.4 }}>
              {w.message}
            </span>
          </div>
        ))}

        <div className="copilot-trust-divider">
          <div className="field-row">
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 10.5, color: 'var(--text-primary)' }}>
              <ShieldIcon size={11} /> 目录安全策略
            </span>
            <span className={`tag ${state.trust.trusted ? 'green' : 'amber'}`}>
              {state.trust.trusted ? '已信任' : '安全预览'}
            </span>
          </div>
          <label className="field-row" style={{ cursor: 'pointer' }}>
            <span className="card-sub">允许 PythonLayer / WebLayer</span>
            <input
              type="checkbox"
              checked={state.trust.trusted && state.trust.allowPythonLayer}
              onChange={(e) => onUpdateTrust(e.target.checked, e.target.checked, e.target.checked)}
            />
          </label>
        </div>
      </CollapsibleCard>
    </>
  );
};

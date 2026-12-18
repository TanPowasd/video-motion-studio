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
          <div
            className="field-row"
            style={{
              padding: '6px 8px',
              background: 'var(--bg-input)',
              borderRadius: 3,
              border: '1px solid var(--border-subtle)',
            }}
          >
            <span className="card-sub" style={{ color: 'var(--text-primary)' }}>
              有 <strong>{state.overrides.length}</strong> 处可视化微调可写回源码
            </span>
            <button type="button" className="pill-btn primary" style={{ height: 21, padding: '0 7px', fontSize: 10 }} onClick={onOpenWriteback}>
              <DiffIcon size={10} /> 审阅写回
            </button>
          </div>
        )}
      </div>

      {/* 2. Hot-Reload Error (Auto-surfaced on top when broken) */}
      {hasHotErr && state.diagnostics.hotReloadError && (
        <div className="card" style={{ background: '#261717', borderBottomColor: 'rgba(201,72,68,0.4)' }}>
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
        title={`待处理批注 (${pendingItems.length})`}
        defaultOpen
        right={
          doneItems.length > 0 ? <span className="card-sub">已完成 {doneItems.length}</span> : undefined
        }
      >
        {state.inbox.length === 0 ? (
          <div className="card-sub">
            按 <span className="kbd">Q</span> 在画面框选问题区域，即可创建结构化批注交给外部 AI，或一键复制指令。
          </div>
        ) : (
          state.inbox.map((req) => {
            const draft = customReplies[req.id] ?? '';
            return (
              <div
                key={req.id}
                style={{
                  padding: 8,
                  background: '#1c1c20',
                  border: '1px solid var(--border-subtle)',
                  borderRadius: 3,
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 6,
                }}
              >
                <div className="field-row">
                  <button
                    type="button"
                    className="resolve-tl-tool mono"
                    style={{ height: 19, padding: '0 5px', fontSize: 10 }}
                    onClick={() => onSeekFrame(req.frame)}
                    title="跳转到该批注所在帧"
                  >
                    {req.id} · F{req.frame}
                  </button>
                  <span className={`tag ${req.status === 'question' ? 'amber' : req.status === 'done' ? 'green' : 'cyan'}`}>
                    {STATUS_LABEL[req.status] ?? req.status}
                  </span>
                </div>

                <div style={{ fontSize: 11.5, color: 'var(--text-primary)', lineHeight: 1.45 }}>
                  {req.prompt}
                </div>

                <div className="mono card-sub">
                  {req.hitNodeId ?? '当前视口'} · {req.sourceRef ?? state.project.entryFile}
                </div>

                {req.question && (
                  <div className="inbox-question-box">
                    <div style={{ fontSize: 11, fontWeight: 500, color: '#ebc074' }}>
                      {req.question.prompt}
                    </div>
                    {req.question.options.map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        className="pill-btn"
                        style={{
                          justifyContent: 'flex-start',
                          height: 'auto',
                          padding: '5px 8px',
                          whiteSpace: 'normal',
                          textAlign: 'left',
                        }}
                        onClick={() => onAnswerInboxQuestion(req.id, req.question!.id, opt.label)}
                      >
                        {opt.label}
                      </button>
                    ))}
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
                  <div className="card-sub" style={{ color: 'var(--accent-ai-text)' }}>
                    {req.summary}
                  </div>
                )}

                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                  <button
                    type="button"
                    className="resolve-tl-tool"
                    onClick={() => onCopyPrompt(buildStructuredPrompt(req))}
                    title="未连接 MCP 时可直接复制结构化指令贴给任意外部 AI"
                  >
                    <CopyIcon size={10} /> 复制指令
                  </button>
                  {req.status !== 'done' && (
                    <button type="button" className="resolve-tl-tool" onClick={() => onResolveInbox(req.id)}>
                      标记完成
                    </button>
                  )}
                </div>
              </div>
            );
          })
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
          <span className="card-sub">热重载守护 (&lt;50ms)</span>
          <span className={`tag ${hasHotErr ? 'crimson' : 'green'}`}>
            {hasHotErr ? '有错误' : '正常'}
          </span>
        </div>

        <div className="field-row">
          <span className="card-sub">位级确定性校验</span>
          <span className={`tag ${state.diagnostics.lastDeterminismDiff === 0 ? 'green' : ''}`}>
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

        <div
          style={{
            borderTop: '1px solid var(--border)',
            paddingTop: 8,
            display: 'flex',
            flexDirection: 'column',
            gap: 6,
          }}
        >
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

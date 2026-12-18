import React, { useState } from 'react';
import type { StudioState, ViewportTool } from '../ipc/types';
import { CollapsibleCard } from './CollapsibleCard';
import { AlertIcon, BoxIcon, BrushIcon, ShieldIcon } from './Icons';

interface InspectorMetaTabsProps {
  tab: 'perf' | 'inbox' | 'diagnostics';
  state: StudioState;
  onArmViewportTool: (tool: ViewportTool) => void;
  onAnswerInboxQuestion: (requestId: string, questionId: string, answer: string) => void;
  onResolveInbox: (requestId: string) => void;
  onRunAudit: () => void;
  onUpdateTrust: (trusted: boolean, allowPython: boolean, allowWeb: boolean) => void;
}

const PASS_COLORS = ['#38BDF8', '#E11D48', '#A78BFA', '#FBBF24', '#34D399', '#14B8A6'];

export const InspectorMetaTabs: React.FC<InspectorMetaTabsProps> = ({
  tab,
  state,
  onArmViewportTool,
  onAnswerInboxQuestion,
  onResolveInbox,
  onRunAudit,
  onUpdateTrust,
}) => {
  const [customReply, setCustomReply] = useState('');
  const totalPassMicros = Math.max(1, state.perf.passes.reduce((acc, p) => acc + p.micros, 0));

  if (tab === 'perf') {
    return (
      <CollapsibleCard
        title="Real-Time GPU Telemetry 帧剖析"
        right={<span className="tag green mono">{state.perf.fps.toFixed(1)} FPS</span>}
      >
        <div className="field-grid-3 mono">
          <div className="kpi-tile">
            <span className="card-sub">Frame</span>
            <span className="kpi-val">{(state.perf.totalMicros / 1000).toFixed(2)}ms</span>
          </div>
          <div className="kpi-tile">
            <span className="card-sub">VRAM</span>
            <span className="kpi-val">{state.perf.vramMb}MB</span>
          </div>
          <div className="kpi-tile">
            <span className="card-sub">Draws</span>
            <span className="kpi-val">{state.perf.drawCalls}</span>
          </div>
        </div>

        <div className="heatbar" title="FrameProfile PassTiming breakdown">
          {state.perf.passes.map((p, idx) => (
            <div
              key={p.name}
              style={{
                width: `${(p.micros / totalPassMicros) * 100}%`,
                background: PASS_COLORS[idx % PASS_COLORS.length],
              }}
              title={`${p.name}: ${(p.micros / 1000).toFixed(2)} ms`}
            />
          ))}
        </div>

        <div style={{ display: 'flex', flexDirection: 'column', gap: 5 }}>
          {state.perf.passes.map((p, idx) => {
            const pct = Math.round((p.micros / totalPassMicros) * 100);
            return (
              <div key={p.name} className="field-row">
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7, fontSize: 11 }}>
                  <span
                    style={{
                      width: 8,
                      height: 8,
                      borderRadius: 3,
                      background: PASS_COLORS[idx % PASS_COLORS.length],
                    }}
                  />
                  {p.name}
                </span>
                <span className="mono" style={{ fontSize: 10.5, color: 'var(--accent-cyan)' }}>
                  {(p.micros / 1000).toFixed(2)}ms <span className="card-sub">({pct}%)</span>
                </span>
              </div>
            );
          })}
        </div>

        <div className="field-row mono card-sub" style={{ borderTop: '1px solid var(--border)', paddingTop: 7 }}>
          <span>Particles: {state.perf.particleCount.toLocaleString()}</span>
          <span>Wires: {state.perf.wireframeEdges.toLocaleString()}</span>
        </div>
      </CollapsibleCard>
    );
  }

  if (tab === 'inbox') {
    return (
      <>
        <div className="card">
          <div className="card-title">
            <span>Canvas Inbox · 指哪改哪画布派单</span>
            <span className="kbd">I</span>
          </div>
          <div className="field-grid-2">
            <button type="button" className="pill-btn cyan" style={{ justifyContent: 'center' }} onClick={() => onArmViewportTool('box')}>
              <BoxIcon size={12} /> Box 框选 (B)
            </button>
            <button type="button" className="pill-btn primary" style={{ justifyContent: 'center' }} onClick={() => onArmViewportTool('brush')}>
              <BrushIcon size={12} /> Brush 涂抹 (P)
            </button>
          </div>
        </div>

        {state.inbox.map((req) => (
          <div key={req.id} className="card">
            <div className="card-title">
              <span className="mono" style={{ fontSize: 10.5 }}>
                {req.id} · F{req.frame}
              </span>
              <span className={`tag ${req.status === 'question' ? 'amber' : req.status === 'done' ? 'green' : 'cyan'}`}>
                {req.status.toUpperCase()}
              </span>
            </div>
            <div style={{ fontSize: 11.5, lineHeight: 1.45 }}>{req.prompt}</div>
            <div className="mono card-sub">
              {req.hitNodeId ?? 'viewport'} · {req.sourceRef ?? 'canvas'} · {req.createdAt}
            </div>

            {req.question && (
              <div className="inbox-question-box">
                <div style={{ fontSize: 11, fontWeight: 600, color: 'var(--accent-amber)' }}>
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
                      borderRadius: 'var(--radius-xs)',
                      padding: '6px 9px',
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
                    placeholder="Custom reply… 自定义回复"
                    value={customReply}
                    onChange={(e) => setCustomReply(e.target.value)}
                  />
                  <button
                    type="button"
                    className="pill-btn cyan"
                    disabled={!customReply.trim()}
                    onClick={() => {
                      onAnswerInboxQuestion(req.id, req.question!.id, customReply.trim());
                      setCustomReply('');
                    }}
                  >
                    Reply
                  </button>
                </div>
              </div>
            )}

            {req.summary && (
              <div className="card-sub" style={{ color: 'var(--accent-green)' }}>
                {req.summary}
              </div>
            )}
            {req.status !== 'done' && (
              <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
                <button type="button" className="pill-btn" onClick={() => onResolveInbox(req.id)}>
                  Mark Done 标记完成
                </button>
              </div>
            )}
          </div>
        ))}
      </>
    );
  }

  return (
    <>
      <CollapsibleCard
        title="Hot-Reload Status 热重载诊断"
        right={
          <span className={`tag ${state.diagnostics.hotReloadError ? 'crimson' : 'green'}`}>
            {state.diagnostics.hotReloadError ? 'ERROR' : 'HEALTHY'}
          </span>
        }
      >
        {state.diagnostics.hotReloadError ? (
          <div style={{ color: 'var(--accent-crimson)', fontSize: 11 }}>
            <div className="mono" style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
              <AlertIcon size={12} /> {state.diagnostics.hotReloadError.file}:{state.diagnostics.hotReloadError.line}:{state.diagnostics.hotReloadError.col}
            </div>
            <div style={{ marginTop: 4 }}>{state.diagnostics.hotReloadError.message}</div>
          </div>
        ) : (
          <div className="card-sub">No syntax/runtime errors. Live &lt;50ms hot-reload armed.</div>
        )}
      </CollapsibleCard>

      <CollapsibleCard
        title="Visual Audit 视觉与响度体检"
        right={
          <button type="button" className="pill-btn cyan" style={{ height: 22, padding: '0 8px' }} onClick={onRunAudit}>
            Run Audit
          </button>
        }
      >
        {state.diagnostics.lastDeterminismDiff !== null && (
          <div className="field-row">
            <span className="card-sub">determinism_max_diff</span>
            <span className={`tag ${state.diagnostics.lastDeterminismDiff === 0 ? 'green' : 'crimson'} mono`}>
              {state.diagnostics.lastDeterminismDiff}
            </span>
          </div>
        )}
        {state.diagnostics.auditWarnings.map((w) => (
          <div key={w.id} style={{ padding: '7px 9px', borderRadius: 'var(--radius-xs)', background: 'var(--bg-input)', border: '1px solid var(--border)' }}>
            <div className="field-row">
              <span className={`tag ${w.severity === 'error' ? 'crimson' : w.severity === 'warn' ? 'amber' : 'green'}`}>
                {w.code}
              </span>
              {w.frame !== undefined && <span className="mono card-sub">F{w.frame}</span>}
            </div>
            <div style={{ fontSize: 11, marginTop: 4, color: 'var(--text-secondary)' }}>{w.message}</div>
          </div>
        ))}
      </CollapsibleCard>

      <CollapsibleCard
        title={
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
            <ShieldIcon size={13} /> Workspace Trust 工作区信任
          </span>
        }
        right={
          <span className={`tag ${state.trust.trusted ? 'green' : 'amber'}`}>
            {state.trust.trusted ? 'TRUSTED' : 'RESTRICTED'}
          </span>
        }
      >
        <div className="mono card-sub" style={{ wordBreak: 'break-all' }}>{state.trust.workspacePath}</div>
        <label className="field-row" style={{ cursor: 'pointer' }}>
          <span>Allow &lt;PythonLayer&gt; SHM</span>
          <input
            type="checkbox"
            checked={state.trust.allowPythonLayer}
            onChange={(e) => onUpdateTrust(state.trust.trusted || e.target.checked, e.target.checked, state.trust.allowWebLayer)}
          />
        </label>
        <label className="field-row" style={{ cursor: 'pointer' }}>
          <span>Allow &lt;WebLayer&gt; WebView2</span>
          <input
            type="checkbox"
            checked={state.trust.allowWebLayer}
            onChange={(e) => onUpdateTrust(state.trust.trusted || e.target.checked, state.trust.allowPythonLayer, e.target.checked)}
          />
        </label>
        <button
          type="button"
          className={`pill-btn ${state.trust.trusted ? '' : 'primary'}`}
          style={{ justifyContent: 'center' }}
          onClick={() => onUpdateTrust(!state.trust.trusted, !state.trust.trusted, !state.trust.trusted)}
        >
          {state.trust.trusted ? 'Revoke Trust 撤销信任' : 'Trust Workspace 信任此工作区'}
        </button>
      </CollapsibleCard>
    </>
  );
};

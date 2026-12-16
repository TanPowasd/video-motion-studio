import React, { useState } from 'react';
import type { StudioState, ViewportTool } from '../ipc/types';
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

const PASS_COLORS = ['#38BDF8', '#E11D48', '#A855F7', '#F59E0B', '#22C55E', '#14B8A6'];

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
      <div className="card">
        <div className="card-title">
          <span>Real-Time GPU Telemetry 帧耗时剖析</span>
          <span className="tag green mono">{state.perf.fps.toFixed(1)} FPS</span>
        </div>
        <div className="field-grid-3 mono">
          <div><div className="card-sub">Frame Time</div><strong>{(state.perf.totalMicros / 1000).toFixed(2)} ms</strong></div>
          <div><div className="card-sub">VRAM</div><strong>{state.perf.vramMb} MB</strong></div>
          <div><div className="card-sub">Draw Calls</div><strong>{state.perf.drawCalls}</strong></div>
        </div>
        <div className="heatbar" title="FrameProfile PassTiming">
          {state.perf.passes.map((p, idx) => (
            <div
              key={p.name}
              style={{ width: `${(p.micros / totalPassMicros) * 100}%`, background: PASS_COLORS[idx % PASS_COLORS.length] }}
              title={`${p.name}: ${(p.micros / 1000).toFixed(2)} ms`}
            />
          ))}
        </div>
        {state.perf.passes.map((p, idx) => (
          <div key={p.name} className="field-row">
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
              <span style={{ width: 8, height: 8, borderRadius: 2, background: PASS_COLORS[idx % PASS_COLORS.length] }} />
              {p.name}
            </span>
            <span className="mono" style={{ color: 'var(--accent-cyan)' }}>{(p.micros / 1000).toFixed(2)} ms</span>
          </div>
        ))}
        <div className="field-row mono card-sub" style={{ borderTop: '1px solid var(--border)', paddingTop: 6 }}>
          <span>Particles: {state.perf.particleCount.toLocaleString()}</span>
          <span>Wires: {state.perf.wireframeEdges.toLocaleString()}</span>
        </div>
      </div>
    );
  }

  if (tab === 'inbox') {
    return (
      <>
        <div className="card">
          <div className="card-title"><span>New Canvas Inbox Request 画布派单</span></div>
          <div className="field-grid-2">
            <button type="button" className="pill-btn cyan" style={{ justifyContent: 'center' }} onClick={() => onArmViewportTool('box')}>
              <BoxIcon size={12} /> Box Mask 框选
            </button>
            <button type="button" className="pill-btn primary" style={{ justifyContent: 'center' }} onClick={() => onArmViewportTool('brush')}>
              <BrushIcon size={12} /> Brush 涂抹
            </button>
          </div>
        </div>

        {state.inbox.map((req) => (
          <div key={req.id} className="card">
            <div className="card-title">
              <span className="mono">{req.id} · F{req.frame}</span>
              <span className={`tag ${req.status === 'question' ? 'amber' : req.status === 'done' ? 'green' : 'cyan'}`}>
                {req.status.toUpperCase()}
              </span>
            </div>
            <div style={{ fontSize: 11.5 }}>{req.prompt}</div>
            <div className="mono card-sub">{req.hitNodeId ?? 'viewport'} · {req.sourceRef ?? 'canvas'} · {req.createdAt}</div>

            {req.question && (
              <div style={{ padding: 7, borderRadius: 3, background: 'rgba(245,158,11,0.1)', border: '1px solid rgba(245,158,11,0.4)', display: 'flex', flexDirection: 'column', gap: 5 }}>
                <div style={{ fontSize: 11, fontWeight: 600, color: '#fde68a' }}>{req.question.prompt}</div>
                {req.question.options.map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    className="pill-btn"
                    style={{ justifyContent: 'flex-start', height: 'auto', padding: '5px 8px', whiteSpace: 'normal', textAlign: 'left' }}
                    onClick={() => onAnswerInboxQuestion(req.id, req.question!.id, opt.label)}
                  >
                    {opt.label}
                  </button>
                ))}
                <div style={{ display: 'flex', gap: 4 }}>
                  <input type="text" className="text-input" placeholder="Custom answer…" value={customReply} onChange={(e) => setCustomReply(e.target.value)} />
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

            {req.summary && <div className="card-sub" style={{ color: '#86efac' }}>{req.summary}</div>}
            {req.status !== 'done' && (
              <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
                <button type="button" className="pill-btn" onClick={() => onResolveInbox(req.id)}>Mark Done 标记完成</button>
              </div>
            )}
          </div>
        ))}
      </>
    );
  }

  return (
    <>
      <div className="card">
        <div className="card-title">
          <span>Hot-Reload Status 热重载诊断</span>
          <span className={`tag ${state.diagnostics.hotReloadError ? 'crimson' : 'green'}`}>
            {state.diagnostics.hotReloadError ? 'ERROR' : 'HEALTHY'}
          </span>
        </div>
        {state.diagnostics.hotReloadError ? (
          <div style={{ color: '#fda4af', fontSize: 11 }}>
            <div className="mono">
              <AlertIcon size={12} /> {state.diagnostics.hotReloadError.file}:{state.diagnostics.hotReloadError.line}:{state.diagnostics.hotReloadError.col}
            </div>
            <div style={{ marginTop: 4 }}>{state.diagnostics.hotReloadError.message}</div>
          </div>
        ) : (
          <div className="card-sub">No syntax/runtime errors. Live &lt;50ms hot-reload ready.</div>
        )}
      </div>

      <div className="card">
        <div className="card-title">
          <span>Visual Audit 视觉与响度体检</span>
          <button type="button" className="pill-btn cyan" onClick={onRunAudit}>Run Audit 体检</button>
        </div>
        {state.diagnostics.lastDeterminismDiff !== null && (
          <div className="field-row">
            <span className="card-sub">determinism_max_diff</span>
            <span className={`tag ${state.diagnostics.lastDeterminismDiff === 0 ? 'green' : 'crimson'} mono`}>
              {state.diagnostics.lastDeterminismDiff}
            </span>
          </div>
        )}
        {state.diagnostics.auditWarnings.map((w) => (
          <div key={w.id} style={{ padding: '5px 7px', borderRadius: 4, background: 'var(--bg-input)', border: '1px solid var(--border)' }}>
            <div className="field-row">
              <span className={`tag ${w.severity === 'error' ? 'crimson' : w.severity === 'warn' ? 'amber' : 'green'}`}>{w.code}</span>
              {w.frame !== undefined && <span className="mono card-sub">F{w.frame}</span>}
            </div>
            <div style={{ fontSize: 11, marginTop: 3 }}>{w.message}</div>
          </div>
        ))}
      </div>

      <div className="card">
        <div className="card-title">
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}><ShieldIcon size={13} /> Workspace Trust 工作区信任</span>
          <span className={`tag ${state.trust.trusted ? 'green' : 'amber'}`}>{state.trust.trusted ? 'TRUSTED' : 'RESTRICTED'}</span>
        </div>
        <div className="mono card-sub" style={{ wordBreak: 'break-all' }}>{state.trust.workspacePath}</div>
        <label className="field-row" style={{ cursor: 'pointer' }}>
          <span>Allow &lt;PythonLayer&gt; SHM</span>
          <input type="checkbox" checked={state.trust.allowPythonLayer} onChange={(e) => onUpdateTrust(state.trust.trusted || e.target.checked, e.target.checked, state.trust.allowWebLayer)} />
        </label>
        <label className="field-row" style={{ cursor: 'pointer' }}>
          <span>Allow &lt;WebLayer&gt; WebView2</span>
          <input type="checkbox" checked={state.trust.allowWebLayer} onChange={(e) => onUpdateTrust(state.trust.trusted || e.target.checked, state.trust.allowPythonLayer, e.target.checked)} />
        </label>
        <button type="button" className={`pill-btn ${state.trust.trusted ? '' : 'primary'}`} style={{ justifyContent: 'center' }} onClick={() => onUpdateTrust(!state.trust.trusted, !state.trust.trusted, !state.trust.trusted)}>
          {state.trust.trusted ? 'Revoke Trust 撤销信任' : 'Trust Workspace 信任此工作区'}
        </button>
      </div>
    </>
  );
};

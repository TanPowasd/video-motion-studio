import React, { useCallback, useEffect, useState } from 'react';
import { ipcBridge } from './ipc/bridge';
import type {
  EditInspectorState,
  ExportJobConfig,
  ExportProgressEvent,
  ExportTarget,
  InspectorTab,
  StudioState,
  ViewportBounds,
  ViewportTool,
  WorkspaceMode,
  WritebackPlan,
} from './ipc/types';
import { TopBar } from './components/TopBar';
import { ViewportOverlay } from './components/ViewportOverlay';
import { TimelinePanel } from './components/TimelinePanel';
import { MusicWorkspace } from './components/MusicWorkspace';
import { InspectorPanel } from './components/InspectorPanel';
import { WritebackModal } from './components/WritebackModal';
import { ExportModal } from './components/ExportModal';

interface ToastMsg {
  id: number;
  level: 'info' | 'warn' | 'error';
  message: string;
}

export const App: React.FC = () => {
  const [state, setState] = useState<StudioState | null>(null);
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>('properties');
  const [vpTool, setVpTool] = useState<ViewportTool>('select');

  const [writebackOpen, setWritebackOpen] = useState(false);
  const [writebackLoading, setWritebackLoading] = useState(false);
  const [writebackPlan, setWritebackPlan] = useState<WritebackPlan | null>(null);

  const [exportOpen, setExportOpen] = useState(false);
  const [exportTarget, setExportTarget] = useState<ExportTarget>('mp4');
  const [exportProgress, setExportProgress] = useState<ExportProgressEvent | null>(null);

  const [toasts, setToasts] = useState<ToastMsg[]>([]);

  const pushToast = useCallback((level: 'info' | 'warn' | 'error', message: string) => {
    const id = Date.now() + Math.random();
    setToasts((prev) => [...prev.slice(-3), { id, level, message }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 3600);
  }, []);

  useEffect(() => {
    let mounted = true;
    ipcBridge
      .call('get_state', {})
      .then((snap) => {
        if (mounted) setState(snap);
      })
      .catch((err: Error) => pushToast('error', err.message));

    const unsub = ipcBridge.onEvent((ev) => {
      switch (ev.type) {
        case 'state_snapshot':
          setState(ev.payload);
          break;
        case 'transport_tick':
          setState((prev) => (prev ? { ...prev, transport: ev.payload } : prev));
          break;
        case 'perf_frame':
          setState((prev) => (prev ? { ...prev, perf: ev.payload } : prev));
          break;
        case 'scopes_update':
          setState((prev) =>
            prev ? { ...prev, editInspector: { ...prev.editInspector, scopes: ev.payload } } : prev,
          );
          break;
        case 'hot_reload_error':
          setState((prev) =>
            prev ? { ...prev, diagnostics: { ...prev.diagnostics, hotReloadError: ev.payload } } : prev,
          );
          break;
        case 'inbox_updated':
          setState((prev) => (prev ? { ...prev, inbox: ev.payload } : prev));
          break;
        case 'export_progress':
          setExportProgress(ev.payload);
          break;
        case 'toast':
          pushToast(ev.payload.level, ev.payload.message);
          break;
      }
    });

    return () => {
      mounted = false;
      unsub();
    };
  }, [pushToast]);

  // Global keyboard shortcuts (delegating straight to Rust IPC)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;

      if (e.code === 'Space') {
        e.preventDefault();
        if (state) void ipcBridge.call('transport_play', { playing: !state.transport.playing });
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z') {
        e.preventDefault();
        void ipcBridge.call(e.shiftKey ? 'redo' : 'undo', {});
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'y') {
        e.preventDefault();
        void ipcBridge.call('redo', {});
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        void ipcBridge.call('transport_step', { delta: e.shiftKey ? -10 : -1 });
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        void ipcBridge.call('transport_step', { delta: e.shiftKey ? 10 : 1 });
      } else if (e.key.toLowerCase() === 'h' && !e.ctrlKey && !e.metaKey) {
        if (state) void ipcBridge.call('set_agent_hold', { hold: !state.transport.agentOnHold });
      } else if (e.key === 'Escape') {
        setWritebackOpen(false);
        setExportOpen(false);
        setVpTool('select');
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [state]);

  const handleBoundsChange = useCallback((bounds: ViewportBounds) => {
    void ipcBridge.call('viewport_bounds', bounds);
  }, []);

  const handleWorkspaceChange = (mode: WorkspaceMode) => {
    if (mode === 'forge3d') setVpTool('orbit');
    else if (vpTool === 'orbit') setVpTool('select');
    void ipcBridge.call('set_workspace', { workspace: mode });
  };

  const openWriteback = () => {
    setWritebackOpen(true);
    setWritebackLoading(true);
    ipcBridge
      .call('writeback_plan', {})
      .then((plan) => setWritebackPlan(plan))
      .catch((err: Error) => pushToast('error', err.message))
      .finally(() => setWritebackLoading(false));
  };

  const openExport = (target?: ExportTarget) => {
    const inferred: ExportTarget =
      target ??
      (state?.workspace === 'forge3d'
        ? 'glb'
        : state?.workspace === 'music'
          ? 'music'
          : state?.workspace === 'edit'
            ? 'mp4'
            : 'mp4');
    setExportTarget(inferred);
    setExportProgress(null);
    setExportOpen(true);
  };

  if (!state) {
    return (
      <div className="studio-shell is-mock" style={{ alignItems: 'center', justifyContent: 'center' }}>
        <div className="mono" style={{ color: 'var(--accent-cyan)' }}>
          Connecting to Vmotion Studio Host…
        </div>
      </div>
    );
  }

  const handleEditPatch = (patch: Partial<EditInspectorState>) => {
    void ipcBridge.call('nle_op', {
      op: 'update_clip_effect',
      clipId: state.timeline.selectedClipId ?? 'master',
      patch,
    });
  };

  const handleStartExport = (cfg: ExportJobConfig) => {
    setExportProgress({ jobId: 'starting', status: 'running', progress: 0.05, message: 'Initializing export…' });
    void ipcBridge.call('export_start', cfg).catch((err: Error) => {
      setExportProgress({ jobId: 'err', status: 'error', progress: 0, message: err.message });
    });
  };

  return (
    <div className={`studio-shell ${ipcBridge.isNativeHost ? '' : 'is-mock'}`}>
      <TopBar
        project={state.project}
        workspace={state.workspace}
        transport={state.transport}
        trust={state.trust}
        overrideCount={state.overrides.length}
        onWorkspaceChange={handleWorkspaceChange}
        onOpenProject={(template) => void ipcBridge.call('open_project', { template })}
        onPlayToggle={() => void ipcBridge.call('transport_play', { playing: !state.transport.playing })}
        onLoopToggle={() => void ipcBridge.call('transport_loop', { loop: !state.transport.loop })}
        onStep={(delta) => void ipcBridge.call('transport_step', { delta })}
        onPreviewScale={(scale) => void ipcBridge.call('set_preview_scale', { scale })}
        onHoldToggle={() => void ipcBridge.call('set_agent_hold', { hold: !state.transport.agentOnHold })}
        onUndo={() => void ipcBridge.call('undo', {})}
        onRedo={() => void ipcBridge.call('redo', {})}
        onOpenWriteback={openWriteback}
        onOpenExport={() => openExport()}
        onTrustWorkspace={() =>
          void ipcBridge.call('set_trust', { trusted: true, allowPythonLayer: true, allowWebLayer: true })
        }
        onInspectTrust={() => setInspectorTab('diagnostics')}
      />

      <main className="studio-middle">
        <ViewportOverlay
          isNativeHost={ipcBridge.isNativeHost}
          workspace={state.workspace}
          project={state.project}
          tool={vpTool}
          hotReloadError={state.diagnostics.hotReloadError}
          onToolChange={setVpTool}
          onBoundsChange={handleBoundsChange}
          onViewportPointer={(payload) => void ipcBridge.call('viewport_pointer', payload)}
          onSubmitInbox={(payload) => {
            void ipcBridge.call('inbox_create', payload).then(() => {
              setInspectorTab('inbox');
              pushToast('info', 'Canvas Inbox request queued for AI Agent');
            });
          }}
          onOpenDiagnostics={() => setInspectorTab('diagnostics')}
        />

        <InspectorPanel
          state={state}
          activeTab={inspectorTab}
          onTabChange={setInspectorTab}
          onEditPatch={handleEditPatch}
          onSelectMotionNode={(nodeId) => void ipcBridge.call('select_motion_node', { nodeId })}
          onSetOverride={(nodeId, prop, value) => void ipcBridge.call('set_override', { nodeId, prop, value })}
          onClearOverride={(nodeId, prop) => void ipcBridge.call('clear_override', { nodeId, prop })}
          onUpdateMusicChannel={(channelId, patch) => void ipcBridge.call('music_update_channel', { channelId, patch })}
          onSelectForgeNode={(nodeId) => void ipcBridge.call('forge3d_select_node', { nodeId })}
          onUpdateForgeMaterial={(materialId, patch) => void ipcBridge.call('forge3d_update_material', { materialId, patch })}
          onSelectForgeAnim={(animationId) => void ipcBridge.call('forge3d_select_animation', { animationId })}
          onExportBlender={(generatePy) => void ipcBridge.call('forge3d_export_blender', { generatePy })}
          onArmViewportTool={(tool) => setVpTool(tool)}
          onAnswerInboxQuestion={(requestId, questionId, answer) =>
            void ipcBridge.call('inbox_answer', { requestId, questionId, answer })
          }
          onResolveInbox={(requestId) => void ipcBridge.call('inbox_resolve', { requestId })}
          onRunAudit={() =>
            void ipcBridge.call('run_visual_audit', {}).then((diag) =>
              setState((prev) => (prev ? { ...prev, diagnostics: diag } : prev)),
            )
          }
          onUpdateTrust={(trusted, allowPythonLayer, allowWebLayer) =>
            void ipcBridge.call('set_trust', { trusted, allowPythonLayer, allowWebLayer })
          }
        />
      </main>

      {state.workspace === 'music' ? (
        <MusicWorkspace
          music={state.music}
          transport={state.transport}
          onSelectPattern={(patternId) => void ipcBridge.call('music_select_pattern', { patternId })}
          onSetStepCount={(stepCount) => void ipcBridge.call('music_set_step_count', { stepCount })}
          onToggleStep={(channelId, stepIndex) => void ipcBridge.call('music_toggle_step', { channelId, stepIndex })}
          onSelectChannel={(channelId, patch) => void ipcBridge.call('music_update_channel', { channelId, patch: patch ?? {} })}
          onEditNote={(action, note) => void ipcBridge.call('music_edit_note', { action, note })}
          onSetMixer={(stripId, patch) => void ipcBridge.call('music_set_mixer', { stripId, patch })}
          onQuickExportMusic={() => openExport('music')}
        />
      ) : (
        <TimelinePanel
          workspace={state.workspace}
          timeline={state.timeline}
          transport={state.transport}
          forge3d={state.forge3d}
          onSeek={(frame) => void ipcBridge.call('transport_seek', { frame })}
          onSelectClip={(clipId) => void ipcBridge.call('select_clip', { clipId })}
          onTrackToggle={(trackId, field) => void ipcBridge.call('track_toggle', { trackId, field })}
          onNleOp={(op) => void ipcBridge.call('nle_op', op)}
          onSetOverride={(nodeId, prop, value) => void ipcBridge.call('set_override', { nodeId, prop, value })}
          onSelectAnimation={(animationId) => void ipcBridge.call('forge3d_select_animation', { animationId })}
        />
      )}

      <WritebackModal
        open={writebackOpen}
        plan={writebackPlan}
        loading={writebackLoading}
        onClose={() => setWritebackOpen(false)}
        onApply={(itemIds) => {
          void ipcBridge.call('writeback_apply', { itemIds }).then(() => setWritebackOpen(false));
        }}
      />

      <ExportModal
        open={exportOpen}
        initialTarget={exportTarget}
        project={state.project}
        progress={exportProgress}
        onClose={() => setExportOpen(false)}
        onStartExport={handleStartExport}
      />

      {toasts.length > 0 && (
        <div className="toast-stack" aria-live="polite">
          {toasts.map((t) => (
            <div key={t.id} className={`toast-item ${t.level}`}>
              {t.message}
            </div>
          ))}
        </div>
      )}
    </div>
  );
};

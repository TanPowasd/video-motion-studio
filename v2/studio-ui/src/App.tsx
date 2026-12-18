import React, { useCallback, useEffect, useMemo, useState } from 'react';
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
import { TopBar, type StudioTheme } from './components/TopBar';
import { ResolveSidebar } from './components/ResolveSidebar';
import type { ResolvePageId } from './components/ResolvePageBar';
import { ColorDeck } from './components/ColorDeck';
import { ViewportOverlay } from './components/ViewportOverlay';
import { TimelinePanel } from './components/TimelinePanel';
import { MusicWorkspace } from './components/MusicWorkspace';
import { InspectorPanel } from './components/InspectorPanel';
import { WritebackModal } from './components/WritebackModal';
import { ExportModal } from './components/ExportModal';
import { ProjectHome } from './components/ProjectHome';
import { McpConnectModal } from './components/McpConnectModal';
import { SplitHandle } from './components/SplitHandle';
import { CommandPalette, type PaletteCommand } from './components/CommandPalette';
import { buildPaletteCommands } from './components/paletteCommands';
import { ShortcutModal } from './components/ShortcutModal';
import { PanelBottomIcon, PanelRightIcon } from './components/Icons';
import { useStudioShortcuts } from './hooks/useStudioShortcuts';

interface ToastMsg {
  id: number;
  level: 'info' | 'warn' | 'error';
  message: string;
}

const SIDEBAR_DEFAULT = 236;
const SIDEBAR_MIN = 188;
const SIDEBAR_MAX = 360;
const INSPECTOR_DEFAULT = 336;
const INSPECTOR_MIN = 268;
const INSPECTOR_MAX = 500;
const BOTTOM_DEFAULT = 248;
const BOTTOM_MUSIC_DEFAULT = 312;
const BOTTOM_MIN = 176;
const BOTTOM_MAX = 460;

function readInitialTheme(): StudioTheme {
  try {
    const saved = window.localStorage.getItem('vmotion-studio-theme');
    if (saved === 'light' || saved === 'dark') return saved;
  } catch {
    // Ignore storage access restrictions inside embedded runtimes
  }
  return 'dark';
}

export const App: React.FC = () => {
  const [state, setState] = useState<StudioState | null>(null);
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>('properties');
  const [vpTool, setVpTool] = useState<ViewportTool>('select');

  const [theme, setTheme] = useState<StudioTheme>(readInitialTheme);
  const [zenMode, setZenMode] = useState(false);
  const [sidebarWidth, setSidebarWidth] = useState(SIDEBAR_DEFAULT);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [inspectorWidth, setInspectorWidth] = useState(INSPECTOR_DEFAULT);
  const [bottomHeight, setBottomHeight] = useState(BOTTOM_DEFAULT);
  const [inspectorCollapsed, setInspectorCollapsed] = useState(false);
  const [bottomCollapsed, setBottomCollapsed] = useState(false);
  const [resizeAxis, setResizeAxis] = useState<'col' | 'row' | null>(null);

  const [paletteOpen, setPaletteOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [homeOpen, setHomeOpen] = useState(false);
  const [homeInitialized, setHomeInitialized] = useState(false);
  const [mcpOpen, setMcpOpen] = useState(false);

  const [writebackOpen, setWritebackOpen] = useState(false);
  const [writebackLoading, setWritebackLoading] = useState(false);
  const [writebackPlan, setWritebackPlan] = useState<WritebackPlan | null>(null);

  const [exportOpen, setExportOpen] = useState(false);
  const [exportTarget, setExportTarget] = useState<ExportTarget>('mp4');
  const [exportProgress, setExportProgress] = useState<ExportProgressEvent | null>(null);

  const [toasts, setToasts] = useState<ToastMsg[]>([]);
  const [nativeFrameSeq, setNativeFrameSeq] = useState(0);
  const [colorPageActive, setColorPageActive] = useState(false);
  const [volume, setVolume] = useState(0.85);
  const [muted, setMuted] = useState(false);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      window.localStorage.setItem('vmotion-studio-theme', theme);
    } catch {
      // Ignore storage restrictions
    }
  }, [theme]);

  const pushToast = useCallback((level: 'info' | 'warn' | 'error', message: string) => {
    const id = Date.now() + Math.random();
    setToasts((prev) => [...prev.slice(-3), { id, level, message }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 3400);
  }, []);

  useEffect(() => {
    let mounted = true;
    ipcBridge
      .call('get_state', {})
      .then((snap) => {
        if (mounted) {
          setState(snap);
          if (!homeInitialized && snap.project.path.includes('vmotion-studio-default-tsx')) {
            setHomeOpen(true);
          }
          setHomeInitialized(true);
        }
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
        case 'viewport_frame_ready':
          setNativeFrameSeq(ev.payload.seq);
          break;
      }
    });

    return () => {
      mounted = false;
      unsub();
    };
  }, [pushToast]);

  const handleBoundsChange = useCallback((bounds: ViewportBounds) => {
    void ipcBridge.call('viewport_bounds', bounds);
  }, []);

  const handleWorkspaceChange = useCallback((mode: WorkspaceMode) => {
    setColorPageActive(false);
    setVpTool((prev) => (mode === 'forge3d' ? 'orbit' : prev === 'orbit' ? 'select' : prev));
    void ipcBridge.call('set_workspace', { workspace: mode });
  }, []);

  const handleSelectResolvePage = useCallback(
    (page: ResolvePageId) => {
      if (page === 'color') {
        setColorPageActive(true);
        setBottomCollapsed(false);
        return;
      }
      handleWorkspaceChange(page);
    },
    [handleWorkspaceChange],
  );

  const handleVolumeChange = useCallback((nextVol: number, nextMuted: boolean) => {
    setVolume(nextVol);
    setMuted(nextMuted);
    void ipcBridge.call('transport_set_volume', { volume: nextVol, muted: nextMuted });
  }, []);

  const openWriteback = useCallback(() => {
    setWritebackOpen(true);
    setWritebackLoading(true);
    ipcBridge
      .call('writeback_plan', {})
      .then((plan) => setWritebackPlan(plan))
      .catch((err: Error) => pushToast('error', err.message))
      .finally(() => setWritebackLoading(false));
  }, [pushToast]);

  const openExport = useCallback(
    (target?: ExportTarget) => {
      const inferred: ExportTarget =
        target ??
        (state?.workspace === 'forge3d'
          ? 'glb'
          : state?.workspace === 'music'
            ? 'music'
            : 'mp4');
      setExportTarget(inferred);
      setExportProgress(null);
      setExportOpen(true);
    },
    [state?.workspace],
  );

  const armQuickInbox = useCallback(() => {
    setVpTool('box');
    setInspectorTab('inbox');
    setInspectorCollapsed(false);
    setZenMode(false);
  }, []);

  useStudioShortcuts({
    state,
    onTogglePalette: useCallback(() => setPaletteOpen((v) => !v), []),
    onToggleZen: useCallback(() => setZenMode((v) => !v), []),
    onToggleShortcuts: useCallback(() => setShortcutsOpen((v) => !v), []),
    onSetVpTool: setVpTool,
    onArmQuickInbox: armQuickInbox,
    onToggleBottom: useCallback(() => {
      setZenMode(false);
      setBottomCollapsed((v) => !v);
    }, []),
    onToggleInspector: useCallback(() => {
      setZenMode(false);
      setInspectorCollapsed((v) => !v);
    }, []),
    onEscape: useCallback(() => {
      setPaletteOpen(false);
      setShortcutsOpen(false);
      setHomeOpen(false);
      setMcpOpen(false);
      setWritebackOpen(false);
      setExportOpen(false);
      setVpTool('select');
    }, []),
  });

  const paletteCommands = useMemo<PaletteCommand[]>(() => {
    if (!state) return [];
    return buildPaletteCommands({
      state,
      zenMode,
      theme,
      onWorkspaceChange: handleWorkspaceChange,
      onSetVpTool: setVpTool,
      onOpenWriteback: openWriteback,
      onOpenExport: openExport,
      onToggleZen: () => setZenMode((v) => !v),
      onToggleTheme: () => setTheme((t) => (t === 'dark' ? 'light' : 'dark')),
      onToggleInspector: () => {
        setZenMode(false);
        setInspectorCollapsed((v) => !v);
      },
      onToggleBottom: () => {
        setZenMode(false);
        setBottomCollapsed((v) => !v);
      },
      onOpenShortcuts: () => setShortcutsOpen(true),
      onDiagnosticsUpdated: (diag, tab) => {
        setState((p) => (p ? { ...p, diagnostics: diag } : p));
        setInspectorTab(tab);
      },
    });
  }, [state, zenMode, theme, handleWorkspaceChange, openWriteback, openExport]);

  if (!state) {
    return (
      <div className="studio-shell is-mock" style={{ alignItems: 'center', justifyContent: 'center' }}>
        <div className="mono" style={{ color: 'var(--accent-cyan)', fontSize: 12 }}>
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

  const handleDragMoveSelected = (dxPx: number, dyPx: number) => {
    if (state.workspace === 'motion') {
      const node =
        state.motionNodes.find((n) => n.id === state.selectedMotionNodeId) ??
        state.motionNodes.find((n) => typeof n.props.x === 'number' || typeof n.props.y === 'number');
      if (!node) return;
      if (typeof node.props.x === 'number') {
        void ipcBridge.call('set_override', {
          nodeId: node.id,
          prop: 'x',
          value: Math.round(node.props.x + dxPx),
        });
      }
      if (typeof node.props.y === 'number') {
        void ipcBridge.call('set_override', {
          nodeId: node.id,
          prop: 'y',
          value: Math.round(node.props.y + dyPx),
        });
      }
    } else if (state.workspace === 'edit' || colorPageActive) {
      handleEditPatch({
        transform: {
          ...state.editInspector.transform,
          x: Math.round(state.editInspector.transform.x + dxPx),
          y: Math.round(state.editInspector.transform.y + dyPx),
        },
      });
    }
  };

  const handleStartExport = (cfg: ExportJobConfig) => {
    setExportProgress({ jobId: 'starting', status: 'running', progress: 0.05, message: 'Initializing export…' });
    void ipcBridge.call('export_start', cfg).catch((err: Error) => {
      setExportProgress({ jobId: 'err', status: 'error', progress: 0, message: err.message });
    });
  };

  const showSidebar = !zenMode && !sidebarCollapsed;
  const showInspector = !zenMode && !inspectorCollapsed;
  const showBottom = !zenMode && !bottomCollapsed;
  const effectiveBottomH = Math.max(
    BOTTOM_MIN,
    Math.min(BOTTOM_MAX, state.workspace === 'music' ? Math.max(bottomHeight, 248) : bottomHeight),
  );
  const layoutKey = `${zenMode}:${sidebarCollapsed}:${sidebarWidth}:${inspectorCollapsed}:${bottomCollapsed}:${inspectorWidth}:${effectiveBottomH}:${state.trust.trusted}:${state.workspace}`;

  const shellStyle = {
    '--sidebar-w': `${sidebarWidth}px`,
    '--inspector-w': `${inspectorWidth}px`,
    '--bottom-h': `${effectiveBottomH}px`,
  } as React.CSSProperties;

  return (
    <div
      className={[
        'studio-shell',
        ipcBridge.isNativeHost ? '' : 'is-mock',
        resizeAxis === 'col' ? 'is-resizing' : '',
        resizeAxis === 'row' ? 'is-resizing-row' : '',
      ].join(' ')}
      style={shellStyle}
    >
      <TopBar
        project={state.project}
        activePage={colorPageActive ? 'color' : state.workspace}
        transport={state.transport}
        trust={state.trust}
        overrideCount={state.overrides.length}
        theme={theme}
        sidebarOpen={showSidebar}
        inspectorOpen={showInspector}
        bottomOpen={showBottom}
        zenMode={zenMode}
        onSelectPage={handleSelectResolvePage}
        onToggleSidebar={() => {
          setZenMode(false);
          setSidebarCollapsed((v) => !v);
        }}
        onToggleInspector={() => {
          setZenMode(false);
          setInspectorCollapsed((v) => !v);
        }}
        onToggleBottom={() => {
          setZenMode(false);
          setBottomCollapsed((v) => !v);
        }}
        onToggleZen={() => setZenMode((v) => !v)}
        onOpenProject={(template) => void ipcBridge.call('open_project', { template })}
        onHoldToggle={() => void ipcBridge.call('set_agent_hold', { hold: !state.transport.agentOnHold })}
        onUndo={() => void ipcBridge.call('undo', {})}
        onRedo={() => void ipcBridge.call('redo', {})}
        onOpenWriteback={openWriteback}
        onOpenExport={() => openExport()}
        onOpenHome={() => setHomeOpen(true)}
        onOpenMcp={() => setMcpOpen(true)}
        onToggleTheme={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
        onOpenPalette={() => setPaletteOpen(true)}
        onOpenShortcuts={() => setShortcutsOpen(true)}
        onTrustWorkspace={() =>
          void ipcBridge.call('set_trust', { trusted: true, allowPythonLayer: true, allowWebLayer: true })
        }
        onInspectTrust={() => {
          setZenMode(false);
          setInspectorCollapsed(false);
          setInspectorTab('diagnostics');
        }}
      />

      <main className="studio-middle">
        {showSidebar && (
          <>
            <ResolveSidebar
              state={state}
              onSelectClip={(clipId) => {
                void ipcBridge.call('select_clip', { clipId });
                const c = state.timeline.clips.find((x) => x.id === clipId);
                if (c) void ipcBridge.call('transport_seek', { frame: Math.round(c.startSec * state.transport.fps) });
              }}
              onSelectMotionNode={(nodeId) => void ipcBridge.call('select_motion_node', { nodeId })}
              onSelectForgeNode={(nodeId) => void ipcBridge.call('forge3d_select_node', { nodeId })}
              onSelectPattern={(patternId) => void ipcBridge.call('music_select_pattern', { patternId })}
              onOpenProject={(template) => void ipcBridge.call('open_project', { template })}
              onArmViewportTool={(tool) => setVpTool(tool)}
              onExportBlender={() => void ipcBridge.call('forge3d_export_blender', { generatePy: true })}
            />
            <SplitHandle
              orientation="vertical"
              onDelta={(dx) =>
                setSidebarWidth((w) => Math.max(SIDEBAR_MIN, Math.min(SIDEBAR_MAX, w + dx)))
              }
              onReset={() => setSidebarWidth(SIDEBAR_DEFAULT)}
              onCollapse={() => setSidebarCollapsed(true)}
              onDraggingChange={(d) => setResizeAxis(d ? 'col' : null)}
              collapseTitle="Collapse Left Drawer 折叠左侧池"
            />
          </>
        )}

        <ViewportOverlay
          isNativeHost={ipcBridge.isNativeHost}
          nativeFrameSeq={nativeFrameSeq}
          state={state}
          tool={vpTool}
          zenMode={zenMode}
          layoutKey={layoutKey}
          onToolChange={setVpTool}
          onQuickInbox={armQuickInbox}
          onExitZen={() => setZenMode(false)}
          onSeek={(frame) => void ipcBridge.call('transport_seek', { frame })}
          onPlayToggle={() => void ipcBridge.call('transport_play', { playing: !state.transport.playing })}
          onLoopToggle={() => void ipcBridge.call('transport_loop', { loop: !state.transport.loop })}
          onStep={(delta) => void ipcBridge.call('transport_step', { delta })}
          onPreviewScale={(scale) => void ipcBridge.call('set_preview_scale', { scale })}
          onBoundsChange={handleBoundsChange}
          onViewportPointer={(payload) => void ipcBridge.call('viewport_pointer', payload)}
          onDragMoveSelected={handleDragMoveSelected}
          volume={volume}
          muted={muted}
          onVolumeChange={handleVolumeChange}
          onSubmitInbox={(payload) => {
            void ipcBridge.call('inbox_create', payload).then(() => {
              setInspectorTab('inbox');
              setInspectorCollapsed(false);
              pushToast('info', 'Canvas Inbox request queued for AI Agent');
            });
          }}
          onOpenDiagnostics={() => {
            setZenMode(false);
            setInspectorCollapsed(false);
            setInspectorTab('diagnostics');
          }}
        />

        {showInspector && (
          <>
            <SplitHandle
              orientation="vertical"
              onDelta={(dx) =>
                setInspectorWidth((w) => Math.max(INSPECTOR_MIN, Math.min(INSPECTOR_MAX, w - dx)))
              }
              onReset={() => setInspectorWidth(INSPECTOR_DEFAULT)}
              onCollapse={() => setInspectorCollapsed(true)}
              onDraggingChange={(d) => setResizeAxis(d ? 'col' : null)}
              collapseTitle="Collapse Inspector 折叠属性栏 (])"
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
          </>
        )}

        {!zenMode && inspectorCollapsed && (
          <button
            type="button"
            className="dock-restore-btn right"
            onClick={() => setInspectorCollapsed(false)}
            title="Show Inspector (])"
          >
            <PanelRightIcon size={12} />
            <span>Inspector</span>
            <span className="kbd">]</span>
          </button>
        )}

        {!zenMode && bottomCollapsed && (
          <button
            type="button"
            className="dock-restore-btn bottom"
            onClick={() => setBottomCollapsed(false)}
            title="Show Timeline / Music Dock ([)"
          >
            <PanelBottomIcon size={12} />
            <span>{state.workspace === 'music' ? 'Music DAW' : 'Timeline'}</span>
            <span className="kbd">[</span>
          </button>
        )}
      </main>

      {showBottom && (
        <>
          <SplitHandle
            orientation="horizontal"
            onDelta={(dy) =>
              setBottomHeight((h) => Math.max(BOTTOM_MIN, Math.min(BOTTOM_MAX, h - dy)))
            }
            onReset={() =>
              setBottomHeight(state.workspace === 'music' ? BOTTOM_MUSIC_DEFAULT : BOTTOM_DEFAULT)
            }
            onCollapse={() => setBottomCollapsed(true)}
            onDraggingChange={(d) => setResizeAxis(d ? 'row' : null)}
            collapseTitle="Collapse Bottom Dock 折叠底栏 ([)"
          />

          {colorPageActive ? (
            <ColorDeck state={state.editInspector} onPatch={handleEditPatch} />
          ) : state.workspace === 'music' ? (
            <MusicWorkspace
              music={state.music}
              transport={state.transport}
              theme={theme}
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
              theme={theme}
              onSeek={(frame) => void ipcBridge.call('transport_seek', { frame })}
              onSelectClip={(clipId) => void ipcBridge.call('select_clip', { clipId })}
              onTrackToggle={(trackId, field) => void ipcBridge.call('track_toggle', { trackId, field })}
              onNleOp={(op) => void ipcBridge.call('nle_op', op)}
              onSetOverride={(nodeId, prop, value) => void ipcBridge.call('set_override', { nodeId, prop, value })}
              onSelectAnimation={(animationId) => void ipcBridge.call('forge3d_select_animation', { animationId })}
            />
          )}
        </>
      )}

      <ProjectHome
        open={homeOpen}
        currentProjectName={state.project.name}
        currentProjectPath={state.project.path}
        onClose={() => setHomeOpen(false)}
        onCreateTemplate={(template) => void ipcBridge.call('open_project', { template })}
        onOpenLocal={() => {
          setHomeOpen(false);
          void ipcBridge.call('open_project', {});
        }}
        onOpenMcp={() => setMcpOpen(true)}
      />

      <McpConnectModal
        open={mcpOpen}
        projectPath={state.project.path}
        entryFile={state.project.entryFile}
        agentOnHold={state.transport.agentOnHold}
        onToggleHold={() => void ipcBridge.call('set_agent_hold', { hold: !state.transport.agentOnHold })}
        onClose={() => setMcpOpen(false)}
      />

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

      <CommandPalette
        open={paletteOpen}
        commands={paletteCommands}
        onClose={() => setPaletteOpen(false)}
      />

      <ShortcutModal open={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />

      {toasts.length > 0 && (
        <div className="toast-stack" aria-live="polite">
          {toasts.map((t) => (
            <div key={t.id} className={`toast-item ${t.level}`}>
              <span className="toast-dot" />
              <span>{t.message}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};

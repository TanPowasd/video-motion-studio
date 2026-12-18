import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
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
import { MediaPoolPane, type LeftPaneTab } from './components/MediaPoolPane';
import { AePropertiesPane } from './components/AePropertiesPane';
import { AeWorkspaceDeck } from './components/AeWorkspaceDeck';
import { ResolvePageBar, type ResolvePageId } from './components/ResolvePageBar';
import { ColorDeck } from './components/ColorDeck';
import { ViewportOverlay } from './components/ViewportOverlay';
import { TimelinePanel } from './components/TimelinePanel';
import { MusicWorkspace } from './components/MusicWorkspace';
import { InspectorPanel } from './components/InspectorPanel';
import { WritebackModal } from './components/WritebackModal';
import { ExportModal } from './components/ExportModal';
import { McpConnectModal } from './components/McpConnectModal';
import { SplitHandle } from './components/SplitHandle';
import { CommandPalette, type PaletteCommand } from './components/CommandPalette';
import { buildPaletteCommands } from './components/paletteCommands';
import { ShortcutModal } from './components/ShortcutModal';
import { StudioContextMenu, type ContextMenuState, type ContextZone } from './components/StudioContextMenu';
import { useStudioShortcuts } from './hooks/useStudioShortcuts';

interface ToastMsg {
  id: number;
  level: 'info' | 'warn' | 'error';
  message: string;
}

const INSPECTOR_DEFAULT = 312;
const INSPECTOR_MIN = 260;
const INSPECTOR_MAX = 460;
const BOTTOM_MIN = 200;
const BOTTOM_MAX = 560;

export const App: React.FC = () => {
  const [state, setState] = useState<StudioState | null>(null);
  const [leftTab, setLeftTab] = useState<LeftPaneTab>('media');
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>('properties');
  const [vpTool, setVpTool] = useState<ViewportTool>('select');

  const [theme, setTheme] = useState<StudioTheme>('dark');
  const [zenMode, setZenMode] = useState(false);
  const [inspectorWidth, setInspectorWidth] = useState(INSPECTOR_DEFAULT);
  // DaVinci Resolve 20 Cut-Page default: Inspector CLOSED so Media Pool (50%) + Viewer (50%) breathe!
  const [inspectorCollapsed, setInspectorCollapsed] = useState(true);
  const [bottomHeight, setBottomHeight] = useState(() =>
    Math.max(260, Math.min(460, Math.round(window.innerHeight * 0.45))),
  );
  const [bottomCollapsed, setBottomCollapsed] = useState(false);
  const [resizeAxis, setResizeAxis] = useState<'col' | 'row' | null>(null);

  const [paletteOpen, setPaletteOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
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
  const [selectedAeLayerId, setSelectedAeLayerId] = useState<string | null>(null);
  const prevAeLayerCountRef = useRef(0);
  const [volume, setVolume] = useState(0.85);

  useEffect(() => {
    const layers = state?.editInspector.aeLayers ?? [];
    if (layers.length > prevAeLayerCountRef.current && layers.length > 0) {
      setSelectedAeLayerId(layers[layers.length - 1].id);
    } else if (
      selectedAeLayerId &&
      !layers.some((l) => l.id === selectedAeLayerId)
    ) {
      setSelectedAeLayerId(layers.length > 0 ? layers[layers.length - 1].id : null);
    }
    prevAeLayerCountRef.current = layers.length;
  }, [state?.editInspector.aeLayers, selectedAeLayerId]);
  const [muted, setMuted] = useState(false);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  // Block native WebView2 browser context menu & browser accelerators (Ctrl+P, Ctrl+R, F5, Alt+Left)
  // and open Vmotion Studio's own dark DaVinci/AE context menu instead!
  useEffect(() => {
    const onContextMenu = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)) {
        return;
      }
      e.preventDefault();
      let zone: ContextZone = 'timeline';
      if (target?.closest('.dr-media-pane')) zone = 'media';
      else if (target?.closest('.viewport-stage')) zone = 'viewer';
      else if (target?.closest('.ae-deck-body')) zone = 'ae';
      setContextMenu({ x: e.clientX, y: e.clientY, zone });
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.key === 'F5' ||
        ((e.ctrlKey || e.metaKey) && ['p', 'P', 'r', 'R', 's', 'S'].includes(e.key)) ||
        (e.altKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight'))
      ) {
        e.preventDefault();
      }
    };
    window.addEventListener('contextmenu', onContextMenu);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('contextmenu', onContextMenu);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, []);

  const pushToast = useCallback((level: 'info' | 'warn' | 'error', message: string) => {
    const id = Date.now() + Math.random();
    setToasts((prev) => [...prev.slice(-3), { id, level, message }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 3200);
  }, []);

  useEffect(() => {
    let mounted = true;
    ipcBridge
      .call('get_state', {})
      .then((snap) => {
        if (!mounted) return;
        setState(snap);
        if (snap.workspace === 'motion') {
          setLeftTab('ae');
          const firstAe = snap.editInspector.aeLayers?.[0]?.id ?? null;
          if (firstAe) setSelectedAeLayerId(firstAe);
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
    if (mode === 'motion') setLeftTab('ae');
    else if (mode === 'edit') setLeftTab('media');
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
        (state?.workspace === 'forge3d' ? 'glb' : state?.workspace === 'music' ? 'music' : 'mp4');
      setExportTarget(inferred);
      setExportProgress(null);
      setExportOpen(true);
    },
    [state?.workspace],
  );

  const armQuickInbox = useCallback(() => {
    setVpTool('box');
    setLeftTab('ai');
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
        setInspectorCollapsed(false);
      },
    });
  }, [state, zenMode, theme, handleWorkspaceChange, openWriteback, openExport]);

  if (!state) {
    return (
      <div className="studio-shell" style={{ alignItems: 'center', justifyContent: 'center' }}>
        <div className="mono" style={{ color: 'var(--text-muted)', fontSize: 11.5 }}>
          正在启动 Vmotion Studio…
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
    const aeLayers = state.editInspector.aeLayers ?? [];
    const activeAe = selectedAeLayerId ? aeLayers.find((l) => l.id === selectedAeLayerId) : null;
    if (activeAe) {
      void ipcBridge.call('nle_op', {
        op: 'update_ae_layer',
        layerId: activeAe.id,
        patch: { x: Math.round(activeAe.x + dxPx), y: Math.round(activeAe.y + dyPx) },
        timeSec: state.transport.seconds,
      });
      return;
    }
    if (state.workspace === 'motion' && state.motionNodes.length > 0) {
      const node =
        state.motionNodes.find((n) => n.id === state.selectedMotionNodeId) ??
        state.motionNodes.find((n) => typeof n.props.x === 'number' || typeof n.props.y === 'number');
      if (!node) return;
      if (typeof node.props.x === 'number') {
        void ipcBridge.call('set_override', { nodeId: node.id, prop: 'x', value: Math.round(node.props.x + dxPx) });
      }
      if (typeof node.props.y === 'number') {
        void ipcBridge.call('set_override', { nodeId: node.id, prop: 'y', value: Math.round(node.props.y + dyPx) });
      }
    } else {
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
    setExportProgress({ jobId: 'starting', status: 'running', progress: 0.05, message: '正在初始化渲染导出…' });
    void ipcBridge.call('export_start', cfg).catch((err: Error) => {
      setExportProgress({ jobId: 'err', status: 'error', progress: 0, message: err.message });
    });
  };

  const showMediaPool = !zenMode;
  const showInspector = !zenMode && !inspectorCollapsed;
  const showBottom = !zenMode && !bottomCollapsed;
  const effectiveBottomH = Math.max(BOTTOM_MIN, Math.min(BOTTOM_MAX, bottomHeight));
  const layoutKey = `${zenMode}:${inspectorCollapsed}:${bottomCollapsed}:${inspectorWidth}:${effectiveBottomH}:${state.trust.trusted}:${state.workspace}`;

  const shellStyle = {
    '--inspector-w': `${inspectorWidth}px`,
    '--bottom-h': `${effectiveBottomH}px`,
  } as React.CSSProperties;

  return (
    <div
      className={[
        'studio-shell',
        resizeAxis === 'col' ? 'is-resizing' : '',
        resizeAxis === 'row' ? 'is-resizing-row' : '',
      ].join(' ')}
      style={shellStyle}
    >
      <TopBar
        project={state.project}
        leftTab={leftTab}
        transport={state.transport}
        trust={state.trust}
        inspectorOpen={showInspector}
        zenMode={zenMode}
        onLeftTabChange={setLeftTab}
        onToggleInspector={() => {
          setZenMode(false);
          setInspectorCollapsed((v) => !v);
        }}
        onToggleZen={() => setZenMode((v) => !v)}
        onOpenProject={(template) => void ipcBridge.call('open_project', { template })}
        onUndo={() => void ipcBridge.call('undo', {})}
        onRedo={() => void ipcBridge.call('redo', {})}
        onOpenExport={() => openExport()}
        onTrustWorkspace={() =>
          void ipcBridge.call('set_trust', { trusted: true, allowPythonLayer: true, allowWebLayer: true })
        }
        onInspectTrust={() => {
          setZenMode(false);
          setInspectorCollapsed(false);
          setInspectorTab('diagnostics');
        }}
      />

      {/* Top 50%: Left 50% Media Pool / AE Properties + Right 50% Matte Viewer */}
      <main className="studio-middle">
        {showMediaPool &&
          (leftTab === 'ae' ? (
            <AePropertiesPane
              compact={showInspector}
              state={state}
              selectedAeLayerId={selectedAeLayerId}
              onSelectAeLayer={setSelectedAeLayerId}
              onNleOp={(op) => void ipcBridge.call('nle_op', op)}
              onEditPatch={handleEditPatch}
            />
          ) : (
            <MediaPoolPane
              tab={leftTab}
              compact={showInspector}
              state={state}
              onNleOp={(op) => void ipcBridge.call('nle_op', op)}
              onSelectClip={(clipId) => void ipcBridge.call('select_clip', { clipId })}
              onSelectMotionNode={(nodeId) => void ipcBridge.call('select_motion_node', { nodeId })}
              onArmViewportTool={(tool) => setVpTool(tool)}
              onOpenMcp={() => setMcpOpen(true)}
              onOpenProject={(template) => void ipcBridge.call('open_project', { template })}
            />
          ))}

        <ViewportOverlay
          isNativeHost={ipcBridge.isNativeHost}
          nativeFrameSeq={nativeFrameSeq}
          state={state}
          tool={vpTool}
          layoutKey={layoutKey}
          onToolChange={setVpTool}
          onPreviewScale={(scale) => void ipcBridge.call('set_preview_scale', { scale })}
          onBoundsChange={handleBoundsChange}
          onViewportPointer={(payload) => void ipcBridge.call('viewport_pointer', payload)}
          onDragMoveSelected={handleDragMoveSelected}
          onSubmitInbox={(payload) => {
            void ipcBridge.call('inbox_create', payload).then(() => {
              setLeftTab('ai');
              pushToast('info', '已派发画面批注到 AI Inbox');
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
              collapseTitle="收起检查器"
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
      </main>

      {/* Bottom 45%: Middle Spine + Dual Timeline (or Color Deck / Music DAW) */}
      {showBottom && (
        <>
          <SplitHandle
            orientation="horizontal"
            onDelta={(dy) =>
              setBottomHeight((h) => Math.max(BOTTOM_MIN, Math.min(BOTTOM_MAX, h - dy)))
            }
            onReset={() => setBottomHeight(Math.round(window.innerHeight * 0.45))}
            onCollapse={() => setBottomCollapsed(true)}
            onDraggingChange={(d) => setResizeAxis(d ? 'row' : null)}
            collapseTitle="收起时间轴"
          />

          {colorPageActive ? (
            <ColorDeck state={state.editInspector} onPatch={handleEditPatch} />
          ) : state.workspace === 'motion' ? (
            <AeWorkspaceDeck
              state={state}
              selectedAeLayerId={selectedAeLayerId}
              onSelectAeLayer={setSelectedAeLayerId}
              onPlayToggle={() => void ipcBridge.call('transport_play', { playing: !state.transport.playing })}
              onLoopToggle={() => void ipcBridge.call('transport_loop', { loop: !state.transport.loop })}
              onStep={(delta) => void ipcBridge.call('transport_step', { delta })}
              onSeek={(frame) => void ipcBridge.call('transport_seek', { frame })}
              onNleOp={(op) => void ipcBridge.call('nle_op', op)}
              onEditPatch={handleEditPatch}
            />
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
              vpTool={vpTool}
              volume={volume}
              muted={muted}
              onVpToolChange={setVpTool}
              onVolumeChange={handleVolumeChange}
              onPlayToggle={() => void ipcBridge.call('transport_play', { playing: !state.transport.playing })}
              onLoopToggle={() => void ipcBridge.call('transport_loop', { loop: !state.transport.loop })}
              onStep={(delta) => void ipcBridge.call('transport_step', { delta })}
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

      {/* Very Bottom 34px DaVinci Resolve 20 Page Bar */}
      <ResolvePageBar
        activePage={colorPageActive ? 'color' : state.workspace}
        onSelectPage={handleSelectResolvePage}
        onOpenDeliver={() => openExport()}
        onOpenProjectManager={() => void ipcBridge.call('open_project', {})}
        onOpenShortcuts={() => setShortcutsOpen(true)}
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

      <StudioContextMenu
        menu={contextMenu}
        state={state}
        inspectorOpen={showInspector}
        zenMode={zenMode}
        onClose={() => setContextMenu(null)}
        onNleOp={(op) => void ipcBridge.call('nle_op', op)}
        onUndo={() => void ipcBridge.call('undo', {})}
        onRedo={() => void ipcBridge.call('redo', {})}
        onPreviewScale={(scale) => void ipcBridge.call('set_preview_scale', { scale })}
        onToggleInspector={() => {
          setZenMode(false);
          setInspectorCollapsed((v) => !v);
        }}
        onToggleZen={() => setZenMode((v) => !v)}
        onOpenExport={() => openExport()}
        onOpenProject={(template) => void ipcBridge.call('open_project', { template })}
      />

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

import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ipcBridge } from './ipc/bridge';
import type {
  EditInspectorState,
  ExportJobConfig,
  ExportProgressEvent,
  ExportTarget,
  InspectorTab,
  NleToolMode,
  StudioState,
  ViewportBounds,
  ViewportTool,
  WorkspaceMode,
  WritebackPlan,
} from './ipc/types';
import type { StudioPage } from './config/keybindings';
import { TopBar } from './components/TopBar';
import { LeftRail } from './components/LeftRail';
import { AeWorkspaceDeck } from './components/AeWorkspaceDeck';
import { ResolvePageBar } from './components/ResolvePageBar';
import { ColorDeck } from './components/ColorDeck';
import { ViewportOverlay } from './components/ViewportOverlay';
import { TimelinePanel } from './components/TimelinePanel';
import { MusicWorkspace } from './components/MusicWorkspace';
import { OverviewStoryboardDeck } from './components/OverviewStoryboardDeck';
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

interface PageLayoutState {
  leftWidth: number;
  leftCollapsed: boolean;
  rightWidth: number;
  rightCollapsed: boolean;
  bottomHeight: number;
  bottomCollapsed: boolean;
}

const LAYOUT_STORAGE_KEY = 'vmotion.studio.pageLayout.v2';

const DEFAULT_PAGE_LAYOUTS: Record<StudioPage, PageLayoutState> = {
  edit: { leftWidth: 252, leftCollapsed: false, rightWidth: 292, rightCollapsed: false, bottomHeight: 280, bottomCollapsed: false },
  motion: { leftWidth: 244, leftCollapsed: false, rightWidth: 296, rightCollapsed: false, bottomHeight: 272, bottomCollapsed: false },
  color: { leftWidth: 240, leftCollapsed: false, rightWidth: 292, rightCollapsed: false, bottomHeight: 264, bottomCollapsed: false },
  music: { leftWidth: 232, leftCollapsed: false, rightWidth: 284, rightCollapsed: false, bottomHeight: 332, bottomCollapsed: false },
  forge3d: { leftWidth: 244, leftCollapsed: false, rightWidth: 292, rightCollapsed: false, bottomHeight: 168, bottomCollapsed: false },
  overview: { leftWidth: 244, leftCollapsed: false, rightWidth: 300, rightCollapsed: false, bottomHeight: 196, bottomCollapsed: false },
};

function loadInitialLayouts(): Record<StudioPage, PageLayoutState> {
  try {
    const raw = window.localStorage.getItem(LAYOUT_STORAGE_KEY);
    if (!raw) return DEFAULT_PAGE_LAYOUTS;
    const parsed = JSON.parse(raw) as Partial<Record<StudioPage, Partial<PageLayoutState>>>;
    return {
      edit: { ...DEFAULT_PAGE_LAYOUTS.edit, ...(parsed.edit ?? {}) },
      motion: { ...DEFAULT_PAGE_LAYOUTS.motion, ...(parsed.motion ?? {}) },
      color: { ...DEFAULT_PAGE_LAYOUTS.color, ...(parsed.color ?? {}) },
      music: { ...DEFAULT_PAGE_LAYOUTS.music, ...(parsed.music ?? {}) },
      forge3d: { ...DEFAULT_PAGE_LAYOUTS.forge3d, ...(parsed.forge3d ?? {}) },
      overview: { ...DEFAULT_PAGE_LAYOUTS.overview, ...(parsed.overview ?? {}) },
    };
  } catch {
    return DEFAULT_PAGE_LAYOUTS;
  }
}

const LEFT_MIN = 200;
const LEFT_MAX = 400;
const RIGHT_MIN = 240;
const RIGHT_MAX = 420;
const BOTTOM_MIN = 156;
const BOTTOM_MAX = 520;

export const App: React.FC = () => {
  const [state, setState] = useState<StudioState | null>(null);
  const [activePage, setActivePage] = useState<StudioPage>('edit');
  const [inspectorTab, setInspectorTab] = useState<InspectorTab>('properties');
  const [vpTool, setVpTool] = useState<ViewportTool>('select');
  const [nleTool, setNleTool] = useState<NleToolMode>('select');
  const [snapBeat, setSnapBeat] = useState(true);

  const [zenMode, setZenMode] = useState(false);
  const [layouts, setLayouts] = useState<Record<StudioPage, PageLayoutState>>(loadInitialLayouts);
  const [winSize, setWinSize] = useState(() => ({ w: window.innerWidth, h: window.innerHeight }));
  const [resizeAxis, setResizeAxis] = useState<'col' | 'row' | null>(null);
  const [viewResetToken, setViewResetToken] = useState(0);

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
  const [selectedAeLayerId, setSelectedAeLayerId] = useState<string | null>(null);
  const prevAeLayerCountRef = useRef<number | null>(null);
  const [volume, setVolume] = useState(0.85);
  const [muted, setMuted] = useState(false);

  const pageLayout = layouts[activePage];

  const patchPageLayout = useCallback(
    (patch: Partial<PageLayoutState>, targetPage?: StudioPage) => {
      const key = targetPage ?? activePage;
      setLayouts((prev) => {
        const next = { ...prev, [key]: { ...prev[key], ...patch } };
        try {
          window.localStorage.setItem(LAYOUT_STORAGE_KEY, JSON.stringify(next));
        } catch {
          // ignore quota error
        }
        return next;
      });
    },
    [activePage],
  );

  useEffect(() => {
    document.documentElement.dataset.theme = 'dark';
    const onResize = () => setWinSize({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  useEffect(() => {
    const layers = state?.editInspector.aeLayers ?? [];
    if (prevAeLayerCountRef.current === null) {
      if (state) prevAeLayerCountRef.current = layers.length;
      return;
    }
    if (layers.length > prevAeLayerCountRef.current && layers.length > 0) {
      setSelectedAeLayerId(layers[layers.length - 1].id);
    } else if (selectedAeLayerId && !layers.some((l) => l.id === selectedAeLayerId)) {
      setSelectedAeLayerId(layers.length > 0 ? layers[layers.length - 1].id : null);
    }
    prevAeLayerCountRef.current = layers.length;
  }, [state, selectedAeLayerId]);

  // Native dark context menu (correctly matching .viewport-stage / .left-rail / .ae-deck-body)
  useEffect(() => {
    const onContextMenu = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)) {
        return;
      }
      e.preventDefault();
      let zone: ContextZone = 'timeline';
      if (target?.closest('.viewport-stage')) zone = 'viewer';
      else if (target?.closest('.left-rail')) zone = 'media';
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
        setActivePage(snap.workspace);
        if (snap.workspace === 'motion') {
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

  const handleSelectPage = useCallback((page: StudioPage) => {
    setActivePage(page);
    setNleTool('select');
    const backendWs: WorkspaceMode = page === 'color' ? 'edit' : page;
    setVpTool((prev) =>
      page === 'forge3d' ? 'orbit' : page === 'overview' ? 'select' : prev === 'orbit' ? 'select' : prev,
    );
    if (page === 'overview') {
      setInspectorTab('properties');
    }
    void ipcBridge.call('set_workspace', { workspace: backendWs });
  }, []);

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
        (activePage === 'forge3d' ? 'glb' : activePage === 'music' ? 'music' : 'mp4');
      setExportTarget(inferred);
      setExportProgress(null);
      setExportOpen(true);
    },
    [activePage],
  );

  const handleOpenCopilot = useCallback(() => {
    setZenMode(false);
    setInspectorTab('copilot');
    patchPageLayout({ rightCollapsed: false });
  }, [patchPageLayout]);

  const handleDeleteSelected = useCallback(
    (ripple: boolean) => {
      if (!state) return;
      if (activePage === 'motion' && selectedAeLayerId) {
        void ipcBridge.call('nle_op', { op: 'delete_ae_layer', layerId: selectedAeLayerId });
        setSelectedAeLayerId(null);
        pushToast('info', '已删除选中的 AE 图层');
        return;
      }
      const clip = state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId);
      if (clip) {
        void ipcBridge.call('nle_op', { op: 'ripple_delete', trackId: clip.trackId, clipId: clip.id });
        pushToast('info', ripple ? `已波纹删除「${clip.label}」` : `已删除片段「${clip.label}」`);
      }
    },
    [state, activePage, selectedAeLayerId, pushToast],
  );

  const handleEditPatch = useCallback(
    (patch: Partial<EditInspectorState>, coalesceKey?: string) => {
      if (!state) return;
      void ipcBridge.call('nle_op', {
        op: 'update_clip_effect',
        clipId: state.timeline.selectedClipId ?? 'master',
        patch,
        coalesceKey,
      });
    },
    [state],
  );

  const handleResetSelectedTransform = useCallback(() => {
    if (!state) return;
    if (activePage === 'motion' && selectedAeLayerId) {
      void ipcBridge.call('nle_op', {
        op: 'update_ae_layer',
        layerId: selectedAeLayerId,
        patch: {
          x: Math.round(state.project.width * 0.5),
          y: Math.round(state.project.height * 0.5),
          rotationDeg: 0,
        },
        timeSec: state.transport.seconds,
      });
      pushToast('info', '已复位 AE 图层位置与旋转');
      return;
    }
    handleEditPatch({
      transform: {
        ...state.editInspector.transform,
        x: 0,
        y: 0,
        scale: 1,
        rotationDeg: 0,
      },
    });
    pushToast('info', '已复位画面变换');
  }, [state, activePage, selectedAeLayerId, handleEditPatch, pushToast]);

  const handleOpenProject = useCallback((template?: string) => {
    void ipcBridge.call('open_project', { template }).then((snap) => {
      setActivePage(snap.workspace);
    });
  }, []);

  useStudioShortcuts({
    state,
    activePage,
    selectedAeLayerId,
    onSelectPage: handleSelectPage,
    onTogglePalette: useCallback(() => setPaletteOpen((v) => !v), []),
    onToggleZen: useCallback(() => setZenMode((v) => !v), []),
    onToggleShortcuts: useCallback(() => setShortcutsOpen((v) => !v), []),
    onOpenExport: useCallback(() => openExport(), [openExport]),
    onOpenWriteback: openWriteback,
    onImportMedia: useCallback(() => void ipcBridge.call('nle_op', { op: 'import_media', autoAppend: false }), []),
    onSetVpTool: setVpTool,
    onSetNleTool: setNleTool,
    onToggleSnap: useCallback(() => setSnapBeat((v) => !v), []),
    onDeleteSelected: handleDeleteSelected,
    onToggleLeft: useCallback(() => {
      setZenMode(false);
      patchPageLayout({ leftCollapsed: !pageLayout.leftCollapsed });
    }, [patchPageLayout, pageLayout.leftCollapsed]),
    onToggleBottom: useCallback(() => {
      setZenMode(false);
      patchPageLayout({ bottomCollapsed: !pageLayout.bottomCollapsed });
    }, [patchPageLayout, pageLayout.bottomCollapsed]),
    onToggleInspector: useCallback(() => {
      setZenMode(false);
      patchPageLayout({ rightCollapsed: !pageLayout.rightCollapsed });
    }, [patchPageLayout, pageLayout.rightCollapsed]),
    onEscape: useCallback(() => {
      setPaletteOpen(false);
      setShortcutsOpen(false);
      setMcpOpen(false);
      setWritebackOpen(false);
      setExportOpen(false);
      setContextMenu(null);
      setVpTool('select');
      setNleTool('select');
    }, []),
  });

  const paletteCommands = useMemo<PaletteCommand[]>(() => {
    if (!state) return [];
    return buildPaletteCommands({
      state,
      zenMode,
      onSelectPage: handleSelectPage,
      onSetVpTool: setVpTool,
      onOpenWriteback: openWriteback,
      onOpenExport: openExport,
      onToggleZen: () => setZenMode((v) => !v),
      onToggleLeft: () => {
        setZenMode(false);
        patchPageLayout({ leftCollapsed: !pageLayout.leftCollapsed });
      },
      onToggleInspector: () => {
        setZenMode(false);
        patchPageLayout({ rightCollapsed: !pageLayout.rightCollapsed });
      },
      onToggleBottom: () => {
        setZenMode(false);
        patchPageLayout({ bottomCollapsed: !pageLayout.bottomCollapsed });
      },
      onOpenShortcuts: () => setShortcutsOpen(true),
      onDiagnosticsUpdated: (diag) => {
        setState((p) => (p ? { ...p, diagnostics: diag } : p));
        setInspectorTab('copilot');
        patchPageLayout({ rightCollapsed: false });
      },
    });
  }, [state, zenMode, handleSelectPage, openWriteback, openExport, patchPageLayout, pageLayout]);

  if (!state) {
    return (
      <div className="studio-shell" style={{ alignItems: 'center', justifyContent: 'center' }}>
        <div className="mono" style={{ color: 'var(--text-muted)', fontSize: 11.5 }}>
          正在启动 Vmotion Studio…
        </div>
      </div>
    );
  }

  const handleStartExport = (cfg: ExportJobConfig) => {
    setExportProgress({ jobId: 'starting', status: 'running', progress: 0.05, message: '正在初始化渲染导出…' });
    void ipcBridge.call('export_start', cfg).catch((err: Error) => {
      setExportProgress({ jobId: 'err', status: 'error', progress: 0, message: err.message });
    });
  };

  const showLeft = !zenMode && !pageLayout.leftCollapsed;
  const showRight = !zenMode && !pageLayout.rightCollapsed;
  const showBottom = !zenMode && !pageLayout.bottomCollapsed;

  // Responsive clamps so the primary Viewer NEVER gets crushed at 1280×720!
  const minViewerW = winSize.w < 1340 ? 480 : 560;
  let effectiveLeftW = Math.max(LEFT_MIN, Math.min(LEFT_MAX, pageLayout.leftWidth));
  let effectiveRightW = Math.max(RIGHT_MIN, Math.min(RIGHT_MAX, pageLayout.rightWidth));
  if (showLeft && showRight && winSize.w - effectiveLeftW - effectiveRightW - 12 < minViewerW) {
    const budget = Math.max(LEFT_MIN + RIGHT_MIN, winSize.w - minViewerW - 12);
    const ratio = budget / (effectiveLeftW + effectiveRightW);
    effectiveLeftW = Math.max(LEFT_MIN, Math.floor(effectiveLeftW * ratio));
    effectiveRightW = Math.max(RIGHT_MIN, Math.floor(effectiveRightW * ratio));
  }
  const maxResponsiveBottom = Math.max(BOTTOM_MIN, Math.round(winSize.h * 0.44));
  const effectiveBottomH = Math.max(BOTTOM_MIN, Math.min(BOTTOM_MAX, maxResponsiveBottom, pageLayout.bottomHeight));

  const pendingInboxCount = state.inbox.filter((r) => r.status !== 'done').length;
  const hasInboxQuestion = state.inbox.some((r) => r.status === 'question');
  const layoutKey = `${zenMode}:${activePage}:${showLeft}:${showRight}:${showBottom}:${effectiveLeftW}:${effectiveRightW}:${effectiveBottomH}:${state.trust.trusted}`;

  const shellStyle = {
    '--left-w': `${effectiveLeftW}px`,
    '--inspector-w': `${effectiveRightW}px`,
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
        activePage={activePage}
        transport={state.transport}
        trust={state.trust}
        pendingInboxCount={pendingInboxCount}
        hasInboxQuestion={hasInboxQuestion}
        overridesCount={state.overrides.length}
        leftOpen={showLeft}
        bottomOpen={showBottom}
        rightOpen={showRight}
        copilotOpen={showRight && inspectorTab === 'copilot'}
        zenMode={zenMode}
        onOpenProject={handleOpenProject}
        onUndo={() => void ipcBridge.call('undo', {})}
        onRedo={() => void ipcBridge.call('redo', {})}
        onOpenCopilot={handleOpenCopilot}
        onOpenWriteback={openWriteback}
        onToggleHold={() => void ipcBridge.call('set_agent_hold', { hold: !state.transport.agentOnHold })}
        onToggleLeft={() => {
          setZenMode(false);
          patchPageLayout({ leftCollapsed: !pageLayout.leftCollapsed });
        }}
        onToggleBottom={() => {
          setZenMode(false);
          patchPageLayout({ bottomCollapsed: !pageLayout.bottomCollapsed });
        }}
        onToggleRight={() => {
          setZenMode(false);
          patchPageLayout({ rightCollapsed: !pageLayout.rightCollapsed });
        }}
        onToggleZen={() => setZenMode((v) => !v)}
        onOpenPalette={() => setPaletteOpen(true)}
        onOpenExport={() => openExport()}
        onTrustWorkspace={() =>
          void ipcBridge.call('set_trust', { trusted: true, allowPythonLayer: true, allowWebLayer: true })
        }
        onInspectTrust={handleOpenCopilot}
      />

      {/* Stage-First 3-Column Middle Workspace: Context Left Rail | Hero Viewer | Right Inspector */}
      <main className="studio-middle">
        {showLeft && (
          <>
            <LeftRail
              page={activePage}
              state={state}
              selectedAeLayerId={selectedAeLayerId}
              onSelectAeLayer={setSelectedAeLayerId}
              onSelectClip={(clipId) => void ipcBridge.call('select_clip', { clipId })}
              onSelectMotionNode={(nodeId) => void ipcBridge.call('select_motion_node', { nodeId })}
              onSelectMusicPattern={(patternId) => void ipcBridge.call('music_select_pattern', { patternId })}
              onSelectMusicChannel={(channelId) => void ipcBridge.call('music_update_channel', { channelId, patch: {} })}
              onSelectForgeNode={(nodeId) => void ipcBridge.call('forge3d_select_node', { nodeId })}
              onSelectForgeAnim={(animationId) => void ipcBridge.call('forge3d_select_animation', { animationId })}
              onNleOp={(op) => void ipcBridge.call('nle_op', op)}
              onEditPatch={handleEditPatch}
              onOpenProject={handleOpenProject}
              onSeekFrame={(frame) => void ipcBridge.call('transport_seek', { frame })}
              onJumpPage={handleSelectPage}
            />
            <SplitHandle
              orientation="vertical"
              onDelta={(dx) =>
                patchPageLayout({ leftWidth: Math.max(LEFT_MIN, Math.min(LEFT_MAX, pageLayout.leftWidth + dx)) })
              }
              onReset={() => patchPageLayout({ leftWidth: DEFAULT_PAGE_LAYOUTS[activePage].leftWidth })}
              onCollapse={() => patchPageLayout({ leftCollapsed: true })}
              onDraggingChange={(d) => setResizeAxis(d ? 'col' : null)}
              collapseTitle="折叠左侧栏"
            />
          </>
        )}

        <ViewportOverlay
          isNativeHost={ipcBridge.isNativeHost}
          nativeFrameSeq={nativeFrameSeq}
          page={activePage}
          state={state}
          selectedAeLayerId={selectedAeLayerId}
          tool={vpTool}
          zenMode={zenMode}
          volume={volume}
          muted={muted}
          layoutKey={layoutKey}
          viewResetToken={viewResetToken}
          onToolChange={setVpTool}
          onPreviewScale={(scale) => void ipcBridge.call('set_preview_scale', { scale })}
          onVolumeChange={handleVolumeChange}
          onSeek={(frame) => void ipcBridge.call('transport_seek', { frame })}
          onPlayToggle={() => void ipcBridge.call('transport_play', { playing: !state.transport.playing })}
          onLoopToggle={() => void ipcBridge.call('transport_loop', { loop: !state.transport.loop })}
          onStep={(delta) => void ipcBridge.call('transport_step', { delta })}
          onToggleZen={() => setZenMode((v) => !v)}
          onExitZen={() => setZenMode(false)}
          onBoundsChange={handleBoundsChange}
          onViewportPointer={(payload) => void ipcBridge.call('viewport_pointer', payload)}
          onTransformClip={(next, coalesceKey) =>
            handleEditPatch(
              {
                transform: {
                  ...state.editInspector.transform,
                  x: next.x,
                  y: next.y,
                  scale: next.scale,
                  rotationDeg: next.rotationDeg,
                },
              },
              coalesceKey,
            )
          }
          onTransformAeLayer={(layerId, patch, coalesceKey) =>
            void ipcBridge.call('nle_op', {
              op: 'update_ae_layer',
              layerId,
              patch,
              timeSec: state.transport.seconds,
              coalesceKey,
            })
          }
          onResetSelectedTransform={handleResetSelectedTransform}
          onSubmitInbox={(payload) => {
            void ipcBridge.call('inbox_create', payload).then(() => {
              setZenMode(false);
              setInspectorTab('copilot');
              patchPageLayout({ rightCollapsed: false });
              pushToast('info', '已派发画面批注到右侧 AI 协同队列');
            });
          }}
          onOpenDiagnostics={handleOpenCopilot}
        />

        {showRight && (
          <>
            <SplitHandle
              orientation="vertical"
              onDelta={(dx) =>
                patchPageLayout({ rightWidth: Math.max(RIGHT_MIN, Math.min(RIGHT_MAX, pageLayout.rightWidth - dx)) })
              }
              onReset={() => patchPageLayout({ rightWidth: DEFAULT_PAGE_LAYOUTS[activePage].rightWidth })}
              onCollapse={() => patchPageLayout({ rightCollapsed: true })}
              onDraggingChange={(d) => setResizeAxis(d ? 'col' : null)}
              collapseTitle="收起右侧检查器"
            />
            <InspectorPanel
              page={activePage}
              state={state}
              activeTab={inspectorTab}
              selectedAeLayerId={selectedAeLayerId}
              onTabChange={setInspectorTab}
              onEditPatch={handleEditPatch}
              onNleOp={(op) => void ipcBridge.call('nle_op', op)}
              onSelectAeLayer={setSelectedAeLayerId}
              onSetOverride={(nodeId, prop, value, coalesceKey) =>
                void ipcBridge.call('set_override', { nodeId, prop, value, coalesceKey })
              }
              onClearOverride={(nodeId, prop) => void ipcBridge.call('clear_override', { nodeId, prop })}
              onUpdateMusicChannel={(channelId, patch) => void ipcBridge.call('music_update_channel', { channelId, patch })}
              onUpdateForgeMaterial={(materialId, patch) => void ipcBridge.call('forge3d_update_material', { materialId, patch })}
              onExportBlender={(generatePy) => void ipcBridge.call('forge3d_export_blender', { generatePy })}
              onArmViewportTool={(tool) => setVpTool(tool)}
              onSeekFrame={(frame) => void ipcBridge.call('transport_seek', { frame })}
              onOpenMcp={() => setMcpOpen(true)}
              onOpenWriteback={openWriteback}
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
              onCopyPrompt={(text) => {
                void navigator.clipboard?.writeText(text).then(
                  () => pushToast('info', '已复制结构化 AI 修改指令到剪贴板'),
                  () => pushToast('warn', '剪贴板写入受限，请手动复制'),
                );
              }}
              exportProgress={exportProgress}
              onStartExport={handleStartExport}
            />
          </>
        )}
      </main>

      {/* Page-Specific Bottom Workstation Deck */}
      {showBottom && (
        <>
          <SplitHandle
            orientation="horizontal"
            onDelta={(dy) =>
              patchPageLayout({
                bottomHeight: Math.max(BOTTOM_MIN, Math.min(BOTTOM_MAX, pageLayout.bottomHeight - dy)),
              })
            }
            onReset={() => patchPageLayout({ bottomHeight: DEFAULT_PAGE_LAYOUTS[activePage].bottomHeight })}
            onCollapse={() => patchPageLayout({ bottomCollapsed: true })}
            onDraggingChange={(d) => setResizeAxis(d ? 'row' : null)}
            collapseTitle="收起底部面板"
          />

          {activePage === 'overview' ? (
            <OverviewStoryboardDeck
              state={state}
              onSeek={(frame) => void ipcBridge.call('transport_seek', { frame })}
              onPlayAtFrame={(frame) => {
                void ipcBridge.call('transport_seek', { frame });
                void ipcBridge.call('transport_play', { playing: true });
              }}
            />
          ) : activePage === 'color' ? (
            <ColorDeck state={state.editInspector} onPatch={handleEditPatch} />
          ) : activePage === 'motion' ? (
            <AeWorkspaceDeck
              state={state}
              selectedAeLayerId={selectedAeLayerId}
              onSelectAeLayer={setSelectedAeLayerId}
              onSeek={(frame) => void ipcBridge.call('transport_seek', { frame })}
              onNleOp={(op) => void ipcBridge.call('nle_op', op)}
              onEditPatch={handleEditPatch}
            />
          ) : activePage === 'music' ? (
            <MusicWorkspace
              music={state.music}
              transport={state.transport}
              theme="dark"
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
              workspace={activePage === 'forge3d' ? 'forge3d' : 'edit'}
              timeline={state.timeline}
              inbox={state.inbox}
              transport={state.transport}
              forge3d={state.forge3d}
              theme="dark"
              nleTool={nleTool}
              snapBeat={snapBeat}
              onNleToolChange={setNleTool}
              onToggleSnap={() => setSnapBeat((v) => !v)}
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

      {/* Single Authoritative Bottom Page Switcher + GPU Perf Badge */}
      <ResolvePageBar
        activePage={activePage}
        perf={state.perf}
        onSelectPage={handleSelectPage}
        onOpenDeliver={() => openExport()}
        onOpenProjectManager={() => handleOpenProject()}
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
        inspectorOpen={showRight}
        zenMode={zenMode}
        onClose={() => setContextMenu(null)}
        onNleOp={(op) => void ipcBridge.call('nle_op', op)}
        onUndo={() => void ipcBridge.call('undo', {})}
        onRedo={() => void ipcBridge.call('redo', {})}
        onPreviewScale={(scale) => void ipcBridge.call('set_preview_scale', { scale })}
        onResetViewportView={() => setViewResetToken((n) => n + 1)}
        onResetSelectedTransform={handleResetSelectedTransform}
        onSetVpTool={setVpTool}
        onToggleInspector={() => {
          setZenMode(false);
          patchPageLayout({ rightCollapsed: !pageLayout.rightCollapsed });
        }}
        onToggleZen={() => setZenMode((v) => !v)}
        onOpenExport={() => openExport()}
        onOpenProject={handleOpenProject}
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

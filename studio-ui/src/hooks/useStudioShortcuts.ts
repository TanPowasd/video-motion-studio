import { useEffect } from 'react';
import { ipcBridge } from '../ipc/bridge';
import type { NleToolMode, StudioState, ViewportTool } from '../ipc/types';
import type { StudioPage } from '../config/keybindings';

interface StudioShortcutHandlers {
  state: StudioState | null;
  activePage: StudioPage;
  selectedAeLayerId: string | null;
  onSelectPage: (page: StudioPage) => void;
  onTogglePalette: () => void;
  onToggleZen: () => void;
  onToggleShortcuts: () => void;
  onOpenExport: () => void;
  onOpenWriteback: () => void;
  onImportMedia: () => void;
  onSetVpTool: (tool: ViewportTool) => void;
  onSetNleTool: (tool: NleToolMode) => void;
  onToggleSnap: () => void;
  onDeleteSelected: (ripple: boolean) => void;
  onToggleLeft: () => void;
  onToggleBottom: () => void;
  onToggleInspector: () => void;
  onEscape: () => void;
}

export function useStudioShortcuts({
  state,
  activePage,
  selectedAeLayerId,
  onSelectPage,
  onTogglePalette,
  onToggleZen,
  onToggleShortcuts,
  onOpenExport,
  onOpenWriteback,
  onImportMedia,
  onSetVpTool,
  onSetNleTool,
  onToggleSnap,
  onDeleteSelected,
  onToggleLeft,
  onToggleBottom,
  onToggleInspector,
  onEscape,
}: StudioShortcutHandlers): void {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const lower = e.key.toLowerCase();

      // Always-available modifier shortcuts
      if (mod && lower === 'k') {
        e.preventDefault();
        onTogglePalette();
        return;
      }
      if (mod && lower === 'o') {
        e.preventDefault();
        void ipcBridge.call('open_project', {});
        return;
      }
      if (mod && lower === 'i' && !e.shiftKey) {
        e.preventDefault();
        onImportMedia();
        return;
      }
      if (mod && e.shiftKey && lower === 'e') {
        e.preventDefault();
        onOpenExport();
        return;
      }
      if (mod && e.shiftKey && lower === 'w') {
        e.preventDefault();
        onOpenWriteback();
        return;
      }

      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target?.isContentEditable) {
        if (e.key === 'Escape') {
          target?.blur();
          onEscape();
        }
        return;
      }

      if (mod && lower === 'z') {
        e.preventDefault();
        void ipcBridge.call(e.shiftKey ? 'redo' : 'undo', {});
        return;
      }
      if (mod && lower === 'y') {
        e.preventDefault();
        void ipcBridge.call('redo', {});
        return;
      }

      if (e.code === 'Space') {
        e.preventDefault();
        if (document.activeElement instanceof HTMLButtonElement) {
          document.activeElement.blur();
        }
        if (state) void ipcBridge.call('transport_play', { playing: !state.transport.playing });
        return;
      }

      if (e.key === 'Home') {
        e.preventDefault();
        void ipcBridge.call('transport_seek', { frame: 0 });
        return;
      }
      if (e.key === 'End') {
        e.preventDefault();
        if (state) void ipcBridge.call('transport_seek', { frame: Math.max(0, state.transport.totalFrames - 1) });
        return;
      }
      if (e.key === 'Tab') {
        e.preventDefault();
        onToggleZen();
        return;
      }
      if (e.key === '?' || (e.key === '/' && e.shiftKey)) {
        e.preventDefault();
        onToggleShortcuts();
        return;
      }
      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        void ipcBridge.call('transport_step', { delta: e.shiftKey ? -10 : -1 });
        return;
      }
      if (e.key === 'ArrowRight') {
        e.preventDefault();
        void ipcBridge.call('transport_step', { delta: e.shiftKey ? 10 : 1 });
        return;
      }
      if (e.key === 'Delete' || e.key === 'Backspace') {
        e.preventDefault();
        onDeleteSelected(e.shiftKey);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        onEscape();
        return;
      }

      if (mod || e.altKey) return;

      // Single-key shortcuts (Zero Conflicts!)
      switch (lower) {
        // 5-page switching
        case '1':
          onSelectPage('edit');
          break;
        case '2':
          onSelectPage('motion');
          break;
        case '3':
          onSelectPage('color');
          break;
        case '4':
          onSelectPage('music');
          break;
        case '5':
          onSelectPage('forge3d');
          break;
        case '6':
          onSelectPage('overview');
          break;

        // J/K/L Shuttle
        case 'j':
          if (state?.transport.playing) void ipcBridge.call('transport_play', { playing: false });
          void ipcBridge.call('transport_step', { delta: -5 });
          break;
        case 'k':
          void ipcBridge.call('transport_play', { playing: false });
          break;
        case 'l':
          void ipcBridge.call('transport_play', { playing: true });
          break;

        // Timeline NLE tools (B is strictly Blade!)
        case 'a':
          onSetNleTool('select');
          break;
        case 'b':
          if (activePage === 'edit') onSetNleTool('razor');
          break;
        case 't':
          if (activePage === 'edit') onSetNleTool('ripple');
          break;
        case 'y':
          if (activePage === 'edit') onSetNleTool('slip');
          break;
        case 'n':
          onToggleSnap();
          break;

        // Viewport & AI tools (Q/W completely separate from B!)
        case 'v':
          onSetVpTool('select');
          break;
        case 'g':
          onSetVpTool('hand');
          break;
        case 'q':
          onSetVpTool('box');
          break;
        case 'w':
          onSetVpTool('brush');
          break;
        case 'o':
          onSetVpTool('orbit');
          break;
        case 'h':
          if (state) void ipcBridge.call('set_agent_hold', { hold: !state.transport.agentOnHold });
          break;

        // Panel toggles
        case '\\':
          onToggleLeft();
          break;
        case '[':
          onToggleBottom();
          break;
        case ']':
          onToggleInspector();
          break;
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    state,
    activePage,
    selectedAeLayerId,
    onSelectPage,
    onTogglePalette,
    onToggleZen,
    onToggleShortcuts,
    onOpenExport,
    onOpenWriteback,
    onImportMedia,
    onSetVpTool,
    onSetNleTool,
    onToggleSnap,
    onDeleteSelected,
    onToggleLeft,
    onToggleBottom,
    onToggleInspector,
    onEscape,
  ]);
}

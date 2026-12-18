import { useEffect } from 'react';
import { ipcBridge } from '../ipc/bridge';
import type { StudioState, ViewportTool } from '../ipc/types';

interface StudioShortcutHandlers {
  state: StudioState | null;
  onTogglePalette: () => void;
  onToggleZen: () => void;
  onToggleShortcuts: () => void;
  onSetVpTool: (tool: ViewportTool) => void;
  onArmQuickInbox: () => void;
  onToggleBottom: () => void;
  onToggleInspector: () => void;
  onEscape: () => void;
}

export function useStudioShortcuts({
  state,
  onTogglePalette,
  onToggleZen,
  onToggleShortcuts,
  onSetVpTool,
  onArmQuickInbox,
  onToggleBottom,
  onToggleInspector,
  onEscape,
}: StudioShortcutHandlers): void {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        onTogglePalette();
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'o') {
        e.preventDefault();
        void ipcBridge.call('open_project', {});
        return;
      }

      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;

      const lower = e.key.toLowerCase();

      if (e.code === 'Space') {
        e.preventDefault();
        if (document.activeElement instanceof HTMLButtonElement) {
          document.activeElement.blur();
        }
        if (state) void ipcBridge.call('transport_play', { playing: !state.transport.playing });
      } else if (e.key === 'Home') {
        e.preventDefault();
        void ipcBridge.call('transport_seek', { frame: 0 });
      } else if (e.key === 'End') {
        e.preventDefault();
        if (state) void ipcBridge.call('transport_seek', { frame: Math.max(0, state.transport.totalFrames - 1) });
      } else if (e.key === 'Tab') {
        e.preventDefault();
        onToggleZen();
      } else if (e.key === '?' || (e.key === '/' && e.shiftKey)) {
        e.preventDefault();
        onToggleShortcuts();
      } else if ((e.ctrlKey || e.metaKey) && lower === 'z') {
        e.preventDefault();
        void ipcBridge.call(e.shiftKey ? 'redo' : 'undo', {});
      } else if ((e.ctrlKey || e.metaKey) && lower === 'y') {
        e.preventDefault();
        void ipcBridge.call('redo', {});
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        void ipcBridge.call('transport_step', { delta: e.shiftKey ? -10 : -1 });
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        void ipcBridge.call('transport_step', { delta: e.shiftKey ? 10 : 1 });
      } else if (!e.ctrlKey && !e.metaKey && !e.altKey) {
        if (lower === 'j') {
          if (state?.transport.playing) void ipcBridge.call('transport_play', { playing: false });
          void ipcBridge.call('transport_step', { delta: -5 });
        } else if (lower === 'k') {
          void ipcBridge.call('transport_play', { playing: false });
        } else if (lower === 'l') {
          void ipcBridge.call('transport_play', { playing: true });
        } else if (lower === 'v') {
          onSetVpTool('select');
        } else if (lower === 'b') {
          onSetVpTool('box');
        } else if (lower === 'p') {
          onSetVpTool('brush');
        } else if (lower === 'o') {
          onSetVpTool('orbit');
        } else if (lower === 'i') {
          onArmQuickInbox();
        } else if (lower === 'h') {
          if (state) void ipcBridge.call('set_agent_hold', { hold: !state.transport.agentOnHold });
        } else if (e.key === '[') {
          onToggleBottom();
        } else if (e.key === ']') {
          onToggleInspector();
        } else if (e.key === 'Escape') {
          onEscape();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    state,
    onTogglePalette,
    onToggleZen,
    onToggleShortcuts,
    onSetVpTool,
    onArmQuickInbox,
    onToggleBottom,
    onToggleInspector,
    onEscape,
  ]);
}

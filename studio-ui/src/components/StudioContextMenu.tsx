import React, { useEffect } from 'react';
import type { NleOp, PreviewScale, StudioState, ViewportTool } from '../ipc/types';
import { shortcutDisplay } from '../config/keybindings';

export type ContextZone = 'timeline' | 'media' | 'viewer' | 'ae';

export interface ContextMenuState {
  x: number;
  y: number;
  zone: ContextZone;
}

interface StudioContextMenuProps {
  menu: ContextMenuState | null;
  state: StudioState;
  inspectorOpen: boolean;
  zenMode: boolean;
  onClose: () => void;
  onNleOp: (op: NleOp) => void;
  onUndo: () => void;
  onRedo: () => void;
  onPreviewScale: (scale: PreviewScale) => void;
  onResetViewportView: () => void;
  onResetSelectedTransform: () => void;
  onSetVpTool: (tool: ViewportTool) => void;
  onToggleInspector: () => void;
  onToggleZen: () => void;
  onOpenExport: () => void;
  onOpenProject: (template?: string) => void;
}

interface MenuEntry {
  kind: 'item' | 'sep';
  label?: string;
  shortcut?: string;
  disabled?: boolean;
  danger?: boolean;
  onSelect?: () => void;
}

export const StudioContextMenu: React.FC<StudioContextMenuProps> = ({
  menu,
  state,
  inspectorOpen,
  zenMode,
  onClose,
  onNleOp,
  onUndo,
  onRedo,
  onPreviewScale,
  onResetViewportView,
  onResetSelectedTransform,
  onSetVpTool,
  onToggleInspector,
  onToggleZen,
  onOpenExport,
  onOpenProject,
}) => {
  useEffect(() => {
    if (!menu) return;
    const onDown = () => onClose();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', onKey);
    window.addEventListener('blur', onDown);
    return () => {
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('blur', onDown);
    };
  }, [menu, onClose]);

  if (!menu) return null;

  const selectedClip =
    state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId) ?? null;

  const entries: MenuEntry[] = [];
  if (menu.zone === 'media') {
    entries.push(
      {
        kind: 'item',
        label: '导入本地媒体…',
        shortcut: shortcutDisplay('import_media'),
        onSelect: () => onNleOp({ op: 'import_media', autoAppend: false }),
      },
      {
        kind: 'item',
        label: '导入并直接上轨…',
        onSelect: () => onNleOp({ op: 'import_media', autoAppend: true }),
      },
      { kind: 'sep' },
      {
        kind: 'item',
        label: '新建空白剪辑工程',
        onSelect: () => onOpenProject('nle-empty'),
      },
      {
        kind: 'item',
        label: inspectorOpen ? '收起右侧检查器' : '展开右侧检查器',
        shortcut: shortcutDisplay('toggle_right'),
        onSelect: onToggleInspector,
      },
    );
  } else if (menu.zone === 'viewer') {
    entries.push(
      {
        kind: 'item',
        label: '画面适应视口 (100% 居中)',
        onSelect: onResetViewportView,
      },
      {
        kind: 'item',
        label: '复位选中元素位置与缩放',
        onSelect: onResetSelectedTransform,
      },
      { kind: 'sep' },
      {
        kind: 'item',
        label: 'AI 框选区域派单',
        shortcut: shortcutDisplay('vp_box'),
        onSelect: () => onSetVpTool('box'),
      },
      {
        kind: 'item',
        label: 'AI 画笔涂抹派单',
        shortcut: shortcutDisplay('vp_brush'),
        onSelect: () => onSetVpTool('brush'),
      },
      { kind: 'sep' },
      {
        kind: 'item',
        label: '预览画质：1/1 全分辨率',
        onSelect: () => onPreviewScale('1/1'),
      },
      {
        kind: 'item',
        label: '预览画质：1/2 半分辨率',
        onSelect: () => onPreviewScale('1/2'),
      },
      {
        kind: 'item',
        label: '预览画质：1/4 流畅代理',
        onSelect: () => onPreviewScale('1/4'),
      },
      { kind: 'sep' },
      {
        kind: 'item',
        label: zenMode ? '退出全屏审片' : '全屏沉浸审片',
        shortcut: shortcutDisplay('zen'),
        onSelect: onToggleZen,
      },
      {
        kind: 'item',
        label: '导出视频 / 工程…',
        shortcut: shortcutDisplay('export'),
        onSelect: onOpenExport,
      },
    );
  } else {
    entries.push(
      {
        kind: 'item',
        label: selectedClip ? `切开「${selectedClip.label}」` : '在播放头位置切开',
        shortcut: shortcutDisplay('nle_razor'),
        disabled: !selectedClip,
        onSelect: () =>
          selectedClip &&
          onNleOp({
            op: 'razor_cut',
            trackId: selectedClip.trackId,
            timeSec: state.transport.seconds,
          }),
      },
      {
        kind: 'item',
        label: '波纹删除选中片段',
        shortcut: shortcutDisplay('ripple_delete'),
        danger: true,
        disabled: !selectedClip,
        onSelect: () =>
          selectedClip &&
          onNleOp({
            op: 'ripple_delete',
            trackId: selectedClip.trackId,
            clipId: selectedClip.id,
          }),
      },
      { kind: 'sep' },
      {
        kind: 'item',
        label: '导入本地媒体并上轨…',
        shortcut: shortcutDisplay('import_media'),
        onSelect: () => onNleOp({ op: 'import_media', autoAppend: true }),
      },
      {
        kind: 'item',
        label: '在播放头添加字幕 / 标题',
        onSelect: () =>
          onNleOp({
            op: 'add_subtitle',
            text: '新标题字幕',
            startSec: state.transport.seconds,
            durationSec: 3.0,
          }),
      },
      {
        kind: 'item',
        label: '在播放头添加调整层',
        onSelect: () =>
          onNleOp({
            op: 'add_adjustment',
            label: '调整图层',
            startSec: state.transport.seconds,
            durationSec: 4.0,
          }),
      },
      { kind: 'sep' },
      {
        kind: 'item',
        label: '新建 AE 文字图层',
        onSelect: () =>
          onNleOp({
            op: 'add_ae_layer',
            kind: 'text',
            text: 'AE 动态标题',
            startSec: state.transport.seconds,
            durationSec: 4.0,
          }),
      },
      {
        kind: 'item',
        label: '新建 AE 几何形状层',
        onSelect: () =>
          onNleOp({
            op: 'add_ae_layer',
            kind: 'shape',
            shape: 'ring',
            startSec: state.transport.seconds,
            durationSec: 4.0,
          }),
      },
      { kind: 'sep' },
      {
        kind: 'item',
        label: '撤销',
        shortcut: shortcutDisplay('undo'),
        disabled: !state.transport.canUndo,
        onSelect: onUndo,
      },
      {
        kind: 'item',
        label: '重做',
        shortcut: shortcutDisplay('redo'),
        disabled: !state.transport.canRedo,
        onSelect: onRedo,
      },
    );
  }

  const menuW = 228;
  const approxH = entries.reduce((acc, it) => acc + (it.kind === 'sep' ? 9 : 26), 10);
  const left = Math.max(6, Math.min(window.innerWidth - menuW - 8, menu.x));
  const top = Math.max(6, Math.min(window.innerHeight - approxH - 8, menu.y));

  return (
    <div
      className="dr-context-menu"
      style={{ left, top, width: menuW }}
      role="menu"
      onMouseDown={(e) => e.stopPropagation()}
      onContextMenu={(e) => e.preventDefault()}
    >
      {entries.map((entry, idx) =>
        entry.kind === 'sep' ? (
          <div key={`sep-${idx}`} className="dr-context-sep" />
        ) : (
          <button
            key={entry.label}
            type="button"
            role="menuitem"
            className={`dr-context-item ${entry.danger ? 'danger' : ''}`}
            disabled={entry.disabled}
            onClick={() => {
              onClose();
              entry.onSelect?.();
            }}
          >
            <span>{entry.label}</span>
            {entry.shortcut && <span className="dr-context-kbd">{entry.shortcut}</span>}
          </button>
        ),
      )}
    </div>
  );
};

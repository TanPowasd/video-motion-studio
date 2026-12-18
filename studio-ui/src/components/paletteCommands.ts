import { ipcBridge } from '../ipc/bridge';
import type { ExportTarget, InspectorTab, StudioState, ViewportTool, WorkspaceMode } from '../ipc/types';
import type { PaletteCommand } from './CommandPalette';
import { SHOWCASE_PRESETS, type StudioTheme } from './TopBar';

interface BuildPaletteArgs {
  state: StudioState;
  zenMode: boolean;
  theme: StudioTheme;
  onWorkspaceChange: (mode: WorkspaceMode) => void;
  onSetVpTool: (tool: ViewportTool) => void;
  onOpenWriteback: () => void;
  onOpenExport: (target?: ExportTarget) => void;
  onToggleZen: () => void;
  onToggleTheme: () => void;
  onToggleInspector: () => void;
  onToggleBottom: () => void;
  onOpenShortcuts: () => void;
  onDiagnosticsUpdated: (diag: StudioState['diagnostics'], tab: InspectorTab) => void;
}

export function buildPaletteCommands({
  state,
  zenMode,
  theme,
  onWorkspaceChange,
  onSetVpTool,
  onOpenWriteback,
  onOpenExport,
  onToggleZen,
  onToggleTheme,
  onToggleInspector,
  onToggleBottom,
  onOpenShortcuts,
  onDiagnosticsUpdated,
}: BuildPaletteArgs): PaletteCommand[] {
  const selectedClip =
    state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId) ?? state.timeline.clips[0];
  const activeTrackId = selectedClip?.trackId ?? state.timeline.tracks[0]?.id ?? 'v1';

  return [
    { id: 'ws-edit', group: 'Workspaces 工作区', label: 'Switch to Edit 剪辑', keywords: 'nle color cut', run: () => onWorkspaceChange('edit') },
    { id: 'ws-motion', group: 'Workspaces 工作区', label: 'Switch to Motion 动效', keywords: 'tsx react canvas', run: () => onWorkspaceChange('motion') },
    { id: 'ws-music', group: 'Workspaces 工作区', label: 'Switch to Music 编曲', keywords: 'daw fl piano drum', run: () => onWorkspaceChange('music') },
    { id: 'ws-3d', group: 'Workspaces 工作区', label: 'Switch to 3D Forge 建模', keywords: 'model glb blender sdf', run: () => onWorkspaceChange('forge3d') },

    { id: 'tr-play', group: 'Transport 播放控制', label: state.transport.playing ? 'Pause Playback 暂停' : 'Start Playback 播放', shortcut: 'Space', run: () => void ipcBridge.call('transport_play', { playing: !state.transport.playing }) },
    { id: 'tr-loop', group: 'Transport 播放控制', label: `Toggle Loop (${state.transport.loop ? 'On' : 'Off'})`, run: () => void ipcBridge.call('transport_loop', { loop: !state.transport.loop }) },
    { id: 'tr-s1', group: 'Transport 播放控制', label: 'Preview Resolution: 1/1 Full', run: () => void ipcBridge.call('set_preview_scale', { scale: '1/1' }) },
    { id: 'tr-s2', group: 'Transport 播放控制', label: 'Preview Resolution: 1/2 Half', run: () => void ipcBridge.call('set_preview_scale', { scale: '1/2' }) },
    { id: 'tr-s4', group: 'Transport 播放控制', label: 'Preview Resolution: 1/4 Draft', run: () => void ipcBridge.call('set_preview_scale', { scale: '1/4' }) },

    { id: 'nle-razor', group: 'NLE Operations 剪辑操作', label: 'Razor Cut at Playhead 剃刀切割', keywords: 'split clip', run: () => void ipcBridge.call('nle_op', { op: 'razor_cut', trackId: activeTrackId, timeSec: state.transport.seconds }) },
    { id: 'nle-ripple', group: 'NLE Operations 剪辑操作', label: 'Ripple Delete Selected Clip 波纹删除', run: () => { if (selectedClip) void ipcBridge.call('nle_op', { op: 'ripple_delete', trackId: selectedClip.trackId, clipId: selectedClip.id }); } },
    { id: 'nle-jcut', group: 'NLE Operations 剪辑操作', label: 'Apply J-Cut (Audio Lead -0.6s)', run: () => { if (selectedClip) void ipcBridge.call('nle_op', { op: 'split_av_jl_cut', clipId: selectedClip.id, audioHeadDeltaSec: -0.6, audioTailDeltaSec: 0 }); } },
    { id: 'nle-lcut', group: 'NLE Operations 剪辑操作', label: 'Apply L-Cut (Audio Trail +0.6s)', run: () => { if (selectedClip) void ipcBridge.call('nle_op', { op: 'split_av_jl_cut', clipId: selectedClip.id, audioHeadDeltaSec: 0, audioTailDeltaSec: 0.6 }); } },
    { id: 'nle-sil', group: 'NLE Operations 剪辑操作', label: 'Auto Silence Cut 自动切气口', run: () => { if (selectedClip) void ipcBridge.call('nle_op', { op: 'auto_silence_cut', clipId: selectedClip.id, thresholdDb: -36, minSilenceSec: 0.35 }); } },

    { id: 'ai-box', group: 'AI Co-Edit & Inbox 智能协同', label: 'Canvas Inbox: Box Mask 框选派单', shortcut: 'B', run: () => onSetVpTool('box') },
    { id: 'ai-brush', group: 'AI Co-Edit & Inbox 智能协同', label: 'Canvas Inbox: Brush Mask 画笔涂抹', shortcut: 'P', run: () => onSetVpTool('brush') },
    { id: 'ai-hold', group: 'AI Co-Edit & Inbox 智能协同', label: state.transport.agentOnHold ? 'Release AGENT_ON_HOLD 解除锁定' : 'Arm AGENT_ON_HOLD 锁定防写', shortcut: 'H', run: () => void ipcBridge.call('set_agent_hold', { hold: !state.transport.agentOnHold }) },
    { id: 'ai-audit', group: 'AI Co-Edit & Inbox 智能协同', label: 'Run Visual Audit 视觉与响度体检', run: () => void ipcBridge.call('run_visual_audit', {}).then((diag) => onDiagnosticsUpdated(diag, 'diagnostics')) },
    { id: 'ai-wb', group: 'AI Co-Edit & Inbox 智能协同', label: 'Review AST Source Write-Back 源码写回', run: onOpenWriteback },

    { id: 'ex-mp4', group: 'Export 导出交付', label: 'Export MP4 Video 视频导出', run: () => onOpenExport('mp4') },
    { id: 'ex-glb', group: 'Export 导出交付', label: 'Export 3D .glb + Blender Script', run: () => onOpenExport('glb') },
    { id: 'ex-music', group: 'Export 导出交付', label: 'Export Music MIDI & Stems 分轨', run: () => onOpenExport('music') },
    { id: 'ex-nle', group: 'Export 导出交付', label: 'Export NLE FCPXML / OTIO', run: () => onOpenExport('nle') },

    { id: 'ui-zen', group: 'View & Interface 界面视图', label: zenMode ? 'Exit Zen Cinema Mode 退出沉浸审片' : 'Enter Zen Cinema Mode 沉浸审片', shortcut: 'Tab', run: onToggleZen },
    { id: 'ui-theme', group: 'View & Interface 界面视图', label: theme === 'dark' ? 'Theme: Switch to Swiss Porcelain (Light)' : 'Theme: Switch to Obsidian Atelier (Dark)', run: onToggleTheme },
    { id: 'ui-insp', group: 'View & Interface 界面视图', label: 'Toggle Right Inspector 折叠右侧面板', shortcut: ']', run: onToggleInspector },
    { id: 'ui-bot', group: 'View & Interface 界面视图', label: 'Toggle Bottom Dock 折叠底部轨道', shortcut: '[', run: onToggleBottom },
    { id: 'ui-keys', group: 'View & Interface 界面视图', label: 'Show Keyboard Shortcuts 快捷键速查', shortcut: '?', run: onOpenShortcuts },

    { id: 'pr-open', group: 'Projects 工程切换', label: 'Open Local Project File… 打开本地工程', shortcut: '⌘O', run: () => void ipcBridge.call('open_project', {}) },
    ...SHOWCASE_PRESETS.map((p) => ({
      id: `pr-${p.template}`,
      group: 'Projects 工程切换',
      label: `Open Preset: ${p.title}`,
      keywords: p.subtitle,
      run: () => void ipcBridge.call('open_project', { template: p.template }),
    })),
  ];
}

import { ipcBridge } from '../ipc/bridge';
import type { ExportTarget, StudioState, ViewportTool } from '../ipc/types';
import { shortcutDisplay, type StudioPage } from '../config/keybindings';
import type { PaletteCommand } from './CommandPalette';
import { SHOWCASE_PRESETS } from './TopBar';

interface BuildPaletteArgs {
  state: StudioState;
  zenMode: boolean;
  onSelectPage: (page: StudioPage) => void;
  onSetVpTool: (tool: ViewportTool) => void;
  onOpenWriteback: () => void;
  onOpenExport: (target?: ExportTarget) => void;
  onToggleZen: () => void;
  onToggleLeft: () => void;
  onToggleInspector: () => void;
  onToggleBottom: () => void;
  onOpenShortcuts: () => void;
  onDiagnosticsUpdated: (diag: StudioState['diagnostics']) => void;
}

export function buildPaletteCommands({
  state,
  zenMode,
  onSelectPage,
  onSetVpTool,
  onOpenWriteback,
  onOpenExport,
  onToggleZen,
  onToggleLeft,
  onToggleInspector,
  onToggleBottom,
  onOpenShortcuts,
  onDiagnosticsUpdated,
}: BuildPaletteArgs): PaletteCommand[] {
  const selectedClip =
    state.timeline.clips.find((c) => c.id === state.timeline.selectedClipId) ?? state.timeline.clips[0];
  const activeTrackId = selectedClip?.trackId ?? state.timeline.tracks[0]?.id ?? 'v1';

  return [
    { id: 'ws-edit', group: '工作区页面', label: '切换到 剪辑页面', keywords: 'edit nle cut', shortcut: '1', run: () => onSelectPage('edit') },
    { id: 'ws-motion', group: '工作区页面', label: '切换到 动效页面', keywords: 'motion ae tsx', shortcut: '2', run: () => onSelectPage('motion') },
    { id: 'ws-color', group: '工作区页面', label: '切换到 调色页面', keywords: 'color grade lut', shortcut: '3', run: () => onSelectPage('color') },
    { id: 'ws-music', group: '工作区页面', label: '切换到 音频页面', keywords: 'music daw fl piano', shortcut: '4', run: () => onSelectPage('music') },
    { id: 'ws-3d', group: '工作区页面', label: '切换到 3D 建模页面', keywords: '3d forge glb blender', shortcut: '5', run: () => onSelectPage('forge3d') },
    { id: 'ws-overview', group: '工作区页面', label: '切换到 总览（最终成片预览与交付）', keywords: 'overview master preview deliver final', shortcut: '6', run: () => onSelectPage('overview') },

    { id: 'tr-play', group: '播放控制', label: state.transport.playing ? '暂停播放' : '开始播放', shortcut: shortcutDisplay('play_pause'), run: () => void ipcBridge.call('transport_play', { playing: !state.transport.playing }) },
    { id: 'tr-loop', group: '播放控制', label: `切换循环播放 (${state.transport.loop ? '已开启' : '已关闭'})`, run: () => void ipcBridge.call('transport_loop', { loop: !state.transport.loop }) },
    { id: 'tr-s1', group: '播放控制', label: '预览分辨率：1/1 全分辨率', run: () => void ipcBridge.call('set_preview_scale', { scale: '1/1' }) },
    { id: 'tr-s2', group: '播放控制', label: '预览分辨率：1/2 半分辨率', run: () => void ipcBridge.call('set_preview_scale', { scale: '1/2' }) },
    { id: 'tr-s4', group: '播放控制', label: '预览分辨率：1/4 流畅代理', run: () => void ipcBridge.call('set_preview_scale', { scale: '1/4' }) },

    { id: 'nle-import', group: '剪辑操作', label: '导入本地媒体素材', shortcut: shortcutDisplay('import_media'), run: () => void ipcBridge.call('nle_op', { op: 'import_media', autoAppend: false }) },
    { id: 'nle-razor', group: '剪辑操作', label: '在播放头处切开片段', keywords: 'razor split cut', run: () => void ipcBridge.call('nle_op', { op: 'razor_cut', trackId: activeTrackId, timeSec: state.transport.seconds }) },
    { id: 'nle-ripple', group: '剪辑操作', label: '波纹删除选中片段', shortcut: shortcutDisplay('ripple_delete'), run: () => { if (selectedClip) void ipcBridge.call('nle_op', { op: 'ripple_delete', trackId: selectedClip.trackId, clipId: selectedClip.id }); } },
    { id: 'nle-jcut', group: '剪辑操作', label: '应用 J-Cut（音频前置 0.6s）', run: () => { if (selectedClip) void ipcBridge.call('nle_op', { op: 'split_av_jl_cut', clipId: selectedClip.id, audioHeadDeltaSec: -0.6, audioTailDeltaSec: 0 }); } },
    { id: 'nle-lcut', group: '剪辑操作', label: '应用 L-Cut（音频延后 0.6s）', run: () => { if (selectedClip) void ipcBridge.call('nle_op', { op: 'split_av_jl_cut', clipId: selectedClip.id, audioHeadDeltaSec: 0, audioTailDeltaSec: 0.6 }); } },
    { id: 'nle-sil', group: '剪辑操作', label: '自动切除静音气口', run: () => { if (selectedClip) void ipcBridge.call('nle_op', { op: 'auto_silence_cut', clipId: selectedClip.id, thresholdDb: -36, minSilenceSec: 0.35 }); } },

    { id: 'ai-box', group: 'AI 协同', label: '画面框选区域派单', shortcut: shortcutDisplay('vp_box'), run: () => onSetVpTool('box') },
    { id: 'ai-brush', group: 'AI 协同', label: '画面画笔涂抹派单', shortcut: shortcutDisplay('vp_brush'), run: () => onSetVpTool('brush') },
    { id: 'ai-hold', group: 'AI 协同', label: state.transport.agentOnHold ? '解除 AI 写保护锁' : '开启 AI 写保护锁 (AGENT_ON_HOLD)', shortcut: shortcutDisplay('agent_hold'), run: () => void ipcBridge.call('set_agent_hold', { hold: !state.transport.agentOnHold }) },
    { id: 'ai-wb', group: 'AI 协同', label: '审阅可视化微调并写回源码', shortcut: shortcutDisplay('writeback'), run: onOpenWriteback },
    { id: 'ai-audit', group: 'AI 协同', label: '运行视觉与响度确定性体检', run: () => void ipcBridge.call('run_visual_audit', {}).then((diag) => onDiagnosticsUpdated(diag)) },

    { id: 'ex-mp4', group: '导出与交付', label: '导出 MP4 视频', shortcut: shortcutDisplay('export'), run: () => onOpenExport('mp4') },
    { id: 'ex-glb', group: '导出与交付', label: '导出 3D .glb 与 Blender 脚本', run: () => onOpenExport('glb') },
    { id: 'ex-music', group: '导出与交付', label: '导出 MIDI 与分轨音频', run: () => onOpenExport('music') },
    { id: 'ex-nle', group: '导出与交付', label: '导出 FCPXML / OTIO 非编工程', run: () => onOpenExport('nle') },

    { id: 'ui-zen', group: '界面布局', label: zenMode ? '退出全屏审片' : '进入全屏审片', shortcut: shortcutDisplay('zen'), run: onToggleZen },
    { id: 'ui-left', group: '界面布局', label: '展开 / 折叠左侧栏', shortcut: shortcutDisplay('toggle_left'), run: onToggleLeft },
    { id: 'ui-bot', group: '界面布局', label: '展开 / 折叠底部栏', shortcut: shortcutDisplay('toggle_bottom'), run: onToggleBottom },
    { id: 'ui-insp', group: '界面布局', label: '展开 / 折叠右侧检查器', shortcut: shortcutDisplay('toggle_right'), run: onToggleInspector },
    { id: 'ui-keys', group: '界面布局', label: '查看快捷键速查表', shortcut: shortcutDisplay('shortcuts'), run: onOpenShortcuts },

    { id: 'pr-open', group: '工程管理', label: '打开本地工程文件…', shortcut: shortcutDisplay('open_project'), run: () => void ipcBridge.call('open_project', {}) },
    ...SHOWCASE_PRESETS.map((p) => ({
      id: `pr-${p.template}`,
      group: '工程管理',
      label: `打开示例：${p.title}`,
      keywords: p.subtitle,
      run: () => void ipcBridge.call('open_project', { template: p.template }),
    })),
  ];
}

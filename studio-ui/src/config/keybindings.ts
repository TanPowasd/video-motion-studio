export type StudioPage = 'edit' | 'motion' | 'color' | 'music' | 'forge3d' | 'overview';

export interface KeybindingDef {
  id: string;
  group: '播放与穿梭' | '时间轴剪辑' | '视口与 AI 协同' | '工作区页面' | '布局与系统';
  label: string;
  keys: string[];
  display: string;
}

export const KEYBINDINGS: readonly KeybindingDef[] = [
  // 播放与穿梭
  { id: 'play_pause', group: '播放与穿梭', label: '播放 / 暂停', keys: ['Space'], display: 'Space' },
  { id: 'shuttle_back', group: '播放与穿梭', label: '倒退步进', keys: ['J'], display: 'J' },
  { id: 'shuttle_stop', group: '播放与穿梭', label: '停止穿梭', keys: ['K'], display: 'K' },
  { id: 'shuttle_play', group: '播放与穿梭', label: '正向播放', keys: ['L'], display: 'L' },
  { id: 'step_frame', group: '播放与穿梭', label: '单帧步进', keys: ['←', '→'], display: '← / →' },
  { id: 'step_10', group: '播放与穿梭', label: '十帧跳转', keys: ['Shift', '←/→'], display: 'Shift+←/→' },
  { id: 'seek_bounds', group: '播放与穿梭', label: '跳至片头 / 片尾', keys: ['Home', 'End'], display: 'Home / End' },

  // 时间轴剪辑
  { id: 'nle_select', group: '时间轴剪辑', label: '时间轴选择工具', keys: ['A'], display: 'A' },
  { id: 'nle_razor', group: '时间轴剪辑', label: '切刀分割工具', keys: ['B'], display: 'B' },
  { id: 'nle_trim', group: '时间轴剪辑', label: '波纹修剪工具', keys: ['T'], display: 'T' },
  { id: 'nle_slip', group: '时间轴剪辑', label: '滑移内容工具', keys: ['Y'], display: 'Y' },
  { id: 'nle_snap', group: '时间轴剪辑', label: '开关磁铁吸附', keys: ['N'], display: 'N' },
  { id: 'work_in', group: '时间轴剪辑', label: '设置工作区入点', keys: ['Alt', 'I'], display: 'Alt+I' },
  { id: 'work_out', group: '时间轴剪辑', label: '设置工作区出点', keys: ['Alt', 'O'], display: 'Alt+O' },
  { id: 'work_clear', group: '时间轴剪辑', label: '清除工作区间', keys: ['Alt', 'X'], display: 'Alt+X' },
  { id: 'add_marker', group: '时间轴剪辑', label: '添加章节标记', keys: ['M'], display: 'M' },
  { id: 'delete_item', group: '时间轴剪辑', label: '删除选中片段 / 图层', keys: ['Del'], display: 'Del' },
  { id: 'ripple_delete', group: '时间轴剪辑', label: '波纹删除选中片段', keys: ['Shift', 'Del'], display: 'Shift+Del' },
  { id: 'import_media', group: '时间轴剪辑', label: '导入本地媒体', keys: ['Ctrl', 'I'], display: 'Ctrl+I' },

  // 视口与 AI 协同
  { id: 'vp_select', group: '视口与 AI 协同', label: '视口选择与变换', keys: ['V'], display: 'V' },
  { id: 'vp_hand', group: '视口与 AI 协同', label: '视口抓手平移', keys: ['G'], display: 'G' },
  { id: 'vp_box', group: '视口与 AI 协同', label: 'AI 框选区域派单', keys: ['Q'], display: 'Q' },
  { id: 'vp_brush', group: '视口与 AI 协同', label: 'AI 画笔涂抹派单', keys: ['W'], display: 'W' },
  { id: 'vp_orbit', group: '视口与 AI 协同', label: '3D 视角轨道旋转', keys: ['O'], display: 'O' },
  { id: 'agent_hold', group: '视口与 AI 协同', label: '切换 AI 写保护锁', keys: ['H'], display: 'H' },
  { id: 'writeback', group: '视口与 AI 协同', label: '审阅并写回源码', keys: ['Ctrl', 'Shift', 'W'], display: 'Ctrl+Shift+W' },

  // 工作区页面
  { id: 'page_edit', group: '工作区页面', label: '切换到 剪辑', keys: ['1'], display: '1' },
  { id: 'page_motion', group: '工作区页面', label: '切换到 动效', keys: ['2'], display: '2' },
  { id: 'page_color', group: '工作区页面', label: '切换到 调色', keys: ['3'], display: '3' },
  { id: 'page_music', group: '工作区页面', label: '切换到 音频', keys: ['4'], display: '4' },
  { id: 'page_3d', group: '工作区页面', label: '切换到 3D', keys: ['5'], display: '5' },
  { id: 'page_overview', group: '工作区页面', label: '切换到 总览（成片预览）', keys: ['6'], display: '6' },

  // 布局与系统
  { id: 'undo', group: '布局与系统', label: '协同撤销', keys: ['Ctrl', 'Z'], display: 'Ctrl+Z' },
  { id: 'redo', group: '布局与系统', label: '协同重做', keys: ['Ctrl', 'Shift', 'Z'], display: 'Ctrl+Shift+Z' },
  { id: 'palette', group: '布局与系统', label: '打开命令面板', keys: ['Ctrl', 'K'], display: 'Ctrl+K' },
  { id: 'open_project', group: '布局与系统', label: '打开本地工程', keys: ['Ctrl', 'O'], display: 'Ctrl+O' },
  { id: 'export', group: '布局与系统', label: '打开导出面板', keys: ['Ctrl', 'Shift', 'E'], display: 'Ctrl+Shift+E' },
  { id: 'zen', group: '布局与系统', label: '全屏沉浸审片', keys: ['Tab'], display: 'Tab' },
  { id: 'toggle_left', group: '布局与系统', label: '折叠 / 展开左侧栏', keys: ['\\'], display: '\\' },
  { id: 'toggle_bottom', group: '布局与系统', label: '折叠 / 展开底部栏', keys: ['['], display: '[' },
  { id: 'toggle_right', group: '布局与系统', label: '折叠 / 展开右侧属性', keys: [']'], display: ']' },
  { id: 'shortcuts', group: '布局与系统', label: '快捷键速查', keys: ['?'], display: '?' },
  { id: 'escape', group: '布局与系统', label: '取消当前工具 / 关闭弹窗', keys: ['Esc'], display: 'Esc' },
] as const;

export const KEYBINDING_GROUPS: Array<KeybindingDef['group']> = [
  '播放与穿梭',
  '时间轴剪辑',
  '视口与 AI 协同',
  '工作区页面',
  '布局与系统',
];

export function shortcutDisplay(id: string): string {
  return KEYBINDINGS.find((k) => k.id === id)?.display ?? '';
}

export const STUDIO_PAGES: Array<{ id: StudioPage; label: string; key: string }> = [
  { id: 'edit', label: '剪辑', key: '1' },
  { id: 'motion', label: '动效', key: '2' },
  { id: 'color', label: '调色', key: '3' },
  { id: 'music', label: '音频', key: '4' },
  { id: 'forge3d', label: '3D', key: '5' },
  { id: 'overview', label: '总览', key: '6' },
];

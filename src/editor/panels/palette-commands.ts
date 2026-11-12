import type { Node, Project, Scene, Snapshot } from '../../core/model.js';
import type { AlignMode } from '../../core/still.js';
import type { PaletteCommand } from '../CommandPalette.js';
import { openMcpConnection } from '../McpConnection.js';
import type { useWorkbenchController } from '../state/workbench-controller.js';
import { studioTabs, type StudioTab } from '../studio/types.js';
import { MODES, type StudioLayout, type StudioMode } from '../studio-ui/model.js';
import type { AgentStatus } from '../studio-ui/StudioTopBar.js';
import {
  THEME_PREFERENCES,
  THEME_TOGGLE_KEYS,
  setThemePreference,
  themeCommandLabel,
  toggledTheme,
  type ThemePreference,
} from '../theme.js';

type ControllerValues = ReturnType<typeof useWorkbenchController>;

export interface PaletteCommandDeps {
  state: NonNullable<ControllerValues['state']>;
  project: Project;
  scene: Scene;
  snapshot: Snapshot;
  mode: StudioMode;
  workspace: ControllerValues['workspace'];
  sceneId: string;
  selectedIds: string[];
  focusPath: string[];
  interactions: ControllerValues['interactions'];
  studio: StudioLayout;
  agents?: AgentStatus;
  stillMode: boolean;
  stillScene?: Scene;
  playing: boolean;
  activeDuration: number;
  visualCheckBusy: boolean;
  theme: { preference: ThemePreference; resolved: 'dark' | 'light' };
  switchMode: (next: StudioMode) => void;
  switchSub: (id: 'drawing' | 'code') => void;
  setFocusPath: ControllerValues['setFocusPath'];
  setFocusContextFrames: ControllerValues['setFocusContextFrames'];
  setComposition: ControllerValues['setComposition'];
  selectMany: ControllerValues['selectMany'];
  setStudio: (patch: Partial<StudioLayout> | ((s: StudioLayout) => Partial<StudioLayout>)) => void;
  leaveMusic: () => void;
  enterScene: ControllerValues['enterScene'];
  setAgentHold: (hold: boolean) => Promise<void>;
  openInbox: () => void;
  openChangesTab: () => void;
  setModal: ControllerValues['setModal'];
  setPlaying: ControllerValues['setPlaying'];
  setImageDialog: (dialog: 'new' | 'export' | undefined) => void;
  alignSelection: (mode: AlignMode) => Promise<void>;
  run: ControllerValues['run'];
  setMediaManaging: ControllerValues['setMediaManaging'];
  openPlugins: (view: 'list' | 'install') => void;
  setStudioTab: (tab: StudioTab | undefined) => void;
  setFrame: ControllerValues['setFrame'];
  addNode: ControllerValues['addNode'];
  editStructure: ControllerValues['editStructure'];
  checkVisual: ControllerValues['checkVisual'];
  toggleLayout: (side: 'left' | 'right' | 'timeline') => void;
  resetStudioLayout: () => void;
  setOverlay: (overlay: 'palette' | 'shortcuts' | undefined) => void;
}

export function buildWorkbenchPaletteCommands(deps: PaletteCommandDeps): PaletteCommand[] {
  const {
    state,
    scene,
    snapshot,
    mode,
    workspace,
    sceneId,
    selectedIds,
    focusPath,
    interactions,
    studio,
    agents,
    stillMode,
    stillScene,
    playing,
    activeDuration,
    visualCheckBusy,
    theme,
    switchMode,
    switchSub,
    setFocusPath,
    setFocusContextFrames,
    setComposition,
    selectMany,
    setStudio,
    leaveMusic,
    enterScene,
    setAgentHold,
    openInbox,
    openChangesTab,
    setModal,
    setPlaying,
    setImageDialog,
    alignSelection,
    run,
    setMediaManaging,
    openPlugins,
    setStudioTab,
    setFrame,
    addNode,
    editStructure,
    checkVisual,
    toggleLayout,
    resetStudioLayout,
    setOverlay,
  } = deps;

  const animation = workspace === 'animation';
  const none = !selectedIds.length;

  return [
    ...MODES.map((m) => ({
      id: `mode.${m.id}`,
      group: '模式',
      label: `${m.name}模式 — ${m.hint}`,
      keywords: `mode workspace ${m.id} ${m.id === 'motion' ? '动画 animation' : ''}`,
      icon: m.icon,
      keys: m.keys,
      disabled: m.id === mode && workspace !== 'code',
      run: () => switchMode(m.id),
    })),
    ...(
      [
        ['drawing', '绘画', 'brush', '逐帧画稿'],
        ['code', '代码', 'code', 'TypeScript 组件'],
      ] as const
    ).map(([id, name, icon, hint]) => ({
      id: `workspace.${id}`,
      group: '模式',
      label: `打开${name}工作区 — ${hint}`,
      keywords: `workspace ${id}`,
      icon,
      disabled: workspace === id,
      run: () => switchSub(id),
    })),
    ...(workspace === 'animation' && mode !== 'music'
      ? scene.nodes.map((n) => ({
          id: `object.${n.id}`,
          group: '对象',
          label: `${n.name}`,
          keywords: `${n.id} ${n.type} ${n.type === 'text' ? (n.text ?? '') : ''} 对象 图层 layer`,
          icon:
            n.type === 'text'
              ? 'text'
              : n.type === 'component'
                ? 'code'
                : n.type === 'ellipse'
                  ? 'ellipse'
                  : n.type === 'rect'
                    ? 'rect'
                    : 'layers',
          run: () => {
            if (focusPath.length && !interactions?.layers.some((l) => l.node.id === n.id)) {
              setFocusPath([]);
              setFocusContextFrames([]);
              setComposition(undefined);
            }
            selectMany([n.id]);
          },
        }))
      : []),
    ...snapshot.scenes.map((sc, i) => ({
      id: `scene.${sc.id}`,
      group: '场景',
      label: `${i + 1} ${sc.name}`,
      keywords: `scene 场景 ${sc.id}`,
      icon: sc.still ? 'image' : 'scene',
      disabled: workspace === 'animation' && sc.id === sceneId,
      run: () => {
        if (sc.still) setStudio({ mode: 'still' });
        else if (mode === 'edit' || mode === 'music' || mode === 'still') {
          setStudio({ mode: 'motion' });
        }
        leaveMusic();
        enterScene(sc.id);
      },
    })),
    {
      id: 'ai.follow',
      group: 'AI 协作',
      label: studio.followAi ? '关闭跟随 AI' : '开启跟随 AI（自动跳到 AI 刚改的地方）',
      keywords: 'follow ai 跟随',
      icon: 'eye',
      run: () => setStudio((v) => ({ followAi: !v.followAi })),
    },
    {
      id: 'ai.hold',
      group: 'AI 协作',
      label: agents?.hold ? '恢复 AI 修改' : '暂停 AI 修改（拒绝 MCP 写入）',
      keywords: 'pause hold ai mcp 暂停',
      icon: agents?.hold ? 'play' : 'pause',
      run: () => void setAgentHold(!agents?.hold),
    },
    {
      id: 'ai.inbox',
      group: 'AI 协作',
      label: none
        ? '向 AI 发画布指令（整个画面）'
        : `向 AI 发画布指令（${selectedIds.length} 个对象）`,
      keywords: 'inbox request ask ai prompt 画布指令 指令 外部 AI 请求',
      keys: 'Ctrl+Enter',
      icon: 'sparkles',
      run: () => openInbox(),
    },
    {
      id: 'ai.feed',
      group: 'AI 协作',
      label: '打开改动记录',
      keywords: 'changes history feed 改动 记录',
      icon: 'reset',
      run: openChangesTab,
    },
    {
      id: 'file.export',
      group: '工程',
      label: '导出作品…',
      keywords: 'export render mp4 png wav',
      icon: 'export',
      run: () => setModal('export'),
    },
    {
      id: 'file.newImage',
      group: '图片',
      label: '新建图片…',
      keywords: 'new image still poster cover thumbnail 图片 海报 封面 缩略图 小红书 公众号',
      icon: 'image',
      run: () => {
        setPlaying(false);
        setImageDialog('new');
      },
    },
    {
      id: 'file.exportImage',
      group: '图片',
      label: '导出图片…',
      keywords: 'export image png jpeg webp still poster 导出 图片 海报 封面',
      icon: 'export',
      disabled: !stillScene,
      run: () => {
        if (!stillScene) return;
        if (!stillMode) enterScene(stillScene.id);
        setImageDialog('export');
      },
    },
    ...(stillMode
      ? (
          [
            ['left', '左对齐'],
            ['hcenter', '水平居中'],
            ['right', '右对齐'],
            ['top', '顶对齐'],
            ['vcenter', '垂直居中'],
            ['bottom', '底对齐'],
            ['distribute-h', '水平等距分布'],
            ['distribute-v', '垂直等距分布'],
          ] as const
        ).map(([alignMode, label]) => ({
          id: `still.align.${alignMode}`,
          group: '图片',
          label: `${label}（选中图层）`,
          keywords: `align distribute ${alignMode} 对齐 分布`,
          icon: 'layers',
          disabled:
            !selectedIds.length ||
            (alignMode.startsWith('distribute') && selectedIds.length < 3),
          run: () => void alignSelection(alignMode),
        }))
      : []),
    {
      id: 'file.save',
      group: '工程',
      label: '保存',
      keywords: 'save',
      icon: 'check',
      keys: 'Ctrl+S',
      run: () => void run('save'),
    },
    {
      id: 'edit.undo',
      group: '工程',
      label: '撤销',
      keywords: 'undo',
      icon: 'undo',
      keys: 'Ctrl+Z',
      disabled: !state.canUndo,
      run: () => void run('undo'),
    },
    {
      id: 'edit.redo',
      group: '工程',
      label: '重做',
      keywords: 'redo',
      icon: 'redo',
      keys: 'Ctrl+Shift+Z',
      disabled: !state.canRedo,
      run: () => void run('redo'),
    },
    {
      id: 'file.settings',
      group: '工程',
      label: '工程设置（画布、帧率、时长）',
      keywords: 'settings project canvas fps',
      icon: 'settings',
      run: () => setModal('settings'),
    },
    {
      id: 'file.mcp',
      group: '工程',
      label: '连接 MCP / 外部 AI',
      keywords: 'mcp agent ai connect',
      icon: 'link',
      run: () => openMcpConnection(),
    },
    {
      id: 'file.media',
      group: '工程',
      label: '媒体与缓存管理',
      keywords: 'media cache proxy',
      icon: 'image',
      run: () => setMediaManaging(true),
    },
    {
      id: 'file.plugins',
      group: '工程',
      label: '打开插件管理器',
      keywords: 'plugins plugin manager 插件 扩展 模块 依赖',
      icon: 'plug',
      run: () => openPlugins('list'),
    },
    {
      id: 'file.plugins.install',
      group: '工程',
      label: '安装插件…',
      keywords: 'install plugin vmplugin zip git folder upgrade 插件 安装 升级 导入',
      icon: 'plus',
      run: () => openPlugins('install'),
    },
    ...studioTabs.map((tab) => ({
      id: `studio.${tab.id}`,
      group: '创作工具',
      label: `${tab.name} — ${tab.description}`,
      keywords: `studio tool ${tab.id}`,
      icon: tab.icon,
      run: () => {
        setPlaying(false);
        setStudioTab(tab.id);
      },
    })),
    ...(stillMode
      ? []
      : [
          {
            id: 'play.toggle',
            group: '播放',
            label: playing ? '暂停' : '播放',
            keywords: 'play pause',
            icon: playing ? 'pause' : 'play',
            keys: 'Space',
            run: () => setPlaying(!playing),
          },
          {
            id: 'play.start',
            group: '播放',
            label: '跳到第一帧',
            keywords: 'start home',
            icon: 'skipBack',
            keys: 'Home',
            run: () => setFrame(0),
          },
          {
            id: 'play.end',
            group: '播放',
            label: '跳到最后一帧',
            keywords: 'end',
            icon: 'skipForward',
            keys: 'End',
            run: () => setFrame(Math.max(0, activeDuration - 1)),
          },
        ]),
    ...(workspace === 'animation' || workspace === 'editing'
      ? (
          [
            ['text', '文字', 'text'],
            ['rect', '形状', 'shape rect'],
            ['ellipse', '椭圆', 'ellipse circle'],
            ['formula', '公式', 'formula math'],
            ['chart', '图表', 'chart'],
          ] as const
        ).map(([type, label, keywords]) => ({
          id: `add.${type}`,
          group: '添加',
          label: `添加${label}`,
          keywords: `add ${keywords}`,
          icon: type === 'formula' ? 'text' : type,
          run: () => void addNode(type as Node['type']),
        }))
      : []),
    ...(animation
      ? [
          {
            id: 'layer.group',
            group: '图层',
            label: '编组选中图层',
            keywords: 'group',
            icon: 'layers',
            keys: 'Ctrl+G',
            disabled: none,
            run: () => void editStructure('group'),
          },
          {
            id: 'layer.duplicate',
            group: '图层',
            label: '复制图层',
            keywords: 'duplicate',
            icon: 'copy',
            keys: 'Ctrl+D',
            disabled: none,
            run: () => void editStructure('duplicate', { offset: { x: 0, y: 0 } }),
          },
          {
            id: 'layer.delete',
            group: '图层',
            label: '删除图层',
            keywords: 'delete remove',
            icon: 'delete',
            keys: 'Delete',
            disabled: none,
            run: () => void editStructure('delete'),
          },
          {
            id: 'layer.up',
            group: '图层',
            label: '上移一层',
            keywords: 'order up raise',
            icon: 'up',
            disabled: none,
            run: () => void editStructure('order', { direction: 'up' }),
          },
          {
            id: 'layer.down',
            group: '图层',
            label: '下移一层',
            keywords: 'order down lower',
            icon: 'down',
            disabled: none,
            run: () => void editStructure('order', { direction: 'down' }),
          },
          {
            id: 'layer.check',
            group: '图层',
            label: '检查画面',
            keywords: 'visual check audit',
            icon: 'eye',
            disabled: visualCheckBusy || playing,
            run: () => void checkVisual(),
          },
        ]
      : []),
    {
      id: 'view.left',
      group: '面板',
      label: studio.showLeft ? '隐藏场景与图层栏' : '显示场景与图层栏',
      keywords: 'panel sidebar left project',
      icon: 'sidebarLeft',
      keys: 'Ctrl+Alt+L',
      run: () => toggleLayout('left'),
    },
    {
      id: 'view.right',
      group: '面板',
      label: studio.showRight ? '隐藏改动记录 / 属性栏' : '显示改动记录 / 属性栏',
      keywords: 'panel inspector right',
      icon: 'sidebarRight',
      keys: 'Ctrl+Alt+I',
      run: () => toggleLayout('right'),
    },
    {
      id: 'view.timeline',
      group: '面板',
      label: studio.showTimeline ? '折叠时间轴' : '展开时间轴',
      disabled: stillMode,
      keywords: 'timeline collapse expand',
      icon: 'panelBottom',
      keys: 'Ctrl+Alt+T',
      run: () => toggleLayout('timeline'),
    },
    {
      id: 'view.reset',
      group: '面板',
      label: '重置布局',
      keywords: 'reset layout',
      icon: 'reset',
      run: resetStudioLayout,
    },
    ...THEME_PREFERENCES.map((p) => ({
      id: `view.theme.${p.id}`,
      group: '外观',
      label: themeCommandLabel(p.id),
      keywords: `theme appearance ${p.id} 主题 外观 ${p.id === 'light' ? '亮色 浅色 白色 light' : p.id === 'dark' ? '暗色 深色 黑色 dark' : '跟随系统 自动 system auto'}`,
      icon: p.icon,
      keys: p.id === toggledTheme(theme.resolved) ? THEME_TOGGLE_KEYS : undefined,
      disabled: theme.preference === p.id,
      run: () => setThemePreference(p.id),
    })),
    {
      id: 'help.shortcuts',
      group: '帮助',
      label: '键盘快捷键',
      keywords: 'shortcuts keyboard help',
      icon: 'keyboard',
      keys: '?',
      run: () => setOverlay('shortcuts'),
    },
  ];
}

import {
  arePinsCompatible,
  defaultPinValue,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintHeaderTone,
  type BlueprintNode,
  type BlueprintPinSpec,
  type BlueprintPinType,
  type BlueprintScope,
} from './schema.js';

export interface BlueprintNodeSpec {
  type: string;
  title: string;
  subtitle?: string;
  category: string;
  headerTone: BlueprintHeaderTone;
  scopes: BlueprintScope[];
  keywords: string[];
  inputs: BlueprintPinSpec[];
  outputs: BlueprintPinSpec[];
}

const execIn: BlueprintPinSpec = { name: 'exec', label: '', type: 'exec' };
const execThen: BlueprintPinSpec = { name: 'then', label: '', type: 'exec' };

export const BLUEPRINT_NODE_CATALOG: readonly BlueprintNodeSpec[] = [
  // 1. Events (UE Crimson Red)
  {
    type: 'event.buildTimeline',
    title: '事件：构建时间线 (Event Build Timeline)',
    subtitle: 'Timeline Entry',
    category: '事件 (Events)',
    headerTone: 'event',
    scopes: ['timeline'],
    keywords: ['event', 'start', 'begin', 'timeline', 'sequence', '事件', '入口', '时间线'],
    inputs: [],
    outputs: [
      execThen,
      { name: 'projectWidth', label: '画布宽', type: 'int' },
      { name: 'projectHeight', label: '画布高', type: 'int' },
      { name: 'fps', label: '帧率 FPS', type: 'float' },
    ],
  },

  // 2. Timeline Segments & Structure (UE Action Blue)
  {
    type: 'timeline.prepareSequence',
    title: '初始化时间线 (Prepare Sequence)',
    category: '时间线与片段结构 (Timeline & Segments)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['sequence', 'prepare', 'reset', 'timeline', '时间线', '序列', '初始化', '清空轨道'],
    inputs: [
      execIn,
      { name: 'sequenceName', label: '序列名称', type: 'string', defaultValue: '蓝图编排时间线' },
      { name: 'clearExisting', label: '重置现有轨道', type: 'boolean', defaultValue: true },
      { name: 'bgColor', label: '新建场景底色', type: 'color', defaultValue: '#101525' },
    ],
    outputs: [execThen, { name: 'sequenceId', label: 'Sequence ID', type: 'string' }],
  },
  {
    type: 'timeline.sceneSegment',
    title: '场景片段 (Scene Segment)',
    subtitle: 'Timeline Clip',
    category: '时间线与片段结构 (Timeline & Segments)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['scene', 'clip', 'segment', 'shot', '场景', '片段', '镜头', '时间线分段'],
    inputs: [
      execIn,
      { name: 'sceneId', label: '源场景 ID', type: 'scene', defaultValue: '' },
      { name: 'label', label: '片段名称', type: 'string', defaultValue: '场景片段' },
      { name: 'durationFrames', label: '时长 (帧)', type: 'int', defaultValue: 90, min: 1 },
      { name: 'sourceIn', label: '源起点 (帧)', type: 'int', defaultValue: 0, min: 0 },
    ],
    outputs: [
      execThen,
      { name: 'clip', label: '片段 (Clip)', type: 'clip' },
      { name: 'durationFrames', label: '时长 (帧)', type: 'int' },
    ],
  },
  {
    type: 'timeline.assetSegment',
    title: '媒体素材片段 (Asset Segment)',
    subtitle: 'Image / Video Clip',
    category: '时间线与片段结构 (Timeline & Segments)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['asset', 'media', 'video', 'image', 'clip', '素材', '视频', '图片', '片段'],
    inputs: [
      execIn,
      { name: 'assetId', label: '素材资产 ID', type: 'asset', defaultValue: '' },
      { name: 'label', label: '片段名称', type: 'string', defaultValue: '素材片段' },
      { name: 'durationFrames', label: '时长 (帧)', type: 'int', defaultValue: 90, min: 1 },
      { name: 'sourceIn', label: '源起点 (帧)', type: 'int', defaultValue: 0, min: 0 },
      {
        name: 'fit',
        label: '画面适配',
        type: 'string',
        defaultValue: 'cover',
        options: ['cover', 'contain', 'fill'],
      },
    ],
    outputs: [
      execThen,
      { name: 'clip', label: '片段 (Clip)', type: 'clip' },
      { name: 'durationFrames', label: '时长 (帧)', type: 'int' },
    ],
  },
  {
    type: 'timeline.splitSegment',
    title: '拆分片段 (Split Segment)',
    subtitle: '1 → 2 Parts',
    category: '时间线与片段结构 (Timeline & Segments)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['split', 'cut', 'razor', 'divide', '拆分', '切分', '一拆二', '分段'],
    inputs: [
      execIn,
      { name: 'clip', label: '输入片段', type: 'clip' },
      { name: 'splitFrame', label: '拆分点 (帧)', type: 'int', defaultValue: 45, min: 1 },
    ],
    outputs: [
      execThen,
      { name: 'firstClip', label: '前半段 (First)', type: 'clip' },
      { name: 'secondClip', label: '后半段 (Second)', type: 'clip' },
    ],
  },
  {
    type: 'timeline.trimSpeed',
    title: '裁剪与变速 (Trim & Speed)',
    category: '时间线与片段结构 (Timeline & Segments)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['trim', 'speed', 'rate', 'fade', '裁剪', '入出点', '变速', '淡入淡出'],
    inputs: [
      execIn,
      { name: 'clip', label: '输入片段', type: 'clip' },
      { name: 'trimStart', label: '裁头 (帧)', type: 'int', defaultValue: 0, min: 0 },
      { name: 'trimEnd', label: '裁尾 (帧)', type: 'int', defaultValue: 0, min: 0 },
      { name: 'speed', label: '速率倍数', type: 'float', defaultValue: 1, min: 0.1, max: 8, step: 0.1 },
      { name: 'fadeIn', label: '淡入 (帧)', type: 'int', defaultValue: 0, min: 0 },
      { name: 'fadeOut', label: '淡出 (帧)', type: 'int', defaultValue: 0, min: 0 },
    ],
    outputs: [
      execThen,
      { name: 'clip', label: '片段 (Clip)', type: 'clip' },
      { name: 'durationFrames', label: '输出时长 (帧)', type: 'int' },
    ],
  },
  {
    type: 'timeline.overlayLayer',
    title: '叠加画中画 / 包装层 (Overlay Layer)',
    category: '时间线与片段结构 (Timeline & Segments)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['overlay', 'pip', 'component', 'badge', '叠加', '画中画', '包装层', '角标', 'tsx'],
    inputs: [
      execIn,
      { name: 'baseClip', label: '主片段', type: 'clip' },
      { name: 'overlaySceneId', label: '叠加场景 ID', type: 'scene', defaultValue: '' },
      { name: 'componentPath', label: '或 TSX 组件路径', type: 'string', defaultValue: '' },
      { name: 'x', label: 'X 坐标', type: 'float', defaultValue: 80 },
      { name: 'y', label: 'Y 坐标', type: 'float', defaultValue: 80 },
      { name: 'scale', label: '缩放比例', type: 'float', defaultValue: 1, min: 0.05, max: 4, step: 0.05 },
      { name: 'opacity', label: '不透明度', type: 'float', defaultValue: 1, min: 0, max: 1, step: 0.05 },
    ],
    outputs: [execThen, { name: 'clip', label: '合成后片段', type: 'clip' }],
  },
  {
    type: 'timeline.appendTrack',
    title: '拼接到轨道 (Append to Track)',
    category: '时间线与片段结构 (Timeline & Segments)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['append', 'place', 'track', 'concat', '入轨', '拼接', '写入轨道', '时间线'],
    inputs: [
      execIn,
      { name: 'clip', label: '输入片段', type: 'clip' },
      { name: 'trackName', label: '目标视频轨', type: 'string', defaultValue: '主画面轨' },
      { name: 'gapFrames', label: '前置留白 (帧)', type: 'int', defaultValue: 0, min: 0 },
    ],
    outputs: [
      execThen,
      { name: 'placedClip', label: '已入轨片段', type: 'clip' },
      { name: 'startFrame', label: '起始帧', type: 'int' },
      { name: 'endFrame', label: '结束帧', type: 'int' },
    ],
  },
  {
    type: 'timeline.placeAudio',
    title: '放置音频与闪避 (Place Audio)',
    category: '时间线与片段结构 (Timeline & Segments)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['audio', 'bgm', 'music', 'sfx', 'ducking', '音频', '配乐', '音效', '闪避'],
    inputs: [
      execIn,
      { name: 'assetId', label: '音频资产 ID', type: 'asset', defaultValue: '' },
      { name: 'trackName', label: '音频轨道名', type: 'string', defaultValue: '配乐轨' },
      { name: 'startFrame', label: '起始帧', type: 'int', defaultValue: 0, min: 0 },
      { name: 'durationFrames', label: '时长 (0=跟随序列)', type: 'int', defaultValue: 0, min: 0 },
      { name: 'volume', label: '音量', type: 'float', defaultValue: 0.8, min: 0, max: 2, step: 0.05 },
      { name: 'fadeIn', label: '淡入 (帧)', type: 'int', defaultValue: 15, min: 0 },
      { name: 'fadeOut', label: '淡出 (帧)', type: 'int', defaultValue: 24, min: 0 },
      { name: 'duckUnderVoice', label: '启用人声闪避', type: 'boolean', defaultValue: true },
    ],
    outputs: [execThen, { name: 'endFrame', label: '结束帧', type: 'int' }],
  },
  {
    type: 'timeline.addMarker',
    title: '打章节 / 节拍标记 (Add Marker)',
    category: '时间线与片段结构 (Timeline & Segments)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['marker', 'chapter', 'beat', 'cue', '标记', '章节', '节拍点'],
    inputs: [
      execIn,
      { name: 'frame', label: '时间帧', type: 'int', defaultValue: 0, min: 0 },
      { name: 'label', label: '标记名称', type: 'string', defaultValue: '关键节点' },
      {
        name: 'kind',
        label: '标记类型',
        type: 'string',
        defaultValue: 'chapter',
        options: ['chapter', 'beat', 'marker'],
      },
    ],
    outputs: [execThen],
  },

  // 3. MCP AI Requirement Nodes (Mint/AI Tone — Strictly for External MCP Agent to Read & Author)
  {
    type: 'ai.requirement',
    title: 'AI 要求节点 (MCP AI Requirement)',
    subtitle: '供外部 MCP AI 读取并实现',
    category: 'MCP AI 要求 (AI Requirements)',
    headerTone: 'ai',
    scopes: ['timeline', 'macro'],
    keywords: [
      'ai',
      'mcp',
      'prompt',
      'requirement',
      'instruction',
      'inbox',
      'agent',
      '要求',
      '提示词',
      '指令',
      '委托',
    ],
    inputs: [
      execIn,
      { name: 'inputClip', label: '上游片段 (可选)', type: 'clip' },
      { name: 'referenceAsset', label: '参考素材 (可选)', type: 'asset', defaultValue: '' },
      {
        name: 'requirement',
        label: 'AI 要求提示词',
        type: 'string',
        defaultValue: '为当前镜头添加科技感动态信息框与节奏卡点动效',
        multiline: true,
      },
      {
        name: 'deliverable',
        label: '期望交付方式',
        type: 'string',
        defaultValue: 'modify-scene',
        options: ['modify-scene', 'tsx-component', 'keyframes', 'new-scene'],
      },
      { name: 'durationFrames', label: '段落时长 (帧)', type: 'int', defaultValue: 90, min: 1 },
      { name: 'styleNotes', label: '风格与约束补充', type: 'string', defaultValue: '' },
    ],
    outputs: [
      execThen,
      { name: 'clip', label: '输出片段 (Clip)', type: 'clip' },
      { name: 'sceneId', label: '绑定场景 ID', type: 'scene' },
    ],
  },

  // 4. Native Motion & Camera Nodes (UE Action Blue)
  {
    type: 'motion.applyPreset',
    title: '添加动效预设 (Motion Preset)',
    subtitle: 'Native Motion Template',
    category: '动效与镜头运镜 (Motion & Camera)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['motion', 'preset', 'pop', 'slide', 'pulse', 'wipe', 'fade', '动效', '入场', '弹出', '预设'],
    inputs: [
      execIn,
      { name: 'clip', label: '输入片段', type: 'clip' },
      {
        name: 'preset',
        label: '内置动效',
        type: 'string',
        defaultValue: 'pop',
        options: ['pop', 'fadeSlide', 'pulse', 'wipeText', 'fadeOut'],
      },
      { name: 'startOffset', label: '起始偏移 (帧)', type: 'int', defaultValue: 0, min: 0 },
      { name: 'durationFrames', label: '动效时长 (帧)', type: 'int', defaultValue: 24, min: 2 },
      { name: 'targetNodeId', label: '指定图层 ID (空=主层)', type: 'string', defaultValue: '' },
    ],
    outputs: [execThen, { name: 'clip', label: '带预设动效片段', type: 'clip' }],
  },
  {
    type: 'motion.springCurve',
    title: '弹簧与缓动关键帧 (Spring / Ease)',
    category: '动效与镜头运镜 (Motion & Camera)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['spring', 'ease', 'keyframe', 'curve', 'overshoot', '弹簧', '缓动', '关键帧', '动画曲线'],
    inputs: [
      execIn,
      { name: 'clip', label: '输入片段', type: 'clip' },
      {
        name: 'property',
        label: '动画属性',
        type: 'string',
        defaultValue: 'scale',
        options: ['scale', 'x', 'y', 'rotation', 'opacity'],
      },
      { name: 'fromValue', label: '起始值', type: 'float', defaultValue: 0.82, step: 0.05 },
      { name: 'toValue', label: '目标值', type: 'float', defaultValue: 1, step: 0.05 },
      { name: 'startOffset', label: '起始偏移 (帧)', type: 'int', defaultValue: 0, min: 0 },
      { name: 'durationFrames', label: '过渡帧数', type: 'int', defaultValue: 24, min: 2 },
      {
        name: 'easing',
        label: '曲线类型',
        type: 'string',
        defaultValue: 'overshoot',
        options: ['overshoot', 'easeOut', 'easeInOut', 'linear'],
      },
      { name: 'targetNodeId', label: '指定图层 ID (空=主层)', type: 'string', defaultValue: '' },
    ],
    outputs: [execThen, { name: 'clip', label: '带关键帧片段', type: 'clip' }],
  },
  {
    type: 'motion.textReveal',
    title: '文字逐字动效 (Text Reveal)',
    category: '动效与镜头运镜 (Motion & Camera)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['text', 'typewriter', 'stagger', 'grapheme', 'word', '文字动效', '逐字', '打字机', '错位弹出'],
    inputs: [
      execIn,
      { name: 'clip', label: '输入片段', type: 'clip' },
      {
        name: 'unit',
        label: '拆分粒度',
        type: 'string',
        defaultValue: 'grapheme',
        options: ['grapheme', 'word'],
      },
      { name: 'startOffset', label: '起始帧', type: 'int', defaultValue: 0, min: 0 },
      { name: 'durationFrames', label: '单字时长 (帧)', type: 'int', defaultValue: 16, min: 2 },
      { name: 'stagger', label: '错位间隔 (帧)', type: 'int', defaultValue: 2, min: 0 },
      { name: 'offsetY', label: 'Y 轴位移', type: 'float', defaultValue: 24 },
      { name: 'scale', label: '初始缩放', type: 'float', defaultValue: 0.85, min: 0.1, max: 3, step: 0.05 },
    ],
    outputs: [execThen, { name: 'clip', label: '带文字动效片段', type: 'clip' }],
  },
  {
    type: 'motion.cameraMove',
    title: '镜头推拉摇移 (Camera Move)',
    category: '动效与镜头运镜 (Motion & Camera)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['camera', 'zoom', 'pan', 'push', 'ken burns', 'shake', '镜头', '推拉', '运镜', '震屏'],
    inputs: [
      execIn,
      { name: 'clip', label: '输入片段', type: 'clip' },
      {
        name: 'move',
        label: '运镜方式',
        type: 'string',
        defaultValue: 'push-in',
        options: ['push-in', 'pull-out', 'pan-right', 'pan-left', 'ken-burns', 'shake'],
      },
      {
        name: 'intensity',
        label: '运镜幅度',
        type: 'float',
        defaultValue: 0.14,
        min: 0.02,
        max: 0.8,
        step: 0.02,
      },
      { name: 'durationFrames', label: '时长 (0=铺满片段)', type: 'int', defaultValue: 0, min: 0 },
    ],
    outputs: [execThen, { name: 'clip', label: '带运镜片段', type: 'clip' }],
  },

  // 5. Visual Effects, Transitions & Captions (UE Action Blue)
  {
    type: 'fx.transition',
    title: '片段转场连接 (Clip Transition)',
    subtitle: 'Connect A → B',
    category: '视觉特效、转场与字幕 (Effects & Transitions)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['transition', 'crossfade', 'wipe', 'zoom', 'slide', '转场', '叠化', '衔接', '连接片段'],
    inputs: [
      execIn,
      { name: 'fromClip', label: '前一段 (From)', type: 'clip' },
      { name: 'toClip', label: '后一段 (To)', type: 'clip' },
      {
        name: 'style',
        label: '转场样式',
        type: 'string',
        defaultValue: 'zoom',
        options: ['crossfade', 'zoom', 'slide', 'push', 'wipe', 'iris', 'dip'],
      },
      {
        name: 'direction',
        label: '转场方向',
        type: 'string',
        defaultValue: 'left',
        options: ['left', 'right', 'up', 'down'],
      },
      { name: 'durationFrames', label: '重叠帧数', type: 'int', defaultValue: 18, min: 2, max: 180 },
      { name: 'trackName', label: '目标视频轨', type: 'string', defaultValue: '主画面轨' },
    ],
    outputs: [
      execThen,
      { name: 'tailClip', label: '后段片段 (可继续串转场)', type: 'clip' },
      { name: 'endFrame', label: '合成结束帧', type: 'int' },
    ],
  },
  {
    type: 'fx.visualFilter',
    title: '添加视觉滤镜 (Visual Filter)',
    category: '视觉特效、转场与字幕 (Effects & Transitions)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['effect', 'filter', 'glow', 'bloom', 'blur', 'rgbSplit', 'color', '滤镜', '发光', '色差', '调色'],
    inputs: [
      execIn,
      { name: 'clip', label: '输入片段', type: 'clip' },
      {
        name: 'effectType',
        label: '滤镜类型',
        type: 'string',
        defaultValue: 'glow',
        options: ['glow', 'bloom', 'blur', 'color', 'rgbSplit', 'shadow'],
      },
      { name: 'intensity', label: '强度', type: 'float', defaultValue: 1, min: 0, max: 4, step: 0.1 },
      { name: 'radius', label: '半径 / 偏移', type: 'float', defaultValue: 24, min: 0, max: 200, step: 2 },
      { name: 'tintColor', label: '光晕 / 投影色', type: 'color', defaultValue: '#38bdf8' },
    ],
    outputs: [execThen, { name: 'clip', label: '带滤镜片段', type: 'clip' }],
  },
  {
    type: 'fx.attachCaptions',
    title: '挂载字幕轨道 (Attach Captions)',
    category: '视觉特效、转场与字幕 (Effects & Transitions)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['caption', 'subtitle', 'srt', 'lyrics', '字幕', '台词', '花字轨'],
    inputs: [
      execIn,
      { name: 'lines', label: '字幕数组', type: 'string', isArray: true },
      { name: 'startFrame', label: '起始帧', type: 'int', defaultValue: 0, min: 0 },
      { name: 'framesPerLine', label: '每句帧数', type: 'int', defaultValue: 75, min: 10 },
      { name: 'fontSize', label: '字号', type: 'int', defaultValue: 44, min: 16, max: 140 },
      { name: 'textColor', label: '字幕颜色', type: 'color', defaultValue: '#f8fafc' },
    ],
    outputs: [execThen, { name: 'endFrame', label: '字幕结束帧', type: 'int' }],
  },

  // 6. UE Flow Control, Variables, Macros & Pure Data
  {
    type: 'flow.sequence',
    title: '顺序执行 (Sequence)',
    category: '流程控制 (Flow Control)',
    headerTone: 'flow',
    scopes: ['timeline', 'macro'],
    keywords: ['sequence', 'then', 'order', '顺序', '串行', '多路执行'],
    inputs: [execIn],
    outputs: [
      { name: 'then0', label: 'Then 0', type: 'exec' },
      { name: 'then1', label: 'Then 1', type: 'exec' },
    ],
  },
  {
    type: 'flow.branch',
    title: '条件分支 (Branch)',
    category: '流程控制 (Flow Control)',
    headerTone: 'flow',
    scopes: ['timeline', 'macro'],
    keywords: ['if', 'branch', 'condition', 'bool', '分支', '判断', '条件'],
    inputs: [
      execIn,
      { name: 'condition', label: 'Condition', type: 'boolean', defaultValue: true },
    ],
    outputs: [
      { name: 'true', label: 'True', type: 'exec' },
      { name: 'false', label: 'False', type: 'exec' },
    ],
  },
  {
    type: 'flow.forEach',
    title: '遍历数组 (ForEachLoop)',
    category: '流程控制 (Flow Control)',
    headerTone: 'flow',
    scopes: ['timeline', 'macro'],
    keywords: ['foreach', 'loop', 'array', 'map', '遍历', '循环', '批量片段'],
    inputs: [execIn, { name: 'array', label: 'Array', type: 'any', isArray: true }],
    outputs: [
      { name: 'loopBody', label: 'Loop Body', type: 'exec' },
      { name: 'element', label: 'Array Element', type: 'any' },
      { name: 'index', label: 'Array Index', type: 'int' },
      { name: 'completed', label: 'Completed', type: 'exec' },
    ],
  },
  {
    type: 'flow.forLoop',
    title: '计数循环 (ForLoop)',
    category: '流程控制 (Flow Control)',
    headerTone: 'flow',
    scopes: ['timeline', 'macro'],
    keywords: ['for', 'loop', 'index', 'count', '计数', '循环'],
    inputs: [
      execIn,
      { name: 'firstIndex', label: 'First Index', type: 'int', defaultValue: 0 },
      { name: 'lastIndex', label: 'Last Index', type: 'int', defaultValue: 2 },
    ],
    outputs: [
      { name: 'loopBody', label: 'Loop Body', type: 'exec' },
      { name: 'index', label: 'Index', type: 'int' },
      { name: 'completed', label: 'Completed', type: 'exec' },
    ],
  },
  {
    type: 'flow.select',
    title: '数据选择 (Select)',
    category: '流程控制 (Flow Control)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['select', 'ternary', 'switch', 'pick', '选择', '三元'],
    inputs: [
      { name: 'pickA', label: 'Pick A', type: 'boolean', defaultValue: true },
      { name: 'a', label: 'Option A', type: 'any', defaultValue: '' },
      { name: 'b', label: 'Option B', type: 'any', defaultValue: '' },
    ],
    outputs: [{ name: 'value', label: 'Return Value', type: 'any' }],
  },
  {
    type: 'macro.entry',
    title: '宏输入 (Macro Inputs)',
    category: '宏与子图 (Macros)',
    headerTone: 'flow',
    scopes: ['macro'],
    keywords: ['macro', 'input', 'entry', '宏输入'],
    inputs: [],
    outputs: [],
  },
  {
    type: 'macro.exit',
    title: '宏输出 (Macro Outputs)',
    category: '宏与子图 (Macros)',
    headerTone: 'flow',
    scopes: ['macro'],
    keywords: ['macro', 'output', 'exit', 'return', '宏输出'],
    inputs: [],
    outputs: [],
  },
  {
    type: 'macro.call',
    title: '调用宏 (Call Macro)',
    subtitle: 'Subgraph',
    category: '宏与子图 (Macros)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['macro', 'subgraph', 'call', 'function', '宏', '子图', '封装'],
    inputs: [execIn],
    outputs: [execThen],
  },
  {
    type: 'var.get',
    title: '读取变量 (Get)',
    category: '变量 (Variables)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['get', 'variable', 'read', '读取变量'],
    inputs: [],
    outputs: [{ name: 'value', label: 'Value', type: 'any' }],
  },
  {
    type: 'var.set',
    title: '设置变量 (Set)',
    category: '变量 (Variables)',
    headerTone: 'action',
    scopes: ['timeline', 'macro'],
    keywords: ['set', 'variable', 'write', 'assign', '设置变量'],
    inputs: [execIn, { name: 'value', label: 'Value', type: 'any' }],
    outputs: [execThen, { name: 'value', label: 'Value', type: 'any' }],
  },

  // Pure String / Array / Math Helpers (UE Pure Emerald Green)
  {
    type: 'str.split',
    title: '多行 / 分隔拆数组 (Split Text)',
    category: '纯数据运算 (Pure Data & Math)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['split', 'lines', 'array', 'string', '分行', '拆数组', '文本分割'],
    inputs: [
      { name: 'text', label: 'Text', type: 'string', defaultValue: '', multiline: true },
      { name: 'delimiter', label: 'Delimiter', type: 'string', defaultValue: '\\n' },
      { name: 'trimEmpty', label: 'Trim Empty', type: 'boolean', defaultValue: true },
    ],
    outputs: [
      { name: 'items', label: 'Items', type: 'string', isArray: true },
      { name: 'count', label: 'Count', type: 'int' },
    ],
  },
  {
    type: 'str.format',
    title: '格式化文本 (Format Text)',
    category: '纯数据运算 (Pure Data & Math)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['format', 'concat', 'join', 'template', '拼接文本', '格式化'],
    inputs: [
      { name: 'template', label: 'Template', type: 'string', defaultValue: '{0} — {1}' },
      { name: 'arg0', label: '{0}', type: 'string', defaultValue: '' },
      { name: 'arg1', label: '{1}', type: 'string', defaultValue: '' },
    ],
    outputs: [{ name: 'text', label: 'Text', type: 'string' }],
  },
  {
    type: 'arr.make',
    title: '构建数组 (Make Array)',
    category: '纯数据运算 (Pure Data & Math)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['array', 'make', 'list', '构建数组', '列表'],
    inputs: [
      { name: 'item0', label: '[0]', type: 'any', defaultValue: '' },
      { name: 'item1', label: '[1]', type: 'any', defaultValue: '' },
    ],
    outputs: [{ name: 'array', label: 'Array', type: 'any', isArray: true }],
  },
  {
    type: 'arr.get',
    title: '按索引取元素 (Array Get)',
    category: '纯数据运算 (Pure Data & Math)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['array', 'get', 'index', 'item', '取元素', '下标'],
    inputs: [
      { name: 'array', label: 'Array', type: 'any', isArray: true },
      { name: 'index', label: 'Index', type: 'int', defaultValue: 0, min: 0 },
    ],
    outputs: [{ name: 'item', label: 'Element', type: 'any' }],
  },
  {
    type: 'arr.length',
    title: '数组长度 (Array Length)',
    category: '纯数据运算 (Pure Data & Math)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['array', 'length', 'count', 'size', '数组长度', '数量'],
    inputs: [{ name: 'array', label: 'Array', type: 'any', isArray: true }],
    outputs: [{ name: 'length', label: 'Length', type: 'int' }],
  },
  {
    type: 'math.secondsToFrames',
    title: '秒转帧数 (Seconds → Frames)',
    category: '纯数据运算 (Pure Data & Math)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['seconds', 'frames', 'fps', 'time', '秒转帧', '时长换算'],
    inputs: [
      { name: 'seconds', label: '秒数 (s)', type: 'float', defaultValue: 3, min: 0, step: 0.25 },
      { name: 'fps', label: 'FPS', type: 'float', defaultValue: 30, min: 1 },
    ],
    outputs: [{ name: 'frames', label: '帧数 (Frames)', type: 'int' }],
  },
  {
    type: 'math.op',
    title: '数值运算 (Math Op)',
    category: '纯数据运算 (Pure Data & Math)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['math', 'add', 'sub', 'mul', 'div', '加减乘除', '数值计算'],
    inputs: [
      {
        name: 'op',
        label: 'Op',
        type: 'string',
        defaultValue: 'add',
        options: ['add', 'sub', 'mul', 'div', 'min', 'max'],
      },
      { name: 'a', label: 'A', type: 'float', defaultValue: 0 },
      { name: 'b', label: 'B', type: 'float', defaultValue: 1 },
    ],
    outputs: [{ name: 'result', label: 'Result', type: 'float' }],
  },
  {
    type: 'math.compare',
    title: '数值比较 (Compare)',
    category: '纯数据运算 (Pure Data & Math)',
    headerTone: 'pure',
    scopes: ['timeline', 'macro'],
    keywords: ['compare', 'gt', 'lt', 'eq', '比较', '大于', '小于'],
    inputs: [
      {
        name: 'op',
        label: 'Op',
        type: 'string',
        defaultValue: 'gt',
        options: ['gt', 'gte', 'lt', 'lte', 'eq', 'neq'],
      },
      { name: 'a', label: 'A', type: 'float', defaultValue: 0 },
      { name: 'b', label: 'B', type: 'float', defaultValue: 0 },
    ],
    outputs: [{ name: 'result', label: 'Bool', type: 'boolean' }],
  },
];

const specByType = new Map<string, BlueprintNodeSpec>(
  BLUEPRINT_NODE_CATALOG.map((spec) => [spec.type, spec]),
);

export function getBlueprintNodeSpec(type: string): BlueprintNodeSpec | undefined {
  return specByType.get(type);
}

export interface ResolvedNodePins {
  title: string;
  subtitle?: string;
  headerTone: BlueprintHeaderTone;
  isAiRequirement: boolean;
  inputs: BlueprintPinSpec[];
  outputs: BlueprintPinSpec[];
}

export function resolveBlueprintNodePins(
  node: BlueprintNode,
  doc: BlueprintDocument,
  graph: BlueprintGraph,
  resolveExternal?: (source: string) => BlueprintDocument | undefined,
): ResolvedNodePins {
  if (node.type === 'var.get' || node.type === 'var.set') {
    const variable = doc.variables.find((v) => v.name === node.variableName);
    const pinType: BlueprintPinType = variable ? variable.type : 'any';
    const isArray = variable ? variable.isArray : false;
    const display = variable?.label || node.variableName || 'Variable';
    if (node.type === 'var.get') {
      return {
        title: node.title || `Get ${display}`,
        headerTone: 'pure',
        isAiRequirement: false,
        inputs: [],
        outputs: [{ name: 'value', label: display, type: pinType, isArray }],
      };
    }
    return {
      title: node.title || `Set ${display}`,
      headerTone: 'action',
      isAiRequirement: false,
      inputs: [
        execIn,
        {
          name: 'value',
          label: display,
          type: pinType,
          isArray,
          defaultValue: variable?.defaultValue ?? defaultPinValue(pinType, isArray),
        },
      ],
      outputs: [execThen, { name: 'value', label: display, type: pinType, isArray }],
    };
  }

  if (node.type === 'flow.sequence') {
    const count = Math.max(2, Math.min(12, node.sequenceCount ?? 2));
    return {
      title: node.title || '顺序执行 (Sequence)',
      headerTone: 'flow',
      isAiRequirement: false,
      inputs: [execIn],
      outputs: Array.from({ length: count }, (_, i) => ({
        name: `then${i}`,
        label: `Then ${i}`,
        type: 'exec' as const,
      })),
    };
  }

  if (node.type === 'arr.make') {
    const count = Math.max(1, Math.min(12, node.sequenceCount ?? 2));
    return {
      title: node.title || '构建数组 (Make Array)',
      headerTone: 'pure',
      isAiRequirement: false,
      inputs: Array.from({ length: count }, (_, i) => ({
        name: `item${i}`,
        label: `[${i}]`,
        type: 'any' as const,
        defaultValue: '',
      })),
      outputs: [{ name: 'array', label: 'Array', type: 'any', isArray: true }],
    };
  }

  if (node.type === 'str.format') {
    const count = Math.max(1, Math.min(8, node.sequenceCount ?? 2));
    return {
      title: node.title || '格式化文本 (Format Text)',
      headerTone: 'pure',
      isAiRequirement: false,
      inputs: [
        { name: 'template', label: 'Template', type: 'string', defaultValue: '{0} — {1}' },
        ...Array.from({ length: count }, (_, i) => ({
          name: `arg${i}`,
          label: `{${i}}`,
          type: 'string' as const,
          defaultValue: '',
        })),
      ],
      outputs: [{ name: 'text', label: 'Text', type: 'string' }],
    };
  }

  if (node.type === 'macro.entry') {
    return {
      title: node.title || '宏输入 (Inputs)',
      headerTone: 'flow',
      isAiRequirement: false,
      inputs: [],
      outputs: graph.inputs,
    };
  }

  if (node.type === 'macro.exit') {
    return {
      title: node.title || '宏输出 (Outputs)',
      headerTone: 'flow',
      isAiRequirement: false,
      inputs: graph.outputs,
      outputs: [],
    };
  }

  if (node.type === 'macro.call') {
    let targetGraph: BlueprintGraph | undefined;
    let subtitle = 'Local Macro';
    if (node.macroGraphId) {
      targetGraph = doc.graphs.find((g) => g.id === node.macroGraphId);
    } else if (node.macroSource && resolveExternal) {
      const ext = resolveExternal(node.macroSource);
      targetGraph = ext?.graphs.find((g) => g.kind === 'macro') ?? ext?.graphs[0];
      subtitle = ext?.name ?? node.macroSource;
    }
    const inputs = targetGraph?.inputs ?? node.customPins ?? [execIn];
    const outputs = targetGraph?.outputs ?? [execThen];
    const hasExec =
      inputs.some((p) => p.type === 'exec') || outputs.some((p) => p.type === 'exec');
    return {
      title: node.title || targetGraph?.name || '调用宏 (Call Macro)',
      subtitle,
      headerTone: hasExec ? 'action' : 'pure',
      isAiRequirement: false,
      inputs,
      outputs,
    };
  }

  const spec = specByType.get(node.type);
  if (!spec) {
    return {
      title: node.title || node.type,
      headerTone: 'action',
      isAiRequirement: false,
      inputs: node.customPins ?? [],
      outputs: [],
    };
  }

  const extraInputs = node.customPins ?? [];
  return {
    title: node.title || spec.title,
    subtitle: spec.subtitle,
    headerTone: spec.headerTone,
    isAiRequirement: spec.type === 'ai.requirement',
    inputs: extraInputs.length ? [...spec.inputs, ...extraInputs] : [...spec.inputs],
    outputs: [...spec.outputs],
  };
}

export interface BlueprintSearchContext {
  scope: BlueprintScope;
  query?: string;
  doc?: BlueprintDocument;
  fromPin?: {
    direction: 'output' | 'input';
    type: BlueprintPinType;
    isArray?: boolean;
  };
}

export interface BlueprintSearchCandidate {
  key: string;
  nodeType: string;
  title: string;
  category: string;
  headerTone: BlueprintHeaderTone;
  variableName?: string;
  macroGraphId?: string;
  autoConnectPin?: string;
  score: number;
}

function matchQueryScore(query: string, texts: string[]): number {
  const q = query.trim().toLowerCase();
  if (!q) return 1;
  const hay = texts.join(' ').toLowerCase();
  if (hay.startsWith(q)) return 100;
  if (hay.includes(q)) return 75;
  const tokens = q.split(/\s+/).filter(Boolean);
  if (tokens.every((t) => hay.includes(t))) return 60;
  return 0;
}

/**
 * UE-style context-sensitive node search: filters by Blueprint scope, fuzzy query, AND
 * pin wire compatibility when dragging a pin into empty canvas space.
 */
export function searchBlueprintNodes(ctx: BlueprintSearchContext): BlueprintSearchCandidate[] {
  const query = ctx.query ?? '';
  const results: BlueprintSearchCandidate[] = [];

  const checkCompatibility = (
    inputs: BlueprintPinSpec[],
    outputs: BlueprintPinSpec[],
  ): { ok: boolean; autoConnectPin?: string } => {
    if (!ctx.fromPin) return { ok: true };
    if (ctx.fromPin.direction === 'output') {
      const hit = inputs.find((pin) => arePinsCompatible(ctx.fromPin!, pin));
      return hit ? { ok: true, autoConnectPin: hit.name } : { ok: false };
    }
    const hit = outputs.find((pin) => arePinsCompatible(pin, ctx.fromPin!));
    return hit ? { ok: true, autoConnectPin: hit.name } : { ok: false };
  };

  for (const spec of BLUEPRINT_NODE_CATALOG) {
    if (spec.type === 'var.get' || spec.type === 'var.set' || spec.type === 'macro.call') continue;
    if (spec.type === 'macro.entry' || spec.type === 'macro.exit') continue;
    const scopeAllowed =
      ctx.scope === 'macro'
        ? spec.scopes.includes('macro')
        : spec.scopes.includes(ctx.scope);
    if (!scopeAllowed) continue;

    const compat = checkCompatibility(spec.inputs, spec.outputs);
    if (!compat.ok) continue;

    const score = matchQueryScore(query, [
      spec.title,
      spec.type,
      spec.category,
      ...spec.keywords,
    ]);
    if (score <= 0) continue;

    const priorityBoost =
      spec.type === 'ai.requirement'
        ? 8
        : spec.type.startsWith('motion.') || spec.type.startsWith('fx.') || spec.type.startsWith('timeline.')
          ? 5
          : 0;

    results.push({
      key: spec.type,
      nodeType: spec.type,
      title: spec.title,
      category: spec.category,
      headerTone: spec.headerTone,
      autoConnectPin: compat.autoConnectPin,
      score: score + priorityBoost,
    });
  }

  if (ctx.doc) {
    for (const v of ctx.doc.variables) {
      const display = v.label || v.name;
      const getOutputs: BlueprintPinSpec[] = [
        { name: 'value', label: display, type: v.type, isArray: v.isArray },
      ];
      const getCompat = checkCompatibility([], getOutputs);
      const getScore = matchQueryScore(query, [`Get ${display}`, v.name, 'get', '读取', '变量']);
      if (getCompat.ok && getScore > 0) {
        results.push({
          key: `var.get:${v.name}`,
          nodeType: 'var.get',
          title: `Get ${display}`,
          category: '变量 (Variables)',
          headerTone: 'pure',
          variableName: v.name,
          autoConnectPin: getCompat.autoConnectPin,
          score: getScore + 6,
        });
      }

      const setInputs: BlueprintPinSpec[] = [
        execIn,
        { name: 'value', label: display, type: v.type, isArray: v.isArray },
      ];
      const setOutputs: BlueprintPinSpec[] = [
        execThen,
        { name: 'value', label: display, type: v.type, isArray: v.isArray },
      ];
      const setCompat = checkCompatibility(setInputs, setOutputs);
      const setScore = matchQueryScore(query, [`Set ${display}`, v.name, 'set', '设置', '变量']);
      if (setCompat.ok && setScore > 0) {
        results.push({
          key: `var.set:${v.name}`,
          nodeType: 'var.set',
          title: `Set ${display}`,
          category: '变量 (Variables)',
          headerTone: 'action',
          variableName: v.name,
          autoConnectPin: setCompat.autoConnectPin,
          score: setScore + 4,
        });
      }
    }

    for (const macro of ctx.doc.graphs.filter((g) => g.kind === 'macro')) {
      const compat = checkCompatibility(macro.inputs, macro.outputs);
      const score = matchQueryScore(query, [macro.name, 'macro', '宏', '调用']);
      if (compat.ok && score > 0) {
        const hasExec =
          macro.inputs.some((p) => p.type === 'exec') ||
          macro.outputs.some((p) => p.type === 'exec');
        results.push({
          key: `macro.call:${macro.id}`,
          nodeType: 'macro.call',
          title: `调用宏：${macro.name}`,
          category: '宏与子图 (Macros)',
          headerTone: hasExec ? 'action' : 'pure',
          macroGraphId: macro.id,
          autoConnectPin: compat.autoConnectPin,
          score: score + 7,
        });
      }
    }
  }

  return results.sort((a, b) => b.score - a.score || a.title.localeCompare(b.title, 'zh-CN'));
}

export function createStarterTimelineBlueprint(
  id = 'bp-timeline-main',
  name = '时间线分段与动效编排蓝图',
  sceneIds: string[] = [],
): BlueprintDocument {
  const firstSceneId = sceneIds[0] ?? '';
  const secondSceneId = sceneIds[1] ?? firstSceneId;
  return {
    kind: 'blueprint',
    version: 1,
    id,
    name,
    description:
      '将时间线拆分为可连线的片段节点，在段落之间串联原生动效、镜头推拉、转场与供外部 MCP AI 读取执行的要求节点。',
    scope: 'timeline',
    variables: [
      {
        id: 'v-title',
        name: 'episodeTitle',
        label: '本期主标题',
        type: 'string',
        isArray: false,
        defaultValue: 'Vmotion 蓝图：时间线拆解与动效编排',
        instanceEditable: true,
        category: '本期可变内容',
      },
      {
        id: 'v-ai-req',
        name: 'coreAiPrompt',
        label: '中段 AI 动效要求 (给 MCP)',
        type: 'string',
        isArray: false,
        defaultValue: '在主体右侧设计一组三行科技感指标浮层，按节拍错位弹入并带轻微光晕',
        instanceEditable: true,
        category: 'MCP AI 要求槽位',
      },
      {
        id: 'v-captions',
        name: 'captionScript',
        label: '同步字幕台词 (每行一句)',
        type: 'string',
        isArray: false,
        defaultValue:
          '第一部分：把时间线的各个片段拆出来自由连线。\n第二部分：在中间串入原生动效预设与供 MCP AI 读取的要求节点。\n第三部分：通过转场节点衔接各段，一键同步回多轨时间线。',
        instanceEditable: true,
        category: '本期可变内容',
      },
      {
        id: 'v-accent',
        name: 'accentColor',
        label: '全局强调色',
        type: 'color',
        isArray: false,
        defaultValue: '#38bdf8',
        instanceEditable: true,
        category: '模板风格锁',
      },
    ],
    instanceValues: {},
    lockedAssetIds: [],
    graphs: [
      {
        id: 'event-graph',
        name: 'EventGraph',
        kind: 'eventGraph',
        inputs: [],
        outputs: [],
        viewport: { x: 28, y: 36, zoom: 0.78 },
        comments: [],
        nodes: [
          { id: 'n-start', type: 'event.buildTimeline', x: 64, y: 110, pinDefaults: {} },
          {
            id: 'n-prep',
            type: 'timeline.prepareSequence',
            x: 330,
            y: 110,
            pinDefaults: {
              sequenceName: '蓝图编排时间线',
              clearExisting: true,
              bgColor: '#101525',
            },
          },
          {
            id: 'n-seg1',
            type: 'timeline.sceneSegment',
            x: 610,
            y: 110,
            pinDefaults: {
              sceneId: firstSceneId,
              label: '开场段落',
              durationFrames: 90,
              sourceIn: 0,
            },
          },
          {
            id: 'n-seg1-pop',
            type: 'motion.applyPreset',
            x: 900,
            y: 110,
            pinDefaults: {
              preset: 'pop',
              startOffset: 0,
              durationFrames: 24,
              targetNodeId: '',
            },
          },
          {
            id: 'n-seg2',
            type: 'timeline.sceneSegment',
            x: 64,
            y: 472,
            pinDefaults: {
              sceneId: secondSceneId,
              label: '主体演示段',
              durationFrames: 150,
              sourceIn: 0,
            },
          },
          {
            id: 'n-split',
            type: 'timeline.splitSegment',
            x: 350,
            y: 472,
            pinDefaults: { splitFrame: 75 },
          },
          {
            id: 'n-get-ai',
            type: 'var.get',
            variableName: 'coreAiPrompt',
            x: 350,
            y: 745,
            pinDefaults: {},
          },
          {
            id: 'n-ai-req',
            type: 'ai.requirement',
            x: 640,
            y: 452,
            pinDefaults: {
              referenceAsset: '',
              requirement: '',
              deliverable: 'modify-scene',
              durationFrames: 75,
              styleNotes: '保持深色高对比科技质感，不遮挡中心主体',
            },
            aiTask: {
              status: 'pending',
              deliverable: 'modify-scene',
            },
          },
          {
            id: 'n-cam',
            type: 'motion.cameraMove',
            x: 965,
            y: 452,
            pinDefaults: {
              move: 'push-in',
              intensity: 0.14,
              durationFrames: 0,
            },
          },
          {
            id: 'n-get-accent',
            type: 'var.get',
            variableName: 'accentColor',
            x: 655,
            y: 842,
            pinDefaults: {},
          },
          {
            id: 'n-filter',
            type: 'fx.visualFilter',
            x: 965,
            y: 695,
            pinDefaults: {
              effectType: 'glow',
              intensity: 1.1,
              radius: 22,
              tintColor: '#38bdf8',
            },
          },
          {
            id: 'n-trans1',
            type: 'fx.transition',
            x: 1330,
            y: 120,
            pinDefaults: {
              style: 'zoom',
              direction: 'left',
              durationFrames: 18,
              trackName: '主画面轨',
            },
          },
          {
            id: 'n-trans2',
            type: 'fx.transition',
            x: 1640,
            y: 120,
            pinDefaults: {
              style: 'slide',
              direction: 'left',
              durationFrames: 15,
              trackName: '主画面轨',
            },
          },
          {
            id: 'n-get-caps',
            type: 'var.get',
            variableName: 'captionScript',
            x: 1330,
            y: 500,
            pinDefaults: {},
          },
          {
            id: 'n-split-caps',
            type: 'str.split',
            x: 1330,
            y: 600,
            pinDefaults: { text: '', delimiter: '\\n', trimEmpty: true },
          },
          {
            id: 'n-captions',
            type: 'fx.attachCaptions',
            x: 1640,
            y: 510,
            pinDefaults: {
              startFrame: 0,
              framesPerLine: 70,
              fontSize: 42,
              textColor: '#f8fafc',
            },
          },
        ],
        links: [
          { id: 'e1', fromNodeId: 'n-start', fromPin: 'then', toNodeId: 'n-prep', toPin: 'exec' },
          { id: 'e2', fromNodeId: 'n-prep', fromPin: 'then', toNodeId: 'n-seg1', toPin: 'exec' },
          { id: 'e3', fromNodeId: 'n-seg1', fromPin: 'then', toNodeId: 'n-seg1-pop', toPin: 'exec' },
          { id: 'd1', fromNodeId: 'n-seg1', fromPin: 'clip', toNodeId: 'n-seg1-pop', toPin: 'clip' },
          { id: 'e4', fromNodeId: 'n-seg1-pop', fromPin: 'then', toNodeId: 'n-seg2', toPin: 'exec' },
          { id: 'e5', fromNodeId: 'n-seg2', fromPin: 'then', toNodeId: 'n-split', toPin: 'exec' },
          { id: 'd2', fromNodeId: 'n-seg2', fromPin: 'clip', toNodeId: 'n-split', toPin: 'clip' },
          { id: 'e6', fromNodeId: 'n-split', fromPin: 'then', toNodeId: 'n-ai-req', toPin: 'exec' },
          { id: 'd3', fromNodeId: 'n-split', fromPin: 'firstClip', toNodeId: 'n-ai-req', toPin: 'inputClip' },
          { id: 'd4', fromNodeId: 'n-get-ai', fromPin: 'value', toNodeId: 'n-ai-req', toPin: 'requirement' },
          { id: 'e7', fromNodeId: 'n-ai-req', fromPin: 'then', toNodeId: 'n-cam', toPin: 'exec' },
          { id: 'd5', fromNodeId: 'n-ai-req', fromPin: 'clip', toNodeId: 'n-cam', toPin: 'clip' },
          { id: 'e8', fromNodeId: 'n-cam', fromPin: 'then', toNodeId: 'n-filter', toPin: 'exec' },
          { id: 'd6', fromNodeId: 'n-split', fromPin: 'secondClip', toNodeId: 'n-filter', toPin: 'clip' },
          { id: 'd7', fromNodeId: 'n-get-accent', fromPin: 'value', toNodeId: 'n-filter', toPin: 'tintColor' },
          { id: 'e9', fromNodeId: 'n-filter', fromPin: 'then', toNodeId: 'n-trans1', toPin: 'exec' },
          { id: 'd8', fromNodeId: 'n-seg1-pop', fromPin: 'clip', toNodeId: 'n-trans1', toPin: 'fromClip' },
          { id: 'd9', fromNodeId: 'n-cam', fromPin: 'clip', toNodeId: 'n-trans1', toPin: 'toClip' },
          { id: 'e10', fromNodeId: 'n-trans1', fromPin: 'then', toNodeId: 'n-trans2', toPin: 'exec' },
          { id: 'd10', fromNodeId: 'n-trans1', fromPin: 'tailClip', toNodeId: 'n-trans2', toPin: 'fromClip' },
          { id: 'd11', fromNodeId: 'n-filter', fromPin: 'clip', toNodeId: 'n-trans2', toPin: 'toClip' },
          { id: 'e11', fromNodeId: 'n-trans2', fromPin: 'then', toNodeId: 'n-captions', toPin: 'exec' },
          { id: 'd12', fromNodeId: 'n-get-caps', fromPin: 'value', toNodeId: 'n-split-caps', toPin: 'text' },
          { id: 'd13', fromNodeId: 'n-split-caps', fromPin: 'items', toNodeId: 'n-captions', toPin: 'lines' },
        ],
      },
    ],
  };
}

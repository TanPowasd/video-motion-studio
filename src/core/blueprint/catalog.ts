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
  hasMediaPreview?: boolean;
  inputs: BlueprintPinSpec[];
  outputs: BlueprintPinSpec[];
}

const execIn: BlueprintPinSpec = { name: 'exec', label: '', type: 'exec' };
const execThen: BlueprintPinSpec = { name: 'then', label: '', type: 'exec' };

export const BLUEPRINT_NODE_CATALOG: readonly BlueprintNodeSpec[] = [
  // Events (UE Crimson Red)
  {
    type: 'event.buildFilm',
    title: '事件：构建全片 (Event Build Film)',
    subtitle: 'Film Entry',
    category: '事件 (Events)',
    headerTone: 'event',
    scopes: ['film'],
    keywords: ['event', 'start', 'begin', 'build', 'film', '事件', '入口', '全片'],
    inputs: [],
    outputs: [
      execThen,
      { name: 'projectWidth', label: '画布宽', type: 'int' },
      { name: 'projectHeight', label: '画布高', type: 'int' },
      { name: 'fps', label: '帧率 FPS', type: 'float' },
    ],
  },
  {
    type: 'event.construct',
    title: '事件：逐帧构造 (Event Construct)',
    subtitle: 'Component Tick',
    category: '事件 (Events)',
    headerTone: 'event',
    scopes: ['component'],
    keywords: ['event', 'construct', 'tick', 'render', 'frame', '事件', '构造', '组件'],
    inputs: [],
    outputs: [
      execThen,
      { name: 'frame', label: '当前帧', type: 'int' },
      { name: 'time', label: '时间 (秒)', type: 'float' },
      { name: 'duration', label: '总帧数', type: 'int' },
      { name: 'progress', label: '进度 0..1', type: 'float' },
      { name: 'width', label: '宽', type: 'int' },
      { name: 'height', label: '高', type: 'int' },
    ],
  },

  // Flow Control (UE Cool Slate/Silver)
  {
    type: 'flow.sequence',
    title: '顺序执行 (Sequence)',
    category: '流程控制 (Flow Control)',
    headerTone: 'flow',
    scopes: ['film', 'component', 'macro'],
    keywords: ['sequence', 'then', 'order', '顺序', '串行', '分步'],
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
    scopes: ['film', 'component', 'macro'],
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
    scopes: ['film', 'component', 'macro'],
    keywords: ['foreach', 'loop', 'array', 'map', '遍历', '循环', '分镜列表'],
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
    scopes: ['film', 'component', 'macro'],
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
    scopes: ['film', 'component', 'macro'],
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
    scopes: ['film', 'component', 'macro'],
    keywords: ['macro', 'subgraph', 'call', 'function', '宏', '子图', '封装'],
    inputs: [execIn],
    outputs: [execThen],
  },

  // Variables
  {
    type: 'var.get',
    title: '读取变量 (Get)',
    category: '变量 (Variables)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['get', 'variable', 'read', '读取', '变量'],
    inputs: [],
    outputs: [{ name: 'value', label: 'Value', type: 'any' }],
  },
  {
    type: 'var.set',
    title: '写入变量 (Set)',
    category: '变量 (Variables)',
    headerTone: 'action',
    scopes: ['film', 'component', 'macro'],
    keywords: ['set', 'variable', 'write', 'assign', '设置', '赋值', '变量'],
    inputs: [execIn, { name: 'value', label: 'Value', type: 'any' }],
    outputs: [execThen, { name: 'value', label: 'Value', type: 'any' }],
  },

  // Pure Math, Time & Easing (UE Emerald Green)
  {
    type: 'time.clock',
    title: '场景时钟 (Scene Clock)',
    category: '时间与缓动 (Time & Easing)',
    headerTone: 'pure',
    scopes: ['component', 'macro'],
    keywords: ['clock', 'time', 'frame', 'progress', 'fps', '时间', '帧', '时钟'],
    inputs: [],
    outputs: [
      { name: 'frame', label: 'Frame', type: 'int' },
      { name: 'time', label: 'Time (s)', type: 'float' },
      { name: 'duration', label: 'Duration', type: 'int' },
      { name: 'progress', label: 'Progress 0..1', type: 'float' },
      { name: 'fps', label: 'FPS', type: 'float' },
    ],
  },
  {
    type: 'time.ease',
    title: '缓动插值 (Ease / Lerp)',
    category: '时间与缓动 (Time & Easing)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['ease', 'lerp', 'interpolate', 'smooth', '缓动', '插值', '动画'],
    inputs: [
      { name: 'progress', label: 'Alpha 0..1', type: 'float', defaultValue: 0, step: 0.05 },
      { name: 'from', label: 'From', type: 'float', defaultValue: 0 },
      { name: 'to', label: 'To', type: 'float', defaultValue: 100 },
      {
        name: 'curve',
        label: 'Curve',
        type: 'string',
        defaultValue: 'easeOutCubic',
        options: [
          'linear',
          'easeInQuad',
          'easeOutQuad',
          'easeInOutQuad',
          'easeOutCubic',
          'easeInOutCubic',
          'easeOutBack',
        ],
      },
    ],
    outputs: [{ name: 'value', label: 'Value', type: 'float' }],
  },
  {
    type: 'math.arithmetic',
    title: '四则运算 (Math + − × ÷)',
    category: '数学与逻辑 (Math)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['add', 'sub', 'mul', 'div', 'math', 'plus', 'minus', '加', '减', '乘', '除', '运算'],
    inputs: [
      {
        name: 'op',
        label: 'Op',
        type: 'string',
        defaultValue: 'add',
        options: ['add', 'sub', 'mul', 'div', 'mod', 'min', 'max'],
      },
      { name: 'a', label: 'A', type: 'float', defaultValue: 0 },
      { name: 'b', label: 'B', type: 'float', defaultValue: 1 },
    ],
    outputs: [{ name: 'result', label: 'Result', type: 'float' }],
  },
  {
    type: 'math.clamp',
    title: '区间映射 (Clamp / Remap)',
    category: '数学与逻辑 (Math)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['clamp', 'remap', 'map', 'range', '映射', '限幅'],
    inputs: [
      { name: 'value', label: 'Value', type: 'float', defaultValue: 0 },
      { name: 'inMin', label: 'In Min', type: 'float', defaultValue: 0 },
      { name: 'inMax', label: 'In Max', type: 'float', defaultValue: 1 },
      { name: 'outMin', label: 'Out Min', type: 'float', defaultValue: 0 },
      { name: 'outMax', label: 'Out Max', type: 'float', defaultValue: 1 },
    ],
    outputs: [{ name: 'result', label: 'Result', type: 'float' }],
  },
  {
    type: 'math.trig',
    title: '周期波形 (Sin / Cos Wave)',
    category: '数学与逻辑 (Math)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['sin', 'cos', 'wave', 'oscillate', '正弦', '余弦', '波形', '呼吸'],
    inputs: [
      { name: 'mode', label: 'Mode', type: 'string', defaultValue: 'sin', options: ['sin', 'cos'] },
      { name: 'phase', label: 'Phase (s)', type: 'float', defaultValue: 0 },
      { name: 'frequency', label: 'Freq (Hz)', type: 'float', defaultValue: 1 },
      { name: 'amplitude', label: 'Amplitude', type: 'float', defaultValue: 12 },
      { name: 'offset', label: 'Center', type: 'float', defaultValue: 0 },
    ],
    outputs: [{ name: 'result', label: 'Wave', type: 'float' }],
  },
  {
    type: 'math.compare',
    title: '数值比较 (Compare)',
    category: '数学与逻辑 (Math)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['compare', 'gt', 'lt', 'eq', 'equal', '比较', '大于', '等于'],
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
    outputs: [{ name: 'result', label: 'Result', type: 'boolean' }],
  },
  {
    type: 'math.boolean',
    title: '布尔逻辑 (AND / OR / NOT)',
    category: '数学与逻辑 (Math)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['and', 'or', 'not', 'boolean', 'logic', '布尔', '逻辑'],
    inputs: [
      {
        name: 'op',
        label: 'Op',
        type: 'string',
        defaultValue: 'and',
        options: ['and', 'or', 'not', 'xor'],
      },
      { name: 'a', label: 'A', type: 'boolean', defaultValue: true },
      { name: 'b', label: 'B', type: 'boolean', defaultValue: true },
    ],
    outputs: [{ name: 'result', label: 'Result', type: 'boolean' }],
  },
  {
    type: 'math.randomSeeded',
    title: '确定性随机 (Seeded Random)',
    category: '数学与逻辑 (Math)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['random', 'seed', 'noise', '随机', '种子'],
    inputs: [
      { name: 'seed', label: 'Seed', type: 'int', defaultValue: 1024 },
      { name: 'index', label: 'Salt / Index', type: 'int', defaultValue: 0 },
      { name: 'min', label: 'Min', type: 'float', defaultValue: 0 },
      { name: 'max', label: 'Max', type: 'float', defaultValue: 1 },
    ],
    outputs: [
      { name: 'value', label: 'Float', type: 'float' },
      { name: 'intValue', label: 'Integer', type: 'int' },
    ],
  },

  // Strings, Arrays & Structs
  {
    type: 'str.format',
    title: '格式化文本 (Format Text)',
    category: '字符串与数组 (Data)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['format', 'string', 'concat', 'template', 'prompt', '拼接', '格式化', '提示词'],
    inputs: [
      { name: 'template', label: 'Template', type: 'string', defaultValue: '{0}, {1}' },
      { name: 'arg0', label: '{0}', type: 'string', defaultValue: '' },
      { name: 'arg1', label: '{1}', type: 'string', defaultValue: '' },
    ],
    outputs: [{ name: 'text', label: 'Text', type: 'string' }],
  },
  {
    type: 'str.split',
    title: '按行/分隔符切分 (Split Text)',
    category: '字符串与数组 (Data)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['split', 'lines', 'script', 'paragraphs', '切分', '分句', '文案分行'],
    inputs: [
      { name: 'text', label: 'Source Text', type: 'string', defaultValue: '', multiline: true },
      { name: 'delimiter', label: 'Delimiter', type: 'string', defaultValue: '\\n' },
      { name: 'trimEmpty', label: 'Skip Empty', type: 'boolean', defaultValue: true },
    ],
    outputs: [
      { name: 'items', label: 'Items', type: 'string', isArray: true },
      { name: 'count', label: 'Count', type: 'int' },
    ],
  },
  {
    type: 'arr.make',
    title: '构建数组 (Make Array)',
    category: '字符串与数组 (Data)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['array', 'make', 'list', '数组', '列表'],
    inputs: [
      { name: 'item0', label: '[0]', type: 'any', defaultValue: '' },
      { name: 'item1', label: '[1]', type: 'any', defaultValue: '' },
    ],
    outputs: [{ name: 'array', label: 'Array', type: 'any', isArray: true }],
  },
  {
    type: 'arr.get',
    title: '按下标取项 (Array Get)',
    category: '字符串与数组 (Data)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['array', 'get', 'index', 'item', '取元素', '下标'],
    inputs: [
      { name: 'array', label: 'Array', type: 'any', isArray: true },
      { name: 'index', label: 'Index', type: 'int', defaultValue: 0 },
    ],
    outputs: [
      { name: 'item', label: 'Item', type: 'any' },
      { name: 'valid', label: 'Valid', type: 'boolean' },
    ],
  },
  {
    type: 'arr.length',
    title: '数组长度 (Array Length)',
    category: '字符串与数组 (Data)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['array', 'length', 'size', 'count', '长度', '数量'],
    inputs: [{ name: 'array', label: 'Array', type: 'any', isArray: true }],
    outputs: [{ name: 'length', label: 'Length', type: 'int' }],
  },
  {
    type: 'struct.makeShot',
    title: '封装镜头包 (Make Shot)',
    category: '字符串与数组 (Data)',
    headerTone: 'pure',
    scopes: ['film', 'macro'],
    keywords: ['shot', 'struct', 'make', '镜头', '分镜包'],
    inputs: [
      { name: 'title', label: '镜头名', type: 'string', defaultValue: '镜头 01' },
      { name: 'visualPrompt', label: '画面描述', type: 'string', defaultValue: '' },
      { name: 'narrationText', label: '口播词', type: 'string', defaultValue: '' },
      { name: 'subtitleText', label: '字幕词', type: 'string', defaultValue: '' },
      { name: 'durationSec', label: '时长 (秒)', type: 'float', defaultValue: 4 },
    ],
    outputs: [{ name: 'shot', label: 'Shot Struct', type: 'struct' }],
  },
  {
    type: 'struct.breakShot',
    title: '拆解镜头包 (Break Shot)',
    category: '字符串与数组 (Data)',
    headerTone: 'pure',
    scopes: ['film', 'macro'],
    keywords: ['shot', 'break', 'struct', '拆解', '分镜字段'],
    inputs: [{ name: 'shot', label: 'Shot Struct', type: 'struct' }],
    outputs: [
      { name: 'title', label: '镜头名', type: 'string' },
      { name: 'visualPrompt', label: '画面描述', type: 'string' },
      { name: 'narrationText', label: '口播词', type: 'string' },
      { name: 'subtitleText', label: '字幕词', type: 'string' },
      { name: 'durationSec', label: '时长 (秒)', type: 'float' },
    ],
  },
  {
    type: 'struct.makeParams',
    title: '组装参数表 (Make Params)',
    category: '字符串与数组 (Data)',
    headerTone: 'pure',
    scopes: ['film', 'component', 'macro'],
    keywords: ['params', 'props', 'struct', 'object', '参数表', '属性字典'],
    inputs: [
      { name: 'key0', label: 'Key 0', type: 'string', defaultValue: 'title' },
      { name: 'val0', label: 'Value 0', type: 'any', defaultValue: '' },
      { name: 'key1', label: 'Key 1', type: 'string', defaultValue: 'subtitle' },
      { name: 'val1', label: 'Value 1', type: 'any', defaultValue: '' },
    ],
    outputs: [{ name: 'params', label: 'Params', type: 'struct' }],
  },

  // Component Layer Nodes (UE Action Blue)
  {
    type: 'layer.addRect',
    title: '添加矩形图层 (Add Rect)',
    category: '组件图层 (Component Layers)',
    headerTone: 'action',
    scopes: ['component', 'macro'],
    keywords: ['rect', 'box', 'card', 'background', '矩形', '底板', '卡片'],
    inputs: [
      execIn,
      { name: 'id', label: 'Layer ID', type: 'string', defaultValue: 'rect-card' },
      { name: 'x', label: 'X', type: 'float', defaultValue: 80 },
      { name: 'y', label: 'Y', type: 'float', defaultValue: 840 },
      { name: 'width', label: 'Width', type: 'float', defaultValue: 760 },
      { name: 'height', label: 'Height', type: 'float', defaultValue: 140 },
      { name: 'fill', label: 'Fill', type: 'color', defaultValue: '#131c31' },
      { name: 'radius', label: 'Radius', type: 'float', defaultValue: 20 },
      { name: 'opacity', label: 'Opacity', type: 'float', defaultValue: 0.94, min: 0, max: 1, step: 0.05 },
      { name: 'stroke', label: 'Stroke', type: 'color', defaultValue: '#3b82f6' },
      { name: 'strokeWidth', label: 'Stroke W', type: 'float', defaultValue: 2 },
    ],
    outputs: [execThen, { name: 'layer', label: 'Layer', type: 'layer' }],
  },
  {
    type: 'layer.addEllipse',
    title: '添加椭圆图层 (Add Ellipse)',
    category: '组件图层 (Component Layers)',
    headerTone: 'action',
    scopes: ['component', 'macro'],
    keywords: ['ellipse', 'circle', 'dot', 'badge', '椭圆', '圆点', '光斑'],
    inputs: [
      execIn,
      { name: 'id', label: 'Layer ID', type: 'string', defaultValue: 'ellipse-dot' },
      { name: 'x', label: 'X', type: 'float', defaultValue: 120 },
      { name: 'y', label: 'Y', type: 'float', defaultValue: 120 },
      { name: 'width', label: 'Width', type: 'float', defaultValue: 96 },
      { name: 'height', label: 'Height', type: 'float', defaultValue: 96 },
      { name: 'fill', label: 'Fill', type: 'color', defaultValue: '#38bdf8' },
      { name: 'opacity', label: 'Opacity', type: 'float', defaultValue: 1, min: 0, max: 1, step: 0.05 },
    ],
    outputs: [execThen, { name: 'layer', label: 'Layer', type: 'layer' }],
  },
  {
    type: 'layer.addText',
    title: '添加文字图层 (Add Text)',
    category: '组件图层 (Component Layers)',
    headerTone: 'action',
    scopes: ['component', 'macro'],
    keywords: ['text', 'title', 'label', 'caption', '文字', '标题', '花字'],
    inputs: [
      execIn,
      { name: 'id', label: 'Layer ID', type: 'string', defaultValue: 'title-text' },
      { name: 'text', label: 'Text', type: 'string', defaultValue: 'Vmotion Blueprint' },
      { name: 'x', label: 'X', type: 'float', defaultValue: 120 },
      { name: 'y', label: 'Y', type: 'float', defaultValue: 868 },
      { name: 'width', label: 'Width', type: 'float', defaultValue: 680 },
      { name: 'height', label: 'Height', type: 'float', defaultValue: 84 },
      { name: 'fontSize', label: 'Font Size', type: 'float', defaultValue: 44 },
      { name: 'fontWeight', label: 'Weight', type: 'int', defaultValue: 700 },
      { name: 'fill', label: 'Color', type: 'color', defaultValue: '#f8fafc' },
      {
        name: 'align',
        label: 'Align',
        type: 'string',
        defaultValue: 'left',
        options: ['left', 'center', 'right'],
      },
      { name: 'opacity', label: 'Opacity', type: 'float', defaultValue: 1, min: 0, max: 1, step: 0.05 },
    ],
    outputs: [execThen, { name: 'layer', label: 'Layer', type: 'layer' }],
  },
  {
    type: 'layer.addMedia',
    title: '添加媒体图层 (Add Media)',
    category: '组件图层 (Component Layers)',
    headerTone: 'action',
    scopes: ['component', 'macro'],
    keywords: ['image', 'video', 'media', 'asset', '图片', '视频', '素材图层'],
    inputs: [
      execIn,
      { name: 'id', label: 'Layer ID', type: 'string', defaultValue: 'media-bg' },
      { name: 'media', label: 'Asset ID', type: 'asset', defaultValue: '' },
      {
        name: 'mediaKind',
        label: 'Kind',
        type: 'string',
        defaultValue: 'image',
        options: ['image', 'video'],
      },
      { name: 'x', label: 'X', type: 'float', defaultValue: 0 },
      { name: 'y', label: 'Y', type: 'float', defaultValue: 0 },
      { name: 'width', label: 'Width', type: 'float', defaultValue: 1920 },
      { name: 'height', label: 'Height', type: 'float', defaultValue: 1080 },
      {
        name: 'fit',
        label: 'Fit',
        type: 'string',
        defaultValue: 'cover',
        options: ['cover', 'contain', 'fill'],
      },
      { name: 'opacity', label: 'Opacity', type: 'float', defaultValue: 1, min: 0, max: 1, step: 0.05 },
    ],
    outputs: [execThen, { name: 'layer', label: 'Layer', type: 'layer' }],
  },
  {
    type: 'layer.addComponent',
    title: '嵌套子组件 (Add Child Component)',
    category: '组件图层 (Component Layers)',
    headerTone: 'action',
    scopes: ['component', 'macro'],
    keywords: ['component', 'child', 'tsx', 'blueprint', '子组件', '嵌套蓝图'],
    inputs: [
      execIn,
      { name: 'id', label: 'Layer ID', type: 'string', defaultValue: 'nested-comp' },
      { name: 'componentPath', label: 'Component Path', type: 'string', defaultValue: '' },
      { name: 'x', label: 'X', type: 'float', defaultValue: 0 },
      { name: 'y', label: 'Y', type: 'float', defaultValue: 0 },
      { name: 'width', label: 'Width', type: 'float', defaultValue: 1920 },
      { name: 'height', label: 'Height', type: 'float', defaultValue: 1080 },
      { name: 'opacity', label: 'Opacity', type: 'float', defaultValue: 1, min: 0, max: 1, step: 0.05 },
      { name: 'params', label: 'Params', type: 'struct' },
    ],
    outputs: [execThen, { name: 'layer', label: 'Layer', type: 'layer' }],
  },
  {
    type: 'layer.setTransform',
    title: '调整图层变换 (Set Transform)',
    category: '组件图层 (Component Layers)',
    headerTone: 'action',
    scopes: ['component', 'macro'],
    keywords: ['transform', 'move', 'scale', 'rotate', 'opacity', '变换', '位移', '缩放'],
    inputs: [
      execIn,
      { name: 'layer', label: 'Target Layer', type: 'layer' },
      { name: 'x', label: 'X', type: 'float', defaultValue: 0 },
      { name: 'y', label: 'Y', type: 'float', defaultValue: 0 },
      { name: 'scaleX', label: 'Scale X', type: 'float', defaultValue: 1 },
      { name: 'scaleY', label: 'Scale Y', type: 'float', defaultValue: 1 },
      { name: 'rotation', label: 'Rotation', type: 'float', defaultValue: 0 },
      { name: 'opacity', label: 'Opacity', type: 'float', defaultValue: 1, min: 0, max: 1, step: 0.05 },
    ],
    outputs: [execThen, { name: 'layer', label: 'Layer', type: 'layer' }],
  },

  // Generative & External API Nodes (UE Async Purple/Coral)
  {
    type: 'gen.image',
    title: '生成画面 (Generate Image)',
    subtitle: 'Local API / Agent / Cached',
    category: '生成与接口 (Generative & API)',
    headerTone: 'async',
    scopes: ['film', 'macro'],
    hasMediaPreview: true,
    keywords: ['generate', 'image', 't2i', 'sd', 'flux', '生图', '画面生成', '配图'],
    inputs: [
      execIn,
      { name: 'prompt', label: 'Prompt', type: 'string', defaultValue: '', multiline: true },
      { name: 'negativePrompt', label: 'Negative', type: 'string', defaultValue: '' },
      { name: 'referenceImage', label: 'Ref Image', type: 'image', defaultValue: '' },
      { name: 'width', label: 'Width', type: 'int', defaultValue: 1920 },
      { name: 'height', label: 'Height', type: 'int', defaultValue: 1080 },
      { name: 'seed', label: 'Seed', type: 'int', defaultValue: 1024 },
    ],
    outputs: [
      execThen,
      { name: 'image', label: 'Image', type: 'image' },
      { name: 'assetId', label: 'Asset ID', type: 'asset' },
    ],
  },
  {
    type: 'gen.video',
    title: '生成视频片段 (Generate Video)',
    subtitle: 'Local API / Agent / Cached',
    category: '生成与接口 (Generative & API)',
    headerTone: 'async',
    scopes: ['film', 'macro'],
    hasMediaPreview: true,
    keywords: ['generate', 'video', 'i2v', 't2v', '生视频', '动态镜头'],
    inputs: [
      execIn,
      { name: 'prompt', label: 'Motion Prompt', type: 'string', defaultValue: '', multiline: true },
      { name: 'firstFrame', label: 'First Frame', type: 'image', defaultValue: '' },
      { name: 'durationSec', label: 'Duration (s)', type: 'float', defaultValue: 4 },
      { name: 'width', label: 'Width', type: 'int', defaultValue: 1920 },
      { name: 'height', label: 'Height', type: 'int', defaultValue: 1080 },
      { name: 'seed', label: 'Seed', type: 'int', defaultValue: 1024 },
    ],
    outputs: [
      execThen,
      { name: 'video', label: 'Video', type: 'video' },
      { name: 'assetId', label: 'Asset ID', type: 'asset' },
      { name: 'durationSec', label: 'Duration (s)', type: 'float' },
    ],
  },
  {
    type: 'gen.speech',
    title: '合成配音 (Synthesize Speech)',
    subtitle: 'TTS / Agent / Cached',
    category: '生成与接口 (Generative & API)',
    headerTone: 'async',
    scopes: ['film', 'macro'],
    hasMediaPreview: true,
    keywords: ['tts', 'speech', 'voice', 'narration', 'audio', '配音', '口播', '语音合成'],
    inputs: [
      execIn,
      { name: 'text', label: 'Speech Text', type: 'string', defaultValue: '', multiline: true },
      { name: 'voice', label: 'Voice ID', type: 'string', defaultValue: 'zh-CN-Narrator' },
      { name: 'speed', label: 'Speed', type: 'float', defaultValue: 1, min: 0.5, max: 2, step: 0.05 },
      { name: 'seed', label: 'Seed', type: 'int', defaultValue: 42 },
    ],
    outputs: [
      execThen,
      { name: 'audio', label: 'Audio', type: 'audio' },
      { name: 'assetId', label: 'Asset ID', type: 'asset' },
      { name: 'durationSec', label: 'Duration (s)', type: 'float' },
    ],
  },
  {
    type: 'gen.text',
    title: '文本改写 / 分镜拆解 (LLM Text)',
    subtitle: 'Local LLM / Agent / Cached',
    category: '生成与接口 (Generative & API)',
    headerTone: 'async',
    scopes: ['film', 'macro'],
    hasMediaPreview: true,
    keywords: ['llm', 'text', 'rewrite', 'storyboard', 'script', '文案', '改写', '拆解'],
    inputs: [
      execIn,
      { name: 'systemPrompt', label: 'System', type: 'string', defaultValue: '将主题拆成简洁口播句子，每行一句。' },
      { name: 'userPrompt', label: 'Input', type: 'string', defaultValue: '', multiline: true },
      { name: 'temperature', label: 'Temp', type: 'float', defaultValue: 0.3, min: 0, max: 2, step: 0.1 },
    ],
    outputs: [
      execThen,
      { name: 'text', label: 'Text', type: 'string' },
      { name: 'lines', label: 'Lines', type: 'string', isArray: true },
    ],
  },
  {
    type: 'net.httpJson',
    title: '自定义 HTTP 请求 (HTTP JSON)',
    subtitle: 'Custom Local / LAN Endpoint',
    category: '生成与接口 (Generative & API)',
    headerTone: 'async',
    scopes: ['film', 'macro'],
    keywords: ['http', 'api', 'rest', 'webhook', 'json', '请求', '接口'],
    inputs: [
      execIn,
      {
        name: 'method',
        label: 'Method',
        type: 'string',
        defaultValue: 'POST',
        options: ['POST', 'GET', 'PUT'],
      },
      { name: 'url', label: 'Endpoint URL', type: 'string', defaultValue: '' },
      { name: 'payload', label: 'JSON Payload', type: 'struct' },
    ],
    outputs: [
      execThen,
      { name: 'response', label: 'Response', type: 'struct' },
      { name: 'text', label: 'Body Text', type: 'string' },
      { name: 'status', label: 'HTTP Status', type: 'int' },
    ],
  },

  // Film & Track Assembly Nodes (UE Action Blue)
  {
    type: 'film.prepareSequence',
    title: '初始化成片序列 (Prepare Sequence)',
    category: '成片与轨道编排 (Film Assembly)',
    headerTone: 'action',
    scopes: ['film', 'macro'],
    keywords: ['sequence', 'prepare', 'reset', 'timeline', '序列', '初始化', '清空轨道'],
    inputs: [
      execIn,
      { name: 'sequenceName', label: '序列名称', type: 'string', defaultValue: '蓝图成片序列' },
      { name: 'clearExisting', label: '清空旧片段', type: 'boolean', defaultValue: true },
      { name: 'bgColor', label: '底色', type: 'color', defaultValue: '#0b1020' },
    ],
    outputs: [execThen, { name: 'sequenceId', label: 'Sequence ID', type: 'string' }],
  },
  {
    type: 'film.spawnComponentScene',
    title: '实例化组件场景 (Spawn Component Scene)',
    category: '成片与轨道编排 (Film Assembly)',
    headerTone: 'action',
    scopes: ['film', 'macro'],
    hasMediaPreview: true,
    keywords: ['spawn', 'scene', 'component', 'blueprint', 'tsx', '实例化', '组件场景', '包装'],
    inputs: [
      execIn,
      { name: 'sceneName', label: '场景名称', type: 'string', defaultValue: '镜头包装场景' },
      { name: 'componentPath', label: '组件/蓝图路径', type: 'string', defaultValue: '' },
      { name: 'backgroundMedia', label: '背景素材', type: 'asset', defaultValue: '' },
      { name: 'durationSec', label: '时长 (秒)', type: 'float', defaultValue: 4 },
      { name: 'params', label: '组件参数', type: 'struct' },
    ],
    outputs: [
      execThen,
      { name: 'scene', label: 'Scene ID', type: 'scene' },
      { name: 'durationSec', label: 'Duration (s)', type: 'float' },
    ],
  },
  {
    type: 'film.appendShot',
    title: '追加镜头入轨 (Append Shot)',
    category: '成片与轨道编排 (Film Assembly)',
    headerTone: 'action',
    scopes: ['film', 'macro'],
    keywords: ['append', 'shot', 'clip', 'track', 'subtitle', '入轨', '追加镜头', '剪辑组装'],
    inputs: [
      execIn,
      { name: 'visual', label: '画面 (素材/场景)', type: 'any', defaultValue: '' },
      { name: 'voiceAudio', label: '口播音频', type: 'audio', defaultValue: '' },
      { name: 'subtitleText', label: '同步字幕', type: 'string', defaultValue: '' },
      { name: 'durationSec', label: '回退时长 (秒)', type: 'float', defaultValue: 4 },
      { name: 'paddingSec', label: '句间留白 (秒)', type: 'float', defaultValue: 0.15 },
      {
        name: 'transitionType',
        label: '转场',
        type: 'string',
        defaultValue: 'fade',
        options: ['none', 'fade', 'wipeLeft', 'slideUp'],
      },
      { name: 'transitionFrames', label: '转场帧数', type: 'int', defaultValue: 8 },
    ],
    outputs: [
      execThen,
      { name: 'clip', label: 'Clip', type: 'clip' },
      { name: 'startSec', label: 'Start (s)', type: 'float' },
      { name: 'endSec', label: 'End (s)', type: 'float' },
    ],
  },
  {
    type: 'film.addOverlay',
    title: '叠加包装片段 (Add Overlay)',
    category: '成片与轨道编排 (Film Assembly)',
    headerTone: 'action',
    scopes: ['film', 'macro'],
    keywords: ['overlay', 'lower-third', 'logo', 'watermark', '叠加', '角标', '字幕条'],
    inputs: [
      execIn,
      { name: 'visual', label: '叠加源 (场景/素材)', type: 'any', defaultValue: '' },
      { name: 'trackName', label: '叠加轨名称', type: 'string', defaultValue: '包装叠加轨' },
      { name: 'startSec', label: '起始 (秒)', type: 'float', defaultValue: 0 },
      { name: 'durationSec', label: '时长 (秒)', type: 'float', defaultValue: 4 },
    ],
    outputs: [execThen, { name: 'clip', label: 'Clip', type: 'clip' }],
  },
  {
    type: 'film.setSoundBed',
    title: '铺设背景音乐 (Set Sound Bed)',
    category: '成片与轨道编排 (Film Assembly)',
    headerTone: 'action',
    scopes: ['film', 'macro'],
    keywords: ['bgm', 'music', 'audio', 'ducking', '背景音乐', '配乐', '闪避'],
    inputs: [
      execIn,
      { name: 'audio', label: 'BGM 素材', type: 'audio', defaultValue: '' },
      { name: 'volume', label: '音量 0..1', type: 'float', defaultValue: 0.22, min: 0, max: 1, step: 0.02 },
      { name: 'fadeOutSec', label: '尾奏淡出 (秒)', type: 'float', defaultValue: 1.2 },
    ],
    outputs: [execThen],
  },
] as const;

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
  hasMediaPreview: boolean;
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
        hasMediaPreview: false,
        inputs: [],
        outputs: [{ name: 'value', label: display, type: pinType, isArray }],
      };
    }
    return {
      title: node.title || `Set ${display}`,
      headerTone: 'action',
      hasMediaPreview: false,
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
      hasMediaPreview: false,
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
      hasMediaPreview: false,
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
      hasMediaPreview: false,
      inputs: [
        { name: 'template', label: 'Template', type: 'string', defaultValue: '{0}, {1}' },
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
      hasMediaPreview: false,
      inputs: [],
      outputs: graph.inputs,
    };
  }

  if (node.type === 'macro.exit') {
    return {
      title: node.title || '宏输出 (Outputs)',
      headerTone: 'flow',
      hasMediaPreview: false,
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
      hasMediaPreview: false,
      inputs,
      outputs,
    };
  }

  const spec = specByType.get(node.type);
  if (!spec) {
    return {
      title: node.title || node.type,
      headerTone: 'action',
      hasMediaPreview: false,
      inputs: node.customPins ?? [],
      outputs: [],
    };
  }

  const extraInputs = node.customPins ?? [];
  return {
    title: node.title || spec.title,
    subtitle: spec.subtitle,
    headerTone: spec.headerTone,
    hasMediaPreview: !!spec.hasMediaPreview,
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
 * pin wire compatibility when dragging a pin into empty canvas space!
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

    results.push({
      key: spec.type,
      nodeType: spec.type,
      title: spec.title,
      category: spec.category,
      headerTone: spec.headerTone,
      autoConnectPin: compat.autoConnectPin,
      score,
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
          score: getScore + 5,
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
          score: score + 6,
        });
      }
    }
  }

  return results.sort((a, b) => b.score - a.score || a.title.localeCompare(b.title, 'zh-CN'));
}

export function createStarterComponentBlueprint(
  id = 'bp-lower-third',
  name = '栏目动态包装条 (Component Blueprint)',
): BlueprintDocument {
  return {
    kind: 'blueprint',
    version: 1,
    id,
    name,
    description: '可随机拖拽定位的 UE 风格动态包装组件蓝图，暴露实例可编辑变量供场景与全片蓝图直接复用。',
    scope: 'component',
    variables: [
      {
        id: 'var-title',
        name: 'headline',
        label: '主标题文字',
        type: 'string',
        isArray: false,
        defaultValue: '深度解析：为什么模块化叙事更高效',
        instanceEditable: true,
        category: '文案内容',
      },
      {
        id: 'var-tag',
        name: 'badgeTag',
        label: '栏目角标',
        type: 'string',
        isArray: false,
        defaultValue: 'EPISODE BLUEPRINT',
        instanceEditable: true,
        category: '文案内容',
      },
      {
        id: 'var-accent',
        name: 'accentColor',
        label: '主题强调色',
        type: 'color',
        isArray: false,
        defaultValue: '#38bdf8',
        instanceEditable: true,
        category: '视觉锁死',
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
        viewport: { x: 40, y: 60, zoom: 0.9 },
        comments: [
          {
            id: 'c-anim',
            title: '确定性时间驱动入场缓动 + 双层图文构造',
            x: 40,
            y: 40,
            width: 1180,
            height: 520,
            tone: 'blue',
          },
        ],
        nodes: [
          { id: 'n-event', type: 'event.construct', x: 80, y: 120, pinDefaults: {} },
          {
            id: 'n-ease',
            type: 'time.ease',
            x: 360,
            y: 300,
            pinDefaults: { progress: 0, from: 940, to: 840, curve: 'easeOutCubic' },
          },
          {
            id: 'n-get-accent',
            type: 'var.get',
            variableName: 'accentColor',
            x: 360,
            y: 460,
            pinDefaults: {},
          },
          {
            id: 'n-rect',
            type: 'layer.addRect',
            x: 650,
            y: 120,
            pinDefaults: {
              id: 'card-bg',
              x: 88,
              y: 840,
              width: 980,
              height: 148,
              fill: '#0f172a',
              radius: 22,
              opacity: 0.92,
              stroke: '#38bdf8',
              strokeWidth: 2,
            },
          },
          {
            id: 'n-get-title',
            type: 'var.get',
            variableName: 'headline',
            x: 650,
            y: 440,
            pinDefaults: {},
          },
          {
            id: 'n-text',
            type: 'layer.addText',
            x: 960,
            y: 120,
            pinDefaults: {
              id: 'card-title',
              text: '',
              x: 126,
              y: 874,
              width: 900,
              height: 84,
              fontSize: 42,
              fontWeight: 700,
              fill: '#f8fafc',
              align: 'left',
              opacity: 1,
            },
          },
        ],
        links: [
          { id: 'l1', fromNodeId: 'n-event', fromPin: 'then', toNodeId: 'n-rect', toPin: 'exec' },
          { id: 'l2', fromNodeId: 'n-event', fromPin: 'progress', toNodeId: 'n-ease', toPin: 'progress' },
          { id: 'l3', fromNodeId: 'n-ease', fromPin: 'value', toNodeId: 'n-rect', toPin: 'y' },
          { id: 'l4', fromNodeId: 'n-get-accent', fromPin: 'value', toNodeId: 'n-rect', toPin: 'stroke' },
          { id: 'l5', fromNodeId: 'n-rect', fromPin: 'then', toNodeId: 'n-text', toPin: 'exec' },
          { id: 'l6', fromNodeId: 'n-get-title', fromPin: 'value', toNodeId: 'n-text', toPin: 'text' },
        ],
      },
    ],
  };
}

export function createStarterFilmBlueprint(
  id = 'bp-series-film',
  name = '系列视频全片编排蓝图 (Film Blueprint)',
): BlueprintDocument {
  return {
    kind: 'blueprint',
    version: 1,
    id,
    name,
    description: 'UE 蓝图式系列成片母版：公开本期文案与风格锁死变量，循环生成画面与配音并自动入轨组装序列。',
    scope: 'film',
    variables: [
      {
        id: 'v-episode',
        name: 'episodeTitle',
        label: '本期标题',
        type: 'string',
        isArray: false,
        defaultValue: '第 01 期：用蓝图节点编排整条系列视频',
        instanceEditable: true,
        category: '本期可变内容',
      },
      {
        id: 'v-script',
        name: 'narrationScript',
        label: '分镜口播稿 (每行一镜)',
        type: 'string',
        isArray: false,
        defaultValue:
          '第一镜：确定统一视觉母版与公开变量，后续每期只换文案。\n第二镜：执行流驱动 ForEachLoop 循环生成配图与口播音频。\n第三镜：自动对齐镜头时长、铺设字幕并一键写入时间线序列。',
        instanceEditable: true,
        category: '本期可变内容',
      },
      {
        id: 'v-style',
        name: 'visualStyleLock',
        label: '系列画风锁死词',
        type: 'string',
        isArray: false,
        defaultValue: 'cinematic dark studio lighting, crisp blueprint schematics, ultra clean 4k',
        instanceEditable: true,
        category: '系列风格锁死',
      },
      {
        id: 'v-voice',
        name: 'narratorVoice',
        label: '固定音色 ID',
        type: 'string',
        isArray: false,
        defaultValue: 'zh-CN-Narrator',
        instanceEditable: true,
        category: '系列风格锁死',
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
        viewport: { x: 32, y: 48, zoom: 0.82 },
        comments: [
          {
            id: 'c-entry',
            title: '1. 初始化目标序列与拆解分镜行',
            x: 40,
            y: 50,
            width: 640,
            height: 440,
            tone: 'slate',
          },
          {
            id: 'c-loop',
            title: '2. ForEachLoop 逐镜生成配图 + 合成配音 + 字幕入轨 (带内容哈希缓存)',
            x: 720,
            y: 50,
            width: 1120,
            height: 520,
            tone: 'purple',
          },
        ],
        nodes: [
          { id: 'n-start', type: 'event.buildFilm', x: 70, y: 120, pinDefaults: {} },
          {
            id: 'n-prep',
            type: 'film.prepareSequence',
            x: 360,
            y: 120,
            pinDefaults: { sequenceName: '蓝图成片序列', clearExisting: true, bgColor: '#0b1020' },
          },
          {
            id: 'n-get-script',
            type: 'var.get',
            variableName: 'narrationScript',
            x: 80,
            y: 330,
            pinDefaults: {},
          },
          {
            id: 'n-split',
            type: 'str.split',
            x: 360,
            y: 310,
            pinDefaults: { text: '', delimiter: '\\n', trimEmpty: true },
          },
          { id: 'n-loop', type: 'flow.forEach', x: 750, y: 120, pinDefaults: {} },
          {
            id: 'n-get-style',
            type: 'var.get',
            variableName: 'visualStyleLock',
            x: 750,
            y: 360,
            pinDefaults: {},
          },
          {
            id: 'n-prompt',
            type: 'str.format',
            x: 980,
            y: 330,
            pinDefaults: { template: '{0} | Style: {1}', arg0: '', arg1: '' },
          },
          {
            id: 'n-img',
            type: 'gen.image',
            x: 1040,
            y: 110,
            pinDefaults: {
              prompt: '',
              negativePrompt: 'blurry, watermark',
              referenceImage: '',
              width: 1920,
              height: 1080,
              seed: 1024,
            },
          },
          {
            id: 'n-get-voice',
            type: 'var.get',
            variableName: 'narratorVoice',
            x: 1040,
            y: 450,
            pinDefaults: {},
          },
          {
            id: 'n-tts',
            type: 'gen.speech',
            x: 1320,
            y: 110,
            pinDefaults: { text: '', voice: 'zh-CN-Narrator', speed: 1, seed: 42 },
          },
          {
            id: 'n-append',
            type: 'film.appendShot',
            x: 1580,
            y: 110,
            pinDefaults: {
              visual: '',
              voiceAudio: '',
              subtitleText: '',
              durationSec: 4,
              paddingSec: 0.15,
              transitionType: 'fade',
              transitionFrames: 8,
            },
          },
        ],
        links: [
          { id: 'e1', fromNodeId: 'n-start', fromPin: 'then', toNodeId: 'n-prep', toPin: 'exec' },
          { id: 'e2', fromNodeId: 'n-prep', fromPin: 'then', toNodeId: 'n-loop', toPin: 'exec' },
          { id: 'd1', fromNodeId: 'n-get-script', fromPin: 'value', toNodeId: 'n-split', toPin: 'text' },
          { id: 'd2', fromNodeId: 'n-split', fromPin: 'items', toNodeId: 'n-loop', toPin: 'array' },
          { id: 'e3', fromNodeId: 'n-loop', fromPin: 'loopBody', toNodeId: 'n-img', toPin: 'exec' },
          { id: 'd3', fromNodeId: 'n-loop', fromPin: 'element', toNodeId: 'n-prompt', toPin: 'arg0' },
          { id: 'd4', fromNodeId: 'n-get-style', fromPin: 'value', toNodeId: 'n-prompt', toPin: 'arg1' },
          { id: 'd5', fromNodeId: 'n-prompt', fromPin: 'text', toNodeId: 'n-img', toPin: 'prompt' },
          { id: 'e4', fromNodeId: 'n-img', fromPin: 'then', toNodeId: 'n-tts', toPin: 'exec' },
          { id: 'd6', fromNodeId: 'n-loop', fromPin: 'element', toNodeId: 'n-tts', toPin: 'text' },
          { id: 'd7', fromNodeId: 'n-get-voice', fromPin: 'value', toNodeId: 'n-tts', toPin: 'voice' },
          { id: 'e5', fromNodeId: 'n-tts', fromPin: 'then', toNodeId: 'n-append', toPin: 'exec' },
          { id: 'd8', fromNodeId: 'n-img', fromPin: 'assetId', toNodeId: 'n-append', toPin: 'visual' },
          { id: 'd9', fromNodeId: 'n-tts', fromPin: 'audio', toNodeId: 'n-append', toPin: 'voiceAudio' },
          { id: 'd10', fromNodeId: 'n-loop', fromPin: 'element', toNodeId: 'n-append', toPin: 'subtitleText' },
        ],
      },
    ],
  };
}

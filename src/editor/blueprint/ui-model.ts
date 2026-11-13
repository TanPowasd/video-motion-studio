import {
  arePinsCompatible,
  BLUEPRINT_NODE_CATALOG,
  blueprintDocumentSchema,
  isBlueprintPath,
  resolveBlueprintNodePins,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintHeaderTone,
  type BlueprintNode,
  type BlueprintPinSpec,
  type BlueprintPinType,
  type BlueprintScope,
} from '../../core/blueprint/index.js';

export interface DragPinState {
  nodeId: string;
  pinName: string;
  direction: 'out' | 'in';
  pinType: BlueprintPinType;
  isArray?: boolean;
  startWorldX: number;
  startWorldY: number;
  currentWorldX: number;
  currentWorldY: number;
}

export interface ContextMenuState {
  screenX: number;
  screenY: number;
  worldX: number;
  worldY: number;
  fromPin?: {
    nodeId: string;
    pinName: string;
    direction: 'out' | 'in';
    pinType: BlueprintPinType;
    isArray?: boolean;
  };
}

export interface BlueprintPaletteAction {
  id: string;
  title: string;
  subtitle?: string;
  category: string;
  headerTone: BlueprintHeaderTone;
  keywords: string;
  autoConnectPin?: string;
  createNode: (id: string, x: number, y: number) => BlueprintNode;
}

export function pinColorVar(type: BlueprintPinType): string {
  return `var(--vm-bp-pin-${type})`;
}

export function commentToneVar(tone: string): string {
  switch (tone) {
    case 'blue':
      return 'var(--vm-bp-cmt-blue)';
    case 'emerald':
      return 'var(--vm-bp-cmt-emerald)';
    case 'amber':
      return 'var(--vm-bp-cmt-amber)';
    case 'purple':
      return 'var(--vm-bp-cmt-purple)';
    case 'rose':
      return 'var(--vm-bp-cmt-rose)';
    default:
      return 'var(--vm-bp-cmt-slate)';
  }
}

export function headerToneClass(tone: BlueprintHeaderTone): string {
  return `bp-hdr-${tone}`;
}

export function pinTypeLabel(type: BlueprintPinType, isArray?: boolean): string {
  const names: Record<BlueprintPinType, string> = {
    exec: '执行流 (Exec)',
    boolean: '布尔 (Bool)',
    int: '整数 (Int)',
    float: '浮点 (Float)',
    string: '文本 (String)',
    color: '颜色 (Color)',
    vec2: '二维向量 (Vec2)',
    asset: '素材引用 (Asset)',
    image: '图像 (Image)',
    video: '视频 (Video)',
    audio: '音频 (Audio)',
    scene: '场景 (Scene)',
    clip: '轨道片段 (Clip)',
    layer: '画面图层 (Layer)',
    struct: '结构体 (Struct)',
    any: '通配 (Wildcard)',
  };
  const base = names[type] ?? type;
  return isArray ? `${base} · 数组` : base;
}

/**
 * Smooth UE5-style horizontal-tangent cubic Bezier wire curve.
 * Handles forward S-curves cleanly and widens control tangents when looping backwards.
 */
export function bezierWirePath(x1: number, y1: number, x2: number, y2: number): string {
  const dx = x2 - x1;
  const dy = Math.abs(y2 - y1);
  const offset =
    dx >= 0
      ? Math.max(56, Math.min(220, dx * 0.52 + dy * 0.14))
      : Math.max(110, Math.min(280, Math.abs(dx) * 0.45 + dy * 0.35 + 80));
  const c1x = x1 + offset;
  const c2x = x2 - offset;
  return `M ${x1.toFixed(1)} ${y1.toFixed(1)} C ${c1x.toFixed(1)} ${y1.toFixed(1)}, ${c2x.toFixed(1)} ${y2.toFixed(1)}, ${x2.toFixed(1)} ${y2.toFixed(1)}`;
}

/**
 * Deterministic fallback pin center in world coordinates before/until DOM pin anchors measure.
 */
export function fallbackPinWorldPos(
  node: BlueprintNode,
  doc: BlueprintDocument,
  direction: 'in' | 'out',
  pinName: string,
  resolveExternal?: (p: string) => BlueprintDocument | undefined,
  graph: BlueprintGraph = doc.graphs[0],
): { x: number; y: number } {
  const resolved = resolveBlueprintNodePins(node, doc, graph, resolveExternal);
  const list = direction === 'in' ? resolved.inputs : resolved.outputs;
  const idx = Math.max(0, list.findIndex((p) => p.name === pinName));
  const width = resolved.hasMediaPreview ? 276 : resolved.headerTone === 'pure' ? 216 : 248;
  const headerH = resolved.headerTone === 'pure' ? 28 : 34;
  return {
    x: direction === 'in' ? node.x + 14 : node.x + width - 14,
    y: node.y + headerH + 18 + idx * 28,
  };
}

function matchCompatiblePin(
  pins: BlueprintPinSpec[],
  fromPin: NonNullable<ContextMenuState['fromPin']>,
): string | undefined {
  for (const candidate of pins) {
    const ok =
      fromPin.direction === 'out'
        ? arePinsCompatible(
            { type: fromPin.pinType, isArray: fromPin.isArray },
            { type: candidate.type, isArray: candidate.isArray },
          )
        : arePinsCompatible(
            { type: candidate.type, isArray: candidate.isArray },
            { type: fromPin.pinType, isArray: fromPin.isArray },
          );
    if (ok) return candidate.name;
  }
  return undefined;
}

/**
 * Builds the context-sensitive UE Blueprint action menu items for a given graph scope,
 * including builtin nodes, Get/Set Variable nodes, local Macro calls, and project Component Blueprints.
 */
export function buildBlueprintContextActions(
  doc: BlueprintDocument,
  activeGraph: BlueprintGraph,
  snapshotFiles: Record<string, string>,
  options: {
    query?: string;
    contextSensitive?: boolean;
    fromPin?: ContextMenuState['fromPin'];
  } = {},
): BlueprintPaletteAction[] {
  const effectiveScope: BlueprintScope = activeGraph.kind === 'macro' ? 'macro' : doc.scope;
  const rawActions: Array<
    BlueprintPaletteAction & { inputs: BlueprintPinSpec[]; outputs: BlueprintPinSpec[] }
  > = [];

  for (const spec of BLUEPRINT_NODE_CATALOG) {
    if (
      spec.type === 'var.get' ||
      spec.type === 'var.set' ||
      spec.type === 'macro.call' ||
      spec.type === 'macro.entry' ||
      spec.type === 'macro.exit'
    ) {
      continue;
    }
    if (!spec.scopes.includes(effectiveScope)) continue;
    if (spec.headerTone === 'event') {
      // Only allow 1 entry event per EventGraph
      if (activeGraph.nodes.some((n) => n.type === spec.type)) continue;
    }
    rawActions.push({
      id: `builtin:${spec.type}`,
      title: spec.title,
      subtitle: spec.subtitle,
      category: spec.category,
      headerTone: spec.headerTone,
      keywords: `${spec.type} ${spec.title} ${spec.keywords.join(' ')}`,
      inputs: spec.inputs,
      outputs: spec.outputs,
      createNode: (id, x, y) => ({
        id,
        type: spec.type,
        x: Math.round(x),
        y: Math.round(y),
        pinDefaults: {},
      }),
    });
  }

  // Variable Get / Set actions
  for (const v of doc.variables) {
    const getOut: BlueprintPinSpec[] = [
      { name: 'value', label: v.label || v.name, type: v.type, isArray: v.isArray },
    ];
    rawActions.push({
      id: `var-get:${v.name}`,
      title: `读取 ${v.label || v.name} (Get ${v.name})`,
      category: '蓝图变量 (Variables)',
      headerTone: 'pure',
      keywords: `get variable 读取 变量 ${v.name} ${v.label ?? ''}`,
      inputs: [],
      outputs: getOut,
      createNode: (id, x, y) => ({
        id,
        type: 'var.get',
        variableName: v.name,
        x: Math.round(x),
        y: Math.round(y),
        pinDefaults: {},
      }),
    });

    const setIn: BlueprintPinSpec[] = [
      { name: 'exec', label: '', type: 'exec' },
      { name: 'value', label: v.label || v.name, type: v.type, isArray: v.isArray },
    ];
    const setOut: BlueprintPinSpec[] = [
      { name: 'then', label: '', type: 'exec' },
      { name: 'value', label: v.label || v.name, type: v.type, isArray: v.isArray },
    ];
    rawActions.push({
      id: `var-set:${v.name}`,
      title: `设置 ${v.label || v.name} (Set ${v.name})`,
      category: '蓝图变量 (Variables)',
      headerTone: 'action',
      keywords: `set variable 设置 写入 变量 ${v.name} ${v.label ?? ''}`,
      inputs: setIn,
      outputs: setOut,
      createNode: (id, x, y) => ({
        id,
        type: 'var.set',
        variableName: v.name,
        x: Math.round(x),
        y: Math.round(y),
        pinDefaults: {},
      }),
    });
  }

  // Local Macro Call actions
  for (const macro of doc.graphs.filter((g) => g.kind === 'macro' && g.id !== activeGraph.id)) {
    rawActions.push({
      id: `macro:${macro.id}`,
      title: `调用宏 · ${macro.name}`,
      subtitle: 'Macro Subgraph',
      category: '宏与复用子图 (Macros)',
      headerTone: 'flow',
      keywords: `macro call 宏 子图 ${macro.name} ${macro.id}`,
      inputs: macro.inputs,
      outputs: macro.outputs,
      createNode: (id, x, y) => ({
        id,
        type: 'macro.call',
        macroGraphId: macro.id,
        title: macro.name,
        x: Math.round(x),
        y: Math.round(y),
        pinDefaults: {},
      }),
    });
  }

  // Project Component Blueprints quick-spawn in Film Blueprints!
  if (effectiveScope === 'film') {
    for (const [file, content] of Object.entries(snapshotFiles)) {
      if (!isBlueprintPath(file)) continue;
      try {
        const parsed = blueprintDocumentSchema.parse(JSON.parse(content));
        if (parsed.scope !== 'component') continue;
        const spawnSpec = BLUEPRINT_NODE_CATALOG.find((s) => s.type === 'film.spawnComponentScene');
        if (!spawnSpec) continue;
        rawActions.push({
          id: `spawn-comp:${file}`,
          title: `实例化组件蓝图 · ${parsed.name}`,
          subtitle: file.split('/').at(-1),
          category: '工程组件蓝图 (Component Blueprints)',
          headerTone: 'action',
          keywords: `spawn component blueprint 组件蓝图 包装 ${parsed.name} ${file}`,
          inputs: spawnSpec.inputs,
          outputs: spawnSpec.outputs,
          createNode: (id, x, y) => ({
            id,
            type: 'film.spawnComponentScene',
            title: `组件包装 · ${parsed.name}`,
            x: Math.round(x),
            y: Math.round(y),
            pinDefaults: {
              sceneName: parsed.name,
              componentPath: file,
              durationSec: 4,
            },
          }),
        });
      } catch {}
    }
  }

  const q = (options.query ?? '').trim().toLowerCase();
  const filtered: BlueprintPaletteAction[] = [];

  for (const item of rawActions) {
    let autoConnectPin: string | undefined;
    if (options.fromPin) {
      const targetPins = options.fromPin.direction === 'out' ? item.inputs : item.outputs;
      autoConnectPin = matchCompatiblePin(targetPins, options.fromPin);
      if (options.contextSensitive !== false && !autoConnectPin) {
        continue;
      }
    }
    if (q) {
      const hay = `${item.title} ${item.category} ${item.keywords}`.toLowerCase();
      if (!q.split(/\s+/).every((part) => hay.includes(part))) continue;
    }
    filtered.push({
      id: item.id,
      title: item.title,
      subtitle: item.subtitle,
      category: item.category,
      headerTone: item.headerTone,
      keywords: item.keywords,
      autoConnectPin,
      createNode: item.createNode,
    });
  }

  return filtered;
}

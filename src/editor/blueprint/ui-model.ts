import type { Scene } from '../../core/model.js';
import {
  arePinsCompatible,
  BLUEPRINT_NODE_CATALOG,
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
    scene: '场景 (Scene)',
    clip: '轨道片段 (Clip)',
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
  const width = resolved.isAiRequirement ? 286 : resolved.headerTone === 'pure' ? 216 : 248;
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
 * including builtin Timeline/Motion/FX/AI Requirement nodes, Get/Set Variable nodes,
 * local Macro calls, and project Scene / TSX Component quick-pickers.
 */
export function buildBlueprintContextActions(
  doc: BlueprintDocument,
  activeGraph: BlueprintGraph,
  snapshotFiles: Record<string, string>,
  options: {
    query?: string;
    contextSensitive?: boolean;
    fromPin?: ContextMenuState['fromPin'];
    scenes?: Scene[];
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
        ...(spec.type === 'ai.requirement'
          ? { aiTask: { status: 'pending' as const, deliverable: 'modify-scene' as const } }
          : {}),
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

  // Project Scenes quick-segment actions
  const segSpec = BLUEPRINT_NODE_CATALOG.find((s) => s.type === 'timeline.sceneSegment');
  if (segSpec && options.scenes?.length) {
    for (const scn of options.scenes.filter((s) => !s.still).slice(0, 16)) {
      rawActions.push({
        id: `scene-seg:${scn.id}`,
        title: `取出场景片段 · ${scn.name}`,
        subtitle: `${scn.id} (${scn.duration}F)`,
        category: '工程已有场景 (Project Scenes)',
        headerTone: 'action',
        keywords: `scene segment 取出 场景 片段 ${scn.name} ${scn.id}`,
        inputs: segSpec.inputs,
        outputs: segSpec.outputs,
        createNode: (id, x, y) => ({
          id,
          type: 'timeline.sceneSegment',
          title: `场景片段 · ${scn.name}`,
          x: Math.round(x),
          y: Math.round(y),
          pinDefaults: {
            sceneId: scn.id,
            durationFrames: scn.duration,
            sourceIn: 0,
            label: scn.name,
          },
        }),
      });
    }
  }

  // Project TSX Components quick-overlay actions
  const ovSpec = BLUEPRINT_NODE_CATALOG.find((s) => s.type === 'timeline.overlayLayer');
  if (ovSpec) {
    for (const file of Object.keys(snapshotFiles).sort()) {
      if (!file.startsWith('components/') || (!file.endsWith('.tsx') && !file.endsWith('.ts'))) {
        continue;
      }
      if (file.includes('/transitions/')) continue;
      const base = file.split('/').at(-1) ?? file;
      rawActions.push({
        id: `tsx-ov:${file}`,
        title: `叠加 TSX 组件 · ${base}`,
        subtitle: file,
        category: '工程代码组件 (TSX Overlays)',
        headerTone: 'action',
        keywords: `overlay tsx component 叠加 包装 组件 ${base} ${file}`,
        inputs: ovSpec.inputs,
        outputs: ovSpec.outputs,
        createNode: (id, x, y) => ({
          id,
          type: 'timeline.overlayLayer',
          title: `叠加组件 · ${base}`,
          x: Math.round(x),
          y: Math.round(y),
          pinDefaults: {
            componentPath: file,
            x: 0,
            y: 0,
            scale: 1,
            opacity: 1,
          },
        }),
      });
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

/**
 * Pure graph wire-splicer: inserts `insertedNode` immediately after `afterNodeId`,
 * splicing both the outgoing `exec` wire (`then -> exec -> then`) and the primary `clip`
 * wire (`clip/firstClip/tailClip -> clip/inputClip/baseClip -> clip/firstClip/tailClip`),
 * shifting downstream nodes on the same horizontal lane for clean visual spacing.
 */
export function spliceNodeAfterInGraph(
  doc: BlueprintDocument,
  graph: BlueprintGraph,
  afterNodeId: string,
  insertedNode: BlueprintNode,
  resolveExternal?: (p: string) => BlueprintDocument | undefined,
): BlueprintGraph {
  const next = structuredClone(graph);
  const afterNode = next.nodes.find((n) => n.id === afterNodeId);
  if (!afterNode) return next;

  const inserted = structuredClone(insertedNode);
  inserted.x = afterNode.x + 296;
  inserted.y = afterNode.y;

  for (const n of next.nodes) {
    if (n.id !== afterNode.id && n.x >= afterNode.x + 220 && Math.abs(n.y - afterNode.y) < 180) {
      n.x += 296;
    }
  }
  next.nodes.push(inserted);

  const afterPins = resolveBlueprintNodePins(afterNode, doc, next, resolveExternal);
  const newPins = resolveBlueprintNodePins(inserted, doc, next, resolveExternal);

  const execOutPin = afterPins.outputs.find((p) => p.type === 'exec')?.name;
  const execInPin = newPins.inputs.find((p) => p.type === 'exec')?.name;
  const newExecOutPin = newPins.outputs.find((p) => p.type === 'exec')?.name;

  if (execOutPin && execInPin) {
    const oldExecIdx = next.links.findIndex(
      (l) => l.fromNodeId === afterNode.id && l.fromPin === execOutPin,
    );
    if (oldExecIdx >= 0 && newExecOutPin) {
      const oldTarget = next.links[oldExecIdx];
      next.links[oldExecIdx] = {
        ...oldTarget,
        fromNodeId: inserted.id,
        fromPin: newExecOutPin,
      };
    }
    next.links.push({
      id: `lnk-${crypto.randomUUID().slice(0, 8)}`,
      fromNodeId: afterNode.id,
      fromPin: execOutPin,
      toNodeId: inserted.id,
      toPin: execInPin,
    });
  }

  const clipOutPin = afterPins.outputs.find((p) => p.type === 'clip')?.name;
  const clipInPin = newPins.inputs.find((p) => p.type === 'clip')?.name;
  const newClipOutPin = newPins.outputs.find((p) => p.type === 'clip')?.name;

  if (clipOutPin && clipInPin) {
    if (newClipOutPin) {
      for (const link of next.links) {
        if (link.fromNodeId === afterNode.id && link.fromPin === clipOutPin) {
          link.fromNodeId = inserted.id;
          link.fromPin = newClipOutPin;
        }
      }
    }
    next.links.push({
      id: `lnk-${crypto.randomUUID().slice(0, 8)}`,
      fromNodeId: afterNode.id,
      fromPin: clipOutPin,
      toNodeId: inserted.id,
      toPin: clipInPin,
    });
  }

  return next;
}

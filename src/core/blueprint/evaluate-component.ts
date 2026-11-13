import { VmotionError, type Node } from '../model.js';
import {
  defaultPinValue,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintNode,
} from './schema.js';
import { resolveBlueprintNodePins } from './catalog.js';

export const MAX_BLUEPRINT_STEPS = 10_000;
export const MAX_COMPONENT_LAYERS = 10_000;

export interface BlueprintClockContext {
  frame: number;
  seconds: number;
  fps: number;
  width: number;
  height: number;
  seed?: number;
  durationFrames?: number;
}

export function seededFloat(seed: number, salt = 0): number {
  let h = (Math.trunc(seed) ^ Math.imul(Math.trunc(salt) + 1, 0x9e3779b9)) >>> 0;
  h = Math.imul(h ^ (h >>> 16), 0x85ebca6b) >>> 0;
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35) >>> 0;
  h = (h ^ (h >>> 16)) >>> 0;
  return h / 4294967296;
}

export function evaluateEasingCurve(curve: string, rawAlpha: number): number {
  const t = Math.max(0, Math.min(1, Number.isFinite(rawAlpha) ? rawAlpha : 0));
  switch (curve) {
    case 'linear':
      return t;
    case 'easeInQuad':
      return t * t;
    case 'easeOutQuad':
      return 1 - (1 - t) * (1 - t);
    case 'easeInOutQuad':
      return t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2;
    case 'easeInOutCubic':
      return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
    case 'easeOutBack': {
      const c1 = 1.70158;
      const c3 = c1 + 1;
      return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
    }
    case 'easeOutCubic':
    default:
      return 1 - Math.pow(1 - t, 3);
  }
}

export function asNum(v: unknown, fallback = 0): number {
  if (typeof v === 'number' && Number.isFinite(v)) return v;
  if (typeof v === 'string' && v.trim() !== '') {
    const n = Number(v);
    if (Number.isFinite(n)) return n;
  }
  if (typeof v === 'boolean') return v ? 1 : 0;
  return fallback;
}

export function asBool(v: unknown, fallback = false): boolean {
  if (typeof v === 'boolean') return v;
  if (typeof v === 'number') return v !== 0;
  if (typeof v === 'string') return v === 'true' || v === '1';
  return fallback;
}

export function asStr(v: unknown, fallback = ''): string {
  if (typeof v === 'string') return v;
  if (typeof v === 'number' || typeof v === 'boolean') return String(v);
  if (v && typeof v === 'object') {
    const rec = v as Record<string, unknown>;
    if (typeof rec.assetId === 'string') return rec.assetId;
    if (typeof rec.text === 'string') return rec.text;
  }
  return fallback;
}

export function extractAssetId(v: unknown): string {
  if (typeof v === 'string') return v.trim();
  if (v && typeof v === 'object') {
    const rec = v as Record<string, unknown>;
    if (typeof rec.assetId === 'string') return rec.assetId.trim();
    if (typeof rec.id === 'string') return rec.id.trim();
  }
  return '';
}

export function initialBlueprintVariables(
  doc: BlueprintDocument,
  overrides: Record<string, unknown> = {},
): Map<string, unknown> {
  const map = new Map<string, unknown>();
  for (const v of doc.variables) {
    const base =
      v.defaultValue !== undefined
        ? structuredClone(v.defaultValue)
        : defaultPinValue(v.type, v.isArray);
    map.set(v.name, base);
  }
  for (const [key, val] of Object.entries(doc.instanceValues ?? {})) {
    if (map.has(key) && val !== undefined) map.set(key, structuredClone(val));
  }
  for (const [key, val] of Object.entries(overrides)) {
    if (map.has(key) && val !== undefined) map.set(key, structuredClone(val));
  }
  return map;
}

/**
 * Evaluates built-in pure Blueprint nodes (shared identically between Component Blueprints and Film Blueprints).
 */
export function evaluatePureBuiltinNode(
  nodeType: string,
  inputs: Record<string, unknown>,
  clock?: BlueprintClockContext,
): Record<string, unknown> {
  switch (nodeType) {
    case 'time.clock': {
      const frame = clock?.frame ?? 0;
      const fps = clock?.fps && clock.fps > 0 ? clock.fps : 30;
      const time = clock?.seconds ?? frame / fps;
      const duration = Math.max(1, Math.round(clock?.durationFrames ?? Math.round(fps * 4)));
      const progress = duration <= 1 ? 1 : Math.max(0, Math.min(1, frame / (duration - 1)));
      return { frame, time, duration, progress, fps };
    }
    case 'time.ease': {
      const progress = asNum(inputs.progress, 0);
      const from = asNum(inputs.from, 0);
      const to = asNum(inputs.to, 1);
      const curve = asStr(inputs.curve, 'easeOutCubic');
      const eased = evaluateEasingCurve(curve, progress);
      return { value: from + (to - from) * eased };
    }
    case 'math.arithmetic': {
      const op = asStr(inputs.op, 'add');
      const a = asNum(inputs.a, 0);
      const b = asNum(inputs.b, 0);
      let result = 0;
      switch (op) {
        case 'sub':
          result = a - b;
          break;
        case 'mul':
          result = a * b;
          break;
        case 'div':
          result = b === 0 ? 0 : a / b;
          break;
        case 'mod':
          result = b === 0 ? 0 : a % b;
          break;
        case 'min':
          result = Math.min(a, b);
          break;
        case 'max':
          result = Math.max(a, b);
          break;
        case 'add':
        default:
          result = a + b;
          break;
      }
      return { result };
    }
    case 'math.clamp': {
      const val = asNum(inputs.value, 0);
      const inMin = asNum(inputs.inMin, 0);
      const inMax = asNum(inputs.inMax, 1);
      const outMin = asNum(inputs.outMin, 0);
      const outMax = asNum(inputs.outMax, 1);
      const t = inMax === inMin ? 0 : Math.max(0, Math.min(1, (val - inMin) / (inMax - inMin)));
      return { result: outMin + (outMax - outMin) * t };
    }
    case 'math.trig': {
      const mode = asStr(inputs.mode, 'sin');
      const phase = asNum(inputs.phase, 0);
      const freq = asNum(inputs.frequency, 1);
      const amp = asNum(inputs.amplitude, 1);
      const offset = asNum(inputs.offset, 0);
      const angle = phase * freq * Math.PI * 2;
      const wave = mode === 'cos' ? Math.cos(angle) : Math.sin(angle);
      return { result: offset + wave * amp };
    }
    case 'math.compare': {
      const op = asStr(inputs.op, 'gt');
      const a = asNum(inputs.a, 0);
      const b = asNum(inputs.b, 0);
      let result = false;
      switch (op) {
        case 'gte':
          result = a >= b;
          break;
        case 'lt':
          result = a < b;
          break;
        case 'lte':
          result = a <= b;
          break;
        case 'eq':
          result = Math.abs(a - b) < 1e-9 || String(inputs.a) === String(inputs.b);
          break;
        case 'neq':
          result = !(Math.abs(a - b) < 1e-9 || String(inputs.a) === String(inputs.b));
          break;
        case 'gt':
        default:
          result = a > b;
          break;
      }
      return { result };
    }
    case 'math.boolean': {
      const op = asStr(inputs.op, 'and');
      const a = asBool(inputs.a, false);
      const b = asBool(inputs.b, false);
      let result = false;
      if (op === 'not') result = !a;
      else if (op === 'or') result = a || b;
      else if (op === 'xor') result = a !== b;
      else result = a && b;
      return { result };
    }
    case 'math.randomSeeded': {
      const seed = Math.trunc(asNum(inputs.seed, clock?.seed ?? 1024));
      const idx = Math.trunc(asNum(inputs.index, 0));
      const min = asNum(inputs.min, 0);
      const max = asNum(inputs.max, 1);
      const r = seededFloat(seed, idx);
      const value = min + (max - min) * r;
      return { value, intValue: Math.floor(value) };
    }
    case 'flow.select': {
      return { value: asBool(inputs.pickA, true) ? inputs.a : inputs.b };
    }
    case 'str.format': {
      let text = asStr(inputs.template, '{0}');
      for (let i = 0; i < 8; i++) {
        const key = `arg${i}`;
        if (Object.hasOwn(inputs, key)) {
          text = text.replaceAll(`{${i}}`, asStr(inputs[key], ''));
        }
      }
      return { text };
    }
    case 'str.split': {
      const raw = asStr(inputs.text, '');
      const rawDelim = asStr(inputs.delimiter, '\\n');
      const delim = rawDelim === '\\n' ? '\n' : rawDelim;
      const trimEmpty = asBool(inputs.trimEmpty, true);
      const parts = (delim ? raw.split(delim) : [raw]).map((s) => s.trim());
      const items = trimEmpty ? parts.filter((s) => s.length > 0) : parts;
      return { items, count: items.length };
    }
    case 'arr.make': {
      const items: unknown[] = [];
      for (let i = 0; i < 12; i++) {
        const key = `item${i}`;
        if (Object.hasOwn(inputs, key)) items.push(inputs[key]);
      }
      return { array: items };
    }
    case 'arr.get': {
      const arr = Array.isArray(inputs.array) ? inputs.array : [];
      const index = Math.trunc(asNum(inputs.index, 0));
      const valid = index >= 0 && index < arr.length;
      return { item: valid ? arr[index] : undefined, valid };
    }
    case 'arr.length': {
      const arr = Array.isArray(inputs.array) ? inputs.array : [];
      return { length: arr.length };
    }
    case 'struct.makeShot': {
      return {
        shot: {
          title: asStr(inputs.title, ''),
          visualPrompt: asStr(inputs.visualPrompt, ''),
          narrationText: asStr(inputs.narrationText, ''),
          subtitleText: asStr(inputs.subtitleText, ''),
          durationSec: Math.max(0.2, asNum(inputs.durationSec, 4)),
        },
      };
    }
    case 'struct.breakShot': {
      const rec =
        inputs.shot && typeof inputs.shot === 'object' && !Array.isArray(inputs.shot)
          ? (inputs.shot as Record<string, unknown>)
          : {};
      return {
        title: asStr(rec.title, ''),
        visualPrompt: asStr(rec.visualPrompt, ''),
        narrationText: asStr(rec.narrationText, ''),
        subtitleText: asStr(rec.subtitleText, ''),
        durationSec: Math.max(0.2, asNum(rec.durationSec, 4)),
      };
    }
    case 'struct.makeParams': {
      const params: Record<string, unknown> = {};
      for (let i = 0; i < 6; i++) {
        const k = asStr(inputs[`key${i}`], '').trim();
        if (k) params[k] = inputs[`val${i}`];
      }
      return { params };
    }
    default:
      return {};
  }
}

export interface EvaluateComponentBlueprintOptions {
  resolveBlueprint?: (source: string) => BlueprintDocument | undefined;
}

type LayerRecord = Partial<Node> & Pick<Node, 'id' | 'type'>;

/**
 * Deterministic synchronous evaluator for Component Blueprints (`scope === 'component'`).
 * Derives all temporal values strictly from `context` so random frame seeking is 100% exact.
 */
export function evaluateComponentBlueprint(
  doc: BlueprintDocument,
  context: BlueprintClockContext,
  params: Record<string, unknown> = {},
  options: EvaluateComponentBlueprintOptions = {},
): LayerRecord[] {
  const eventGraph = doc.graphs.find((g) => g.kind === 'eventGraph') ?? doc.graphs[0];
  if (!eventGraph) return [];

  const entry = eventGraph.nodes.find((n) => n.type === 'event.construct');
  if (!entry) return [];

  const variables = initialBlueprintVariables(doc, params);
  const layers: LayerRecord[] = [];
  const layersById = new Map<string, LayerRecord>();
  const usedIds = new Set<string>();
  let steps = 0;

  const uniqueLayerId = (preferred: string): string => {
    const base = preferred.trim() || `bp-layer-${layers.length + 1}`;
    if (!usedIds.has(base)) {
      usedIds.add(base);
      return base;
    }
    let idx = 2;
    while (usedIds.has(`${base}-${idx}`)) idx++;
    const next = `${base}-${idx}`;
    usedIds.add(next);
    return next;
  };

  const pushLayer = (layer: LayerRecord): LayerRecord => {
    if (layers.length >= MAX_COMPONENT_LAYERS) {
      throw new VmotionError(
        'COMPONENT_LAYER_LIMIT',
        `Component Blueprint "${doc.name}" exceeded ${MAX_COMPONENT_LAYERS} layers`,
      );
    }
    layers.push(layer);
    layersById.set(layer.id, layer);
    return layer;
  };

  const fps = context.fps > 0 ? context.fps : 30;
  const duration = Math.max(1, Math.round(context.durationFrames ?? Math.round(fps * 4)));
  const progress = duration <= 1 ? 1 : Math.max(0, Math.min(1, context.frame / (duration - 1)));

  const executeGraph = (
    activeDoc: BlueprintDocument,
    graph: BlueprintGraph,
    startNode: BlueprintNode,
    startExecPin: string | null,
    tunnelInputs: Record<string, unknown>,
    callDepth: number,
  ): { exitPin?: string; outputs: Record<string, unknown> } => {
    if (callDepth > 16) {
      throw new VmotionError('BLUEPRINT_CALL_DEPTH', 'Macro call depth exceeded 16');
    }

    const nodeMap = new Map(graph.nodes.map((n) => [n.id, n]));
    const pinMap = new Map(
      graph.nodes.map((n) => [
        n.id,
        resolveBlueprintNodePins(n, activeDoc, graph, options.resolveBlueprint),
      ]),
    );
    const incomingDataLink = new Map<string, { fromNodeId: string; fromPin: string }>();
    const outgoingExecLink = new Map<string, { toNodeId: string; toPin: string }>();

    for (const link of graph.links) {
      const fromPins = pinMap.get(link.fromNodeId);
      const outSpec = fromPins?.outputs.find((p) => p.name === link.fromPin);
      if (!outSpec) continue;
      if (outSpec.type === 'exec') {
        outgoingExecLink.set(`${link.fromNodeId}:${link.fromPin}`, {
          toNodeId: link.toNodeId,
          toPin: link.toPin,
        });
      } else {
        incomingDataLink.set(`${link.toNodeId}:${link.toPin}`, {
          fromNodeId: link.fromNodeId,
          fromPin: link.fromPin,
        });
      }
    }

    const nodeOutputs = new Map<string, Record<string, unknown>>();
    const pureEpoch = { value: 0 };
    const pureCache = new Map<string, { epoch: number; values: Record<string, unknown> }>();

    nodeOutputs.set(entry.id, {
      frame: context.frame,
      time: context.seconds,
      duration,
      progress,
      width: context.width,
      height: context.height,
    });
    if (startNode.type === 'macro.entry') {
      nodeOutputs.set(startNode.id, { ...tunnelInputs });
    }

    const readInput = (node: BlueprintNode, pinName: string, pureStack: Set<string>): unknown => {
      const wire = incomingDataLink.get(`${node.id}:${pinName}`);
      if (wire) {
        const upstream = nodeMap.get(wire.fromNodeId);
        if (!upstream) return undefined;
        const upPins = pinMap.get(upstream.id);
        if (upPins?.headerTone === 'pure') {
          if (pureStack.has(upstream.id)) return undefined;
          const cached = pureCache.get(upstream.id);
          if (cached && cached.epoch === pureEpoch.value) {
            return cached.values[wire.fromPin];
          }
          pureStack.add(upstream.id);
          const evaluated = evalPureNode(upstream, pureStack);
          pureStack.delete(upstream.id);
          pureCache.set(upstream.id, { epoch: pureEpoch.value, values: evaluated });
          return evaluated[wire.fromPin];
        }
        return nodeOutputs.get(upstream.id)?.[wire.fromPin];
      }
      if (Object.hasOwn(node.pinDefaults, pinName)) return node.pinDefaults[pinName];
      const spec = pinMap.get(node.id)?.inputs.find((p) => p.name === pinName);
      return spec?.defaultValue !== undefined
        ? spec.defaultValue
        : spec
          ? defaultPinValue(spec.type, spec.isArray)
          : undefined;
    };

    const gatherInputs = (node: BlueprintNode, pureStack: Set<string>): Record<string, unknown> => {
      const resolved = pinMap.get(node.id);
      const res: Record<string, unknown> = {};
      for (const pin of resolved?.inputs ?? []) {
        if (pin.type === 'exec') continue;
        res[pin.name] = readInput(node, pin.name, pureStack);
      }
      return res;
    };

    const evalPureNode = (
      node: BlueprintNode,
      pureStack: Set<string>,
    ): Record<string, unknown> => {
      if (++steps > MAX_BLUEPRINT_STEPS) {
        throw new VmotionError(
          'BLUEPRINT_STEP_LIMIT',
          `Blueprint "${doc.name}" exceeded ${MAX_BLUEPRINT_STEPS} evaluation steps`,
        );
      }
      if (node.type === 'var.get') {
        return { value: node.variableName ? variables.get(node.variableName) : undefined };
      }
      if (node.type === 'macro.call') {
        const callInputs = gatherInputs(node, pureStack);
        return invokeMacro(activeDoc, node, null, callInputs, callDepth + 1).outputs;
      }
      const inputs = gatherInputs(node, pureStack);
      return evaluatePureBuiltinNode(node.type, inputs, context);
    };

    let macroExitResult: { exitPin?: string; outputs: Record<string, unknown> } | undefined;

    const followExec = (fromNodeId: string, outExecPin: string) => {
      const target = outgoingExecLink.get(`${fromNodeId}:${outExecPin}`);
      if (!target) return;
      const nextNode = nodeMap.get(target.toNodeId);
      if (nextNode) runExecNode(nextNode, target.toPin);
    };

    const runExecNode = (node: BlueprintNode, incomingExecPin: string) => {
      if (macroExitResult) return;
      if (++steps > MAX_BLUEPRINT_STEPS) {
        throw new VmotionError(
          'BLUEPRINT_STEP_LIMIT',
          `Blueprint "${doc.name}" exceeded ${MAX_BLUEPRINT_STEPS} execution steps`,
        );
      }

      if (node.type === 'macro.exit') {
        const outValues = gatherInputs(node, new Set());
        macroExitResult = { exitPin: incomingExecPin, outputs: outValues };
        return;
      }

      if (node.type === 'flow.sequence') {
        const pins = pinMap.get(node.id)?.outputs ?? [];
        for (const outPin of pins) {
          if (outPin.type === 'exec') followExec(node.id, outPin.name);
        }
        return;
      }

      if (node.type === 'flow.branch') {
        const cond = asBool(readInput(node, 'condition', new Set()), false);
        followExec(node.id, cond ? 'true' : 'false');
        return;
      }

      if (node.type === 'flow.forEach') {
        const rawArr = readInput(node, 'array', new Set());
        const arr = Array.isArray(rawArr) ? rawArr : [];
        for (let i = 0; i < arr.length; i++) {
          pureEpoch.value++;
          nodeOutputs.set(node.id, { element: arr[i], index: i });
          followExec(node.id, 'loopBody');
          if (macroExitResult) return;
        }
        pureEpoch.value++;
        followExec(node.id, 'completed');
        return;
      }

      if (node.type === 'flow.forLoop') {
        const first = Math.trunc(asNum(readInput(node, 'firstIndex', new Set()), 0));
        const last = Math.trunc(asNum(readInput(node, 'lastIndex', new Set()), 0));
        for (let i = first; i <= last; i++) {
          pureEpoch.value++;
          nodeOutputs.set(node.id, { index: i });
          followExec(node.id, 'loopBody');
          if (macroExitResult) return;
        }
        pureEpoch.value++;
        followExec(node.id, 'completed');
        return;
      }

      if (node.type === 'var.set') {
        const val = readInput(node, 'value', new Set());
        if (node.variableName) {
          variables.set(node.variableName, val);
          pureEpoch.value++;
        }
        nodeOutputs.set(node.id, { value: val });
        followExec(node.id, 'then');
        return;
      }

      if (node.type === 'macro.call') {
        const callInputs = gatherInputs(node, new Set());
        const res = invokeMacro(activeDoc, node, incomingExecPin, callInputs, callDepth + 1);
        nodeOutputs.set(node.id, res.outputs);
        if (res.exitPin) followExec(node.id, res.exitPin);
        return;
      }

      const inputs = gatherInputs(node, new Set());
      if (node.type === 'layer.addRect') {
        const layer = pushLayer({
          id: uniqueLayerId(asStr(inputs.id, 'rect')),
          type: 'rect',
          x: asNum(inputs.x, 0),
          y: asNum(inputs.y, 0),
          width: Math.max(0, asNum(inputs.width, 400)),
          height: Math.max(0, asNum(inputs.height, 120)),
          fill: asStr(inputs.fill, '#131c31'),
          radius: Math.max(0, asNum(inputs.radius, 0)),
          opacity: Math.max(0, Math.min(1, asNum(inputs.opacity, 1))),
          stroke: asStr(inputs.stroke, ''),
          strokeWidth: Math.max(0, asNum(inputs.strokeWidth, 0)),
        });
        nodeOutputs.set(node.id, { layer });
        followExec(node.id, 'then');
        return;
      }

      if (node.type === 'layer.addEllipse') {
        const layer = pushLayer({
          id: uniqueLayerId(asStr(inputs.id, 'ellipse')),
          type: 'ellipse',
          x: asNum(inputs.x, 0),
          y: asNum(inputs.y, 0),
          width: Math.max(0, asNum(inputs.width, 120)),
          height: Math.max(0, asNum(inputs.height, 120)),
          fill: asStr(inputs.fill, '#38bdf8'),
          opacity: Math.max(0, Math.min(1, asNum(inputs.opacity, 1))),
        });
        nodeOutputs.set(node.id, { layer });
        followExec(node.id, 'then');
        return;
      }

      if (node.type === 'layer.addText') {
        const alignRaw = asStr(inputs.align, 'left');
        const align =
          alignRaw === 'center' || alignRaw === 'right' ? alignRaw : ('left' as const);
        const layer = pushLayer({
          id: uniqueLayerId(asStr(inputs.id, 'text')),
          type: 'text',
          text: asStr(inputs.text, ''),
          x: asNum(inputs.x, 0),
          y: asNum(inputs.y, 0),
          width: Math.max(1, asNum(inputs.width, 600)),
          height: Math.max(1, asNum(inputs.height, 80)),
          fontSize: Math.max(8, asNum(inputs.fontSize, 42)),
          fontWeight: Math.max(100, Math.min(900, Math.round(asNum(inputs.fontWeight, 700) / 100) * 100)),
          fill: asStr(inputs.fill, '#f8fafc'),
          align,
          opacity: Math.max(0, Math.min(1, asNum(inputs.opacity, 1))),
        });
        nodeOutputs.set(node.id, { layer });
        followExec(node.id, 'then');
        return;
      }

      if (node.type === 'layer.addMedia') {
        const assetId = extractAssetId(inputs.media);
        if (assetId) {
          const kind = asStr(inputs.mediaKind, 'image') === 'video' ? 'video' : 'image';
          const fitRaw = asStr(inputs.fit, 'cover');
          const fit =
            fitRaw === 'contain' || fitRaw === 'fill' ? fitRaw : ('cover' as const);
          const layer = pushLayer({
            id: uniqueLayerId(asStr(inputs.id, 'media')),
            type: kind,
            assetId,
            x: asNum(inputs.x, 0),
            y: asNum(inputs.y, 0),
            width: Math.max(1, asNum(inputs.width, context.width)),
            height: Math.max(1, asNum(inputs.height, context.height)),
            fit,
            opacity: Math.max(0, Math.min(1, asNum(inputs.opacity, 1))),
          });
          nodeOutputs.set(node.id, { layer });
        }
        followExec(node.id, 'then');
        return;
      }

      if (node.type === 'layer.addComponent') {
        const compPath = asStr(inputs.componentPath, '').trim();
        if (compPath) {
          const childParams =
            inputs.params && typeof inputs.params === 'object' && !Array.isArray(inputs.params)
              ? (inputs.params as Record<string, unknown>)
              : {};
          const layer = pushLayer({
            id: uniqueLayerId(asStr(inputs.id, 'child-comp')),
            type: 'component',
            component: compPath,
            x: asNum(inputs.x, 0),
            y: asNum(inputs.y, 0),
            width: Math.max(1, asNum(inputs.width, context.width)),
            height: Math.max(1, asNum(inputs.height, context.height)),
            opacity: Math.max(0, Math.min(1, asNum(inputs.opacity, 1))),
            params: childParams,
          });
          nodeOutputs.set(node.id, { layer });
        }
        followExec(node.id, 'then');
        return;
      }

      if (node.type === 'layer.setTransform') {
        const target = inputs.layer as LayerRecord | undefined;
        const found = target?.id ? layersById.get(target.id) : undefined;
        if (found) {
          found.x = asNum(inputs.x, found.x ?? 0);
          found.y = asNum(inputs.y, found.y ?? 0);
          found.scaleX = asNum(inputs.scaleX, found.scaleX ?? 1);
          found.scaleY = asNum(inputs.scaleY, found.scaleY ?? 1);
          found.rotation = asNum(inputs.rotation, found.rotation ?? 0);
          found.opacity = Math.max(0, Math.min(1, asNum(inputs.opacity, found.opacity ?? 1)));
          nodeOutputs.set(node.id, { layer: found });
        }
        followExec(node.id, 'then');
        return;
      }

      followExec(node.id, 'then');
    };

    const invokeMacro = (
      callerDoc: BlueprintDocument,
      callNode: BlueprintNode,
      execPin: string | null,
      callInputs: Record<string, unknown>,
      nextDepth: number,
    ): { exitPin?: string; outputs: Record<string, unknown> } => {
      let targetDoc = callerDoc;
      let targetGraph: BlueprintGraph | undefined;
      if (callNode.macroGraphId) {
        targetGraph = callerDoc.graphs.find((g) => g.id === callNode.macroGraphId);
      } else if (callNode.macroSource && options.resolveBlueprint) {
        const ext = options.resolveBlueprint(callNode.macroSource);
        if (ext) {
          targetDoc = ext;
          targetGraph = ext.graphs.find((g) => g.kind === 'macro') ?? ext.graphs[0];
        }
      }
      if (!targetGraph) return { outputs: {} };
      const macroEntry = targetGraph.nodes.find((n) => n.type === 'macro.entry');
      if (!macroEntry) return { outputs: {} };

      if (!execPin) {
        // Pure macro: evaluate exit node's data inputs directly
        const macroExit = targetGraph.nodes.find((n) => n.type === 'macro.exit');
        if (!macroExit) return { outputs: {} };
        return executeGraph(targetDoc, targetGraph, macroEntry, '__pure__', callInputs, nextDepth);
      }
      return executeGraph(targetDoc, targetGraph, macroEntry, execPin, callInputs, nextDepth);
    };

    if (startExecPin === '__pure__') {
      const exitNode = graph.nodes.find((n) => n.type === 'macro.exit');
      if (!exitNode) return { outputs: {} };
      return { outputs: gatherInputs(exitNode, new Set()) };
    }

    if (startExecPin) {
      followExec(startNode.id, startExecPin);
    }

    return macroExitResult ?? { outputs: {} };
  };

  executeGraph(doc, eventGraph, entry, 'then', {}, 0);
  return layers;
}

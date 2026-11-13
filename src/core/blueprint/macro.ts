import {
  arePinsCompatible,
  blueprintDocumentSchema,
  type BlueprintDocument,
  type BlueprintGraph,
  type BlueprintLink,
  type BlueprintNode,
  type BlueprintPinSpec,
} from './schema.js';
import { getBlueprintNodeSpec, resolveBlueprintNodePins } from './catalog.js';

export interface BlueprintCompileDiagnostic {
  severity: 'error' | 'warning';
  code: string;
  message: string;
  graphId?: string;
  nodeId?: string;
  linkId?: string;
}

export interface BlueprintCompileResult {
  ok: boolean;
  diagnostics: BlueprintCompileDiagnostic[];
  dependencies: string[];
  stats: {
    graphCount: number;
    nodeCount: number;
    linkCount: number;
    variableCount: number;
    publicVariableCount: number;
  };
}

export function blueprintExternalDependencies(doc: BlueprintDocument): string[] {
  const deps = new Set<string>();
  if (doc.parentBlueprint) deps.add(doc.parentBlueprint);
  for (const graph of doc.graphs) {
    for (const node of graph.nodes) {
      if (node.macroSource) deps.add(node.macroSource);
      if (node.type === 'layer.addComponent' || node.type === 'film.spawnComponentScene') {
        const compPath = node.pinDefaults.componentPath;
        if (typeof compPath === 'string' && compPath.trim()) deps.add(compPath.trim());
      }
    }
  }
  return [...deps].sort((a, b) => a.localeCompare(b, 'en'));
}

export function compileBlueprint(
  rawDoc: BlueprintDocument,
  resolveExternal?: (source: string) => BlueprintDocument | undefined,
): BlueprintCompileResult {
  const diagnostics: BlueprintCompileDiagnostic[] = [];
  const parsed = blueprintDocumentSchema.safeParse(rawDoc);
  if (!parsed.success) {
    for (const issue of parsed.error.issues) {
      diagnostics.push({
        severity: 'error',
        code: 'BLUEPRINT_SCHEMA',
        message: `${issue.path.join('.') || 'root'}: ${issue.message}`,
      });
    }
    return {
      ok: false,
      diagnostics,
      dependencies: [],
      stats: {
        graphCount: 0,
        nodeCount: 0,
        linkCount: 0,
        variableCount: 0,
        publicVariableCount: 0,
      },
    };
  }

  const doc = parsed.data;
  const varSet = new Set(doc.variables.map((v) => v.name));
  const eventGraph = doc.graphs.find((g) => g.kind === 'eventGraph');

  if (doc.scope !== 'macro') {
    if (!eventGraph) {
      diagnostics.push({
        severity: 'error',
        code: 'MISSING_EVENT_GRAPH',
        message: '蓝图缺少主事件图 (EventGraph)',
      });
    } else {
      const expectedEvent = doc.scope === 'film' ? 'event.buildFilm' : 'event.construct';
      const entries = eventGraph.nodes.filter((n) => n.type === expectedEvent);
      if (entries.length === 0) {
        diagnostics.push({
          severity: 'error',
          code: 'MISSING_ENTRY_EVENT',
          message:
            doc.scope === 'film'
              ? '全片蓝图需要至少一个 Event Build Film 入口节点'
              : '组件蓝图需要至少一个 Event Construct 入口节点',
          graphId: eventGraph.id,
        });
      } else if (entries.length > 1) {
        diagnostics.push({
          severity: 'warning',
          code: 'MULTIPLE_ENTRY_EVENTS',
          message: '存在多个同类型入口事件节点，运行时仅执行第一个入口',
          graphId: eventGraph.id,
          nodeId: entries[1].id,
        });
      }
    }
  }

  const builtInDynamic = new Set([
    'var.get',
    'var.set',
    'flow.sequence',
    'arr.make',
    'str.format',
    'macro.entry',
    'macro.exit',
    'macro.call',
  ]);

  for (const graph of doc.graphs) {
    const nodeMap = new Map(graph.nodes.map((n) => [n.id, n]));
    const pinCache = new Map<string, ReturnType<typeof resolveBlueprintNodePins>>();

    for (const node of graph.nodes) {
      if (!builtInDynamic.has(node.type) && !getBlueprintNodeSpec(node.type)) {
        diagnostics.push({
          severity: 'error',
          code: 'UNKNOWN_NODE_TYPE',
          message: `未知蓝图节点类型 "${node.type}"`,
          graphId: graph.id,
          nodeId: node.id,
        });
      }
      if ((node.type === 'var.get' || node.type === 'var.set') && (!node.variableName || !varSet.has(node.variableName))) {
        diagnostics.push({
          severity: 'error',
          code: 'MISSING_VARIABLE',
          message: `节点引用的变量 "${node.variableName ?? ''}" 不存在`,
          graphId: graph.id,
          nodeId: node.id,
        });
      }
      if (node.type === 'macro.call') {
        if (node.macroGraphId) {
          const target = doc.graphs.find((g) => g.id === node.macroGraphId && g.kind === 'macro');
          if (!target) {
            diagnostics.push({
              severity: 'error',
              code: 'MISSING_MACRO_GRAPH',
              message: `调用的本地宏子图 "${node.macroGraphId}" 不存在`,
              graphId: graph.id,
              nodeId: node.id,
            });
          }
        } else if (node.macroSource) {
          if (resolveExternal && !resolveExternal(node.macroSource)) {
            diagnostics.push({
              severity: 'error',
              code: 'MISSING_EXTERNAL_MACRO',
              message: `调用的外部宏蓝图 "${node.macroSource}" 不存在`,
              graphId: graph.id,
              nodeId: node.id,
            });
          }
        } else {
          diagnostics.push({
            severity: 'error',
            code: 'UNBOUND_MACRO_CALL',
            message: '调用宏节点尚未绑定子图或外部宏文件',
            graphId: graph.id,
            nodeId: node.id,
          });
        }
      }
      pinCache.set(node.id, resolveBlueprintNodePins(node, doc, graph, resolveExternal));
    }

    const incomingDataCount = new Map<string, number>();
    const outgoingExecCount = new Map<string, number>();
    const pureAdj = new Map<string, string[]>();

    for (const link of graph.links) {
      const fromNode = nodeMap.get(link.fromNodeId);
      const toNode = nodeMap.get(link.toNodeId);
      if (!fromNode || !toNode) {
        diagnostics.push({
          severity: 'error',
          code: 'DANGLING_LINK',
          message: `连线 "${link.id}" 引用了不存在的节点`,
          graphId: graph.id,
          linkId: link.id,
        });
        continue;
      }
      if (fromNode.id === toNode.id) {
        diagnostics.push({
          severity: 'error',
          code: 'SELF_LINK',
          message: `节点 "${fromNode.id}" 不能直接连向自身`,
          graphId: graph.id,
          nodeId: fromNode.id,
          linkId: link.id,
        });
        continue;
      }
      const fromPins = pinCache.get(fromNode.id)!;
      const toPins = pinCache.get(toNode.id)!;
      const outPin = fromPins.outputs.find((p) => p.name === link.fromPin);
      const inPin = toPins.inputs.find((p) => p.name === link.toPin);
      if (!outPin) {
        diagnostics.push({
          severity: 'error',
          code: 'MISSING_OUTPUT_PIN',
          message: `节点 "${fromPins.title}" 不存在输出引脚 "${link.fromPin}"`,
          graphId: graph.id,
          nodeId: fromNode.id,
          linkId: link.id,
        });
        continue;
      }
      if (!inPin) {
        diagnostics.push({
          severity: 'error',
          code: 'MISSING_INPUT_PIN',
          message: `节点 "${toPins.title}" 不存在输入引脚 "${link.toPin}"`,
          graphId: graph.id,
          nodeId: toNode.id,
          linkId: link.id,
        });
        continue;
      }
      if (!arePinsCompatible(outPin, inPin)) {
        diagnostics.push({
          severity: 'error',
          code: 'INCOMPATIBLE_PINS',
          message: `引脚类型不兼容：${outPin.type}${outPin.isArray ? '[]' : ''} 无法连接到 ${inPin.type}${inPin.isArray ? '[]' : ''}`,
          graphId: graph.id,
          linkId: link.id,
        });
        continue;
      }

      if (inPin.type !== 'exec') {
        const key = `${toNode.id}:${inPin.name}`;
        const count = (incomingDataCount.get(key) ?? 0) + 1;
        incomingDataCount.set(key, count);
        if (count > 1) {
          diagnostics.push({
            severity: 'error',
            code: 'DUPLICATE_DATA_INPUT',
            message: `数据输入引脚 "${toPins.title}.${inPin.label || inPin.name}" 只能连接一条输入线`,
            graphId: graph.id,
            nodeId: toNode.id,
            linkId: link.id,
          });
        }
        if (fromPins.headerTone === 'pure' && toPins.headerTone === 'pure') {
          const list = pureAdj.get(fromNode.id) ?? [];
          list.push(toNode.id);
          pureAdj.set(fromNode.id, list);
        }
      } else {
        const key = `${fromNode.id}:${outPin.name}`;
        const count = (outgoingExecCount.get(key) ?? 0) + 1;
        outgoingExecCount.set(key, count);
        if (count > 1) {
          diagnostics.push({
            severity: 'error',
            code: 'MULTIPLE_EXEC_FANOUT',
            message: `执行输出引脚 "${fromPins.title}.${outPin.label || outPin.name}" 不能分叉多条执行线（请使用 Sequence 节点）`,
            graphId: graph.id,
            nodeId: fromNode.id,
            linkId: link.id,
          });
        }
      }
    }

    // Detect pure-dataflow cycles
    const state = new Map<string, 0 | 1 | 2>();
    const visitPure = (id: string): boolean => {
      const s = state.get(id) ?? 0;
      if (s === 1) return true;
      if (s === 2) return false;
      state.set(id, 1);
      for (const next of pureAdj.get(id) ?? []) {
        if (visitPure(next)) return true;
      }
      state.set(id, 2);
      return false;
    };
    for (const id of pureAdj.keys()) {
      if ((state.get(id) ?? 0) === 0 && visitPure(id)) {
        diagnostics.push({
          severity: 'error',
          code: 'PURE_DATA_CYCLE',
          message: `图 "${graph.name}" 中存在纯数据节点环路依赖`,
          graphId: graph.id,
          nodeId: id,
        });
        break;
      }
    }
  }

  // Detect local macro call recursion cycles
  const macroGraphs = new Map(doc.graphs.filter((g) => g.kind === 'macro').map((g) => [g.id, g]));
  const macroState = new Map<string, 0 | 1 | 2>();
  const visitMacro = (gid: string): boolean => {
    const s = macroState.get(gid) ?? 0;
    if (s === 1) return true;
    if (s === 2) return false;
    macroState.set(gid, 1);
    const g = macroGraphs.get(gid);
    for (const n of g?.nodes ?? []) {
      if (n.type === 'macro.call' && n.macroGraphId && visitMacro(n.macroGraphId)) return true;
    }
    macroState.set(gid, 2);
    return false;
  };
  for (const gid of macroGraphs.keys()) {
    if ((macroState.get(gid) ?? 0) === 0 && visitMacro(gid)) {
      diagnostics.push({
        severity: 'error',
        code: 'MACRO_RECURSION',
        message: '本地宏子图存在递归调用环路',
        graphId: gid,
      });
      break;
    }
  }

  const totalNodes = doc.graphs.reduce((s, g) => s + g.nodes.length, 0);
  const totalLinks = doc.graphs.reduce((s, g) => s + g.links.length, 0);

  return {
    ok: diagnostics.every((d) => d.severity !== 'error'),
    diagnostics,
    dependencies: blueprintExternalDependencies(doc),
    stats: {
      graphCount: doc.graphs.length,
      nodeCount: totalNodes,
      linkCount: totalLinks,
      variableCount: doc.variables.length,
      publicVariableCount: doc.variables.filter((v) => v.instanceEditable).length,
    },
  };
}

export interface CollapseMacroResult {
  document: BlueprintDocument;
  macroGraphId: string;
  callNodeId: string;
}

/**
 * Collapses a selected subset of nodes in `graphId` into a reusable local UE Macro subgraph,
 * automatically wiring boundary `exec` and `data` wires through `macro.entry` and `macro.exit`.
 */
export function collapseNodesToMacro(
  doc: BlueprintDocument,
  graphId: string,
  selectedIds: string[],
  macroName = '封装宏 (Macro)',
): CollapseMacroResult {
  const parentGraph = doc.graphs.find((g) => g.id === graphId);
  if (!parentGraph) throw new Error(`找不到图 "${graphId}"`);

  const collapsibleSet = new Set(
    selectedIds.filter((id) => {
      const node = parentGraph.nodes.find((n) => n.id === id);
      return (
        node &&
        !node.type.startsWith('event.') &&
        node.type !== 'macro.entry' &&
        node.type !== 'macro.exit'
      );
    }),
  );
  if (collapsibleSet.size === 0) {
    throw new Error('请至少选择一个非入口事件节点来折叠为宏');
  }

  const selectedNodes = parentGraph.nodes.filter((n) => collapsibleSet.has(n.id));
  const pinMap = new Map(
    parentGraph.nodes.map((n) => [n.id, resolveBlueprintNodePins(n, doc, parentGraph)]),
  );

  const internalLinks: BlueprintLink[] = [];
  const incomingLinks: BlueprintLink[] = [];
  const outgoingLinks: BlueprintLink[] = [];
  const untouchedLinks: BlueprintLink[] = [];

  for (const link of parentGraph.links) {
    const fromIn = collapsibleSet.has(link.fromNodeId);
    const toIn = collapsibleSet.has(link.toNodeId);
    if (fromIn && toIn) internalLinks.push(link);
    else if (!fromIn && toIn) incomingLinks.push(link);
    else if (fromIn && !toIn) outgoingLinks.push(link);
    else untouchedLinks.push(link);
  }

  const macroInputs: BlueprintPinSpec[] = [];
  const macroOutputs: BlueprintPinSpec[] = [];
  const inTunnelByTarget = new Map<string, string>();
  const outTunnelBySource = new Map<string, string>();

  let pinCounter = 0;
  for (const link of incomingLinks) {
    const targetKey = `${link.toNodeId}:${link.toPin}`;
    if (!inTunnelByTarget.has(targetKey)) {
      const targetPins = pinMap.get(link.toNodeId);
      const spec = targetPins?.inputs.find((p) => p.name === link.toPin);
      const tunnelName = spec?.type === 'exec' ? `execIn${pinCounter++}` : `in${pinCounter++}`;
      macroInputs.push({
        name: tunnelName,
        label: spec?.label || (spec?.type === 'exec' ? 'Exec' : link.toPin),
        type: spec?.type ?? 'any',
        isArray: spec?.isArray,
      });
      inTunnelByTarget.set(targetKey, tunnelName);
    }
  }

  for (const link of outgoingLinks) {
    const sourceKey = `${link.fromNodeId}:${link.fromPin}`;
    if (!outTunnelBySource.has(sourceKey)) {
      const sourcePins = pinMap.get(link.fromNodeId);
      const spec = sourcePins?.outputs.find((p) => p.name === link.fromPin);
      const tunnelName = spec?.type === 'exec' ? `execOut${pinCounter++}` : `out${pinCounter++}`;
      macroOutputs.push({
        name: tunnelName,
        label: spec?.label || (spec?.type === 'exec' ? 'Then' : link.fromPin),
        type: spec?.type ?? 'any',
        isArray: spec?.isArray,
      });
      outTunnelBySource.set(sourceKey, tunnelName);
    }
  }

  // Sort exec pins before data pins for authentic UE appearance
  const sortExecFirst = (a: BlueprintPinSpec, b: BlueprintPinSpec) =>
    (a.type === 'exec' ? 0 : 1) - (b.type === 'exec' ? 0 : 1);
  macroInputs.sort(sortExecFirst);
  macroOutputs.sort(sortExecFirst);

  const minX = Math.min(...selectedNodes.map((n) => n.x));
  const maxX = Math.max(...selectedNodes.map((n) => n.x));
  const avgY = Math.round(selectedNodes.reduce((s, n) => s + n.y, 0) / selectedNodes.length);

  const suffix = String(doc.graphs.length + 1);
  const macroGraphId = `macro-${suffix}`;
  const callNodeId = `call-${macroGraphId}`;
  const entryId = `${macroGraphId}-entry`;
  const exitId = `${macroGraphId}-exit`;

  const movedNodes: BlueprintNode[] = selectedNodes.map((n) => ({
    ...structuredClone(n),
    x: n.x - minX + 340,
    y: n.y - avgY + 220,
  }));

  const macroLinks: BlueprintLink[] = [...structuredClone(internalLinks)];
  let linkIdx = 0;
  for (const [targetKey, tunnelPin] of inTunnelByTarget.entries()) {
    const [toNodeId, toPin] = targetKey.split(':');
    macroLinks.push({
      id: `ml-in-${++linkIdx}`,
      fromNodeId: entryId,
      fromPin: tunnelPin,
      toNodeId,
      toPin,
    });
  }
  for (const [sourceKey, tunnelPin] of outTunnelBySource.entries()) {
    const [fromNodeId, fromPin] = sourceKey.split(':');
    macroLinks.push({
      id: `ml-out-${++linkIdx}`,
      fromNodeId,
      fromPin,
      toNodeId: exitId,
      toPin: tunnelPin,
    });
  }

  const macroGraph: BlueprintGraph = {
    id: macroGraphId,
    name: macroName,
    kind: 'macro',
    inputs: macroInputs,
    outputs: macroOutputs,
    viewport: { x: 40, y: 40, zoom: 0.9 },
    comments: [],
    nodes: [
      { id: entryId, type: 'macro.entry', x: 60, y: 200, pinDefaults: {} },
      ...movedNodes,
      { id: exitId, type: 'macro.exit', x: maxX - minX + 680, y: 200, pinDefaults: {} },
    ],
    links: macroLinks,
  };

  const callNode: BlueprintNode = {
    id: callNodeId,
    type: 'macro.call',
    title: macroName,
    macroGraphId,
    x: Math.round((minX + maxX) / 2),
    y: avgY,
    pinDefaults: {},
  };

  const rewiredLinks: BlueprintLink[] = [...untouchedLinks];
  const seenParentLinks = new Set<string>();
  for (const link of incomingLinks) {
    const tunnelPin = inTunnelByTarget.get(`${link.toNodeId}:${link.toPin}`)!;
    const dedupe = `${link.fromNodeId}:${link.fromPin}->${callNodeId}:${tunnelPin}`;
    if (seenParentLinks.has(dedupe)) continue;
    seenParentLinks.add(dedupe);
    rewiredLinks.push({
      id: link.id,
      fromNodeId: link.fromNodeId,
      fromPin: link.fromPin,
      toNodeId: callNodeId,
      toPin: tunnelPin,
    });
  }
  for (const link of outgoingLinks) {
    const tunnelPin = outTunnelBySource.get(`${link.fromNodeId}:${link.fromPin}`)!;
    const dedupe = `${callNodeId}:${tunnelPin}->${link.toNodeId}:${link.toPin}`;
    if (seenParentLinks.has(dedupe)) continue;
    seenParentLinks.add(dedupe);
    rewiredLinks.push({
      id: link.id,
      fromNodeId: callNodeId,
      fromPin: tunnelPin,
      toNodeId: link.toNodeId,
      toPin: link.toPin,
    });
  }

  const updatedParent: BlueprintGraph = {
    ...parentGraph,
    nodes: [...parentGraph.nodes.filter((n) => !collapsibleSet.has(n.id)), callNode],
    links: rewiredLinks,
  };

  return {
    document: {
      ...doc,
      graphs: [...doc.graphs.map((g) => (g.id === graphId ? updatedParent : g)), macroGraph],
    },
    macroGraphId,
    callNodeId,
  };
}

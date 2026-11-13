import { describe, expect, it } from 'vitest';
import {
  BLUEPRINT_NODE_CATALOG,
  blueprintDocumentSchema,
  blueprintExternalDependencies,
  blueprintParameters,
  collapseNodesToMacro,
  compileBlueprint,
  createStarterTimelineBlueprint,
  searchBlueprintNodes,
} from '../src/core/blueprint/index.js';

describe('UE Timeline Blueprint Core — Schema, Catalog, Context Search & Macro Collapse', () => {
  it('exposes deterministic v1 nodes with zero generative model/HTTP nodes and maps public variables', () => {
    const types = BLUEPRINT_NODE_CATALOG.map((n) => n.type);
    expect(types).toContain('event.buildTimeline');
    expect(types).toContain('timeline.sceneSegment');
    expect(types).toContain('timeline.splitSegment');
    expect(types).toContain('motion.applyPreset');
    expect(types).toContain('motion.springCurve');
    expect(types).toContain('motion.textReveal');
    expect(types).toContain('motion.cameraMove');
    expect(types).toContain('fx.transition');
    expect(types).toContain('fx.visualFilter');
    expect(types).toContain('fx.attachCaptions');
    expect(types).toContain('ai.requirement');
    expect(types.some((t) => t.startsWith('gen.') || t.startsWith('net.'))).toBe(false);

    const bp = createStarterTimelineBlueprint('bp-ep1', '第一期时间线蓝图', ['intro']);
    bp.variables.push({
      id: 'v-private',
      name: 'internalSeed',
      label: '内部计数',
      type: 'int',
      isArray: false,
      defaultValue: 42,
      instanceEditable: false,
    });

    const params = blueprintParameters(bp);
    expect(Object.keys(params)).toEqual([
      'episodeTitle',
      'coreAiPrompt',
      'captionScript',
      'accentColor',
    ]);
    expect(params).not.toHaveProperty('internalSeed');
    expect(params.coreAiPrompt.type).toBe('string');
    expect(params.accentColor.type).toBe('color');
  });

  it('filters context-sensitive search by scope, fuzzy query, and dragged pin compatibility', () => {
    const bp = createStarterTimelineBlueprint();

    // Dragging a `clip` output pin onto empty space surfaces AI requirement, motion, split, FX & transition nodes
    const fromClip = searchBlueprintNodes({
      scope: 'timeline',
      doc: bp,
      fromPin: { direction: 'output', type: 'clip' },
    });
    const clipKeys = fromClip.map((c) => c.nodeType);
    expect(clipKeys).toContain('ai.requirement');
    expect(clipKeys).toContain('timeline.splitSegment');
    expect(clipKeys).toContain('motion.applyPreset');
    expect(clipKeys).toContain('motion.cameraMove');
    expect(clipKeys).toContain('fx.transition');
    expect(clipKeys).not.toContain('math.op');

    const aiHit = fromClip.find((c) => c.nodeType === 'ai.requirement');
    expect(aiHit?.autoConnectPin).toBe('inputClip');

    // Dragging a `string[]` output pin surfaces ForEachLoop and AttachCaptions
    const fromStringArray = searchBlueprintNodes({
      scope: 'timeline',
      doc: bp,
      fromPin: { direction: 'output', type: 'string', isArray: true },
    });
    const arrKeys = fromStringArray.map((c) => c.nodeType);
    expect(arrKeys).toContain('flow.forEach');
    expect(arrKeys).toContain('fx.attachCaptions');
    expect(fromStringArray.find((c) => c.nodeType === 'fx.attachCaptions')?.autoConnectPin).toBe(
      'lines',
    );
  });

  it('compiles valid Timeline Blueprints and catches UE graph errors and cycles', () => {
    const starter = createStarterTimelineBlueprint('bp-ok', '标准编排', ['intro']);
    const okRes = compileBlueprint(starter);
    expect(okRes.ok).toBe(true);
    expect(okRes.diagnostics).toEqual([]);

    const broken = createStarterTimelineBlueprint('bp-broken', '错误检测');
    broken.graphs[0].nodes.push(
      {
        id: 'n-bad-var',
        type: 'var.get',
        variableName: 'missingVar',
        x: 100,
        y: 850,
        pinDefaults: {},
      },
      { id: 'n-math-a', type: 'math.op', x: 300, y: 850, pinDefaults: { op: 'add', a: 1, b: 2 } },
      { id: 'n-math-b', type: 'math.op', x: 520, y: 850, pinDefaults: { op: 'mul', a: 1, b: 2 } },
    );
    broken.graphs[0].links.push(
      {
        id: 'bad-exec-fanout',
        fromNodeId: 'n-start',
        fromPin: 'then',
        toNodeId: 'n-seg1',
        toPin: 'exec',
      },
      {
        id: 'bad-dup-data',
        fromNodeId: 'n-get-accent',
        fromPin: 'value',
        toNodeId: 'n-ai-req',
        toPin: 'requirement',
      },
      {
        id: 'bad-incompat',
        fromNodeId: 'n-seg1',
        fromPin: 'clip',
        toNodeId: 'n-math-a',
        toPin: 'a',
      },
      {
        id: 'cycle-1',
        fromNodeId: 'n-math-a',
        fromPin: 'result',
        toNodeId: 'n-math-b',
        toPin: 'a',
      },
      {
        id: 'cycle-2',
        fromNodeId: 'n-math-b',
        fromPin: 'result',
        toNodeId: 'n-math-a',
        toPin: 'b',
      },
    );

    const res = compileBlueprint(broken);
    expect(res.ok).toBe(false);
    const codes = res.diagnostics.map((d) => d.code);
    expect(codes).toContain('MISSING_VARIABLE');
    expect(codes).toContain('MULTIPLE_EXEC_FANOUT');
    expect(codes).toContain('DUPLICATE_DATA_INPUT');
    expect(codes).toContain('INCOMPATIBLE_PINS');
    expect(codes).toContain('PURE_DATA_CYCLE');
  });

  it('collapses mid-chain AI & motion nodes into a local Macro subgraph and tracks external dependencies', () => {
    const base = blueprintDocumentSchema.parse(
      createStarterTimelineBlueprint('bp-macro', '宏折叠测试', ['intro']),
    );
    const aiNode = base.graphs[0].nodes.find((n) => n.id === 'n-ai-req')!;
    aiNode.aiTask = {
      status: 'done',
      deliverable: 'tsx-component',
      boundComponentPath: 'components/AiHudOverlay.tsx',
    };
    base.graphs[0].nodes.push({
      id: 'n-overlay',
      type: 'timeline.overlayLayer',
      x: 900,
      y: 300,
      pinDefaults: { componentPath: 'components/LowerThird.tsx' },
    });

    expect(blueprintExternalDependencies(base)).toEqual([
      'components/AiHudOverlay.tsx',
      'components/LowerThird.tsx',
    ]);

    const collapsed = collapseNodesToMacro(
      base,
      'event-graph',
      ['n-ai-req', 'n-cam'],
      '中段 AI 要求与推镜宏',
    );
    expect(collapsed.document.graphs).toHaveLength(2);
    const macroGraph = collapsed.document.graphs[1];
    expect(macroGraph.kind).toBe('macro');
    expect(macroGraph.inputs[0].type).toBe('exec');
    expect(macroGraph.outputs[0].type).toBe('exec');

    const compiled = compileBlueprint(collapsed.document);
    expect(compiled.ok).toBe(true);
    expect(compiled.diagnostics).toEqual([]);
  });
});

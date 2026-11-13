import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  blueprintDocumentSchema,
  blueprintParameters,
  collapseNodesToMacro,
  compileBlueprint,
  createStarterComponentBlueprint,
  createStarterFilmBlueprint,
  evaluateComponentBlueprint,
  searchBlueprintNodes,
  type BlueprintDocument,
} from '../src/core/blueprint/index.js';
import { ComponentHost } from '../src/core/components.js';
import {
  newNode,
  projectSchema,
  sceneSchema,
  sequenceSchema,
  type Snapshot,
} from '../src/core/model.js';
import { Renderer } from '../src/core/renderer.js';

describe('UE Blueprint Core — Schema, Context Search, Macro Collapse & Component VM', () => {
  it('maps only eye-enabled (instanceEditable) variables to Vmotion component parameters', () => {
    const bp = createStarterComponentBlueprint();
    bp.variables.push({
      id: 'v-internal',
      name: 'internalCounter',
      label: '内部计数',
      type: 'int',
      isArray: false,
      defaultValue: 7,
      instanceEditable: false,
    });

    const params = blueprintParameters(bp);
    expect(Object.keys(params)).toEqual(['headline', 'badgeTag', 'accentColor']);
    expect(params).not.toHaveProperty('internalCounter');
    expect(params.headline.type).toBe('string');
    expect(params.accentColor.type).toBe('color');
  });

  it('filters context-sensitive search by scope, fuzzy query, and dragged pin compatibility', () => {
    const filmBp = createStarterFilmBlueprint();

    // Dragging an array<string> output pin onto empty space in a Film Blueprint
    const fromArrayCandidates = searchBlueprintNodes({
      scope: 'film',
      doc: filmBp,
      fromPin: { direction: 'output', type: 'string', isArray: true },
    });
    const keys = fromArrayCandidates.map((c) => c.nodeType);
    expect(keys).toContain('flow.forEach');
    expect(keys).toContain('arr.get');
    expect(keys).toContain('arr.length');
    expect(keys).not.toContain('time.ease');
    expect(keys).not.toContain('layer.addRect'); // component-only scope

    const forEachHit = fromArrayCandidates.find((c) => c.nodeType === 'flow.forEach');
    expect(forEachHit?.autoConnectPin).toBe('array');

    // Dragging an exec output pin onto empty space in a Component Blueprint
    const compBp = createStarterComponentBlueprint();
    const fromExecCandidates = searchBlueprintNodes({
      scope: 'component',
      doc: compBp,
      query: 'rect',
      fromPin: { direction: 'output', type: 'exec' },
    });
    expect(fromExecCandidates.length).toBeGreaterThan(0);
    expect(fromExecCandidates[0].nodeType).toBe('layer.addRect');
    expect(fromExecCandidates[0].autoConnectPin).toBe('exec');
  });

  it('compiles valid Film & Component Blueprints and catches UE graph errors', () => {
    const filmCompile = compileBlueprint(createStarterFilmBlueprint());
    expect(filmCompile.ok).toBe(true);
    expect(filmCompile.diagnostics).toEqual([]);

    const compCompile = compileBlueprint(createStarterComponentBlueprint());
    expect(compCompile.ok).toBe(true);

    // Introduce duplicate data input + exec fan-out + missing variable
    const broken = createStarterComponentBlueprint();
    broken.graphs[0].nodes.push({
      id: 'n-bad-var',
      type: 'var.get',
      variableName: 'nonExistentVar',
      x: 100,
      y: 500,
      pinDefaults: {},
    });
    broken.graphs[0].links.push(
      { id: 'bad-exec-fanout', fromNodeId: 'n-event', fromPin: 'then', toNodeId: 'n-text', toPin: 'exec' },
      { id: 'bad-dup-data', fromNodeId: 'n-get-accent', fromPin: 'value', toNodeId: 'n-text', toPin: 'text' },
    );

    const res = compileBlueprint(broken);
    expect(res.ok).toBe(false);
    const codes = res.diagnostics.map((d) => d.code);
    expect(codes).toContain('MISSING_VARIABLE');
    expect(codes).toContain('MULTIPLE_EXEC_FANOUT');
    expect(codes).toContain('DUPLICATE_DATA_INPUT');
  });

  it('collapses selected nodes into a local Macro subgraph with tunnel pins and executes identically', () => {
    const base = createStarterComponentBlueprint();
    const ctxAtMid = { frame: 30, seconds: 1, fps: 30, width: 1920, height: 1080, durationFrames: 60 };
    const beforeLayers = evaluateComponentBlueprint(base, ctxAtMid, {
      headline: '宏折叠前后一致性验证',
      accentColor: '#22c55e',
    });

    const collapsed = collapseNodesToMacro(
      base,
      'event-graph',
      ['n-ease', 'n-rect'],
      '底板入场宏 (Card Intro Macro)',
    );
    const compiled = compileBlueprint(collapsed.document);
    expect(compiled.ok).toBe(true);
    expect(collapsed.document.graphs).toHaveLength(2);
    expect(collapsed.document.graphs[1].kind).toBe('macro');

    const afterLayers = evaluateComponentBlueprint(collapsed.document, ctxAtMid, {
      headline: '宏折叠前后一致性验证',
      accentColor: '#22c55e',
    });
    expect(afterLayers).toEqual(beforeLayers);
  });

  it('evaluates ForLoop + Branch + Sequence + Set Variable deterministically on random frame seeks', () => {
    const loopDoc: BlueprintDocument = blueprintDocumentSchema.parse({
      kind: 'blueprint',
      version: 1,
      id: 'bp-bars',
      name: 'Equalizer Bars Blueprint',
      scope: 'component',
      variables: [
        {
          id: 'v1',
          name: 'barCount',
          type: 'int',
          isArray: false,
          defaultValue: 4,
          instanceEditable: true,
        },
        {
          id: 'v2',
          name: 'accX',
          type: 'float',
          isArray: false,
          defaultValue: 100,
          instanceEditable: false,
        },
      ],
      instanceValues: {},
      lockedAssetIds: [],
      graphs: [
        {
          id: 'main',
          name: 'EventGraph',
          kind: 'eventGraph',
          inputs: [],
          outputs: [],
          comments: [],
          nodes: [
            { id: 'ev', type: 'event.construct', x: 0, y: 0, pinDefaults: {} },
            { id: 'getCount', type: 'var.get', variableName: 'barCount', x: 0, y: 200, pinDefaults: {} },
            {
              id: 'sub1',
              type: 'math.arithmetic',
              x: 200,
              y: 200,
              pinDefaults: { op: 'sub', a: 4, b: 1 },
            },
            {
              id: 'loop',
              type: 'flow.forLoop',
              x: 360,
              y: 0,
              pinDefaults: { firstIndex: 0, lastIndex: 3 },
            },
            { id: 'getX', type: 'var.get', variableName: 'accX', x: 560, y: 240, pinDefaults: {} },
            {
              id: 'wave',
              type: 'math.trig',
              x: 560,
              y: 360,
              pinDefaults: { mode: 'sin', phase: 0, frequency: 1, amplitude: 40, offset: 120 },
            },
            {
              id: 'rect',
              type: 'layer.addRect',
              x: 820,
              y: 0,
              pinDefaults: {
                id: 'bar',
                x: 100,
                y: 400,
                width: 48,
                height: 120,
                fill: '#38bdf8',
                radius: 8,
                opacity: 1,
                stroke: '',
                strokeWidth: 0,
              },
            },
            {
              id: 'nextX',
              type: 'math.arithmetic',
              x: 820,
              y: 320,
              pinDefaults: { op: 'add', a: 0, b: 72 },
            },
            { id: 'setX', type: 'var.set', variableName: 'accX', x: 1080, y: 0, pinDefaults: {} },
          ],
          links: [
            { id: 'l1', fromNodeId: 'ev', fromPin: 'then', toNodeId: 'loop', toPin: 'exec' },
            { id: 'l2', fromNodeId: 'getCount', fromPin: 'value', toNodeId: 'sub1', toPin: 'a' },
            { id: 'l3', fromNodeId: 'sub1', fromPin: 'result', toNodeId: 'loop', toPin: 'lastIndex' },
            { id: 'l4', fromNodeId: 'loop', fromPin: 'loopBody', toNodeId: 'rect', toPin: 'exec' },
            { id: 'l5', fromNodeId: 'getX', fromPin: 'value', toNodeId: 'rect', toPin: 'x' },
            { id: 'l6', fromNodeId: 'ev', fromPin: 'time', toNodeId: 'wave', toPin: 'phase' },
            { id: 'l7', fromNodeId: 'wave', fromPin: 'result', toNodeId: 'rect', toPin: 'height' },
            { id: 'l8', fromNodeId: 'rect', fromPin: 'then', toNodeId: 'setX', toPin: 'exec' },
            { id: 'l9', fromNodeId: 'getX', fromPin: 'value', toNodeId: 'nextX', toPin: 'a' },
            { id: 'l10', fromNodeId: 'nextX', fromPin: 'result', toNodeId: 'setX', toPin: 'value' },
          ],
        },
      ],
    });

    const f15a = evaluateComponentBlueprint(
      loopDoc,
      { frame: 15, seconds: 0.5, fps: 30, width: 1920, height: 1080, durationFrames: 90 },
      { barCount: 5 },
    );
    const f45 = evaluateComponentBlueprint(
      loopDoc,
      { frame: 45, seconds: 1.5, fps: 30, width: 1920, height: 1080, durationFrames: 90 },
      { barCount: 5 },
    );
    // Seek backward to frame 15 — must match f15a bit-for-bit!
    const f15b = evaluateComponentBlueprint(
      loopDoc,
      { frame: 15, seconds: 0.5, fps: 30, width: 1920, height: 1080, durationFrames: 90 },
      { barCount: 5 },
    );

    expect(f15a).toHaveLength(5);
    expect(f15a.map((l) => l.x)).toEqual([100, 172, 244, 316, 388]);
    expect(f15b).toEqual(f15a);
    expect(f45[0].height).not.toBe(f15a[0].height);
  });

  it('renders a .bp.json Component Blueprint inside ComponentHost and Renderer without spawning workers', async () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'vmotion-bp-comp-'));
    try {
      const bpPath = 'components/blueprints/lower-third.bp.json';
      const bpDoc = createStarterComponentBlueprint('bp-lt', '栏目包装条蓝图');
      const scene = sceneSchema.parse({
        id: 'scene-main',
        name: 'Main Scene',
        duration: 90,
        background: '#0b1020',
        nodes: [
          newNode({
            id: 'bp-instance-1',
            name: '蓝图包装实例',
            type: 'component',
            component: bpPath,
            width: 1920,
            height: 1080,
            params: {
              headline: '第一期：纯蓝图组件直接上屏渲染',
              accentColor: '#f59e0b',
            },
          }),
        ],
      });
      const sequence = sequenceSchema.parse({
        id: 'seq-main',
        name: 'Main Sequence',
        duration: 90,
        tracks: [
          {
            id: 'track-v1',
            name: 'V1',
            type: 'video',
            clips: [{ id: 'clip-1', sceneId: 'scene-main', start: 0, duration: 90 }],
          },
        ],
      });
      const project = projectSchema.parse({
        formatVersion: 1,
        id: 'proj-bp-test',
        name: 'BP Component Host Test',
        width: 1920,
        height: 1080,
        fps: { num: 30, den: 1 },
        scenes: ['scenes/main.scene.json'],
        sequences: ['sequences/main.sequence.json'],
        activeSequence: 'seq-main',
        assets: [],
      });
      const snapshot: Snapshot = {
        revision: 'rev-test-1',
        project,
        scenes: [scene],
        sequences: [sequence],
        files: {
          'project.vmotion.json': JSON.stringify(project),
          'scenes/main.scene.json': JSON.stringify(scene),
          'sequences/main.sequence.json': JSON.stringify(sequence),
          [bpPath]: JSON.stringify(bpDoc, null, 2),
        },
      };

      const host = new ComponentHost(dir);
      const desc = await host.describe(snapshot, bpPath);
      expect(desc.name).toBe('栏目包装条蓝图');
      expect(Object.keys(desc.parameters)).toEqual(['headline', 'badgeTag', 'accentColor']);
      expect(host.stats.compiles).toBe(0); // Zero worker/esbuild compiles!

      const renderer = new Renderer(dir);
      try {
        const frame0a = await renderer.render(snapshot, 0, {
          sceneId: snapshot.scenes[0].id,
          width: 480,
          height: 270,
        });
        const frame60 = await renderer.render(snapshot, 60, {
          sceneId: snapshot.scenes[0].id,
          width: 480,
          height: 270,
        });
        const frame0b = await renderer.render(snapshot, 0, {
          sceneId: snapshot.scenes[0].id,
          width: 480,
          height: 270,
        });
        expect(frame0a.width).toBe(480);
        expect(frame0a.height).toBe(270);
        expect(frame0a.toBuffer('image/png').equals(frame0b.toBuffer('image/png'))).toBe(true);
        expect(frame0a.toBuffer('image/png').equals(frame60.toBuffer('image/png'))).toBe(false);
      } finally {
        await renderer.close();
        await host.close();
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

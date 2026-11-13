import { describe, expect, it } from 'vitest';
import {
  collapseNodesToMacro,
  createStarterComponentBlueprint,
  createStarterFilmBlueprint,
} from '../src/core/blueprint/index.js';
import {
  bezierWirePath,
  buildBlueprintContextActions,
  commentToneVar,
  fallbackPinWorldPos,
  headerToneClass,
  pinColorVar,
  pinTypeLabel,
} from '../src/editor/blueprint/ui-model.js';

describe('UE Blueprint Editor UI Model & Context-Sensitive Action Search', () => {
  it('maps UE pin colors, header tones, comment tones, and Bezier wire splines deterministically', () => {
    expect(pinColorVar('exec')).toBe('var(--vm-bp-pin-exec)');
    expect(pinColorVar('string')).toBe('var(--vm-bp-pin-string)');
    expect(commentToneVar('emerald')).toBe('var(--vm-bp-cmt-emerald)');
    expect(commentToneVar('unknown')).toBe('var(--vm-bp-cmt-slate)');
    expect(headerToneClass('event')).toBe('bp-hdr-event');
    expect(pinTypeLabel('string', true)).toContain('数组');

    const forward = bezierWirePath(100, 120, 420, 200);
    expect(forward.startsWith('M 100.0 120.0 C ')).toBe(true);
    const backward = bezierWirePath(500, 200, 120, 260);
    expect(backward.startsWith('M 500.0 200.0 C ')).toBe(true);
  });

  it('computes fallback pin world coordinates and filters context-sensitive actions by dragged pin type', () => {
    const compDoc = createStarterComponentBlueprint('lower-third', '栏目角标组件');
    const filmDoc = createStarterFilmBlueprint('episode-master', '系列成片母版');
    const snapshotFiles: Record<string, string> = {
      'components/blueprints/lower-third.bp.json': JSON.stringify(compDoc),
      'components/blueprints/episode-master.bp.json': JSON.stringify(filmDoc),
    };
    const graph = filmDoc.graphs[0];
    const entryNode = graph.nodes.find((n) => n.type === 'event.buildFilm')!;
    const outPos = fallbackPinWorldPos(entryNode, filmDoc, 'out', 'then');
    expect(outPos.x).toBeGreaterThan(entryNode.x);
    expect(outPos.y).toBeGreaterThan(entryNode.y);

    // Dragging out of an exec pin: includes flow/action/async/Set nodes, excludes pure green math/Get nodes
    const fromExec = buildBlueprintContextActions(filmDoc, graph, snapshotFiles, {
      contextSensitive: true,
      fromPin: {
        nodeId: entryNode.id,
        pinName: 'then',
        direction: 'out',
        pinType: 'exec',
      },
    });
    expect(fromExec.some((a) => a.id === 'builtin:flow.branch')).toBe(true);
    expect(fromExec.some((a) => a.id === 'builtin:gen.image')).toBe(true);
    expect(fromExec.some((a) => a.id === 'spawn-comp:components/blueprints/lower-third.bp.json')).toBe(true);
    expect(fromExec.every((a) => a.headerTone !== 'pure')).toBe(true);
    expect(fromExec.every((a) => typeof a.autoConnectPin === 'string')).toBe(true);

    // Dragging out of a string pin: includes string-accepting nodes with autoConnectPin, excludes exec-only Sequence
    const fromString = buildBlueprintContextActions(filmDoc, graph, snapshotFiles, {
      contextSensitive: true,
      fromPin: {
        nodeId: 'nd-loop',
        pinName: 'element',
        direction: 'out',
        pinType: 'string',
      },
    });
    const ttsAction = fromString.find((a) => a.id === 'builtin:gen.speech');
    expect(ttsAction?.autoConnectPin).toBe('text');
    expect(fromString.some((a) => a.id === 'builtin:flow.sequence')).toBe(false);

    // Unchecking contextSensitive surfaces all graph-eligible nodes even when incompatible
    const unfiltered = buildBlueprintContextActions(filmDoc, graph, snapshotFiles, {
      contextSensitive: false,
      fromPin: {
        nodeId: 'nd-loop',
        pinName: 'element',
        direction: 'out',
        pinType: 'string',
      },
    });
    expect(unfiltered.some((a) => a.id === 'builtin:flow.sequence')).toBe(true);
  });

  it('surfaces local Macro Call actions in EventGraph after collapsing nodes to a Macro', () => {
    const compDoc = createStarterComponentBlueprint('badge', '动态徽章');
    const mathNodes = compDoc.graphs[0].nodes.filter((n) => n.type === 'time.ease');
    expect(mathNodes.length).toBeGreaterThan(0);

    const collapsed = collapseNodesToMacro(
      compDoc,
      compDoc.graphs[0].id,
      mathNodes.map((n) => n.id),
      '入场缓动宏',
    );
    const eventGraph = collapsed.document.graphs.find((g) => g.id === compDoc.graphs[0].id)!;
    const actions = buildBlueprintContextActions(collapsed.document, eventGraph, {}, {
      query: '入场缓动宏',
    });
    expect(actions.some((a) => a.id === `macro:${collapsed.macroGraphId}`)).toBe(true);
  });
});

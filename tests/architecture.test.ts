import { describe, expect, it } from 'vitest';
import { readdir, readFile } from 'node:fs/promises';
import path from 'node:path';

async function collectTsFiles(root: string): Promise<string[]> {
  const result: string[] = [];
  for (const entry of await readdir(root, { withFileTypes: true })) {
    const file = path.join(root, entry.name);
    if (entry.isDirectory()) result.push(...(await collectTsFiles(file)));
    else if (file.endsWith('.ts') || file.endsWith('.tsx')) result.push(file);
  }
  return result.sort();
}

function extractRelativeSpecifiers(source: string): string[] {
  const stripped = source
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/(^|[^:])\/\/.*$/gm, '$1');
  const specs: string[] = [];
  const staticRe = /\b(?:import|export)\b[\s\S]*?\bfrom\s*['"](\.[^'"]+)['"]/g;
  const sideEffectOrDynamicRe = /\bimport\s*\(?\s*['"](\.[^'"]+)['"]\s*\)?/g;
  for (const match of stripped.matchAll(staticRe)) specs.push(match[1]);
  for (const match of stripped.matchAll(sideEffectOrDynamicRe)) specs.push(match[1]);
  return [...new Set(specs)];
}

interface ResolvedImport {
  fromRel: string;
  fromLayer: string;
  toRel: string;
  toLayer: string;
  raw: string;
}

async function collectSrcImports(): Promise<ResolvedImport[]> {
  const srcRoot = path.resolve('src');
  const allFiles = await collectTsFiles(srcRoot);
  const edges: ResolvedImport[] = [];
  for (const file of allFiles) {
    const fromRel = path.relative(srcRoot, file).replaceAll('\\', '/');
    const fromLayer = fromRel.split('/')[0];
    const text = await readFile(file, 'utf8');
    for (const raw of extractRelativeSpecifiers(text)) {
      const resolvedAbs = path.resolve(path.dirname(file), raw);
      const toRel = path
        .relative(srcRoot, resolvedAbs)
        .replaceAll('\\', '/')
        .replace(/\.(?:c|m)?js$/, '');
      const toLayer = toRel.split('/')[0];
      edges.push({ fromRel, fromLayer, toRel, toLayer, raw });
    }
  }
  return edges;
}

describe('Unidirectional layer boundaries (R1)', () => {
  it('keeps platform free of any upper-layer imports', async () => {
    const edges = await collectSrcImports();
    const violations = edges.filter(
      (e) => e.fromLayer === 'platform' && e.toLayer !== 'platform',
    );
    expect(violations).toEqual([]);
  });

  it('keeps core, sdk, and media independent from service, plugins, mcp, cli, desktop, and editor', async () => {
    const forbidden = new Set([
      'service',
      'plugins',
      'mcp',
      'cli',
      'desktop',
      'editor',
      'agent-editor',
    ]);
    const edges = await collectSrcImports();
    const violations = edges.filter(
      (e) =>
        (e.fromLayer === 'core' || e.fromLayer === 'sdk' || e.fromLayer === 'media') &&
        forbidden.has(e.toLayer),
    );
    expect(violations).toEqual([]);
  });

  it('keeps service independent from cli, desktop, editor, and non-host plugin imports', async () => {
    const forbidden = new Set(['cli', 'desktop', 'editor', 'agent-editor']);
    const allowedPluginImporters = new Set([
      'service/application.ts',
      'service/rpc-contract.ts',
    ]);
    const edges = await collectSrcImports();
    const upperViolations = edges.filter(
      (e) => e.fromLayer === 'service' && forbidden.has(e.toLayer),
    );
    expect(upperViolations).toEqual([]);

    const pluginViolations = edges.filter(
      (e) =>
        e.fromLayer === 'service' &&
        e.toLayer === 'plugins' &&
        !allowedPluginImporters.has(e.fromRel),
    );
    expect(pluginViolations).toEqual([]);
  });

  it('keeps plugins free of mcp/catalog, service/application, and UI/CLI layers', async () => {
    const forbiddenLayers = new Set(['cli', 'desktop', 'editor', 'agent-editor']);
    const edges = await collectSrcImports();
    const violations = edges.filter(
      (e) =>
        e.fromLayer === 'plugins' &&
        (forbiddenLayers.has(e.toLayer) ||
          e.toRel === 'mcp/catalog' ||
          e.toRel === 'service/application'),
    );
    expect(violations).toEqual([]);
  });

  it('breaks the mcp tool-definition/discovery <-> catalog cycle', async () => {
    const edges = await collectSrcImports();
    const violations = edges.filter(
      (e) =>
        (e.fromRel === 'mcp/tool-definition.ts' || e.fromRel === 'mcp/discovery.ts') &&
        e.toRel === 'mcp/catalog',
    );
    expect(violations).toEqual([]);
  });

  it('keeps editor and agent-editor isolated from backend host implementations and desktop/mcp/plugins', async () => {
    const forbiddenLayers = new Set(['plugins', 'mcp', 'cli', 'desktop']);
    const forbiddenTargets = new Set(['service/application', 'service/remote-host']);
    const edges = await collectSrcImports();
    const violations = edges.filter(
      (e) =>
        (e.fromLayer === 'editor' || e.fromLayer === 'agent-editor') &&
        (forbiddenLayers.has(e.toLayer) || forbiddenTargets.has(e.toRel)),
    );
    expect(violations).toEqual([]);
  });
});

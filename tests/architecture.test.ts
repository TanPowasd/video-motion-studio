import { describe, expect, it } from 'vitest';
import { existsSync } from 'node:fs';
import { readdir, readFile, stat } from 'node:fs/promises';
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

describe('Module size & facade invariants (R2 & R3)', () => {
  it('keeps split R2 facades/coordinators and domain submodules within line budgets', async () => {
    const srcRoot = path.resolve('src');
    const allFiles = await collectTsFiles(srcRoot);
    const lineCounts = new Map<string, number>();
    for (const file of allFiles) {
      const rel = path.relative(srcRoot, file).replaceAll('\\', '/');
      const lines = (await readFile(file, 'utf8')).split(/\r?\n/).length;
      lineCounts.set(rel, lines);
    }

    expect(lineCounts.get('service/workflow-runner.ts') ?? Infinity).toBeLessThanOrEqual(40);
    expect(lineCounts.get('cli/index.ts') ?? Infinity).toBeLessThanOrEqual(140);
    expect(lineCounts.get('editor/studio/FlowPanel.tsx') ?? Infinity).toBeLessThanOrEqual(450);

    const submoduleViolations: Array<{ file: string; lines: number }> = [];
    for (const [rel, lines] of lineCounts) {
      if (
        (rel.startsWith('service/workflow/') ||
          rel.startsWith('cli/') ||
          rel.startsWith('editor/studio/flow/') ||
          rel.startsWith('editor/panels/') ||
          rel === 'editor/project-actions.tsx' ||
          rel === 'editor/remote-indicator.tsx' ||
          rel === 'editor/ProjectHome.tsx') &&
        lines >= 1200
      ) {
        submoduleViolations.push({ file: rel, lines });
      }
    }
    expect(submoduleViolations).toEqual([]);
  });

  it('prevents any new >2000-line file in src/ and caps legacy ceilings', async () => {
    const frozenLegacyCeilings: Record<string, number> = {
      'core/slides.ts': 2050,
    };
    const srcRoot = path.resolve('src');
    const allFiles = await collectTsFiles(srcRoot);
    const violations: Array<{ file: string; lines: number; limit: number }> = [];
    for (const file of allFiles) {
      const rel = path.relative(srcRoot, file).replaceAll('\\', '/');
      const lines = (await readFile(file, 'utf8')).split(/\r?\n/).length;
      const limit = frozenLegacyCeilings[rel] ?? 2000;
      if (lines > limit) violations.push({ file: rel, lines, limit });
    }
    expect(violations).toEqual([]);
  });
});

describe('Editor import hygiene & client bundle chunk budget (R3)', () => {
  it('keeps top-level imports contiguous above declarations in Workbench, AssetPanel, and InspectorPanel', async () => {
    for (const rel of [
      'src/editor/Workbench.tsx',
      'src/editor/panels/AssetPanel.tsx',
      'src/editor/panels/InspectorPanel.tsx',
    ]) {
      const lines = (await readFile(path.resolve(rel), 'utf8')).split(/\r?\n/);
      let seenNonImportDeclaration = false;
      const lateImports: string[] = [];
      for (const line of lines) {
        if (/^(?:export\s+)?(?:type|interface|const|let|var|function|class)\b/.test(line)) {
          seenNonImportDeclaration = true;
        } else if (/^import\s/.test(line) && seenNonImportDeclaration) {
          lateImports.push(`${rel}: ${line.trim()}`);
        }
      }
      expect(lateImports).toEqual([]);
    }
  });

  it('keeps initial shell bars decoupled from heavy RemoteCollaboration and ProjectHome modules', async () => {
    for (const rel of [
      'src/editor/main.tsx',
      'src/editor/studio-ui/StudioTopBar.tsx',
      'src/editor/WorkbenchHeader.tsx',
      'src/editor/music/MusicToolbar.tsx',
    ]) {
      const source = await readFile(path.resolve(rel), 'utf8');
      expect(source).not.toMatch(/^import\s+.*from\s+['"]\.?\.\/RemoteCollaboration\.js['"]/m);
      expect(source).not.toMatch(/^import\s+.*from\s+['"]\.?\.\/ProjectHome\.js['"]/m);
    }
  });

  it('keeps memoized AssetPanel and InspectorPanel isolated from high-frequency root/playback props and controller free of dead lazy imports', async () => {
    const assetSource = await readFile(path.resolve('src/editor/panels/AssetPanel.tsx'), 'utf8');
    const inspectorSource = await readFile(
      path.resolve('src/editor/panels/InspectorPanel.tsx'),
      'utf8',
    );
    const controllerSource = await readFile(
      path.resolve('src/editor/state/workbench-controller.tsx'),
      'utf8',
    );

    expect(assetSource).not.toMatch(/^\s*\|\s*'(?:sequenceFrame|frame|playing|state)'/m);
    expect(inspectorSource).not.toMatch(/^\s*\|\s*'state'/m);
    expect(controllerSource).not.toMatch(/\blazy\s*\(/);
  });

  it('keeps main entry chunk and every client JS chunk under 500 kB when built', async () => {
    const assetsDir = path.resolve('dist/client/assets');
    if (!existsSync(assetsDir)) return;
    const files = (await readdir(assetsDir)).filter((name) => name.endsWith('.js'));
    const entryChunks = files.filter((name) => /^index-.*\.js$/.test(name));
    expect(entryChunks.length).toBeGreaterThan(0);

    const oversized: Array<{ chunk: string; bytes: number }> = [];
    for (const chunk of files) {
      const info = await stat(path.join(assetsDir, chunk));
      if (info.size >= 500_000) oversized.push({ chunk, bytes: info.size });
    }
    expect(oversized).toEqual([]);
  });
});

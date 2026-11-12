import type { Command } from 'commander';
import path from 'node:path';
import {
  copyFile as fsCopyFile,
  mkdir as fsMkdir,
  readFile as fsReadFile,
} from 'node:fs/promises';
import { VmotionError } from '../../core/model.js';
import { stillPresetIds, stillPresets, stillTemplates } from '../../core/still.js';
import { pathGeometry } from '../../core/vector.js';
import { describeRepeater } from '../../sdk/repeater.js';
import { existingService } from '../../service/ipc.js';
import { linearAlgebra } from '../../service/linear-algebra.js';
import { matrix3d } from '../../service/matrix3d.js';
import {
  createProjectCommandHelper,
  output,
  withProject,
  withSession,
} from '../shared.js';

export function registerMediaCreativeCommands(program: Command) {
  const projectCommand = createProjectCommandHelper(program);

  program
    .command('matrix3d')
    .description(
      'Evaluate 4x4 transforms, cameras, projected vertices and shaded mesh geometry (no project required)',
    )
    .requiredOption('--request <file>', 'Matrix 3D JSON request')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises');
      output(matrix3d(JSON.parse(await readFile(o.request, 'utf8'))));
    });

  program
    .command('linear-algebra')
    .description(
      'Run bounded matrix, fitting, point-transform or quadratic-optimization calculations (no project required)',
    )
    .requiredOption('--request <file>', 'Numerical JSON request')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises');
      output(linearAlgebra(JSON.parse(await readFile(o.request, 'utf8'))));
    });

  projectCommand(
    'tracking-analyze',
    'Analyze motion with a background service, or wait in a headless standalone CLI',
  )
    .requiredOption('--request <file>', 'JSON action/request/id')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises'),
        request = JSON.parse(await readFile(o.request, 'utf8'));
      if (!(await existingService(o.project))) {
        request.wait = true;
      }
      const result = await withProject(o.project, 'trackingAnalyze', request);
      if (result.status === 'failed' || result.status === 'cancelled')
        throw new VmotionError(
          result.error?.code ?? 'TRACKING_ANALYSIS',
          result.error?.message ?? 'Tracking failed',
        );
      output(result);
    });

  program
    .command('path')
    .description('Compute native SVG geometry from a JSON request (no project required)')
    .requiredOption('--request <file>', 'Path geometry JSON file')
    .option('--json', 'Structured JSON output (default)')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises');
      output(pathGeometry(JSON.parse(await readFile(o.request, 'utf8'))));
    });

  projectCommand('vector-bake', 'Create an editable static path snapshot and preserve source layers')
    .requiredOption('--request <file>', 'JSON scene/path/nodeIds/operation request')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises');
      output(
        await withProject(o.project, 'vectorBake', JSON.parse(await readFile(o.request, 'utf8'))),
      );
    });

  projectCommand('repeat-create', 'Create a programmable repeater from selected sibling layers')
    .requiredOption('--request <file>', 'JSON scene/path/nodeIds/parameters request')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises');
      output(
        await withProject(o.project, 'repeatCreate', JSON.parse(await readFile(o.request, 'utf8'))),
      );
    });

  for (const [name, method, description] of [
    ['precompose', 'scenePrecompose', 'Create a reusable shared scene from selected layers'],
    ['scene-place', 'scenePlace', 'Place a reusable scene reference in a composition'],
    [
      'scene-reset',
      'sceneReset',
      'Reset internal instance overrides while preserving shared sources',
    ],
  ] as const)
    projectCommand(name, description)
      .requiredOption('--request <file>', 'JSON scene/path/node request')
      .action(async (o) => {
        const { readFile } = await import('node:fs/promises');
        output(await withProject(o.project, method, JSON.parse(await readFile(o.request, 'utf8'))));
      });

  projectCommand('scene-refs', 'Inspect shared scene dependencies and incoming references')
    .requiredOption('--source <id>')
    .action(async (o) =>
      output(await withProject(o.project, 'sceneReferences', { sourceId: o.source })),
    );

  for (const [name, method] of [
    ['project-diagnostics', 'projectDiagnostics'],
    ['project-references', 'projectReferences'],
    ['reference-plan', 'referencePlan'],
    ['reference-sample', 'referenceSample'],
    ['color-scopes', 'colorScopes'],
    ['frame-compare', 'frameCompare'],
    ['layer-impact', 'layerImpact'],
    ['sequence-query', 'sequenceQuery'],
    ['time-inspect', 'timeInspect'],
    ['time-edit', 'timeEdit'],
    ['sequence-edit', 'sequenceEdit'],
    ['captions-import', 'captionsImport'],
    ['media-inspect', 'mediaInspect'],
    ['media-sample', 'mediaSample'],
    ['sequence-plan', 'sequencePlan'],
    ['scene3d-render', 'scene3dRender'],
    ['mesh-generate', 'meshGenerate'],
    ['mesh-import', 'meshImport'],
    ['mesh-inspect', 'meshInspect'],
    ['scene3d-materials', 'scene3dMaterials'],
    ['effects-guide', 'effectsGuide'],
    ['drivers-inspect', 'driversInspect'],
    ['drivers-plan', 'driversPlan'],
    ['curve-path', 'curvePath'],
    ['sound-library', 'soundLibrary'],
    ['sound-inspect', 'soundInspect'],
    ['sound-plan', 'soundPlan'],
    ['sound-preview', 'soundPreview'],
    ['sound-export', 'soundExport'],
    ['sound-midi', 'soundMidi'],
    ['render-profile', 'renderProfile'],
    ['render-compare', 'renderCompare'],
    ['animation-layers-inspect', 'animationLayersInspect'],
    ['animation-layers-plan', 'animationLayersPlan'],
    ['media-status', 'mediaStatus'],
    ['media-relink-plan', 'mediaRelinkPlan'],
    ['media-proxy', 'mediaProxy'],
    ['cache-inspect', 'cacheInspect'],
    ['cache-plan', 'cachePlan'],
    ['cache-apply', 'cacheApply'],
    ['visual-templates', 'visualTemplates'],
    ['visual-plan', 'visualPlan'],
    ['storyboard-plan', 'storyboardPlan'],
    ['storyboard-inspect', 'storyboardInspect'],
    ['sequence-audit', 'sequenceAudit'],
    ['transition-plan', 'transitionPlan'],
    ['audio-mix-inspect', 'audioMixInspect'],
    ['audio-mix-plan', 'audioMixPlan'],
    ['audio-audit', 'audioAudit'],
    ['effect-graph-inspect', 'effectGraphInspect'],
    ['effect-graph-query', 'effectGraphQuery'],
    ['effect-graph-plan', 'effectGraphPlan'],
    ['particles-inspect', 'particlesInspect'],
    ['particles-plan', 'particlesPlan'],
    ['motion-templates', 'motionTemplates'],
    ['motion-plan', 'motionPlan'],
    ['visual-repair-plan', 'visualRepairPlan'],
    ['effects-inspect', 'effectsInspect'],
    ['effects-plan', 'effectsPlan'],
    ['graphics-inspect', 'graphicsInspect'],
    ['graphics-plan', 'graphicsPlan'],
    ['tracking-inspect', 'trackingInspect'],
    ['tracking-plan', 'trackingPlan'],
    ['tracking-evidence', 'trackingEvidence'],
    ['theme-inspect', 'themeInspect'],
    ['theme-plan', 'themePlan'],
    ['template-inspect', 'templateInspect'],
    ['template-plan', 'templatePlan'],
    ['plugins-inspect', 'pluginsInspect'],
    ['plugins-plan', 'pluginsPlan'],
    ['plugins-package', 'pluginsPackage'],
    ['plugins-pack', 'pluginsPack'],
    ['plugins-install', 'pluginsInstall'],
  ] as const)
    projectCommand(name, 'Inspect or edit visual content time mapping')
      .requiredOption('--request <file>', 'JSON scene/node/path/frame/clock request')
      .action(async (o) => {
        const { readFile } = await import('node:fs/promises');
        output(await withProject(o.project, method, JSON.parse(await readFile(o.request, 'utf8'))));
      });

  program
    .command('repeat-describe')
    .description('Compute a repeat pattern without opening a project')
    .requiredOption('--request <file>', 'JSON parameters/indices/sourceBounds request')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises');
      output(describeRepeater(JSON.parse(await readFile(o.request, 'utf8'))));
    });

  const imageCli = program
    .command('image')
    .description('Still images: posters, covers, thumbnails and social images');
  imageCli
    .command('presets')
    .description('List still size presets and starter templates (no project required)')
    .action(() => output({ presets: stillPresets, templates: stillTemplates }));
  imageCli
    .command('inspect')
    .description('List still artboards, guides and variants in a project')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--scene <id>', 'Still scene ID')
    .action(async (o) =>
      output(await withProject(o.project, 'stillInspect', o.scene ? { sceneId: o.scene } : {})),
    );
  imageCli
    .command('new')
    .description('Add a still artboard to a project (plan, preflight and apply as one undo)')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--name <name>', 'Artboard name', '图片 1')
    .option('--id <sceneId>', 'Stable scene ID')
    .option('--preset <id>', `Size preset: ${stillPresetIds.join(', ')}`)
    .option('--width <pixels>')
    .option('--height <pixels>')
    .option('--template <id>', 'blank, poster, cover or card', 'blank')
    .option('--background <color>')
    .option('--dry-run', 'Plan and preflight without applying')
    .action(async (o) =>
      output(
        await withSession(o.project, async (call) => {
          const plan = await call('stillPlan', {
            actions: [
              {
                action: 'create',
                name: o.name,
                template: o.template,
                ...(o.id ? { sceneId: o.id } : {}),
                ...(o.preset ? { preset: o.preset } : {}),
                ...(o.width ? { width: Number(o.width) } : {}),
                ...(o.height ? { height: Number(o.height) } : {}),
                ...(o.background ? { background: o.background } : {}),
              },
            ],
          });
          const preflight = await call('projectPreflight', plan.candidate);
          if (!preflight.valid || o.dryRun) {
            if (!preflight.valid) process.exitCode = 2;
            return { plan, preflight: { valid: preflight.valid, diagnostics: preflight.diagnostics } };
          }
          const applied = await call('projectApply', plan.apply);
          return { summary: plan.summary, revision: applied.revision ?? applied.snapshot?.revision };
        }),
      ),
    );
  imageCli
    .command('export')
    .description('Export a still artboard as PNG, JPEG or WebP (same native renderer as preview)')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--scene <id>', 'Still scene ID (default: first still)')
    .option('-o, --output <path>', 'File (single image) or directory (default exports/images)')
    .option('--format <format>', 'png, jpeg or webp', 'png')
    .option('--quality <1-100>', 'JPEG/WebP quality', '92')
    .option('--scale <factor>', 'Pixel scale, e.g. 1, 2 or 3', '1')
    .option('--transparent', 'Omit the background (PNG/WebP)')
    .option('--opaque', 'Keep the background even if the artboard defaults to transparent')
    .option('--trim', 'Crop off the bleed')
    .option('--variants <ids>', "Also export size variants: 'all' or comma-separated IDs")
    .option('--no-main', 'Skip the main artboard (variants only)')
    .option('--dpi <number>', 'Override DPI metadata')
    .option('--revision <hash>', 'Require the accepted project revision')
    .action(async (o) => {
      if (!['png', 'jpeg', 'jpg', 'webp'].includes(o.format))
        throw new VmotionError('FORMAT', 'Expected png, jpeg or webp');
      output(
        await withProject(o.project, 'imageExport', {
          ...(o.scene ? { sceneId: o.scene } : {}),
          ...(o.output ? { output: path.resolve(o.output) } : {}),
          format: o.format === 'jpg' ? 'jpeg' : o.format,
          quality: Number(o.quality),
          scale: Number(o.scale),
          ...(o.transparent ? { transparent: true } : o.opaque ? { transparent: false } : {}),
          trim: !!o.trim,
          ...(o.variants
            ? { variants: o.variants === 'all' ? 'all' : String(o.variants).split(',') }
            : {}),
          main: o.main,
          ...(o.dpi ? { dpi: Number(o.dpi) } : {}),
          ...(o.revision ? { revision: o.revision } : {}),
        }),
      );
    });

  const glyphsCli = program
    .command('glyphs')
    .description('Radical-composed glyph sets (偏旁部件拼字): text without a font file');
  glyphsCli
    .command('inspect')
    .description('List glyph sets, components/glyphs, coverage for text or the whole project')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--set <id>', 'Glyph set: project ID or builtin:<id>')
    .option('--text <text>', 'Coverage report for this text')
    .option('--coverage', 'Coverage of all text layers and captions that use glyph sets')
    .option('--chars <chars>', 'Per-character composition details')
    .option('--components', 'List components')
    .option('--glyphs', 'List glyphs')
    .option('--offset <n>', 'Page offset', '0')
    .option('--limit <n>', 'Page length', '48')
    .option('--request <file>', 'Full glyphs_inspect request JSON')
    .action(async (o) =>
      output(
        await withProject(
          o.project,
          'glyphsInspect',
          o.request
            ? JSON.parse(await fsReadFile(path.resolve(o.request), 'utf8'))
            : {
                ...(o.set ? { set: o.set } : {}),
                ...(o.text !== undefined ? { text: o.text } : {}),
                ...(o.coverage ? { project: true } : {}),
                ...(o.chars ? { chars: o.chars } : {}),
                ...(o.components ? { components: true } : {}),
                ...(o.glyphs ? { glyphs: true } : {}),
                offset: Number(o.offset),
                limit: Number(o.limit),
              },
        ),
      ),
    );
  glyphsCli
    .command('preview')
    .description('Render characters or an IDS expression to a PNG sheet (native renderer)')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--set <id>', 'Glyph set: project ID or builtin:<id>', 'builtin:demo')
    .option('--text <text>', 'Characters to render')
    .option('--ids <expression>', 'IDS expression, e.g. ⿰氵⿱木口')
    .option('--size <px>', 'Cell size', '96')
    .option('-o, --output <file>', 'Copy the PNG here')
    .action(async (o) => {
      if (!o.text && !o.ids) throw new VmotionError('ARGUMENTS', 'Provide --text and/or --ids');
      const result = (await withProject(o.project, 'glyphsInspect', {
        set: o.set,
        ...(o.text ? { preview: o.text } : {}),
        ...(o.ids ? { expression: o.ids } : {}),
        previewSize: Number(o.size),
      })) as Record<string, unknown>;
      if (o.output && typeof result.output === 'string') {
        await fsMkdir(path.dirname(path.resolve(o.output)), { recursive: true });
        await fsCopyFile(result.output, path.resolve(o.output));
        result.output = path.resolve(o.output);
      }
      const { sets: _sets, ...rest } = result;
      output(rest);
    });
  glyphsCli
    .command('plan')
    .description('Plan glyph-set edits (create/style/components/glyphs/assign); apply with --apply')
    .option('-p, --project <directory>', 'Project directory', '.')
    .requiredOption('--request <file>', 'glyphs_plan request JSON ({set?, actions:[…]})')
    .option('--apply', 'Preflight and apply the candidate (one undo)')
    .action(async (o) =>
      output(
        await withSession(o.project, async (call) => {
          const request = JSON.parse(await fsReadFile(path.resolve(o.request), 'utf8'));
          const plan = await call('glyphsPlan', request);
          if (plan.unchanged || !o.apply) return plan;
          const preflight = await call('projectPreflight', plan.candidate);
          if (!preflight.valid) {
            process.exitCode = 2;
            return { plan, preflight: { valid: false, diagnostics: preflight.diagnostics } };
          }
          const applied = await call('projectApply', plan.apply);
          return {
            summary: plan.summary,
            file: plan.file,
            output: plan.output,
            revision: applied.revision ?? applied.snapshot?.revision,
          };
        }),
      ),
    );

  program
    .command('jsx-writeback')
    .description(
      'Write visual-edit overrides of a .tsx component layer back into its JSX source (literal props only; expression/layout-driven props stay overrides). Prints the plan; --apply preflights and applies it (one undo)',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .requiredOption('--scene <id>', 'Scene ID')
    .requiredOption('--node <id>', 'Component layer ID')
    .option('--ids <list>', 'Comma-separated generated node IDs (default: all overridden)')
    .option('--props <list>', 'Comma-separated props to write (default: all)')
    .option('--apply', 'Preflight and apply the candidate')
    .action(async (o) =>
      output(
        await withSession(o.project, async (call) => {
          const list = (v?: string) =>
            v ? v.split(',').map((s) => s.trim()).filter(Boolean) : undefined;
          const plan = await call('jsxWriteBackPlan', {
            sceneId: o.scene,
            nodeId: o.node,
            ...(o.ids ? { ids: list(o.ids) } : {}),
            ...(o.props ? { props: list(o.props) } : {}),
          });
          if (plan.unchanged || !o.apply) return plan;
          const preflight = await call('projectPreflight', plan.candidate);
          if (!preflight.valid) {
            process.exitCode = 2;
            return {
              summary: plan.summary,
              props: plan.props,
              preflight: { valid: false, diagnostics: preflight.diagnostics },
            };
          }
          const applied = await call('projectApply', plan.apply);
          return {
            summary: plan.summary,
            props: plan.props,
            revision: applied.revision ?? applied.snapshot?.revision,
          };
        }),
      ),
    );

  projectCommand('audit', 'Inspect visual layout and sampled motion with annotated frame evidence')
    .requiredOption('--scene <id>')
    .option('--path <json>', 'Composition path', '[]')
    .option('--frames <list>', 'Comma-separated frames; omitted samples the scene')
    .option('--options-file <path>', 'JSON thresholds and node filters')
    .option('--width <pixels>', 'Evidence tile width', '480')
    .option('--max-images <number>', 'Evidence frame limit', '8')
    .option('--no-images')
    .option('--revision <hash>')
    .option('-o, --output <path>')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises'),
        report = await withProject(o.project, 'visualAudit', {
          sceneId: o.scene,
          path: JSON.parse(o.path),
          frames: o.frames ? o.frames.split(',').map(Number) : undefined,
          options: o.optionsFile ? JSON.parse(await readFile(o.optionsFile, 'utf8')) : {},
          width: Number(o.width),
          maxImages: Number(o.maxImages),
          images: o.images,
          revision: o.revision,
          output: o.output,
        });
      output(report);
      if (report.summary.status === 'failed') process.exitCode = 2;
    });

  projectCommand('component-params', 'Inspect typed parameters of a programmable component')
    .requiredOption('--scene <id>')
    .requiredOption('--node <id>')
    .option('--path <json>', 'Composition path', '[]')
    .option('--frame <number>', 'Evaluation frame', '0')
    .action(async (o) =>
      output(
        await withProject(o.project, 'componentParameters', {
          sceneId: o.scene,
          nodeId: o.node,
          path: JSON.parse(o.path),
          frame: Number(o.frame),
        }),
      ),
    );

  projectCommand('animation', 'Inspect layer keyframes and sampled values/velocities')
    .requiredOption('--scene <id>')
    .requiredOption('--node <id>')
    .option('--path <json>', 'Composition path', '[]')
    .option('--frame <number>', 'Inspection frame', '0')
    .option('--frames <list>', 'Comma-separated sample frames')
    .option('--offset <number>', 'Keyframe page offset', '0')
    .option('--limit <number>', 'Keys per channel', '200')
    .action(async (o) =>
      output(
        await withProject(o.project, 'animationInspect', {
          sceneId: o.scene,
          nodeId: o.node,
          path: JSON.parse(o.path),
          frame: Number(o.frame),
          frames: o.frames ? o.frames.split(',').map(Number) : [],
          offset: Number(o.offset),
          limit: Number(o.limit),
        }),
      ),
    );

  projectCommand('audio-timeline', 'Inspect audible clip sample positions and nested mix envelopes')
    .option('--sequence <id>')
    .action(async (o) =>
      output(await withProject(o.project, 'audioTimeline', { sequenceId: o.sequence })),
    );

  projectCommand('audio-preview', 'Render a short actual sequence mix and report sound levels')
    .option('--sequence <id>')
    .option('--start-sample <number>', 'Start sample at 48 kHz', '0')
    .option('--samples <number>', 'Sample count, max 480000', '192000')
    .option('--revision <hash>')
    .option('-o, --output <path>')
    .action(async (o) =>
      output(
        await withProject(o.project, 'audioPreview', {
          sequenceId: o.sequence,
          startSample: Number(o.startSample),
          sampleCount: Number(o.samples),
          revision: o.revision,
          output: o.output,
        }),
      ),
    );

  projectCommand('animate', 'Apply an atomic keyframe request from JSON')
    .requiredOption('--request-file <path>')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises'),
        result = await withProject(
          o.project,
          'animationEdit',
          JSON.parse(await readFile(o.requestFile, 'utf8')),
        );
      output({
        revision: result.snapshot.revision,
        canUndo: result.canUndo,
        canRedo: result.canRedo,
      });
    });

  projectCommand(
    'component-edit',
    'Edit component parameters and numeric keyframes using a JSON request',
  )
    .requiredOption('--request-file <path>')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises');
      const result = await withProject(
        o.project,
        'componentParametersEdit',
        JSON.parse(await readFile(o.requestFile, 'utf8')),
      );
      output({
        revision: result.snapshot.revision,
        values: result.parameterValues,
        canUndo: result.canUndo,
        canRedo: result.canRedo,
      });
    });

  projectCommand('audio-analyze', 'Analyze an audio asset range for reactive animation')
    .requiredOption('--asset <id>')
    .option('--start <seconds>', 'Start time', '0')
    .option('--duration <seconds>', 'Range duration, maximum 600s', '60')
    .option('--rate <number>', 'Feature samples per second', '30')
    .action(async (o) =>
      output(
        await withProject(o.project, 'audioAnalyze', {
          assetId: o.asset,
          start: Number(o.start),
          duration: Number(o.duration),
          rate: Number(o.rate),
        }),
      ),
    );

  projectCommand('lut', 'Import .cube LUT into a layer effect stack')
    .requiredOption('--file <path>')
    .requiredOption('--scene <id>')
    .requiredOption('--node <id>')
    .option('--intensity <number>', 'Mix amount', '1')
    .action(async (o) =>
      output(
        await withProject(o.project, 'importLut', {
          path: o.file,
          sceneId: o.scene,
          nodeId: o.node,
          intensity: Number(o.intensity),
        }),
      ),
    );

  projectCommand('structure', 'Edit scene/group/component structure using a JSON action file')
    .requiredOption('--scene <id>')
    .requiredOption('--action-file <path>')
    .option('--path <json>', 'Composition navigation path', '[]')
    .option('--frame <number>', 'Frame used to inspect generated content', '0')
    .option('--revision <hash>')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises');
      output(
        await withProject(o.project, 'compositionStructure', {
          sceneId: o.scene,
          path: JSON.parse(o.path),
          frame: Number(o.frame),
          action: JSON.parse(await readFile(o.actionFile, 'utf8')),
          revision: o.revision,
        }),
      );
    });

  projectCommand(
    'drawing <action>',
    'Create, inspect, edit, publish or preview independent layered drawings',
  )
    .option('--id <id>', 'Drawing document ID')
    .option('--asset <id>', 'Drawing asset to open')
    .option('--name <name>')
    .option('--width <pixels>')
    .option('--height <pixels>')
    .option('--operations-file <path>', 'JSON file containing drawing edit operations')
    .option('--layers <json>', 'Selected layer IDs to publish; omitted publishes the whole drawing')
    .option('-o, --output <path>', 'Output image for frame')
    .option('--revision <hash>')
    .action(async (action, o) => {
      const methods: Record<string, string> = {
          list: 'drawingList',
          create: 'drawingCreate',
          inspect: 'drawingGet',
          edit: 'drawingEdit',
          publish: 'drawingPublish',
          open: 'drawingOpenAsset',
          frame: 'drawingFrame',
        },
        method = methods[action];
      if (!method)
        throw new VmotionError(
          'DRAWING_COMMAND',
          'Use list, create, inspect, edit, publish, open or frame',
        );
      if (['inspect', 'edit', 'publish', 'frame'].includes(action) && !o.id)
        throw new VmotionError('DRAWING_ID', '--id is required');
      if (action === 'open' && !o.asset)
        throw new VmotionError('DRAWING_ASSET', '--asset is required');
      if (action === 'edit' && !o.operationsFile)
        throw new VmotionError('DRAWING_OPERATIONS', '--operations-file is required');
      const { readFile } = await import('node:fs/promises');
      output(
        await withProject(o.project, method, {
          id: o.id,
          assetId: o.asset,
          name: o.name,
          width: o.width ? Number(o.width) : undefined,
          height: o.height ? Number(o.height) : undefined,
          revision: o.revision,
          output: o.output,
          operations: o.operationsFile
            ? JSON.parse(await readFile(o.operationsFile, 'utf8'))
            : undefined,
          layerIds: o.layers ? JSON.parse(o.layers) : undefined,
        }),
      );
    });

  projectCommand(
    'slides <action>',
    'Inspect, import (.pptx or JSON) or batch-plan/export presentation slide decks',
  )
    .option('--source <path>', 'Slide deck resource path (components/slides/<id>.json)')
    .option('--file <path>', 'Input .pptx file path for import')
    .option('--request <path>', 'JSON request file for import or plan')
    .option('--id <id>', 'Slide deck ID for import', 'main-deck')
    .option('--name <name>', 'Slide deck display name')
    .option(
      '--theme <preset>',
      'Slide theme preset (editorial-dark, executive-light, emerald-tech, sunset-keynote)',
    )
    .option('--export-pptx <path>', 'Export .pptx path under exports/ (e.g. exports/slides/deck.pptx)')
    .option('--offset <number>', 'Pagination offset for inspect', '0')
    .option('--limit <number>', 'Pagination limit for inspect', '25')
    .option('--include-document', 'Include full slide deck JSON in inspect')
    .option('--apply', 'Automatically preflight and apply the planned candidate')
    .action(async (action, o) => {
      const { readFile } = await import('node:fs/promises');
      const filePayload = o.request ? JSON.parse(await readFile(o.request, 'utf8')) : {};
      if (action === 'inspect') {
        output(
          await withProject(o.project, 'slidesInspect', {
            ...filePayload,
            ...(o.source ? { source: o.source } : {}),
            offset: Number(o.offset),
            limit: Number(o.limit),
            includeDocument: Boolean(o.includeDocument),
          }),
        );
        return;
      }
      if (action !== 'import' && action !== 'plan') {
        throw new VmotionError('SLIDES_COMMAND', 'Use inspect, import or plan');
      }
      const method = action === 'import' ? 'slidesImport' : 'slidesPlan';
      const payload =
        action === 'import'
          ? {
              id: o.id,
              ...(o.file ? { file: o.file } : {}),
              ...(o.name ? { name: o.name } : {}),
              ...(o.source ? { source: o.source } : {}),
              ...(o.theme ? { theme: o.theme } : {}),
              ...filePayload,
            }
          : {
              ...(o.source ? { source: o.source } : {}),
              ...(o.exportPptx ? { exportPptx: { path: o.exportPptx } } : {}),
              ...filePayload,
            };
      output(
        await withSession(o.project, async (call) => {
          const planned = await call(method, payload);
          if (!o.apply) return planned;
          const check = await call('projectPreflight', planned.candidate);
          if (!check.valid) {
            process.exitCode = 2;
            return { applied: false, planned, diagnostics: check.diagnostics };
          }
          const applied = await call('projectApply', planned.apply);
          return {
            applied: true,
            revision: applied.revision ?? applied.snapshot?.revision,
            planned,
          };
        }),
      );
    });

  projectCommand('asset-place', 'Place an asset in a composition or sequence')
    .requiredOption('--asset <id>')
    .option('--scene <id>')
    .option('--path <json>', 'Composition path', '[]')
    .option('--sequence <id>')
    .option('--track <id>')
    .option('--frame <number>', 'Start frame', '0')
    .option('--duration <frames>')
    .option('--x <number>')
    .option('--y <number>')
    .option('--revision <hash>')
    .action(async (o) =>
      output(
        await withProject(o.project, 'assetPlace', {
          assetId: o.asset,
          sceneId: o.scene,
          path: JSON.parse(o.path),
          sequenceId: o.sequence,
          trackId: o.track,
          frame: Number(o.frame),
          duration: o.duration ? Number(o.duration) : undefined,
          x: o.x === undefined ? undefined : Number(o.x),
          y: o.y === undefined ? undefined : Number(o.y),
          revision: o.revision,
        }),
      ),
    );
}

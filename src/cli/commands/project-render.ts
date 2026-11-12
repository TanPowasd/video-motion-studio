import { Option, type Command } from 'commander';
import path from 'node:path';
import { VmotionError } from '../../core/model.js';
import { findStillPreset, stillPresetIds } from '../../core/still.js';
import { animationReference } from '../../sdk/reference.js';
import { Application } from '../../service/application.js';
import { serveHttp } from '../../service/http.js';
import { existingService, rpc, servePipe } from '../../service/ipc.js';
import { initProject } from '../../service/template.js';
import { toolDefinitions } from '../../mcp/catalog.js';
import { searchTools, toolSchema, toolSchemaRequestSchema } from '../../mcp/discovery.js';
import { projectPluginTools } from '../../mcp/plugin-tools.js';
import { startMcp } from '../../mcp/server.js';
import {
  createProjectCommandHelper,
  output,
  renderQualityOptions,
  withProject,
  withSession,
} from '../shared.js';

export function registerProjectRenderCommands(program: Command) {
  const projectCommand = createProjectCommandHelper(program);

  projectCommand('agent-guide', 'Read concise external-agent workflow routing')
    .option(
      '--topic <topic>',
      'overview, animation, effects, editing, 3d, math or recovery',
      'overview',
    )
    .action(async (o) => output(await withProject(o.project, 'agentGuide', { topic: o.topic })));

  const pluginCli = program
    .command('plugin')
    .description('Pack and install portable .vmplugin plugin bundles');
  pluginCli
    .command('pack <id>')
    .description(
      'Pack a registered project plugin (with its project-plugin dependencies) into a deterministic .vmplugin',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('-o, --output <file>', 'Bundle path (default exports/plugins/<id>-<version>.vmplugin)')
    .option('--no-deps', 'Do not bundle project-plugin dependencies')
    .action(async (id: string, o) =>
      output(
        await withProject(o.project, 'pluginsPack', {
          id,
          includeDependencies: o.deps,
          ...(o.output ? { output: path.resolve(o.output) } : {}),
        }),
      ),
    );
  pluginCli
    .command('install <source>')
    .description(
      'Install/upgrade from a folder, .vmplugin/.zip or (with --git) a Git URL; plans, preflights and applies one undoable candidate',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--git', 'Treat <source> as a Git URL (uses the system git)')
    .option('--ref <ref>', 'Git branch, tag or commit')
    .option('--subdir <dir>', 'Plugin folder inside the Git repository')
    .option('--manifest <file>', 'Manifest file name inside a folder source')
    .option('--pin', 'Pin installed content hashes')
    .option('--no-pin', 'Remove existing pins while upgrading')
    .option('--no-deps', 'Do not install dependencies bundled in the package')
    .option('--allow-downgrade', 'Allow installing an older version')
    .option('--overwrite', 'Replace files owned by other plugins or the project')
    .option('--disabled', 'Register the plugin disabled')
    .option('--dry-run', 'Only print the candidate preview; do not apply')
    .action(async (input: string, o) => {
      const { stat } = await import('node:fs/promises');
      const resolved = path.resolve(input);
      const source = o.git
        ? {
            type: 'git',
            url: input,
            ...(o.ref ? { ref: o.ref } : {}),
            ...(o.subdir ? { subdir: o.subdir } : {}),
            ...(o.manifest ? { manifest: o.manifest } : {}),
          }
        : (await stat(resolved)).isDirectory()
          ? { type: 'folder', path: resolved, ...(o.manifest ? { manifest: o.manifest } : {}) }
          : { type: 'bundle', path: resolved };
      const pinFlag = process.argv.includes('--no-pin')
        ? false
        : process.argv.includes('--pin')
          ? true
          : undefined;
      output(
        await withSession(o.project, async (call) => {
          const state = await call('projectContext', { limit: 1 });
          const planned = await call('pluginsInstall', {
            revision: state.revision,
            source,
            enabled: !o.disabled,
            ...(pinFlag !== undefined ? { pin: pinFlag } : {}),
            dependencies: o.deps ? 'bundled' : 'none',
            allowDowngrade: !!o.allowDowngrade,
            overwrite: !!o.overwrite,
          });
          if (o.dryRun)
            return { applied: false, install: planned.summary.install, candidate: planned.candidate };
          const check = await call('projectPreflight', planned.candidate);
          if (!check.valid) {
            process.exitCode = 2;
            return {
              applied: false,
              install: planned.summary.install,
              diagnostics: check.diagnostics,
            };
          }
          const applied = await call('projectApply', planned.apply);
          return {
            applied: true,
            revision: applied.revision ?? applied.snapshot?.revision,
            install: planned.summary.install,
          };
        }),
      );
    });

  projectCommand('init', 'Create a local blank/science video project or a still-image project')
    .option('--name <name>', 'Project name', '未命名项目')
    .option('--template <blank|science>', 'Project template', 'blank')
    .option('--kind <video|still>', 'video (default) or still image project', 'video')
    .option('--preset <id>', `Still size preset: ${stillPresetIds.join(', ')}`)
    .option('--still-template <id>', 'Still starter: blank, poster, cover or card', 'poster')
    .option('--width <pixels>', 'Canvas width')
    .option('--height <pixels>', 'Canvas height')
    .option('--fps <number>', 'Integer frame rate', '30')
    .option('--duration <seconds>', 'Initial duration', '10')
    .action(async (options) => {
      const preset = findStillPreset(options.preset);
      if (options.preset && !preset)
        throw new VmotionError('PRESET', `Unknown preset; use ${stillPresetIds.join(', ')}`);
      output({
        project: await initProject(path.resolve(options.project), options.name, {
          template: options.template,
          kind: options.kind,
          ...(preset ? { preset: preset.id } : {}),
          stillTemplate: options.stillTemplate,
          width: Number(options.width ?? preset?.width ?? (options.kind === 'still' ? 1080 : 1920)),
          height: Number(options.height ?? preset?.height ?? 1080),
          fps: { num: Number(options.fps), den: 1 },
          durationSeconds: Number(options.duration),
        }),
        path: path.resolve(options.project),
      });
    });

  projectCommand('inspect', 'Inspect source, nodes, tracks and diagnostics').action(
    async (options) => output(await withProject(options.project, 'state')),
  );

  projectCommand('context', 'Read concise project IDs, source hashes, diagnostics and selection')
    .option('--scene <id>')
    .option('--sequence <id>')
    .option('--offset <number>', 'Page offset', '0')
    .option('--limit <number>', 'Page length', '100')
    .action(async (o) =>
      output(
        await withProject(o.project, 'projectContext', {
          sceneId: o.scene,
          sequenceId: o.sequence,
          offset: Number(o.offset),
          limit: Number(o.limit),
        }),
      ),
    );

  projectCommand('schema', 'Read one authoritative project or operation schema')
    .requiredOption('--name <name>')
    .option('--operation <type>')
    .action(async (o) =>
      output(
        await withProject(o.project, 'projectSchema', { name: o.name, operationType: o.operation }),
      ),
    );

  projectCommand('read', 'Read a project source file range with its content hash')
    .requiredOption('--file <path>')
    .option('--start-line <number>', 'First line', '1')
    .option('--line-count <number>', 'Maximum lines', '200')
    .option('--pending', 'Read pending external edits')
    .action(async (o) =>
      output(
        await withProject(o.project, 'projectFileRead', {
          path: o.file,
          startLine: Number(o.startLine),
          lineCount: Number(o.lineCount),
          version: o.pending ? 'pending' : 'active',
        }),
      ),
    );

  for (const method of ['preflight', 'apply'])
    projectCommand(
      method,
      method === 'preflight'
        ? 'Validate candidate edits and sample frames without saving project changes'
        : 'Validate and commit an inspected candidate atomically',
    )
      .requiredOption(
        '--request-file <path>',
        'JSON request containing operations/files/samples and revision checks',
      )
      .action(async (o) => {
        const { readFile } = await import('node:fs/promises'),
          request = JSON.parse(await readFile(o.requestFile, 'utf8')),
          result = await withProject(
            o.project,
            method === 'preflight' ? 'projectPreflight' : 'projectApply',
            request,
          );
        output(result);
        if (!result.valid) process.exitCode = 2;
      });

  program
    .command('guide')
    .description('Read the animation/effects API and agent workflow')
    .action(() => output(animationReference));

  projectCommand('sample', 'Render 1–12 frames into an animation contact sheet')
    .requiredOption('--frames <list>', 'Comma-separated frame numbers')
    .option('--scene <id>')
    .option('--width <pixels>', 'Each tile width', '640')
    .option('-o, --output <file>')
    .action(async (o) =>
      output(
        await withProject(o.project, 'sample', {
          frames: o.frames.split(',').map(Number),
          sceneId: o.scene,
          width: Number(o.width),
          output: o.output,
        }),
      ),
    );

  projectCommand('validate', 'Validate project and component compilation').action(async (options) => {
    const result = await withProject(options.project, 'validate');
    output(result);
    if (!result.valid) process.exitCode = 2;
  });

  projectCommand('frame', 'Render one frame with the native Skia core')
    .option('--frame <number>', 'Frame number', '0')
    .option('-o, --output <file>', 'Output PNG')
    .option('--width <pixels>')
    .option('--height <pixels>')
    .option('--scene <id>')
    .option('--path <json>', 'Isolated composition path', '[]')
    .option('--context <json>', 'Pinned ancestor content frames', '[]')
    .action(async (o) =>
      output(
        await withProject(o.project, 'frame', {
          frame: Number(o.frame),
          output: o.output,
          width: o.width ? Number(o.width) : undefined,
          height: o.height ? Number(o.height) : undefined,
          sceneId: o.scene,
          path: JSON.parse(o.path),
          contextFrames: JSON.parse(o.context),
        }),
      ),
    );

  projectCommand('encoders', 'Probe FFmpeg hardware video encoders with real test encodes')
    .option('--codec <codec...>', 'h264, hevc and/or av1 (default all)')
    .option('--bit-depth <bits>', 'Probe 8 or 10-bit surfaces', '8')
    .action(async (o) =>
      output(
        await withProject(o.project, 'encoderProbe', {
          codecs: o.codec,
          bitDepth: Number(o.bitDepth),
        }),
      ),
    );

  projectCommand('render', 'Export video, PNG sequence or WAV audio')
    .requiredOption('-o, --output <path>')
    .option('--format <format>', 'mp4, png or wav', 'mp4')
    .option('--start <frame>')
    .option('--end <frame>')
    .option('--width <pixels>')
    .option('--height <pixels>')
    .option(
      '--encoder <mode>',
      'MP4 encoder: auto, software, nvenc, qsv, amf, mediafoundation, videotoolbox, vaapi or an FFmpeg encoder name (default: project videoExport, VMOTION_ENCODER, auto)',
    )
    .option('--codec <codec>', 'MP4 video codec: h264, hevc or av1')
    .option('--crf <n>', 'Constant quality (CRF scale; mapped to cq/global_quality/qp per encoder)')
    .option('--bitrate <kbps>', 'Target video bitrate in kbit/s (overrides --crf)')
    .option('--preset <tier>', 'Encoder speed tier: speed, balanced or quality')
    .option('--keyint <frames>', 'Keyframe interval in frames')
    .option('--bit-depth <bits>', '8 or 10 (10-bit needs HEVC/AV1)')
    .option('--gpu <mode>', 'Point-effect backend: cpu, auto or gpu')
    .option('--no-resume', 'Ignore completed checkpoints')
    .option('--revision <hash>', 'Require the accepted project revision')
    .action(async (o) => {
      if (!['mp4', 'png', 'wav'].includes(o.format))
        throw new VmotionError('FORMAT', 'Expected mp4, png or wav');
      const root = path.resolve(o.project),
        remote = await existingService(root),
        app = remote ? undefined : await new Application(root).open(false);
      const call = (method: string, params: unknown) =>
        app ? app.dispatch(method, params) : rpc(root, method, params);
      try {
        const job = await call('render', {
          output: o.output,
          format: o.format,
          start: o.start ? Number(o.start) : undefined,
          end: o.end ? Number(o.end) : undefined,
          width: o.width ? Number(o.width) : undefined,
          height: o.height ? Number(o.height) : undefined,
          encoder: o.encoder,
          codec: o.codec,
          quality: renderQualityOptions(o),
          gpu: o.gpu,
          resume: o.resume,
          revision: o.revision,
        });
        let final = job;
        if (app) final = await app.renders.wait(job.id);
        else {
          while (['queued', 'running'].includes(final.status)) {
            await new Promise((r) => setTimeout(r, 250));
            final = await call('job', { id: job.id });
          }
        }
        output(final);
        if (final.status !== 'completed') process.exitCode = 3;
      } finally {
        await app?.close();
      }
    });

  projectCommand('pack', 'Collect portable source and assets')
    .requiredOption('-o, --output <directory>')
    .action(async (o) => output(await withProject(o.project, 'pack', { output: o.output })));

  projectCommand('transact', 'Apply operations from JSON')
    .requiredOption('--operations <json>')
    .option('--revision <hash>')
    .action(async (o) =>
      output(
        await withProject(o.project, 'transact', {
          operations: JSON.parse(o.operations),
          revision: o.revision,
        }),
      ),
    );

  projectCommand('mcp', 'Start stdio MCP; attach to an open editor or remote coordinator')
    .addOption(
      new Option(
        '--tools <mode>',
        'compact discovery, all legacy direct tools, or auto (compact; capabilities used via tool_call/tool_schema become direct tools)',
      )
        .choices(['compact', 'all', 'auto'])
        .default('compact'),
    )
    .option(
      '--remote <url>',
      'Connect stdio MCP directly to a remote Vmotion coordinator URL, domain, or domain:port',
    )
    .option('--token <token>', 'Remote coordinator bearer token (or VMOTION_REMOTE_TOKEN)')
    .option('--peer-id <id>', 'Stable collaborator/agent peer ID')
    .option('--peer-name <name>', 'Collaborator/agent display name')
    .action(async (o) => {
      await startMcp(path.resolve(o.project), {
        tools: o.tools,
        ...(o.remote
          ? {
              remote: {
                url: o.remote,
                token: o.token,
                peerId: o.peerId,
                name: o.peerName,
              },
            }
          : {}),
      });
    });

  program
    .command('tools-search')
    .description('Search concise agent capability metadata without opening a project')
    .option('--query <text>', 'English/Chinese terms', '')
    .option('--category <name>')
    .option('--plugin <id>', 'Filter by plugin ID')
    .option('--project <directory>', 'Include enabled project plugin tools')
    .option('--offset <number>', 'Result offset', '0')
    .option('--limit <number>', 'Page size', '12')
    .option('--detail', 'Include argument names and full discovery metadata')
    .action(async (o) =>
      output(
        searchTools(
          [
            ...toolDefinitions(),
            ...(o.project
              ? projectPluginTools(await withProject(o.project, 'pluginCatalog', {}))
              : []),
          ],
          {
            query: o.query,
            category: o.category,
            pluginId: o.plugin,
            offset: Number(o.offset),
            limit: Number(o.limit),
            detail: !!o.detail,
          },
        ),
      ),
    );

  program
    .command('tool-schema')
    .description('Read one exact agent tool input interface without opening a project')
    .requiredOption('--name <tool>')
    .option('--project <directory>', 'Include enabled project plugin interfaces')
    .option('--expanded', 'Return the legacy inline schema')
    .option('--detail', 'Include full interface description and invocation metadata')
    .option('--if-hash <hash>', 'Return notModified when the cached interface is current')
    .option(
      '--paths <list>',
      'Comma-separated property paths for a partial schema; invocation still validates the full tool',
    )
    .action(async (o) => {
      const request = toolSchemaRequestSchema.parse({
        name: o.name,
        format: o.expanded ? 'expanded' : 'compact',
        detail: !!o.detail,
        ifHash: o.ifHash,
        paths: o.paths?.split(',').filter(Boolean),
      });
      output(
        toolSchema(
          [
            ...toolDefinitions(),
            ...(o.project
              ? projectPluginTools(await withProject(o.project, 'pluginCatalog', {}))
              : []),
          ],
          request.name,
          request,
        ),
      );
    });

  projectCommand('tool-call', 'Invoke a capability using the same agent schema with concise results')
    .requiredOption('--name <tool>')
    .option('--request <file>', 'JSON tool arguments')
    .option('--full', 'Return legacy result')
    .option('--fields <list>', 'Comma-separated result paths; revision metadata retained')
    .option('--no-media', 'Do not render inline media blocks')
    .option('--inline', 'Include native media data in JSON')
    .action(async (o) => {
      const { readFile } = await import('node:fs/promises');
      const params = o.request ? JSON.parse(await readFile(o.request, 'utf8')) : {};
      const selectedTool = toolDefinitions().find((t) => t.name === o.name);
      const invoked = await withProject(o.project, 'agentToolInvoke', {
        name: o.name,
        arguments: params,
        response: o.full ? 'full' : 'compact',
        fields: o.fields?.split(',').filter(Boolean),
        media: o.media,
        inline: !!o.inline,
      });
      output(
        o.inline
          ? {
              result: invoked.value,
              media: invoked.result.content.filter(
                (block: { type: string }) => block.type !== 'text',
              ),
            }
          : invoked.value,
      );
      if (
        ['projectPreflight', 'validate'].includes(selectedTool?.method ?? '') &&
        invoked.value.valid === false
      )
        process.exitCode = 2;
    });

  projectCommand('serve', 'Run a local editor service')
    .option('--port <number>', 'HTTP port', '4318')
    .action(async (o) => {
      const app = await new Application(path.resolve(o.project)).open(),
        pipe = await servePipe(app),
        http = await serveHttp(app, Number(o.port));
      output({ url: `http://127.0.0.1:${o.port}`, project: app.service.snapshot.project.name });
      const stop = async () => {
        pipe.close();
        http.closeAllConnections();
        http.close();
        await app.close();
      };
      process.once('SIGINT', () => void stop());
      process.once('SIGTERM', () => void stop());
    });
}

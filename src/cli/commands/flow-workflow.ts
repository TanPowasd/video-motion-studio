import type { Command } from 'commander';
import path from 'node:path';
import {
  mkdir as fsMkdir,
  readFile as fsReadFile,
  writeFile as fsWriteFile,
} from 'node:fs/promises';
import { output, withProject, withSession } from '../shared.js';

export function registerFlowWorkflowCommands(program: Command) {
  const flowCli = program
    .command('flow')
    .description(
      'Split scene-flow orchestration (components/flows/<id>/flow.json + nodes/<nodeId>.json): outline, focus, plan, from-sequence, split, pack, preview-node',
    );
  flowCli
    .command('outline')
    .description('Read compact scene-flow topology, timing, contentHash and unbaked counts')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--flow <path>', 'Flow path (e.g. components/flows/main/flow.json)')
    .option('--sequence <id>', 'Mounted sequence ID')
    .option('--all', 'List all flows in the project')
    .option('--offset <n>', 'Page offset', '0')
    .option('--limit <n>', 'Page size', '50')
    .action(async (o) =>
      output(
        await withProject(o.project, 'flowOutline', {
          ...(o.flow ? { flowPath: o.flow } : {}),
          ...(o.sequence ? { sequenceId: o.sequence } : {}),
          ...(o.all ? { listAll: true } : {}),
          offset: Number(o.offset),
          limit: Number(o.limit),
        }),
      ),
    );
  flowCli
    .command('focus')
    .description('Inspect one split or inline flow node capsule by ID, seconds or frame')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--flow <path>', 'Flow path')
    .option('--sequence <id>', 'Mounted sequence ID')
    .option('--node <id>', 'Node ID')
    .option('--seconds <t>', 'Timeline seconds')
    .option('--frame <f>', 'Timeline frame')
    .option('--neighbors <n>', 'Neighbor count (0-3)', '1')
    .action(async (o) =>
      output(
        await withProject(o.project, 'flowFocus', {
          ...(o.flow ? { flowPath: o.flow } : {}),
          ...(o.sequence ? { sequenceId: o.sequence } : {}),
          ...(o.node ? { nodeId: o.node } : {}),
          ...(o.seconds !== undefined ? { atSeconds: Number(o.seconds) } : {}),
          ...(o.frame !== undefined ? { atFrame: Number(o.frame) } : {}),
          neighbors: Number(o.neighbors),
        }),
      ),
    );
  flowCli
    .command('plan')
    .description('Plan an atomic flow edit from JSON request; pass --apply to preflight and commit')
    .option('-p, --project <directory>', 'Project directory', '.')
    .requiredOption('--request <file>', 'flow_plan request JSON')
    .option('--apply', 'Preflight and apply the candidate (one undo)')
    .action(async (o) =>
      output(
        await withSession(o.project, async (call) => {
          const request = JSON.parse(await fsReadFile(path.resolve(o.request), 'utf8'));
          const plan = await call('flowPlan', request);
          if (!o.apply) return plan;
          const preflight = await call('projectPreflight', {
            ...plan.candidate,
            visual: false,
          });
          if (!preflight.valid) {
            process.exitCode = 2;
            return { plan, preflight: { valid: false, diagnostics: preflight.diagnostics } };
          }
          const applied = await call('projectApply', plan.apply);
          return {
            summary: plan.summary,
            flowPath: plan.flowPath,
            touchedFiles: plan.touchedFiles,
            diff: plan.diff,
            revision: applied.revision ?? applied.snapshot?.revision,
          };
        }),
      ),
    );
  flowCli
    .command('from-sequence')
    .description('Convert a traditional sequence into split flow.json + nodes/<id>.json capsules')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--sequence <id>', 'Source sequence ID (defaults to activeSequence)')
    .option('--id <flowId>', 'Target flow ID')
    .option('--packed', 'Write as single packed .flow.json instead of split capsules')
    .option('--no-mount', 'Do not set sequence.flowSource')
    .option('--apply', 'Preflight and apply immediately')
    .action(async (o) =>
      output(
        await withSession(o.project, async (call) => {
          const plan = await call('flowPlan', {
            action: {
              op: 'fromSequence',
              ...(o.sequence ? { sequenceId: o.sequence } : {}),
              ...(o.id ? { flowId: o.id } : {}),
              split: !o.packed,
              mount: Boolean(o.mount),
            },
          });
          if (!o.apply) return plan;
          const preflight = await call('projectPreflight', { ...plan.candidate, visual: false });
          if (!preflight.valid) {
            process.exitCode = 2;
            return { plan, preflight };
          }
          const applied = await call('projectApply', plan.apply);
          return {
            summary: plan.summary,
            flowPath: plan.flowPath,
            touchedFiles: plan.touchedFiles,
            revision: applied.revision ?? applied.snapshot?.revision,
          };
        }),
      ),
    );
  for (const modeOp of ['split', 'pack'] as const) {
    flowCli
      .command(modeOp)
      .description(
        modeOp === 'split'
          ? 'Split a packed flow into flow.json + nodes/<id>.json capsules'
          : 'Pack split flow capsules into a single .flow.json file',
      )
      .option('-p, --project <directory>', 'Project directory', '.')
      .option('--flow <path>', 'Flow path')
      .option('--apply', 'Preflight and apply immediately')
      .action(async (o) =>
        output(
          await withSession(o.project, async (call) => {
            const plan = await call('flowPlan', {
              ...(o.flow ? { flowPath: o.flow } : {}),
              action: { op: modeOp },
            });
            if (!o.apply) return plan;
            const preflight = await call('projectPreflight', { ...plan.candidate, visual: false });
            if (!preflight.valid) {
              process.exitCode = 2;
              return { plan, preflight };
            }
            const applied = await call('projectApply', plan.apply);
            return {
              summary: plan.summary,
              flowPath: plan.flowPath,
              touchedFiles: plan.touchedFiles,
              revision: applied.revision ?? applied.snapshot?.revision,
            };
          }),
        ),
      );
  }
  flowCli
    .command('preview-node')
    .description('Render a single isolated flow node (0..nodeDuration) without evaluating other shots')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--flow <path>', 'Flow path')
    .requiredOption('--node <id>', 'Flow node ID')
    .option('--item <id>', 'Batch item ID on a pipeline node (e.g. s01)')
    .option('--seconds <t>', 'Local node seconds')
    .option('--progress <r>', 'Normalized progress 0..1', '0.5')
    .option('--width <px>', 'Preview width', '480')
    .option('-o, --output <file>', 'Write PNG to this path')
    .action(async (o) => {
      const res = (await withProject(o.project, 'flowPreviewNode', {
        ...(o.flow ? { flowPath: o.flow } : {}),
        nodeId: o.node,
        ...(o.item ? { itemId: o.item } : {}),
        ...(o.seconds !== undefined ? { localSeconds: Number(o.seconds) } : {}),
        progress: Number(o.progress),
        width: Number(o.width),
        media: Boolean(o.output),
      })) as Record<string, unknown>;
      if (o.output && typeof res.data === 'string') {
        const outPath = path.resolve(o.output);
        await fsMkdir(path.dirname(outPath), { recursive: true });
        await fsWriteFile(outPath, Buffer.from(res.data, 'base64'));
        delete res.data;
        res.output = outPath;
      }
      output(res);
    });

  const workflowCli = program
    .command('workflow')
    .description(
      'Dynamic ComfyUI & local generative workflows (.workflow.json): providers, nodes, inspect, plan, run, takes, accept',
    );
  workflowCli
    .command('providers')
    .description(
      'Inspect, probe or configure local ComfyUI / HTTP TTS providers (.vmotion/providers.local.json)',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--probe', 'Probe local HTTP reachability')
    .option('--comfyui-url <url>', 'Configure local/LAN ComfyUI base URL (e.g. http://127.0.0.1:8188)')
    .option(
      '--tts-preset <name>',
      'Configure HTTP local TTS preset (cosyvoice|gpt-sovits|indextts|fish-speech|custom)',
    )
    .option('--tts-url <url>', 'Configure HTTP local TTS endpoint URL')
    .action(async (o) => {
      const configuring = Boolean(o.comfyuiUrl || (o.ttsPreset && o.ttsUrl));
      output(
        await withProject(o.project, 'workflowProviders', {
          action: configuring ? 'configure' : 'inspect',
          probe: Boolean(o.probe),
          ...(o.comfyuiUrl ? { comfyui: { baseUrl: o.comfyuiUrl } } : {}),
          ...(o.ttsPreset && o.ttsUrl
            ? {
                httpLocal: {
                  [o.ttsPreset]: { preset: o.ttsPreset, endpoint: o.ttsUrl, method: 'POST' },
                },
              }
            : {}),
        }),
      );
    });
  workflowCli
    .command('nodes')
    .description('Search ComfyUI /object_info dynamic node specs + vmotion.* bridge nodes')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--search <query>', 'Keyword filter')
    .option('--category <cat>', 'Category filter')
    .option('--input-type <type>', 'Filter by input port type (IMAGE, MASK, LATENT, AUDIO...)')
    .option('--output-type <type>', 'Filter by output port type')
    .option('--class <types...>', 'Exact classTypes with full port signatures')
    .option('--refresh', 'Fetch fresh /object_info from ComfyUI')
    .option('--detail', 'Include full port & widget definitions')
    .option('--limit <n>', 'Max items', '25')
    .action(async (o) =>
      output(
        await withProject(o.project, 'workflowNodesQuery', {
          ...(o.search ? { search: o.search } : {}),
          ...(o.category ? { category: o.category } : {}),
          ...(o.inputType ? { inputType: o.inputType } : {}),
          ...(o.outputType ? { outputType: o.outputType } : {}),
          ...(o.class ? { classTypes: o.class } : {}),
          refresh: Boolean(o.refresh),
          detail: Boolean(o.detail),
          limit: Number(o.limit),
        }),
      ),
    );
  workflowCli
    .command('inspect')
    .description('List .workflow.json files or inspect one workflow DAG')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--workflow <path>', 'Workflow file path (components/workflows/<id>.workflow.json)')
    .option('--detail', 'Include cached portSignatures')
    .action(async (o) =>
      output(
        await withProject(o.project, 'workflowInspect', {
          ...(o.workflow ? { workflowPath: o.workflow } : {}),
          detail: Boolean(o.detail),
        }),
      ),
    );
  workflowCli
    .command('plan')
    .description(
      'Plan workflow creation, JSON/PNG import, node wiring or capsule binding; pass --apply to commit',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .requiredOption('--request <file>', 'workflow_plan request JSON')
    .option('--apply', 'Preflight and apply the candidate (one undo)')
    .action(async (o) =>
      output(
        await withSession(o.project, async (call) => {
          const request = JSON.parse(await fsReadFile(path.resolve(o.request), 'utf8'));
          const plan = await call('workflowPlan', request);
          if (!o.apply) return plan;
          const preflight = await call('projectPreflight', { ...plan.candidate, visual: false });
          if (!preflight.valid) {
            process.exitCode = 2;
            return { plan, preflight };
          }
          const applied = await call('projectApply', plan.apply);
          return {
            summary: plan.summary,
            workflowPath: plan.workflowPath,
            changedFiles: plan.changedFiles,
            revision: applied.revision ?? applied.snapshot?.revision,
          };
        }),
      ),
    );
  workflowCli
    .command('run')
    .description('Run a generative workflow (Image, Video or TTS) and stage takes in .vmotion/gen-takes/')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--workflow <path>', 'Workflow file path')
    .option('--flow <path>', 'Flow path')
    .option('--node <id>', 'Target flow capsule or pipeline gen-* node ID')
    .option('--item <id>', 'Specific batch item ID on a pipeline gen-* node')
    .option('--all-unbaked', 'Run all unbaked batch items on a pipeline gen-* node')
    .option('--scene <id>', 'Target scene ID')
    .option('--inbox <id>', 'Canvas Inbox request ID for InpaintMask')
    .option('--params <json>', 'JSON object of pinnedInput overrides', '{}')
    .option('--seed <n>', 'Explicit starting seed')
    .option('--takes <n>', 'Number of takes (1-4)', '1')
    .action(async (o) =>
      output(
        await withProject(o.project, 'workflowRun', {
          ...(o.workflow ? { workflowPath: o.workflow } : {}),
          ...(o.flow ? { flowPath: o.flow } : {}),
          ...(o.node ? { nodeId: o.node } : {}),
          ...(o.item ? { itemId: o.item } : {}),
          ...(o.allUnbaked ? { allUnbaked: true } : {}),
          ...(o.scene ? { sceneId: o.scene } : {}),
          ...(o.inbox ? { inboxRequestId: o.inbox } : {}),
          params: JSON.parse(o.params),
          ...(o.seed !== undefined ? { seed: Number(o.seed) } : {}),
          takes: Number(o.takes),
        }),
      ),
    );
  workflowCli
    .command('takes')
    .description('List, inspect or cancel staged takes / active runs')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--action <mode>', 'list | inspect | cancel', 'list')
    .option('--scope <name>', 'Filter by scope/nodeId')
    .option('--take <id>', 'Take ID for inspect')
    .option('--run <id>', 'Run ID for cancel')
    .action(async (o) =>
      output(
        await withProject(o.project, 'workflowTakes', {
          action: o.action,
          ...(o.scope ? { scope: o.scope } : {}),
          ...(o.take ? { takeId: o.take } : {}),
          ...(o.run ? { runId: o.run } : {}),
        }),
      ),
    );
  workflowCli
    .command('accept')
    .description(
      'Accept a staged take into assets/gen/ and bake onto a flow capsule or scene; pass --apply to commit',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--take <id>', 'Staged takeId from workflow run')
    .option('--file <path>', 'Relative media file path (for external agent-inbox output)')
    .option('--flow <path>', 'Flow path')
    .option('--node <id>', 'Target flow capsule or pipeline gen-* node ID')
    .option('--item <id>', 'Target batch item ID on a pipeline gen-* node')
    .option('--slot <kind>', 'visual | voice')
    .option('--fit <policy>', 'trim | fit-speed | extend-shot | freeze-frame')
    .option('--scene <id>', 'Target scene ID')
    .option('--layer <id>', 'Target layer ID')
    .option('--apply', 'Preflight and apply immediately (one undo)')
    .action(async (o) =>
      output(
        await withSession(o.project, async (call) => {
          const plan = await call('workflowAccept', {
            ...(o.take ? { takeId: o.take } : {}),
            ...(o.file ? { sourceFile: o.file } : {}),
            ...(o.flow ? { flowPath: o.flow } : {}),
            ...(o.node ? { nodeId: o.node } : {}),
            ...(o.item ? { itemId: o.item } : {}),
            ...(o.slot ? { slot: o.slot } : {}),
            ...(o.fit ? { fitPolicy: o.fit } : {}),
            ...(o.scene ? { sceneId: o.scene } : {}),
            ...(o.layer ? { layerId: o.layer } : {}),
          });
          if (!o.apply) return plan;
          const preflight = await call('projectPreflight', { ...plan.candidate, visual: false });
          if (!preflight.valid) {
            process.exitCode = 2;
            return { plan, preflight };
          }
          const applied = await call('projectApply', plan.apply);
          return {
            summary: plan.summary,
            assetId: plan.assetId,
            assetPath: plan.assetPath,
            target: plan.target,
            revision: applied.revision ?? applied.snapshot?.revision,
          };
        }),
      ),
    );

  const inboxCli = program
    .command('inbox')
    .description(
      'Canvas requests (画布指令) the person typed in the Studio, for an external AI: list, get, wait (claims the next one), claim, done, ask. Requests live in .vmotion/requests/<id>.json',
    );
  inboxCli
    .command('list')
    .description('List canvas requests (default: open = pending, claimed, question)')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option(
      '--status <status>',
      'open | all | pending | claimed | question | done | cancelled',
      'open',
    )
    .option('--limit <number>', 'Maximum requests', '20')
    .action(async (o) =>
      output(
        await withProject(o.project, 'inboxList', { status: o.status, limit: Number(o.limit) }),
      ),
    );
  inboxCli
    .command('get <id>')
    .description('Read one request with its context pack and question/reply thread')
    .option('-p, --project <directory>', 'Project directory', '.')
    .action(async (id: string, o) => output(await withProject(o.project, 'inboxGet', { id })));
  inboxCli
    .command('wait')
    .description(
      'Wait (≤ 25 s) for the next pending request and claim it, or a reply to your question; request is null on timeout',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--timeout <ms>', 'Long-poll timeout in milliseconds (max 25000)', '20000')
    .action(async (o) =>
      output(await withProject(o.project, 'inboxWait', { timeoutMs: Number(o.timeout) })),
    );
  inboxCli
    .command('claim <id>')
    .description('Claim a pending request')
    .option('-p, --project <directory>', 'Project directory', '.')
    .action(async (id: string, o) => output(await withProject(o.project, 'inboxClaim', { id })));
  inboxCli
    .command('done <id>')
    .description('Finish a claimed request; file changes made while it was claimed are linked to it')
    .option('-p, --project <directory>', 'Project directory', '.')
    .requiredOption('--summary <text>', 'What you changed, one or two sentences')
    .option('--files <list>', 'Comma-separated changed files')
    .action(async (id: string, o) =>
      output(
        await withProject(o.project, 'inboxDone', {
          id,
          summary: o.summary,
          ...(o.files
            ? { changedFiles: String(o.files).split(',').map((f) => f.trim()).filter(Boolean) }
            : {}),
        }),
      ),
    );
  inboxCli
    .command('ask <id>')
    .description(
      'Ask the person a question on the Vmotion Studio card (optional --options for quick choices); --wait blocks for the reply (ms, max 25000)',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .requiredOption('--question <text>', 'The question')
    .option('--options <list>', 'Comma-separated quick choice options shown in Vmotion Studio')
    .option('--wait <ms>', 'Wait for the reply', '0')
    .action(async (id: string, o) =>
      output(
        await withProject(o.project, 'inboxAsk', {
          id,
          question: o.question,
          ...(o.options
            ? { options: String(o.options).split(',').map((s) => s.trim()).filter(Boolean) }
            : {}),
          waitMs: Number(o.wait),
        }),
      ),
    );
}

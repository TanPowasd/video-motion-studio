import type { Command } from 'commander';
import path from 'node:path';
import { VmotionError } from '../../core/model.js';
import { Application } from '../../service/application.js';
import { serveHttp } from '../../service/http.js';
import { servePipe } from '../../service/ipc.js';
import {
  httpUrl,
  localConnectHost,
  parseBindTarget,
  reachableUrls,
} from '../../service/net-address.js';
import {
  parsePublicRemoteUrls,
  remoteBoundRpc,
  remoteCloneProject,
} from '../../service/remote-client.js';
import { generateRemoteToken } from '../../service/remote-coordinator.js';
import { createProjectCommandHelper, output, withProject } from '../shared.js';

type HistoryCliAction =
  | 'log'
  | 'show'
  | 'diff'
  | 'checkout'
  | 'revert'
  | 'branch'
  | 'switch'
  | 'merge';

const historyActions = [
  'log',
  'show',
  'diff',
  'checkout',
  'revert',
  'branch',
  'switch',
  'merge',
] as const;

const planFlag = (o: Record<string, any>) => (o.plan || o.dryRun ? { mode: 'plan' } : {});

/** `history branch|switch|merge` → [method, params]. */
function branchParams(
  action: 'branch' | 'switch' | 'merge',
  target: string | undefined,
  o: Record<string, any>,
): [string, Record<string, unknown>] {
  if (action === 'switch') {
    if (!target)
      throw new VmotionError('TOOL_ARGUMENTS', 'Usage: history switch <branch> [-c] [--force]');
    return [
      'historyRestore',
      {
        action: 'branch_switch',
        branch: target,
        ...(o.create ? { create: true } : {}),
        ...(o.from ? { ref: o.from } : {}),
        ...(o.force ? { force: true } : {}),
        ...planFlag(o),
      },
    ];
  }
  if (action === 'merge') {
    if (o.abort) return ['historyRestore', { action: 'merge_abort', ...planFlag(o) }];
    if (!target) throw new VmotionError('TOOL_ARGUMENTS', 'Usage: history merge <branch> | --abort');
    return [
      'historyRestore',
      {
        action: 'merge',
        branch: target,
        ...(o.message ? { message: o.message } : {}),
        ...planFlag(o),
      },
    ];
  }
  if (!target) return ['historyLog', { action: 'branches' }];
  if (o.delete || o.forceDelete)
    return [
      'historyRestore',
      {
        action: 'branch_delete',
        branch: target,
        ...(o.force || o.forceDelete ? { force: true } : {}),
        ...planFlag(o),
      },
    ];
  if (o.move)
    return [
      'historyRestore',
      { action: 'branch_rename', branch: target, newName: o.move, ...planFlag(o) },
    ];
  return [
    'historyRestore',
    {
      action: 'branch_create',
      branch: target,
      ...(o.from ? { ref: o.from } : {}),
      ...(o.switch ? { switch: true } : {}),
      ...planFlag(o),
    },
  ];
}

function historyParams(action: string, target: string | undefined, o: Record<string, any>) {
  if (action === 'checkout' || action === 'revert')
    return {
      action,
      ref: target ?? 'HEAD',
      ...(o.paths?.length ? { paths: o.paths } : {}),
      ...(o.message ? { message: o.message } : {}),
      ...(o.dryRun ? { dryRun: true } : {}),
    };
  return {
    action,
    ...(action === 'diff'
      ? { ...(o.from ? { from: o.from } : {}), ...(target ? { to: target } : {}) }
      : target
        ? { ref: target }
        : {}),
    ...(o.path ? { path: o.path } : {}),
    ...(o.limit ? { limit: Number(o.limit) } : {}),
    ...(o.patch === false ? { patch: false } : {}),
    ...(o.graph ? { graph: true } : {}),
    ...(o.all ? { all: true } : {}),
    ...(o.branch ? { branch: o.branch } : {}),
  };
}

function historyCommand(parent: Command, action: HistoryCliAction, remote: boolean) {
  const descriptions = {
    log: 'List version-history commits (newest first; --graph draws branch lanes)',
    show: 'Show one commit: author, message, time, changed files and stable-ID targets',
    diff: 'Diff two commits (default: parent of <ref> -> <ref>) with unified hunks',
    checkout: 'Restore the project (or --paths) to a commit as a new undoable commit',
    revert: 'Undo one commit on top of later edits via 3-way merge, as a new commit',
    branch: 'List branches, or create (--from), rename (-m) or delete (-d / -D) <name>',
    switch: 'Switch the working project to a branch (refuses uncommitted changes unless --force)',
    merge: 'Merge <branch> into the current branch (two-parent merge commit), or --abort',
  } as const;
  const arg =
    action === 'branch'
      ? '[name]'
      : action === 'switch' || action === 'merge'
        ? '[branch]'
        : '[ref]';
  const cmd = parent
    .command(`${action} ${arg}`)
    .description(descriptions[action] + (remote ? ' on the remote coordinator' : ''))
    .option('-p, --project <directory>', 'Project directory', '.');
  if (remote)
    cmd.option('--url <url>', 'Remote coordinator URL').option('--token <secret>', 'Bearer token');
  if (action === 'log')
    cmd
      .option('-n, --limit <count>', 'Maximum commits')
      .option('--path <file>', 'Only commits touching this file')
      .option('--graph', 'Print ASCII branch lanes (text; add --json for the structured result)')
      .option('--all', 'Include every branch')
      .option('--branch <name>', 'Start from this branch instead of HEAD')
      .option('--json', 'Structured JSON output even with --graph');
  if (action === 'branch')
    cmd
      .option('--from <ref>', 'Start point for a new branch (default HEAD)')
      .option('-s, --switch', 'Switch to the new branch after creating it')
      .option('-m, --move <newName>', 'Rename <name> to <newName>')
      .option('-d, --delete', 'Delete <name> (must be merged into the current branch)')
      .option('-D, --force-delete', 'Delete <name> even if it is not merged')
      .option('--force', 'With -d: delete even if not merged')
      .option('--plan', 'Preview only');
  if (action === 'switch')
    cmd
      .option('-c, --create', 'Create the branch first')
      .option('--from <ref>', 'With -c: start point (default HEAD)')
      .option('--force', 'Discard uncommitted changes')
      .option('--plan', 'Preview changed files only');
  if (action === 'merge')
    cmd
      .option('--abort', 'Abort the merge in progress and restore the pre-merge state')
      .option('-m, --message <text>', 'Merge commit message')
      .option('--plan', 'Preview changed files and conflicts only');
  if (action === 'diff')
    cmd
      .option('--from <ref>', 'Older side (default: parent of ref)')
      .option('--path <file>', 'Only this file')
      .option('--no-patch', 'Omit unified text hunks');
  if (action === 'checkout') cmd.option('--paths <files...>', 'Restore only these project files');
  if (action === 'checkout' || action === 'revert')
    cmd
      .option('-m, --message <text>', 'Commit message')
      .option('--dry-run', 'Preview changed files only');
  cmd.action(async (target: string | undefined, o: Record<string, any>) => {
    const [method, params] =
      action === 'branch' || action === 'switch' || action === 'merge'
        ? branchParams(action, target, o)
        : [
            action === 'checkout' || action === 'revert' ? 'historyRestore' : 'historyLog',
            historyParams(action, target, o),
          ];
    const result = remote
      ? await remoteBoundRpc<any>(
          path.resolve(o.project),
          { url: o.url, token: o.token },
          method,
          params,
        )
      : await withProject(o.project, method, params);
    if (action === 'log' && o.graph && !o.json && Array.isArray((result as any)?.graph))
      process.stdout.write((result as any).graph.join('\n') + '\n');
    else output(result);
  });
}

export function registerHistoryRemoteCommands(program: Command) {
  const projectCommand = createProjectCommandHelper(program);

  for (const [name, method] of [
    ['remote-status', 'remoteStatus'],
    ['remote-lock', 'remoteLock'],
    ['remote-sync', 'remoteSync'],
    ['remote-render', 'remoteRender'],
  ] as const)
    projectCommand(name, 'Inspect or edit visual content time mapping')
      .requiredOption('--request <file>', 'JSON scene/node/path/frame/clock request')
      .action(async (o) => {
        const { readFile } = await import('node:fs/promises');
        output(await withProject(o.project, method, JSON.parse(await readFile(o.request, 'utf8'))));
      });

  const historyCli = program
    .command('history')
    .description('Persistent Git-like version history of the project (.vmotion/history)');
  for (const action of historyActions) historyCommand(historyCli, action, false);

  const remoteCli = program
    .command('remote')
    .description(
      'Network remote coordination: serve a coordinator, clone, inspect status, manage lease locks, 3-way sync, and remote render',
    );
  remoteCli
    .command('serve')
    .description(
      'Run a network remote coordinator with bearer-token auth, lease locks, sync and remote render',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .option(
      '--host <address>',
      'Bind address: 0.0.0.0 (all IPv4), :: (all IPv4+IPv6, dual-stack), LAN IPv4/IPv6, local hostname, or host:port',
      '127.0.0.1',
    )
    .option('--ipv6-only', 'With an IPv6 bind address such as ::, refuse IPv4 clients')
    .option('--port <number>', 'HTTP port', '4318')
    .option(
      '--public-url <url...>',
      'External domain or domain:port URL(s) to advertise (e.g. https://studio.example.com or ddns.example.com:4318)',
    )
    .option('--token <secret>', 'Editor bearer token (generated automatically when omitted)')
    .option('--viewer-token <secret>', 'Optional read-only viewer bearer token')
    .option('--generate-viewer-token', 'Generate a random read-only viewer bearer token')
    .action(async (o, cmd: Command) => {
      const bindTarget = parseBindTarget(o.host);
      const bindHost = bindTarget.host;
      const explicitCliPort = cmd.getOptionValueSource('port') === 'cli';
      const port = explicitCliPort ? Number(o.port) : (bindTarget.port ?? Number(o.port));
      const publicUrls = parsePublicRemoteUrls(o.publicUrl);
      const editorToken =
        o.token?.trim() || process.env.VMOTION_REMOTE_TOKEN?.trim() || generateRemoteToken();
      const viewerToken =
        o.viewerToken?.trim() || (o.generateViewerToken ? generateRemoteToken() : undefined);
      const app = await new Application(path.resolve(o.project)).open();
      const pipe = await servePipe(app);
      const httpServer = await serveHttp(app, port, path.resolve('dist/client'), {
        host: bindHost,
        ipv6Only: o.ipv6Only === true,
        remote: { publicUrls, editorToken, viewerToken },
      });
      const addr = httpServer.address();
      const actualPort = typeof addr === 'object' && addr ? addr.port : port;
      output({
        url: publicUrls[0] ?? httpUrl(localConnectHost(bindHost), actualPort),
        urls: reachableUrls(bindHost, actualPort, {
          ipv6Only: o.ipv6Only === true,
          publicUrls,
        }),
        ...(publicUrls.length ? { publicUrl: publicUrls[0], publicUrls } : {}),
        bindHost,
        ...(o.ipv6Only ? { ipv6Only: true } : {}),
        port: actualPort,
        project: app.service.snapshot.project.name,
        revision: app.service.snapshot.revision,
        coordinatorId: app.remote.coordinatorId,
        editorToken,
        ...(viewerToken ? { viewerToken } : {}),
      });
      const stop = async () => {
        pipe.close();
        httpServer.closeAllConnections();
        httpServer.close();
        await app.close();
      };
      process.once('SIGINT', () => void stop());
      process.once('SIGTERM', () => void stop());
    });

  remoteCli
    .command('clone [url] [directory]')
    .description('Clone a remote coordinator project and its managed assets into a local directory')
    .option(
      '--url <url>',
      'Remote coordinator URL, domain, or domain:port (e.g. https://studio.example.com or collab.example.com:4318)',
    )
    .option('-p, --project <directory>', 'Destination directory', '.')
    .option('--token <secret>', 'Bearer token (or VMOTION_REMOTE_TOKEN)')
    .option('--save-token', 'Persist token in gitignored .vmotion/remote/auth.json')
    .option('--peer-id <id>', 'Collaborator peer ID')
    .option('--name <name>', 'Collaborator display name')
    .action(async (posUrl: string | undefined, posDir: string | undefined, o) => {
      const targetUrl = o.url ?? posUrl;
      if (!targetUrl) {
        throw new VmotionError(
          'REMOTE_URL',
          'Missing remote coordinator URL; pass <url> or --url <url>',
        );
      }
      output(
        await remoteCloneProject({
          root: posDir ?? o.project,
          url: targetUrl,
          token: o.token,
          saveToken: Boolean(o.saveToken),
          peerId: o.peerId,
          name: o.name,
        }),
      );
    });

  remoteCli
    .command('status')
    .description(
      'Inspect remote coordinator status, active locks, connected peers, and local divergence',
    )
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--url <url>', 'Remote coordinator URL')
    .option('--token <secret>', 'Bearer token')
    .option('--local', 'Inspect local coordinator state only')
    .action(async (o) =>
      output(
        await withProject(o.project, 'remoteStatus', {
          ...(o.url ? { url: o.url } : {}),
          ...(o.token ? { token: o.token } : {}),
          ...(o.local ? { localOnly: true } : {}),
        }),
      ),
    );

  for (const sub of ['pull', 'push', 'sync'] as const) {
    remoteCli
      .command(sub)
      .description(
        sub === 'pull'
          ? 'Pull remote project files and assets with 3-way merge'
          : sub === 'push'
            ? 'Push local project files and assets to the remote coordinator'
            : 'Bidirectionally synchronize local and remote projects via 3-way merge',
      )
      .option('-p, --project <directory>', 'Project directory', '.')
      .option('--url <url>', 'Remote coordinator URL')
      .option('--token <secret>', 'Bearer token')
      .option('--save-token', 'Persist token in gitignored .vmotion/remote/auth.json')
      .option('--strategy <mode>', 'merge, theirs or ours', 'merge')
      .option('--on-conflict <policy>', 'stage or abort')
      .option('--peer-id <id>', 'Collaborator peer ID')
      .option('--name <name>', 'Collaborator display name')
      .option('-m, --message <text>', 'Short change intent for the coordinator journal')
      .option('--plan', 'Produce a candidate plan without committing')
      .option(
        '--branch <name>',
        'Coordinator history branch to sync with (default: its current branch)',
      )
      .action(async (o) =>
        output(
          await withProject(o.project, 'remoteSync', {
            ...(o.branch ? { branch: o.branch } : {}),
            direction: sub,
            mode: o.plan ? 'plan' : 'apply',
            strategy: o.strategy,
            ...(o.onConflict ? { onConflict: o.onConflict } : {}),
            ...(o.url ? { url: o.url } : {}),
            ...(o.token ? { token: o.token } : {}),
            ...(o.saveToken ? { saveToken: true } : {}),
            ...(o.peerId ? { peerId: o.peerId } : {}),
            ...(o.name ? { name: o.name } : {}),
            ...(o.message ? { message: o.message } : {}),
          }),
        ),
      );
  }

  remoteCli
    .command('lock')
    .description('List, acquire, renew or release scoped TTL lease locks on the coordinator')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--action <action>', 'list, acquire, renew or release', 'list')
    .option('--scope <scopes...>', 'Scopes: project, scene:<id>, sequence:<id>, file:<path>')
    .option('--lease <ms>', 'Lease TTL in milliseconds (1000..3600000)')
    .option('--reason <text>', 'Short lock reason')
    .option('--force', 'Force-release locks held by another peer')
    .option('--peer-id <id>', 'Collaborator peer ID')
    .option('--name <name>', 'Collaborator display name')
    .option('--url <url>', 'Remote coordinator URL')
    .option('--token <secret>', 'Bearer token')
    .option('--local', 'Operate on local coordinator locks')
    .action(async (o) =>
      output(
        await withProject(o.project, 'remoteLock', {
          action: o.action,
          ...(o.scope ? { scopes: o.scope } : {}),
          ...(o.lease ? { leaseMs: Number(o.lease) } : {}),
          ...(o.reason ? { reason: o.reason } : {}),
          ...(o.force ? { force: true } : {}),
          ...(o.peerId ? { peerId: o.peerId } : {}),
          ...(o.name ? { name: o.name } : {}),
          ...(o.url ? { url: o.url } : {}),
          ...(o.token ? { token: o.token } : {}),
          ...(o.local ? { localOnly: true } : {}),
        }),
      ),
    );

  remoteCli
    .command('render')
    .description('Start, poll, cancel or download a remote render job on the coordinator')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--action <action>', 'start, status, cancel, list or download', 'list')
    .option('--id <jobId>', 'Remote render job ID')
    .option('--format <format>', 'mp4, png or wav', 'mp4')
    .option('--schedule <mode>', 'serial, auto, split-tracks or split-scenes')
    .option('--start <frame>', 'Start frame')
    .option('--end <frame>', 'End frame')
    .option('--download <path>', 'Relative path under exports/ to save the completed artifact')
    .option('--no-wait', 'Return immediately after starting')
    .option('--url <url>', 'Remote coordinator URL')
    .option('--token <secret>', 'Bearer token')
    .action(async (o) =>
      output(
        await withProject(o.project, 'remoteRender', {
          action: o.action,
          ...(o.id ? { id: o.id } : {}),
          wait: Boolean(o.wait),
          ...(o.download ? { downloadTo: o.download } : {}),
          ...(o.action === 'start'
            ? {
                options: {
                  format: o.format,
                  ...(o.schedule ? { schedule: o.schedule } : {}),
                  ...(o.start ? { start: Number(o.start) } : {}),
                  ...(o.end ? { end: Number(o.end) } : {}),
                },
              }
            : {}),
          ...(o.url ? { url: o.url } : {}),
          ...(o.token ? { token: o.token } : {}),
        }),
      ),
    );

  for (const action of historyActions) historyCommand(remoteCli, action, true);
}

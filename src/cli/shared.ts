import type { Command } from 'commander';
import path from 'node:path';
import { VmotionError } from '../core/model.js';
import { Application } from '../service/application.js';
import { existingService, rpc } from '../service/ipc.js';

export const output = (value: unknown) => {
  process.stdout.write(JSON.stringify(value, null, 2) + '\n');
};

export const fail = (e: unknown) => {
  process.stderr.write(
    JSON.stringify(
      {
        error: {
          code: e instanceof VmotionError ? e.code : 'ERROR',
          message: (e as Error).message,
          details: e instanceof VmotionError ? e.details : undefined,
        },
      },
      null,
      2,
    ) + '\n',
  );
  process.exitCode = 1;
};

export function createProjectCommandHelper(program: Command) {
  return function projectCommand(name: string, description: string) {
    return program
      .command(name)
      .description(description)
      .option('-p, --project <directory>', 'Project directory', '.')
      .option('--json', 'Structured JSON output (also the default)');
  };
}

export async function withProject(root: string, method: string, params: unknown = {}) {
  root = path.resolve(root);
  if (await existingService(root)) return rpc(root, method, params);
  const app = await new Application(root).open(false);
  app.service.defaultOrigin = { kind: 'cli', tool: method };
  try {
    return await app.dispatch(method, params);
  } finally {
    await app.close();
  }
}

export async function withSession<T>(
  root: string,
  work: (call: (method: string, params?: unknown) => Promise<any>) => Promise<T>,
) {
  root = path.resolve(root);
  if (await existingService(root)) return work((method, params = {}) => rpc(root, method, params));
  const app = await new Application(root).open(false);
  app.service.defaultOrigin = { kind: 'cli' };
  try {
    return await work((method, params = {}) => app.dispatch(method, params));
  } finally {
    await app.close();
  }
}

export function renderQualityOptions(o: Record<string, string | undefined>) {
  const quality = Object.fromEntries(
    Object.entries({
      crf: o.crf,
      bitrateKbps: o.bitrate,
      keyframeInterval: o.keyint,
      bitDepth: o.bitDepth,
    })
      .filter(([, v]) => v !== undefined)
      .map(([k, v]) => [k, Number(v)]),
  ) as Record<string, unknown>;
  if (o.preset) quality.preset = o.preset;
  return Object.keys(quality).length ? quality : undefined;
}

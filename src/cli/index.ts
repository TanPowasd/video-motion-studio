#!/usr/bin/env node
import { Command } from 'commander';
import { fail } from './shared.js';
import { packageVersion } from './version.js';
import { registerProjectRenderCommands } from './commands/project-render.js';
import { registerMediaCreativeCommands } from './commands/media-creative.js';
import { registerFlowWorkflowCommands } from './commands/flow-workflow.js';
import { registerHistoryRemoteCommands } from './commands/history-remote.js';

const program = new Command()
  .name('vmotion')
  .description('Local programmable video workstation — external agents welcome')
  .version(packageVersion(import.meta.url));

registerProjectRenderCommands(program);
registerMediaCreativeCommands(program);
registerFlowWorkflowCommands(program);
registerHistoryRemoteCommands(program);

// The CLI always runs with Node-style argv, including Electron's ELECTRON_RUN_AS_NODE runtime.
program.parseAsync(process.argv, { from: 'node' }).catch(fail);

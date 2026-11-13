import { readFile } from 'node:fs/promises';
import type { Command } from 'commander';
import { output, withProject } from '../shared.js';

export function registerBlueprintCommands(program: Command) {
  const bp = program
    .command('blueprint')
    .description(
      'Decompose Sequences, wire motion/transitions/MCP AI requirement nodes, sync to Timeline, and package UE-style Blueprints (.bp.json / .vmbp)',
    );

  bp.command('list')
    .description('List all Blueprints in the project with compile health, AI requirement tasks, and public variables')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--scope <scope>', 'timeline | macro')
    .action(async (o) =>
      output(
        await withProject(o.project, 'blueprintInspect', {
          ...(o.scope ? { scope: o.scope } : {}),
          includeAiTasks: true,
          includeTemplates: true,
        }),
      ),
    );

  bp.command('inspect <file>')
    .description('Inspect one Blueprint file (.bp.json), its AI requirement tasks, variables, graphs and compile diagnostics')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--document', 'Include full Blueprint JSON document', false)
    .action(async (file: string, o) =>
      output(
        await withProject(o.project, 'blueprintInspect', {
          file,
          includeDocument: !!o.document,
          includeAiTasks: true,
        }),
      ),
    );

  bp.command('create <file>')
    .description('Create a starter Timeline Blueprint and apply it to the project')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--name <name>', 'Display name of the Blueprint')
    .action(async (file: string, o) => {
      const planned: any = await withProject(o.project, 'blueprintPlan', {
        file,
        actions: [
          {
            type: 'createStarter',
            ...(o.name ? { name: o.name } : {}),
          },
        ],
      });
      const applied = await withProject(o.project, 'projectApply', {
        planId: planned.plan.planId,
        expectedCandidateRevision: planned.candidateRevision,
        visual: false,
      });
      output({ created: file, ...applied });
    });

  bp.command('decompose <file>')
    .description('Decompose an existing Sequence timeline into a connected UE Blueprint graph')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--sequence <id>', 'Sequence ID to decompose (defaults to active sequence)')
    .option('--name <name>', 'Display name of the Blueprint')
    .action(async (file: string, o) => {
      const planned: any = await withProject(o.project, 'blueprintPlan', {
        file,
        actions: [
          {
            type: 'decomposeTimeline',
            ...(o.sequence ? { sequenceId: o.sequence } : {}),
            ...(o.name ? { name: o.name } : {}),
          },
        ],
      });
      const applied = await withProject(o.project, 'projectApply', {
        planId: planned.plan.planId,
        expectedCandidateRevision: planned.candidateRevision,
        visual: false,
      });
      output({ decomposed: file, ...applied });
    });

  bp.command('run <file>')
    .description('Execute a Timeline Blueprint (Event Build Timeline ▷) and sync clips/motions/transitions to Sequence')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--vars <json>', 'JSON object of public instance variable overrides')
    .option('--vars-file <path>', 'Path to JSON file with public instance variable overrides')
    .option('--sequence <id>', 'Target sequence ID override')
    .option('--plan', 'Return stored candidate plan without committing', false)
    .action(async (file: string, o) => {
      let overrides: Record<string, unknown> | undefined;
      if (o.varsFile) {
        overrides = JSON.parse(await readFile(o.varsFile, 'utf8'));
      } else if (o.vars) {
        overrides = JSON.parse(o.vars);
      }
      output(
        await withProject(o.project, 'blueprintRun', {
          file,
          mode: o.plan ? 'plan' : 'apply',
          ...(overrides ? { instanceOverrides: overrides } : {}),
          ...(o.sequence ? { targetSequenceId: o.sequence } : {}),
        }),
      );
    });

  bp.command('ai-task <action> <file>')
    .description('Manage MCP AI requirement nodes: dispatch | claim | complete | reset')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--node <nodeId>', 'Specific ai.requirement node ID')
    .option('--summary <text>', 'Completion summary written by external AI')
    .option('--scene <sceneId>', 'Bound Scene ID produced by external AI')
    .option('--component <path>', 'Bound TSX component path produced by external AI')
    .option('--asset <assetId>', 'Bound Asset ID produced by external AI')
    .action(async (action: string, file: string, o) => {
      output(
        await withProject(o.project, 'blueprintAiTask', {
          file,
          action,
          ...(o.node ? { nodeId: o.node } : {}),
          ...(o.summary ? { summary: o.summary } : {}),
          ...(o.scene ? { boundSceneId: o.scene } : {}),
          ...(o.component ? { boundComponentPath: o.component } : {}),
          ...(o.asset ? { boundAssetId: o.asset } : {}),
        }),
      );
    });

  bp.command('pack-export <file> <outputPath>')
    .description('Export a portable deterministic .vmbp Blueprint Pack archive')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--no-library', 'Skip saving a copy in .vmotion/blueprint-templates/')
    .action(async (file: string, outputPath: string, o) =>
      output(
        await withProject(o.project, 'blueprintPackExport', {
          file,
          outputPath,
          saveToLibrary: o.library !== false,
        }),
      ),
    );

  bp.command('pack-import <archivePath>')
    .description('Verify and import a .vmbp Blueprint Pack archive into the project')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--overwrite', 'Overwrite existing Blueprint files if present', false)
    .option('--inspect-only', 'Inspect .vmbp manifest without importing', false)
    .option('--plan', 'Return stored candidate plan without applying', false)
    .action(async (archivePath: string, o) => {
      const res: any = await withProject(o.project, 'blueprintPackImport', {
        archivePath,
        overwrite: !!o.overwrite,
        inspectOnly: !!o.inspectOnly,
      });
      if (o.inspectOnly || o.plan) {
        output(res);
        return;
      }
      const applied = await withProject(o.project, 'projectApply', {
        planId: res.plan.planId,
        expectedCandidateRevision: res.candidateRevision,
        visual: false,
      });
      output({ imported: res.pack, ...applied });
    });
}

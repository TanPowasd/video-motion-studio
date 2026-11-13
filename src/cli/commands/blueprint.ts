import { readFile } from 'node:fs/promises';
import type { Command } from 'commander';
import { output, withProject } from '../shared.js';

export function registerBlueprintCommands(program: Command) {
  const bp = program
    .command('blueprint')
    .description(
      'Author, compile, run and package UE-style Film & Component Blueprints (.bp.json / .vmbp)',
    );

  bp.command('list')
    .description('List all Blueprints in the project with compile health and public variables')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--scope <scope>', 'film | component | macro')
    .action(async (o) =>
      output(
        await withProject(o.project, 'blueprintInspect', {
          ...(o.scope ? { scope: o.scope } : {}),
          includeProviders: true,
          includeTemplates: true,
        }),
      ),
    );

  bp.command('inspect <file>')
    .description('Inspect one Blueprint file (.bp.json), its variables, graphs and compile diagnostics')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--document', 'Include full Blueprint JSON document', false)
    .action(async (file: string, o) =>
      output(
        await withProject(o.project, 'blueprintInspect', {
          file,
          includeDocument: !!o.document,
        }),
      ),
    );

  bp.command('create <file>')
    .description('Create a starter Film or Component Blueprint and apply it to the project')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--scope <scope>', 'film | component', 'film')
    .option('--name <name>', 'Display name of the Blueprint')
    .action(async (file: string, o) => {
      const planned: any = await withProject(o.project, 'blueprintPlan', {
        file,
        actions: [
          {
            type: 'createStarter',
            scope: o.scope === 'component' ? 'component' : 'film',
            ...(o.name ? { name: o.name } : {}),
          },
        ],
      });
      const applied = await withProject(o.project, 'projectApply', {
        planId: planned.plan.planId,
        expectedCandidateRevision: planned.candidateRevision,
        visual: false,
      });
      output({ created: file, scope: o.scope, ...applied });
    });

  bp.command('run <file>')
    .description('Execute a Film Blueprint (Event Build Film ▷) and assemble Sequence clips')
    .option('-p, --project <directory>', 'Project directory', '.')
    .option('--vars <json>', 'JSON object of public instance variable overrides')
    .option('--vars-file <path>', 'Path to JSON file with public instance variable overrides')
    .option('--plan', 'Return stored candidate plan without committing', false)
    .option('--bypass-cache', 'Bypass SHA-256 content-hash node cache', false)
    .option('--clear-cache', 'Clear Blueprint cache before running', false)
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
          bypassCache: !!o.bypassCache,
          clearCacheFirst: !!o.clearCache,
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

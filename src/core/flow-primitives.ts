import { z } from 'zod';

export const finite = z.number().finite();
export const nonnegative = finite.nonnegative();
export const positive = finite.positive();

export function collapseZodType<S extends z.ZodTypeAny>(
  schema: S,
): z.ZodType<z.output<S>, z.ZodTypeDef, z.input<S>> {
  return schema;
}

/** Safe identifier usable both as a stable graph ID and as `<id>.json` filename under `nodes/`. */
export const flowNodeIdSchema = z
  .string()
  .min(1)
  .max(80)
  .regex(
    /^[a-zA-Z0-9][a-zA-Z0-9_-]*$/,
    'Flow node IDs must use ASCII letters, digits, underscores or hyphens',
  );

export const flowIdSchema = flowNodeIdSchema;

export const flowCueSchema = z
  .object({
    start: nonnegative,
    end: positive,
    text: z.string().min(1).max(1000),
  })
  .strict()
  .refine((c) => c.end > c.start, 'Cue end must exceed start');

export const flowTimingSchema = z
  .object({
    mode: z.enum(['fixed', 'follow-voice', 'follow-visual', 'bars']).default('fixed'),
    seconds: positive.max(3600).optional(),
    frames: z.number().int().positive().max(216000).optional(),
    bars: positive.max(512).optional(),
    bpm: positive.min(20).max(400).optional(),
    beatsPerBar: z.number().int().min(1).max(16).default(4),
    padStart: nonnegative.max(60).default(0),
    padEnd: nonnegative.max(60).default(0),
    minSeconds: positive.max(3600).optional(),
    maxSeconds: positive.max(3600).optional(),
  })
  .strict()
  .superRefine((t, ctx) => {
    if (
      t.minSeconds !== undefined &&
      t.maxSeconds !== undefined &&
      t.maxSeconds < t.minSeconds
    ) {
      ctx.addIssue({
        code: 'custom',
        message: 'maxSeconds must be greater than or equal to minSeconds',
        path: ['maxSeconds'],
      });
    }
  });

export const flowTransitionSchema = z
  .object({
    type: z.enum(['cut', 'dissolve', 'fade']).default('cut'),
    seconds: nonnegative.max(10).default(0),
  })
  .strict();

export const flowSubtitleSchema = z
  .object({
    mode: z.enum(['none', 'from-voice', 'custom']).default('none'),
    text: z.string().max(4000).optional(),
    cues: z.array(flowCueSchema).max(500).optional(),
    fontSize: positive.min(12).max(240).default(44),
    color: z.string().min(1).max(64).default('#f5f7fb'),
    background: z.string().min(1).max(64).default('rgba(10, 14, 24, 0.72)'),
    yRatio: finite.min(0.05).max(0.95).default(0.86),
  })
  .strict();

export const flowSoundBedSchema = z
  .object({
    assetId: z.string().min(1).max(200),
    volume: finite.min(0).max(4).default(0.45),
    sourceIn: nonnegative.default(0),
    fadeInSeconds: nonnegative.max(30).default(0.3),
    fadeOutSeconds: nonnegative.max(30).default(1.0),
    ducking: z
      .object({
        enabled: z.boolean().default(true),
        reductionDb: finite.min(-40).max(0).default(-10),
        thresholdDb: finite.min(-60).max(0).default(-28),
        attackMs: finite.min(1).max(500).default(25),
        releaseMs: finite.min(10).max(3000).default(280),
      })
      .strict()
      .default({}),
  })
  .strict();

export const flowVariableValueSchema = z.union([
  z.string(),
  finite,
  z.boolean(),
  z.record(z.union([z.string(), finite, z.boolean()])),
]);

export const flowNodeCommonFields = {
  kind: z.literal('flow-node').default('flow-node'),
  version: z.literal(1).default(1),
  id: flowNodeIdSchema,
  name: z.string().min(1).max(240).optional(),
  intent: z.string().max(500).optional(),
  chapter: z.string().min(1).max(240).optional(),
  enabled: z.boolean().default(true),
  locked: z.boolean().default(false),
  pos: z.tuple([finite, finite]).optional(),
};

/**
 * Deterministic pre-bake speech duration estimate from text so `follow-voice` TTS shots
 * already lay out realistic timeline durations before audio generation runs.
 */
export function estimateSpeechSeconds(text: string, speed = 1): number {
  const cleaned = text.trim();
  if (!cleaned) return 1;
  const cjk = (cleaned.match(/[\u3400-\u9fff\uf900-\ufaff\u3040-\u30ff\uac00-\ud7af]/g) ?? [])
    .length;
  const latinWords = cleaned
    .replace(/[\u3400-\u9fff\uf900-\ufaff\u3040-\u30ff\uac00-\ud7af]/g, ' ')
    .split(/\s+/)
    .filter(Boolean).length;
  const pauses = (cleaned.match(/[，,。！？!?；;：:—…]/g) ?? []).length;
  const rawSeconds = cjk / 4.2 + latinWords / 2.6 + pauses * 0.18;
  return Math.max(0.6, Number((rawSeconds / Math.max(0.25, speed)).toFixed(3)));
}

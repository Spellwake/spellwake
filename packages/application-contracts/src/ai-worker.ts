/**
 * Canonical `ai-worker-v2` wire contract between Spellwake's authoritative Rust
 * `NativeGameRuntime` and Cloudflare Dynamic Workers (or Worker + per-seat Durable
 * Objects) AI decision isolates.
 *
 * Rust remains the sole rules, state-custody, and legal-action authority; worker
 * isolates never hold controller custody secrets and only operate on seat-scoped
 * public/revealed views and canonical legal-action surfaces.
 */
import { z } from "zod";
import { playerActionSchema } from "./player-actions.ts";
import { playerBasisSchema } from "./player-primitives.ts";
import { identifierSchema } from "./primitives.ts";

export const AI_WORKER_PROTOCOL_VERSION = "ai-worker-v2" as const;
export const AI_WORKER_DECIDE_PATH = "/v1/ai/decide" as const;
export const AI_WORKER_PROBE_PATH = "/v1/internal/ai/probe" as const;
export const AI_WORKER_PROTOCOL_HEADER = "X-Spellwake-Protocol" as const;
export const AI_WORKER_GAME_SEAT_HEADER = "X-Spellwake-Game-Seat" as const;

export const aiWorkerProtocolVersionSchema = z.literal(
  AI_WORKER_PROTOCOL_VERSION,
);

export const aiWorkerTierSchema = z.enum(["normal", "advanced"]);
export type AiWorkerTier = z.infer<typeof aiWorkerTierSchema>;

export const aiWorkerBoundarySchema = z.enum(["priority", "required-decision"]);
export type AiWorkerBoundary = z.infer<typeof aiWorkerBoundarySchema>;

export const aiWorkerPromptSchema = z.strictObject({
  system: z.string().min(1),
  user: z.string().min(1),
  compactState: z.record(z.string(), z.unknown()),
});
export type AiWorkerPrompt = z.infer<typeof aiWorkerPromptSchema>;

export const aiWorkerDecisionContextSchema = z
  .strictObject({
    attempt: z.number().int().min(1).max(0xffffffff),
    maxAttempts: z.number().int().min(1).max(0xffffffff),
    previousRejection: z.string().nullable().optional(),
    ownRecent: z.array(z.string()),
  })
  .refine(
    (ctx) => ctx.attempt <= ctx.maxAttempts,
    "attempt cannot exceed maxAttempts.",
  );
export type AiWorkerDecisionContext = z.infer<
  typeof aiWorkerDecisionContextSchema
>;

export const aiWorkerDecisionRequestSchema = z
  .strictObject({
    protocolVersion: aiWorkerProtocolVersionSchema,
    gameId: identifierSchema,
    seatId: identifierSchema,
    tier: aiWorkerTierSchema,
    boundary: aiWorkerBoundarySchema,
    basis: playerBasisSchema,
    prompt: aiWorkerPromptSchema,
    responseSchema: z.record(z.string(), z.unknown()),
    context: aiWorkerDecisionContextSchema,
    promptCacheKey: z.string().min(1).nullable().optional(),
  })
  .refine(
    (req) => req.basis.gameId === req.gameId,
    "basis.gameId must match gameId.",
  );
export type AiWorkerDecisionRequest = z.infer<
  typeof aiWorkerDecisionRequestSchema
>;

export const aiWorkerSchedulingSchema = z.strictObject({
  delegatePass: z.boolean(),
  wake: z.array(z.string().min(1)).nullable().optional(),
  maxSkips: z.number().int().min(0).max(0xffffffff).nullable().optional(),
});
export type AiWorkerScheduling = z.infer<typeof aiWorkerSchedulingSchema>;

export const aiWorkerTelemetrySchema = z.strictObject({
  model: z.string().min(1).nullable().optional(),
  effort: z.string().min(1).nullable().optional(),
  latencyMs: z.number().int().min(0).nullable().optional(),
  inputTokens: z.number().int().min(0).nullable().optional(),
  outputTokens: z.number().int().min(0).nullable().optional(),
  cachedInputTokens: z.number().int().min(0).nullable().optional(),
  workerIsolateId: z.string().min(1).nullable().optional(),
});
export type AiWorkerTelemetry = z.infer<typeof aiWorkerTelemetrySchema>;

function hasValidWorkerPlanShape(plan: Record<string, unknown>): boolean {
  const action = plan.action;
  const hasActionObj =
    typeof action === "object" && action !== null && !Array.isArray(action);
  const hasKindStr = typeof plan.kind === "string" && plan.kind.length > 0;
  return hasActionObj || hasKindStr;
}

export const aiWorkerDecisionResponseSchema = z
  .strictObject({
    protocolVersion: aiWorkerProtocolVersionSchema,
    plan: z.record(z.string(), z.unknown()),
    scheduling: aiWorkerSchedulingSchema.nullable().optional(),
    telemetry: aiWorkerTelemetrySchema.nullable().optional(),
  })
  .refine(
    (resp) => hasValidWorkerPlanShape(resp.plan),
    "plan must contain an action object or a non-empty kind string.",
  );
export type AiWorkerDecisionResponse = z.infer<
  typeof aiWorkerDecisionResponseSchema
>;

/**
 * Optional read-only dry-run probe request (`POST /v1/internal/ai/probe`) so a
 * Dynamic Worker isolate can test candidate `PlayerAction`s against the
 * authoritative Rust rules engine without holding custody secrets.
 */
export const aiWorkerProbeRequestSchema = z
  .strictObject({
    gameId: identifierSchema,
    seatId: identifierSchema,
    basis: playerBasisSchema,
    candidates: z.array(playerActionSchema).min(1).max(64),
  })
  .refine(
    (req) => req.basis.gameId === req.gameId,
    "basis.gameId must match gameId.",
  );
export type AiWorkerProbeRequest = z.infer<typeof aiWorkerProbeRequestSchema>;

export const aiWorkerProbeResultSchema = z.strictObject({
  index: z.number().int().min(0).max(0xffffffff),
  legal: z.boolean(),
  reason: z.string().min(1).nullable().optional(),
});
export type AiWorkerProbeResult = z.infer<typeof aiWorkerProbeResultSchema>;

export const aiWorkerProbeResponseSchema = z.strictObject({
  results: z.array(aiWorkerProbeResultSchema).max(64),
});
export type AiWorkerProbeResponse = z.infer<typeof aiWorkerProbeResponseSchema>;

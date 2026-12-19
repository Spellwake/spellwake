/** Human pregame lifecycle intent/status, without provider/source authority. */
import { z } from "zod";
import { amountSchema, identifierSchema, instantSchema } from "./primitives.ts";

export const aiTierSchema = z.enum(["normal", "advanced"]);
export type AiTier = z.infer<typeof aiTierSchema>;

export const revisionRequestSchema = z.strictObject({
  requestId: identifierSchema,
  expectedRevision: amountSchema,
});

export const aiQuotaStatusSchema = z.strictObject({
  accountId: identifierSchema,
  tierName: z.string().min(1).max(64),
  displayUnlimited: z.boolean(),
  dailyLimit: z.number().int().nonnegative().nullable(),
  usedToday: z.number().int().nonnegative(),
  remainingToday: z.number().int().nonnegative().nullable(),
  normalUnlimited: z.literal(true),
  basicCooldown: z.boolean().optional().default(false),
  resetsAt: instantSchema,
});
export type AiQuotaStatus = z.infer<typeof aiQuotaStatusSchema>;

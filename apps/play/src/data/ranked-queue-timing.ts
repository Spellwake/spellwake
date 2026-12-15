import type { SupabaseClient } from "@supabase/supabase-js";
import { identifierSchema } from "@spellwake/application-contracts";
import { z } from "zod";

const waitRange = z
  .strictObject({
    lowSeconds: z.int().min(0).max(300),
    highSeconds: z.int().min(5).max(300),
  })
  .refine(({ lowSeconds, highSeconds }) => lowSeconds <= highSeconds);

export const queueTiming = z.strictObject({
  elapsedSeconds: z
    .int()
    .nonnegative()
    .max(Number.MAX_SAFE_INTEGER / 1000),
  structure: z.enum(["bo1", "bo3"]).nullable(),
  seats: z.int().min(2).max(6).nullable(),
  estimate: waitRange.nullable(),
});

export type WaitRange = z.infer<typeof waitRange>;

/** Optional, owner-scoped telemetry. The matchmaker never waits on this read. */
export function rankedQueueTimingClient(client: SupabaseClient) {
  return async (entry: string, signal: AbortSignal) => {
    const { data, error } = await client
      .schema("app")
      .rpc("read_ranked_queue_timing", {
        p_entry: identifierSchema.parse(entry),
      })
      .abortSignal(signal);
    if (error || !data) return null;
    const timing = queueTiming.safeParse(data);
    if (!timing.success) return null;
    return {
      ...timing.data,
      since: Date.now() - timing.data.elapsedSeconds * 1000,
    };
  };
}

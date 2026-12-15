import type { SupabaseClient } from "@supabase/supabase-js";
import { identifierSchema } from "@spellwake/application-contracts";
import { z } from "zod";

const status = z.strictObject({
  viewer: identifierSchema,
  canceled: z.literal(true).optional(),
  progress: z.record(identifierSchema, z.number().int().min(0).max(100)),
});

export type OpeningLoad = z.infer<typeof status>;

export function openingLoadClient(client: SupabaseClient) {
  return async (gameId: string, progress: number, signal: AbortSignal) => {
    const { data, error } = await client
      .schema("app")
      .rpc("opening_load_status", {
        p_game: identifierSchema.parse(gameId),
        p_progress: progress,
      })
      .abortSignal(signal);
    if (error) return null;
    const parsed = status.safeParse(data);
    return parsed.success ? parsed.data : null;
  };
}

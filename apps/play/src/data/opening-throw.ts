import type { SupabaseClient } from "@supabase/supabase-js";
import { identifierSchema } from "@spellwake/application-contracts";
import { z } from "zod";

const status = z.strictObject({
  viewer: identifierSchema,
  thrown: z.array(identifierSchema).max(6),
});

export function openingThrowClient(client: SupabaseClient) {
  return async (gameId: string, release: boolean, signal: AbortSignal) => {
    const { data, error } = await client.schema("app").rpc("opening_throw_status", {
      p_game: identifierSchema.parse(gameId), p_throw: release,
    }).abortSignal(signal);
    if (error) return null;
    const parsed = status.safeParse(data);
    return parsed.success ? parsed.data : null;
  };
}

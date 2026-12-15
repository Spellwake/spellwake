import type { SupabaseClient } from "@supabase/supabase-js";
import {
  identifierSchema,
  playerPresentationSchema,
} from "@spellwake/application-contracts";

/** Public, current seat cosmetics. Older servers can still show the table with defaults. */
export function matchAppearanceClient(client: SupabaseClient) {
  return async (matchId: string, signal: AbortSignal) => {
    const { data, error } = await client
      .schema("app")
      .rpc("read_match_appearances", {
        p_match: identifierSchema.parse(matchId),
      })
      .abortSignal(signal);
    if (error || !data) return null;
    const parsed = playerPresentationSchema.safeParse(data);
    return parsed.success ? parsed.data : null;
  };
}

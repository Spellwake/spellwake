import {
  deckEntrySchema,
  identifierSchema,
} from "@spellwake/application-contracts";
import type { SupabaseClient } from "@supabase/supabase-js";
import { z } from "zod";

const section = z.enum(["main", "sideboard"]);
const entries = z
  .array(
    z.union([
      deckEntrySchema.extend({ section }),
      z.strictObject({
        customCardRevisionId: identifierSchema,
        section,
        quantity: deckEntrySchema.shape.quantity,
      }),
    ]),
  )
  .max(1000);
export const matchCustomPrefix = "custom:";
const pool = z
  .strictObject({
    revisionId: identifierSchema,
    minimumMain: z.number().int().nonnegative(),
    fixedSize: z.boolean(),
    cardFacts: z.record(identifierSchema, z.object({
      typeLine: z.string().nullish(),
      manaValue: z.number().nullish(),
      manaCost: z.string().nullish(),
      colors: z.array(z.enum(["W", "U", "B", "R", "G"])).nullish(),
    })).optional(),
    customNames: z.record(identifierSchema, z.string().min(1)),
    entries,
  })
  .transform((data) => ({
    ...data,
    entries: data.entries.map((entry) =>
      "customCardRevisionId" in entry
        ? {
            definitionId: matchCustomPrefix + entry.customCardRevisionId,
            printingId: null,
            section: entry.section,
            quantity: entry.quantity,
          }
        : entry,
    ),
  }));

/** The authenticated seat can read and rearrange only its pending match pool.
 * Preparing a list does not answer the decision or publish a library edit. */
export function matchSideboardClient(client: SupabaseClient) {
  const api = client.schema("app");
  return {
    async read(decisionId: string, signal: AbortSignal) {
      const { data, error } = await api
        .rpc("read_match_sideboard", {
          p_decision: identifierSchema.parse(decisionId),
        })
        .abortSignal(signal);
      if (error || !data) throw new Error("Couldn’t read the match deck.");
      return pool.parse(data);
    },
    async prepare(
      decisionId: string,
      revisionId: string,
      list: readonly z.input<typeof deckEntrySchema>[],
    ) {
      const { data, error } = await api.rpc("prepare_match_sideboard", {
        p_decision: identifierSchema.parse(decisionId),
        p_expected: identifierSchema.parse(revisionId),
        p_entries: entries.parse(
          list.map((e) =>
            e.definitionId.startsWith(matchCustomPrefix)
              ? {
                  customCardRevisionId: e.definitionId.slice(
                    matchCustomPrefix.length,
                  ),
                  section: e.section,
                  quantity: e.quantity,
                }
              : e,
          ),
        ),
      });
      if (error || !data) throw new Error("Couldn’t prepare the match deck.");
      return identifierSchema.parse(data);
    },
  };
}

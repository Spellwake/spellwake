import { useMemo } from "react";
import { z } from "zod";
import { useQuery } from "@tanstack/react-query";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import type { DeckLine } from "../../data/deck-draft";
const entries = z.array(z.string());
const rules = z.object({
  sets: entries,
  from: z.string(),
  until: z.string(),
  noUB: z.boolean(),
  noCommander: z.boolean(),
  allow: entries,
  bans: entries,
  rarities: entries,
});
export const poolSchema = z.object({
  id: z.string(),
  name: z.string(),
  count: z.number(),
  rules,
});
export type Pool = z.infer<typeof poolSchema>;
export type Rules = Pool["rules"];
export const empty: Rules = {
  sets: [],
  from: "",
  until: "",
  noUB: false,
  noCommander: false,
  allow: [],
  bans: [],
  rarities: [],
};
export function describe(r: Rules) {
  return [
    r.sets.join(" · ") || "All sets",
    r.from && "From " + r.from,
    r.until && "Through " + r.until,
    r.noUB && "No Universes Beyond",
    r.noCommander && "No Commander sets",
    r.rarities.join(", "),
    r.allow.length > 0 && "Added " + r.allow.join(", "),
    r.bans.length > 0 && "Banned " + r.bans.join(", "),
  ]
    .filter(Boolean)
    .join(" · ");
}
export function usePoolApi() {
  const { state, services } = useAccount();
  const owner = state.status === "ready" ? state.session : null;
  return {
    key: owner?.accountId,
    async call<T>(
      params: Record<string, unknown>,
      schema: z.ZodType<T>,
      signal?: AbortSignal,
    ) {
      if (!owner || !services) throw new Error("Sign in to access card pools.");
      const response = await services.api.cardPools(
        await ownerBearer(services, owner),
        params,
        schema,
        signal,
      );
      if (response.status !== "success")
        throw new Error(
          response.status === "fail" && typeof response.data.pool === "string"
            ? response.data.pool
            : "Couldn’t load card pools.",
        );
      return response.data;
    },
  };
}
export function usePoolQuery<T>(
  params: Record<string, unknown>,
  schema: z.ZodType<T>,
  enabled: boolean,
  cacheKey: unknown = params,
) {
  const api = usePoolApi();
  return useQuery({
    queryKey: ["card-pools", api.key, cacheKey],
    enabled: enabled && !!api.key,
    retry: false,
    staleTime: 30000,
    queryFn: ({ signal }) => api.call(params, schema, signal),
  });
}
export function useEligibleDecks<T extends { revisionId: string }>(
  id: string | null | undefined,
  decks: readonly T[],
) {
  const result = usePoolQuery(
    { action: "check", id },
    z.object({ eligible: entries }),
    !!id,
    ["check", id, decks.map((d) => d.revisionId)],
  );
  return useMemo(() => {
    if (!id) return decks;
    const eligible = new Set(result.data?.eligible);
    return decks.filter((d) => eligible.has(d.revisionId));
  }, [decks, id, result.data]);
}
export function useOutsidePool(id: string | null, lines: readonly DeckLine[]) {
  const active = lines.filter((l) => l.section !== "considering");
  const cards = [
    ...new Set(active.flatMap((l) => (l.card ? [l.card.definitionId] : []))),
  ].sort();
  const result = usePoolQuery(
    { action: "outside", id, cards },
    z.object({ outside: entries }),
    !!id && cards.length > 0,
  );
  return useMemo(() => {
    const outside = new Set(result.data?.outside);
    const excluded = new Set<string>();
    const issues: string[] = [];
    if (id) {
      if (result.isError) issues.push("Couldn’t verify pool eligibility.");
      else if (cards.length && !result.data) issues.push("Checking card pool…");
      else
        for (const line of lines) {
          if (
            line.section === "considering" ||
            (line.card && !outside.has(line.card.definitionId))
          )
            continue;
          excluded.add(line.id);
          issues.push(line.name + " is outside the selected pool.");
        }
    }
    return { issues, excluded };
  }, [result.data, result.isError, id, lines, cards.length]);
}

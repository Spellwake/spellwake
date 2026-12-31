import { toast } from "@spellwake/ui";
import { useEffect, useMemo } from "react";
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
  basicLands: z.boolean().optional(),
  baseFormatId: z.string().optional(),
  baseName: z.string().optional(),
  allow: entries,
  bans: entries,
  rarities: entries,
});
export const poolSchema = z.object({
  id: z.string(),
  code: z.string(),
  owned: z.boolean().optional(),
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
  basicLands: true,
  allow: [],
  bans: [],
  rarities: [],
};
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
      if (!owner || !services) throw new Error("Sign in to access formats.");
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
            : "Couldn’t load formats.",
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
    staleTime: params.action === "read" ? 0 : 30000,
    refetchOnWindowFocus: params.action === "list" ? "always" : false,
    refetchInterval: params.action === "list" ? 60000 : false,
    queryFn: ({ signal }) => api.call(params, schema, signal),
  });
}
export function useSavedFormats(enabled: boolean) {
  const result = usePoolQuery(
    { action: "list" },
    z.object({ pools: z.array(poolSchema) }),
    enabled,
  );
  useEffect(() => {
    if (enabled && result.isError)
      toast.error("Couldn’t load saved formats.", { id: "format-list-error" });
  }, [enabled, result.isError]);
  return result;
}
export function formatOptions(
  pools: readonly {
    id: string;
    name: string;
    code?: string;
    baseName?: string;
    rules?: Rules;
  }[],
  formats: readonly { name: string }[],
) {
  const names = new Set(formats.map((f) => f.name.toLowerCase()));
  const duplicates = new Set<string>();
  for (const p of pools) {
    const name = p.name.toLowerCase();
    if (names.has(name)) duplicates.add(name);
    names.add(name);
  }
  const suffix = (pool: (typeof pools)[number]) => {
    // A pinned deck and the current format can share a code and a name.
    if (
      pool.code &&
      pools.some((other) => other.id !== pool.id && other.code === pool.code)
    )
      return pool.id.slice(0, 6);
    const base = pool.baseName ?? pool.rules?.baseName;
    return base &&
      !pools.some(
        (other) =>
          other.id !== pool.id &&
          other.name.toLowerCase() === pool.name.toLowerCase() &&
          (other.baseName ?? other.rules?.baseName) === base,
      )
      ? base
      : (pool.code ?? pool.id).slice(0, 6);
  };
  return [...pools]
    .sort((a, b) => a.name.localeCompare(b.name))
    .map((p) => ({
      value: p.id,
      label: duplicates.has(p.name.toLowerCase())
        ? p.name + " · " + suffix(p)
        : p.name,
    }));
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
  const compatible = useMemo(() => {
    if (!id) return decks;
    const eligible = new Set(result.data?.eligible);
    return decks.filter((d) => eligible.has(d.revisionId));
  }, [decks, id, result.data]);
  return {
    decks: compatible,
    pending: !!id && result.isPending,
    error: !!id && result.isError,
    retry: result.refetch,
  };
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
      if (result.isError) issues.push("Couldn’t verify format eligibility.");
      else if (cards.length && !result.data) return { issues, excluded };
      else
        for (const line of lines) {
          if (
            line.section === "considering" ||
            (line.card && !outside.has(line.card.definitionId))
          )
            continue;
          excluded.add(line.id);
          issues.push(line.name + " is outside the selected format.");
        }
    }
    return { issues, excluded };
  }, [result.data, result.isError, id, lines, cards.length]);
}

export function useFormatName(
  table:
    | { cardPoolId?: string | null; cardPoolName?: string | null }
    | null
    | undefined,
  base: string | null,
) {
  const id = table?.cardPoolId;
  const { data } = usePoolQuery(
    { action: "read", id },
    poolSchema,
    !!id && !table?.cardPoolName,
  );
  return id ? (table?.cardPoolName ?? data?.name ?? base) : base;
}

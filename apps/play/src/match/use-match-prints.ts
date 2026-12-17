import type { PlayerObject } from "@spellwake/application-contracts";
import { useQueries } from "@tanstack/react-query";
import { useMemo } from "react";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { matchPrint, type MatchPrints } from "./match-prints";

/** Request only printings visible in this live, spectator or replay snapshot. */
export function useMatchPrints(objects?: readonly PlayerObject[]): MatchPrints {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const chunks = useMemo(() => {
    const printingToDef = new Map<string, string | null>();
    for (const { identity } of objects ?? []) {
      if (identity.kind === "known" && identity.printingId) {
        printingToDef.set(identity.printingId, identity.definitionId ?? null);
      }
    }
    const sorted = [...printingToDef.keys()].sort();
    return Array.from({ length: Math.ceil(sorted.length / 50) }, (_, page) => {
      const printingIds = sorted.slice(page * 50, page * 50 + 50);
      const definitionIds = [
        ...new Set(
          printingIds
            .map((pid) => printingToDef.get(pid))
            .filter((did): did is string => Boolean(did)),
        ),
      ].sort();
      return { printingIds, definitionIds };
    });
  }, [objects]);
  return useQueries({
    queries: chunks.map(({ printingIds, definitionIds }) => ({
      queryKey: [
        "match-prints",
        owner?.accountId,
        owner?.sessionId,
        printingIds,
        definitionIds,
      ],
      enabled: !!owner && !!services,
      staleTime: Infinity,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner || !services) return [];
        // The catalogue includes promoTypes (e.g. galaxyfoil), border color,
        // and the full combined definition typeLine (e.g. Battle // Creature).
        const res = await services.api.catalogue(
          await ownerBearer(services, owner),
          { definitionIds, printingIds },
          signal,
        );
        if (res.status !== "success") throw new Error("Could not load match printings.");
        const typeLineByDef = new Map(
          res.data.cards.map((c) => [c.id, c.typeLine ?? null] as const),
        );
        return res.data.printings.map(
          (p) =>
            [
              p.id,
              matchPrint({
                ...p,
                typeLine: typeLineByDef.get(p.definitionId) ?? null,
              }),
            ] as const,
        );
      },
    })),
    combine: (results) => new Map(results.flatMap((r) => r.data ?? [])),
  });
}

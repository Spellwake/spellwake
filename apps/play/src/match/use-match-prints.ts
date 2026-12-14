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
    const ids = new Set<string>();
    for (const { identity } of objects ?? []) {
      if (identity.kind === "known" && identity.printingId) ids.add(identity.printingId);
    }
    const sorted = [...ids].sort();
    return Array.from({ length: Math.ceil(sorted.length / 50) }, (_, page) =>
      sorted.slice(page * 50, page * 50 + 50),
    );
  }, [objects]);
  return useQueries({
    queries: chunks.map((printingIds) => ({
      queryKey: ["match-prints", owner?.accountId, owner?.sessionId, printingIds],
      enabled: !!owner && !!services,
      staleTime: Infinity,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner || !services) return [];
        // The catalogue includes promoTypes (e.g. galaxyfoil) and border color.
        // cardMetadata alone only identifies the stock as foil.
        const res = await services.api.catalogue(
          await ownerBearer(services, owner),
          { definitionIds: [], printingIds },
          signal,
        );
        if (res.status !== "success") throw new Error("Could not load match printings.");
        return res.data.printings.map((p) => [p.id, matchPrint(p)] as const);
      },
    })),
    combine: (results) => new Map(results.flatMap((r) => r.data ?? [])),
  });
}

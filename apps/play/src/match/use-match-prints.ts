import type { PlayerObject } from "@spellwake/application-contracts";
import { useQueries } from "@tanstack/react-query";
import { useMemo, useRef } from "react";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { matchPrint, matchesPrintCardName, missingCopyNames, visibleMatchPrints, type MatchPrints } from "./match-prints";

/** Request only printings visible in this live, spectator or replay snapshot. */
export function useMatchPrints(objects?: readonly PlayerObject[]): MatchPrints {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const sessionKey = `${owner?.accountId ?? ""}:${owner?.sessionId ?? ""}`;
  // Preserve discovered printing order and resolved printing metadata across
  // snapshots so drawing or casting a new card never invalidates prior 50-card
  // query keys or flashes existing battlefield/hand art blank while fetching.
  const stableRef = useRef<{
    sessionKey: string;
    order: string[];
    printingToDef: Map<string, string | null>;
    resolved: Map<string, ReturnType<typeof matchPrint>>;
  }>({
    sessionKey: "",
    order: [],
    printingToDef: new Map(),
    resolved: new Map(),
  });
  if (stableRef.current.sessionKey !== sessionKey) {
    stableRef.current = {
      sessionKey,
      order: [],
      printingToDef: new Map(),
      resolved: new Map(),
    };
  }
  const chunks = useMemo(() => {
    const store = stableRef.current;
    const defOnly = new Set<string>();
    for (const object of objects ?? []) {
      const { identity } = object;
      if (identity.kind !== "known") continue;
      if (identity.printingId) {
        if (!store.printingToDef.has(identity.printingId)) {
          store.order.push(identity.printingId);
          store.printingToDef.set(identity.printingId, identity.definitionId ?? null);
        } else if (
          identity.definitionId &&
          !store.printingToDef.get(identity.printingId)
        ) {
          store.printingToDef.set(identity.printingId, identity.definitionId);
        }
      } else if (
        !identity.customCardRevisionId &&
        identity.definitionId &&
        !/^(?:Token|Plane|Phenomenon|Ongoing Scheme|Scheme)\b/i.test(
          identity.characteristics.typeLine,
        )
      ) {
        defOnly.add(identity.definitionId);
      }
    }
    for (const did of store.printingToDef.values()) {
      if (did) defOnly.delete(did);
    }
    const printingChunks = Array.from(
      { length: Math.ceil(store.order.length / 50) },
      (_, page) => {
        const printingIds = store.order.slice(page * 50, page * 50 + 50);
        const definitionIds = [
          ...new Set(
            printingIds
              .map((pid) => store.printingToDef.get(pid))
              .filter((did): did is string => Boolean(did)),
          ),
        ].sort();
        return { printingIds, definitionIds };
      },
    );
    const defOnlyIds = [...defOnly].sort();
    return { printingChunks, defOnlyIds };
  }, [objects, sessionKey]);
  const entries = useQueries({
    queries: [
      ...chunks.printingChunks.map(({ printingIds, definitionIds }) => ({
        queryKey: [
          "match-prints",
          owner?.accountId,
          owner?.sessionId,
          printingIds,
          definitionIds,
        ],
        enabled: !!owner && !!services,
        staleTime: Infinity,
        retry: 4,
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
          const cardByDef = new Map(
            res.data.cards.map((c) => [c.id, c] as const),
          );
          const entries: [string, ReturnType<typeof matchPrint>][] = [];
          for (const p of res.data.printings) {
            const card = cardByDef.get(p.definitionId);
            const print = matchPrint({
              ...p,
              name: card?.name ?? null,
              typeLine: card?.typeLine ?? null,
            });
            entries.push([p.id, print]);
            entries.push(["def:" + p.definitionId, print]);
          }
          return entries;
        },
      })),
      // Plain-name imported decks store `printing_id = NULL` on deck entries; resolve a
      // default printing per definitionId so they render full artwork in-match too.
      ...chunks.defOnlyIds.map((definitionId) => ({
        queryKey: [
          "match-prints-def",
          owner?.accountId,
          owner?.sessionId,
          definitionId,
        ],
        enabled: !!owner && !!services,
        staleTime: Infinity,
        retry: 4,
        queryFn: async ({ signal }: { signal: AbortSignal }) => {
          if (!owner || !services) return [];
          const res = await services.api.printings(
            await ownerBearer(services, owner),
            definitionId,
            undefined,
            signal,
          );
          if (res.status !== "success") {
            throw new Error("Could not load card printing.");
          }
          if (res.data.items.length === 0) return [];
          const preferred =
            res.data.items.find((item) => item.finish === "nonfoil") ??
            res.data.items[0]!;
          const labels = await services.api.catalogue(
            await ownerBearer(services, owner),
            { definitionIds: [definitionId], printingIds: [] },
            signal,
          );
          const card = labels.status === "success"
            ? labels.data.cards.find((c) => c.id === definitionId)
            : undefined;
          const print = matchPrint({ ...preferred, name: card?.name, typeLine: card?.typeLine });
          return [["def:" + definitionId, print]] as [
            string,
            ReturnType<typeof matchPrint>,
          ][];
        },
      })),
    ],
    combine: (results) => results.flatMap((r) => r.data ?? []),
  });
  const visible = useMemo(() => {
    const resolved = stableRef.current.resolved;
    for (const [key, value] of entries) resolved.set(key, value);
    return visibleMatchPrints(resolved, objects ?? []);
  }, [entries, objects, sessionKey]);

  const missing = useMemo(() => missingCopyNames(visible, objects ?? []), [visible, objects]);
  const copies = useQueries({
    // The deck-import resolver indexes only front names. The catalogue also
    // searches reverse faces. Require an exact face before using a result.
    queries: missing.map((name) => ({
      queryKey: ["match-copy-print", owner?.accountId, owner?.sessionId, name],
      enabled: !!owner && !!services,
      gcTime: 0,
      staleTime: Infinity,
      retry: 1,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner || !services) return null;
        const result = await services.api.searchCardsRich(
          await ownerBearer(services, owner),
          { query: name, uniqueCards: true, limit: 50 },
          signal,
        );
        if (result.status !== "success") throw new Error("Could not load a copied face.");
        const card = result.data.items.find((item) => matchesPrintCardName(item.name, name));
        if (!card) return null;
        return matchPrint({ ...card, set: { code: card.setCode } });
      },
    })),
    combine: (results) => results.map((r) => r.data),
  });
  return useMemo(() => {
    if (!copies.length) return visible;
    const now = new Map(visible);
    for (const [index, name] of missing.entries()) {
      const print = copies[index];
      if (print?.cardName && matchesPrintCardName(print.cardName, name)) {
        now.set("name:" + name.trim().toLowerCase(), print);
      }
    }
    return now;
  }, [visible, copies, missing]);
}

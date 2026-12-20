import { useQuery } from "@tanstack/react-query";
import type { PlayerDomain } from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { disclosedPrints } from "./decision-display";
import type { MatchPrints } from "./match-prints";

/** Scry and search can disclose names without putting the library into
 * visibleObjects. Resolve just those names, in bounded catalogue batches. */
export function useDecisionPrints(
  domain: PlayerDomain,
  prints?: MatchPrints,
  faces?: ReadonlyMap<string, string>,
) {
  const { state, services } = useAccount();
  const owner = state.status === "ready" ? state.session : null;
  const options = domain.kind === "library-top" ? domain.inspected
    : domain.kind === "library-search" ? domain.eligible
    : domain.kind === "ordering" ? domain.labels : [];
  const names = [...new Set(options.map(({ label }) => label))];
  const local = disclosedPrints(prints, names);
  const missing = domain.kind === "library-top" || domain.kind === "library-search"
    ? names.filter((name) => !local.has(name) && !faces?.has(name)).sort()
    : [];
  const { data } = useQuery({
    queryKey: ["decision-prints", owner?.accountId, owner?.sessionId, missing],
    enabled: !!owner?.accountId && !!services && missing.length > 0,
    gcTime: 0,
    staleTime: Infinity,
    retry: 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const bearer = await ownerBearer(services, owner);
      const urls: [string, string][] = [];
      for (let start = 0; start < missing.length; start += 100) {
        const batch = missing.slice(start, start + 100);
        const ids = await services.api.resolveCardNames(bearer, batch, signal);
        if (ids.status !== "success") throw new Error("Could not resolve card names.");
        const resolved = ids.data.items.filter((item) =>
          item.state === "resolved" && item.definitionId && batch.includes(item.name),
        );
        if (!resolved.length) continue;
        const metadata = await services.api.cardMetadata(bearer, {
          definitionIds: [...new Set(resolved.flatMap((item) =>
            item.definitionId && !item.printingId ? [item.definitionId] : [],
          ))],
          printingIds: [...new Set(resolved.flatMap((item) =>
            item.printingId ? [item.printingId] : [],
          ))],
        }, signal);
        if (metadata.status !== "success") throw new Error("Could not load card faces.");
        for (const item of resolved) {
          const print = item.printingId
            ? metadata.data.printings.find((entry) => entry.printingId === item.printingId)
            : metadata.data.definitions.find((entry) => entry.definitionId === item.definitionId);
          if (print?.imageUrl) urls.push([item.name, print.imageUrl]);
        }
      }
      return urls;
    },
  });
  for (const [name, url] of data ?? []) if (missing.includes(name)) local.set(name, url);
  return local;
}

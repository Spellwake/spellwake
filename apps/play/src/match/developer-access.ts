import { queryOptions, type QueryClient } from "@tanstack/react-query";
import { localDevelopmentOrigin } from "./table-panels";

interface DeveloperScope {
  development: boolean;
  pageOrigin: string;
  apiOrigin: string;
  accountId: string;
  sessionId: string;
  gameId: string;
  contextId: string;
  viewerSeatId: string;
  connection: number;
  live: boolean;
  active: boolean;
}

/** A prior seat or live connection cannot authorize a new observation. */
export function developerScope(scope: DeveloperScope): string | null {
  if (!scope.development || !scope.live || !scope.active ||
    !localDevelopmentOrigin(scope.pageOrigin) || !localDevelopmentOrigin(scope.apiOrigin)) return null;
  return JSON.stringify([scope.apiOrigin, scope.accountId, scope.sessionId, scope.gameId,
    scope.contextId, scope.viewerSeatId, scope.connection]);
}

const accessKey = (scope: string | null) => ["developer-access", scope] as const;

export function developerAccessOptions(scope: string | null, check: (signal: AbortSignal) => Promise<boolean>) {
  return queryOptions({
    queryKey: accessKey(scope),
    enabled: scope !== null,
    queryFn: async ({ signal }) => {
      try {
        return await check(signal);
      } catch {
        return false;
      }
    },
    retry: false,
    staleTime: 0,
    gcTime: 0,
    refetchOnWindowFocus: true,
    refetchOnReconnect: true,
    // Also notice service changes on a healthy stream without probing on each frame.
    refetchInterval: 30_000,
  });
}

/** An earlier empty search must never re-authorize a rejected operation. */
export function revokeDeveloperAccess(client: QueryClient, scope: string | null) {
  if (scope === null) return;
  const queryKey = accessKey(scope);
  void client.cancelQueries({ queryKey, exact: true });
  if (client.getQueryState(queryKey)) client.setQueryData(queryKey, false);
}

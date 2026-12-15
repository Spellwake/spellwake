import { useQuery } from "@tanstack/react-query";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { gameRows } from "../match/match-series";
import { verifyGameReveal } from "../match/shuffle-verifier";

/** Only fetch proofs when the player opens this finished match in History. */
export function useMatchVerification(matchId: string) {
  const { state, services } = useAccount();
  const session = state.status === "ready" ? state.session : null;
  return useQuery({
    queryKey: [
      "history-verification",
      session?.accountId,
      session?.sessionId,
      matchId,
    ],
    enabled: !!session?.accountId && !!services,
    retry: false,
    staleTime: 0,
    queryFn: async ({ signal }) => {
      if (!session?.accountId || !services)
        throw new Error("Sign in to verify.");
      const bearer = await ownerBearer(services, {
        ...session,
        accountId: session.accountId,
      });
      const games = await services.api.matchGames(
        bearer,
        matchId,
        null,
        50,
        signal,
      );
      if (games.status !== "success" || !Array.isArray(games.data.items))
        throw new Error("Games unavailable.");
      const rows = gameRows(games.data.items);
      if (rows.length !== games.data.items.length || games.data.nextCursor)
        throw new Error("Incomplete game list.");
      const results = await Promise.allSettled(
        rows.map(async ({ id }) => {
          const read = await services.api.gameEntropyReveal(bearer, id, signal);
          return read.status === "success"
            ? verifyGameReveal(id, read.data)
            : null;
        }),
      );
      return results.map((result, i) => ({
        id: rows[i]!.id,
        check: result.status === "fulfilled" ? result.value : null,
      }));
    },
  });
}

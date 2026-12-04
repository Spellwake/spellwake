import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { eventSummarySchema } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";

export type ActiveSystemEventSummary = {
  readonly id: string;
  readonly title: string;
};

const UPCOMING_JOIN_WINDOW_MS = 15 * 60 * 1000;

/**
 * Watches for an active, joinable system-hosted event (`system_scheduled` or
 * `system_queue` in `lobby`, or starting within 15 minutes) so the header can
 * surface a one-click join badge beside League.
 */
export function useActiveSystemEvent(): ActiveSystemEventSummary | null {
  const { state, services } = useAccount();
  const owner = useMemo(
    () =>
      state.status === "ready" && state.session.state !== "needs_registration"
        ? state.session
        : null,
    [state],
  );

  const query = useQuery({
    queryKey: ["shell-active-system-event", owner?.accountId, owner?.sessionId],
    enabled: Boolean(owner && services),
    staleTime: 30_000,
    refetchInterval: 60_000,
    retry: false,
    queryFn: async ({ signal }): Promise<ActiveSystemEventSummary | null> => {
      if (!owner || !services) return null;
      const bearer = await ownerBearer(services, owner);
      const res = await services.api.listEvents(bearer, { limit: 20 }, signal);
      if (res.status !== "success") return null;
      const now = Date.now();
      for (const raw of res.data.events) {
        const parsed = eventSummarySchema.safeParse(raw);
        if (!parsed.success) continue;
        const ev = parsed.data;
        if (ev.origin !== "system_scheduled" && ev.origin !== "system_queue") {
          continue;
        }
        if (ev.state === "lobby") {
          return { id: ev.id, title: ev.title };
        }
        if (ev.state === "scheduled" && ev.startsAt) {
          const startsMs = Date.parse(ev.startsAt);
          if (
            Number.isFinite(startsMs) &&
            startsMs - now <= UPCOMING_JOIN_WINDOW_MS &&
            startsMs >= now - 5 * 60 * 1000
          ) {
            return { id: ev.id, title: ev.title };
          }
        }
      }
      return null;
    },
  });

  return query.data ?? null;
}

import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { z } from "zod";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { SYSTEM_EVENT_OPEN_WINDOW_MS } from "../../league/event-calendar";

export type ActiveSystemEventSummary = {
  readonly id: string;
  readonly title: string;
  readonly to?: string;
};

type QueriedSystemEvent = ActiveSystemEventSummary & {
  readonly lobbyExpiresMs: number | null;
};

/**
 * Accepts both raw PostgREST snake_case rows from `GET /v1/events` and
 * camelCase DTOs so the quick-join badge works regardless of wire casing.
 */
const activeSystemEventRowSchema = z
  .object({
    id: z.string().min(1),
    title: z.string().min(1),
    origin: z.string().min(1),
    state: z.string().min(1),
    lobby_expires_at: z.string().nullable().optional(),
    lobbyExpiresAt: z.string().nullable().optional(),
    starts_at: z.string().nullable().optional(),
    startsAt: z.string().nullable().optional(),
  })
  .passthrough();

function resolveLobbyWindow(
  startsAt: string | null | undefined,
  lobbyExpiresAt: string | null | undefined,
  nowMs: number,
): { open: boolean; expiresMs: number | null } {
  const startMs = startsAt ? Date.parse(startsAt) : NaN;
  if (Number.isFinite(startMs) && startMs > nowMs) {
    return { open: false, expiresMs: null };
  }
  const explicitExpiresMs = lobbyExpiresAt ? Date.parse(lobbyExpiresAt) : NaN;
  const expiresMs = Number.isFinite(explicitExpiresMs)
    ? explicitExpiresMs
    : Number.isFinite(startMs)
      ? startMs + SYSTEM_EVENT_OPEN_WINDOW_MS
      : null;
  if (expiresMs !== null && expiresMs <= nowMs) {
    return { open: false, expiresMs };
  }
  return { open: true, expiresMs };
}

/**
 * Watches for an active, open system-hosted event (`system_scheduled` or
 * `system_queue` currently in `lobby` within its 30-minute open window) so
 * the header can surface a one-click join badge beside League. Never surfaces
 * before `starts_at` or after `lobby_expires_at`.
 */
export function useActiveSystemEvent(): ActiveSystemEventSummary | null {
  const { state, services } = useAccount();
  const queryClient = useQueryClient();
  const owner = useMemo(
    () =>
      state.status === "ready" && state.session.state !== "needs_registration"
        ? state.session
        : null,
    [state],
  );

  const lastCalendarFallbackRef = useRef<number>(0);

  const query = useQuery({
    queryKey: ["shell-active-system-event", owner?.accountId, owner?.sessionId],
    enabled: Boolean(owner && services),
    staleTime: 45_000,
    refetchInterval: 90_000,
    retry: false,
    queryFn: async ({ signal }): Promise<QueriedSystemEvent | null> => {
      if (!owner || !services) return null;
      const bearer = await ownerBearer(services, owner);
      const nowMs = Date.now();

      const res = await services.api.listEvents(
        bearer,
        { state: "lobby", limit: 20 },
        signal,
      );
      if (res.status === "success") {
        for (const raw of res.data.events) {
          const parsed = activeSystemEventRowSchema.safeParse(raw);
          if (!parsed.success) continue;
          const ev = parsed.data;
          if (
            ev.origin !== "system_scheduled" &&
            ev.origin !== "system_queue"
          ) {
            continue;
          }
          if (ev.state !== "lobby") continue;
          const expiresAt = ev.lobbyExpiresAt ?? ev.lobby_expires_at ?? null;
          const startsAt = ev.startsAt ?? ev.starts_at ?? null;
          const win = resolveLobbyWindow(startsAt, expiresAt, nowMs);
          if (!win.open) continue;
          return { id: ev.id, title: ev.title, lobbyExpiresMs: win.expiresMs };
        }
      }

      // Check the calendar RPC as fallback (and to self-heal scheduled lobbies
      // on local dev instances without pg_cron before visiting /league/events),
      // throttled to at most once every 5 minutes when no open lobby is listed.
      if (nowMs - lastCalendarFallbackRef.current < 5 * 60_000) {
        return null;
      }
      lastCalendarFallbackRef.current = nowMs;
      const fromIso = new Date(nowMs - 60 * 60_000).toISOString();
      const untilIso = new Date(nowMs + 60 * 60_000).toISOString();
      const cal = await services.api.collectionEventCalendar(
        bearer,
        { from: fromIso, until: untilIso },
        signal,
      );
      if (cal.status === "success") {
        for (const occ of cal.data.occurrences) {
          if (occ.state === "open" && occ.unifiedEventId) {
            const win = resolveLobbyWindow(
              occ.startsAt,
              occ.lobbyExpiresAt,
              nowMs,
            );
            if (!win.open) continue;
            return {
              id: occ.unifiedEventId,
              title: occ.title,
              lobbyExpiresMs: win.expiresMs,
            };
          }
        }
      }
      return null;
    },
  });

  // Drop the header badge the instant its 30-minute lobby window expires.
  const [expiredId, setExpiredId] = useState<string | null>(null);
  const queried = query.data ?? null;
  const expiresMs = queried?.lobbyExpiresMs ?? null;
  const queriedId = queried?.id ?? null;

  useEffect(() => {
    setExpiredId(null);
    if (!queriedId || expiresMs === null) return;
    const delayMs = expiresMs - Date.now();
    if (delayMs <= 0) {
      setExpiredId(queriedId);
      return;
    }
    const timer = window.setTimeout(() => {
      setExpiredId(queriedId);
      if (owner) {
        void queryClient.invalidateQueries({
          queryKey: ["shell-active-system-event", owner.accountId],
        });
      }
    }, delayMs + 50);
    return () => window.clearTimeout(timer);
  }, [queriedId, expiresMs, owner, queryClient]);

  if (!queried || queried.id === expiredId) {
    return null;
  }
  if (queried.lobbyExpiresMs !== null && queried.lobbyExpiresMs <= Date.now()) {
    return null;
  }
  return { id: queried.id, title: queried.title };
}

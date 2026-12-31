import { useCallback, useMemo } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import {
  inventoryQueryOptions,
  marketQueryOptions,
  type EconomyReadScope,
} from "../data/economy-queries";
import { eventsCalendarWindow } from "../league/event-calendar";

const CHUNK_RETRY_DELAYS_MS = [300, 800, 1600] as const;

const retryingStylesheets = new Set<string>();

/**
 * Retries any failed Vite lazy-chunk `<link rel="stylesheet">` tags with
 * exponential backoff so a transient single-hit CSS preload drop does not
 * leave a lazy modal or route permanently unstyled.
 */
export function retryPreloadStylesheet(
  payload?: unknown,
  doc: Document | null = typeof document !== "undefined" ? document : null,
): void {
  if (!doc?.head) return;
  const message =
    payload instanceof Error
      ? payload.message
      : typeof payload === "string"
        ? payload
        : "";
  const match = /Unable to preload CSS for\s+(\S+)/i.exec(message);
  const failedHref = match?.[1]?.replace(/[.)]+$/, "") ?? null;

  const links = Array.from(
    doc.querySelectorAll<HTMLLinkElement>('link[rel="stylesheet"][href]'),
  );
  const targets = links.filter((link) => {
    const rawHref = link.getAttribute("href") ?? "";
    if (failedHref && (rawHref === failedHref || link.href.endsWith(failedHref))) {
      return true;
    }
    // Also detect any CSS link whose stylesheet failed to attach (sheet === null).
    return failedHref === null && link.sheet === null && rawHref.includes("/assets/");
  });

  for (const original of targets) {
    const baseHref = original.getAttribute("href");
    if (!baseHref || retryingStylesheets.has(baseHref)) continue;
    retryingStylesheets.add(baseHref);

    const attemptLoad = (attempt: number, prev: HTMLLinkElement): void => {
      const delayMs = CHUNK_RETRY_DELAYS_MS[attempt];
      if (delayMs === undefined) {
        retryingStylesheets.delete(baseHref);
        return;
      }
      globalThis.setTimeout(() => {
        const next = doc.createElement("link");
        next.rel = "stylesheet";
        if (prev.crossOrigin) next.crossOrigin = prev.crossOrigin;
        const sep = baseHref.includes("?") ? "&" : "?";
        next.href = `${baseHref}${sep}css_retry=${attempt + 1}`;
        next.onload = () => {
          prev.remove();
          retryingStylesheets.delete(baseHref);
        };
        next.onerror = () => {
          next.remove();
          attemptLoad(attempt + 1, prev);
        };
        doc.head.appendChild(next);
      }, delayMs);
    };

    attemptLoad(0, original);
  }
}

export function loadWithRetry<T>(loader: () => Promise<T>): () => Promise<T> {
  return async () => {
    let lastError: unknown;
    for (let attempt = 0; attempt <= CHUNK_RETRY_DELAYS_MS.length; attempt++) {
      try {
        return await loader();
      } catch (error) {
        lastError = error;
        const delayMs = CHUNK_RETRY_DELAYS_MS[attempt];
        if (delayMs === undefined) break;
        await new Promise<void>((resolve) => {
          setTimeout(resolve, delayMs);
        });
      }
    }
    throw lastError;
  };
}

/**
 * Lazy route chunk loaders shared between `Application.tsx` (React.lazy) and
 * navigation hover/focus prefetchers so Vite splits heavy routes out of cold
 * boot while still loading chunks before the user clicks.
 */
export const routeLoaders = {
  collection: loadWithRetry(() => import("../collection/CollectionRoutes")),
  market: loadWithRetry(() => import("../market/MarketRoutes")),
  league: loadWithRetry(() => import("../league/LeagueRoutes")),
  milestones: loadWithRetry(() => import("./league/MilestonesPage")),
  formats: loadWithRetry(() => import("./pools/CardPools")),
  cubesShelf: loadWithRetry(() => import("./cubes/CubeShelfRoute")),
  cubesBuilder: loadWithRetry(() => import("./cubes/CubeBuilderRoute")),
  customCards: loadWithRetry(
    () => import("./custom-cards/CustomCardsStudioRoute"),
  ),
  eventsLobby: loadWithRetry(() => import("./events/UnifiedEventLobbyRoute")),
  eventsDraft: loadWithRetry(() => import("./events/EventDraftPage")),
  eventsDeckbuild: loadWithRetry(() => import("./events/EventDeckbuildPage")),
  eventsHub: loadWithRetry(() => import("./events/TournamentHubPage")),
  trade: loadWithRetry(() => import("../trade/TradeRoutes")),
  match: loadWithRetry(() => import("../match/MatchRoutes")),
  spectator: loadWithRetry(() => import("./match/SpectatorRoute")),
  onboarding: loadWithRetry(() => import("./onboarding/OnboardingRoute")),
  patreonReturn: loadWithRetry(() => import("./patreon/PatreonReturnRoute")),
  deckBuilder: loadWithRetry(() => import("./builder/DeckBuilderPage")),
  moderation: loadWithRetry(() => import("./moderation/ModerationPage")),
  crucibleFormat: loadWithRetry(() => import("./formats/CrucibleFormatPage")),
  publicFormat: loadWithRetry(() => import("./pools/PublicFormatPage")),
  policy: loadWithRetry(() => import("./policy/PolicyCommitmentDialog")),
} as const;

const warmedChunks = new Set<keyof typeof routeLoaders>();

function warmChunk(key: keyof typeof routeLoaders): void {
  if (warmedChunks.has(key)) return;
  warmedChunks.add(key);
  void routeLoaders[key]().catch(() => {
    warmedChunks.delete(key);
  });
}

/** Eagerly fetch the JS chunk for a destination path on hover or keyboard focus. */
export function preloadRouteChunk(path: string): void {
  const clean = path.split("?")[0]?.split("#")[0] ?? path;
  if (
    clean.startsWith("/collection/cards") ||
    clean.startsWith("/collection/packs")
  ) {
    warmChunk("collection");
  } else if (clean.startsWith("/market")) {
    warmChunk("market");
  } else if (clean.startsWith("/league/milestones")) {
    warmChunk("milestones");
  } else if (clean.startsWith("/league")) {
    warmChunk("league");
  } else if (clean === "/open-play/formats") {
    warmChunk("formats");
  } else if (clean.startsWith("/cubes/")) {
    warmChunk("cubesBuilder");
  } else if (clean.includes("/cubes")) {
    warmChunk("cubesShelf");
  } else if (clean.includes("/custom-cards")) {
    warmChunk("customCards");
  } else if (clean.startsWith("/events/") && clean.endsWith("/draft")) {
    warmChunk("eventsDraft");
  } else if (clean.startsWith("/events/") && clean.endsWith("/deckbuild")) {
    warmChunk("eventsDeckbuild");
  } else if (clean.startsWith("/events/") && clean.endsWith("/hub")) {
    warmChunk("eventsHub");
  } else if (clean.startsWith("/events/") || clean.includes("/tables")) {
    warmChunk("eventsLobby");
  } else if (clean.startsWith("/decks/")) {
    warmChunk("deckBuilder");
  } else if (clean.startsWith("/collection/trade")) {
    warmChunk("trade");
  } else if (clean.startsWith("/match")) {
    warmChunk("match");
  } else if (clean.startsWith("/spectate")) {
    warmChunk("spectator");
  }
}

/**
 * Returns a stable hover/focus callback that warms both the JS chunk and key
 * cached API queries (respecting existing `staleTime` so already-warm data is
 * never refetched).
 */
export function usePrefetchRoute(): (path: string) => void {
  const queryClient = useQueryClient();
  const { state, services, isCurrentSession } = useAccount();

  const session =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;

  const economyScope = useMemo<EconomyReadScope | null>(
    () =>
      session && services
        ? {
            owner: session,
            services,
            isCurrent: () => isCurrentSession(session),
          }
        : null,
    [isCurrentSession, services, session],
  );

  return useCallback(
    (path: string) => {
      preloadRouteChunk(path);
      const clean = path.split("?")[0]?.split("#")[0] ?? path;
      if (!economyScope || !session || !services) return;

      if (
        clean === "/market" ||
        clean.startsWith("/market/listings") ||
        clean.startsWith("/market/my-market")
      ) {
        void queryClient.prefetchInfiniteQuery(
          marketQueryOptions(economyScope, {}, true),
        );
        void queryClient.prefetchInfiniteQuery(
          marketQueryOptions(economyScope, { owned: true }, true),
        );
      } else if (
        clean.startsWith("/collection/cards") ||
        clean.startsWith("/collection/packs")
      ) {
        void queryClient.prefetchInfiniteQuery(
          inventoryQueryOptions(economyScope, true),
        );
      } else if (clean.startsWith("/market/supply")) {
        void queryClient.prefetchQuery({
          queryKey: ["set-supply-shop", session.accountId, session.sessionId],
          staleTime: 60_000,
          queryFn: async ({ signal }) => {
            const result = await services.api.supplyShop(
              await ownerBearer(services, session),
              undefined,
              signal,
            );
            if (!isCurrentSession(session)) {
              throw new Error("Session changed during supply prefetch.");
            }
            if (result.status !== "success") {
              throw new Error("Supply catalog unavailable.");
            }
            return result.data.pools;
          },
        });
        void queryClient.prefetchQuery({
          queryKey: ["supply-ballot", session.accountId, session.sessionId],
          staleTime: 60_000,
          queryFn: async ({ signal }) => {
            const { fetchSupplyBallot } = await import(
              "../market/connected-supply"
            );
            const payload = await fetchSupplyBallot(services, session, signal);
            if (!isCurrentSession(session)) {
              throw new Error("Session changed during ballot prefetch.");
            }
            return payload;
          },
        });
      } else if (
        clean === "/league" ||
        clean.startsWith("/league/events")
      ) {
        const win = eventsCalendarWindow(new Date(), 0);
        void queryClient.prefetchQuery({
          queryKey: [
            "collection-event-calendar",
            session.accountId,
            win.from,
            win.until,
          ],
          staleTime: 30_000,
          queryFn: async ({ signal }) => {
            const res = await services.api.collectionEventCalendar(
              await ownerBearer(services, session),
              win,
              signal,
            );
            if (!isCurrentSession(session)) {
              throw new Error("Session changed during events prefetch.");
            }
            if (res.status !== "success") {
              throw new Error("Events unavailable.");
            }
            return res.data.occurrences;
          },
        });
      }
    },
    [economyScope, isCurrentSession, queryClient, services, session],
  );
}

import type { ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { EventPlayMode } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { UnifiedEventLobbyPage } from "./UnifiedEventLobbyPage";

export function UnifiedEventLobbyRoute({
  mode,
}: {
  mode?: EventPlayMode;
}): ReactElement {
  const { eventId } = useParams();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { state, services } = useAccount();
  const queryClient = useQueryClient();

  const modeParam = searchParams.get("mode");
  const initialMode: EventPlayMode =
    mode ?? (modeParam === "open" ? "open" : "collection");
  const isDemo =
    (import.meta.env.DEV && searchParams.get("preview") === "demo") ||
    !services;
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;

  const eventQuery = useQuery({
    queryKey: ["event-detail", eventId ?? "none", owner?.accountId ?? "anon"],
    enabled: Boolean(eventId && owner && services && !isDemo),
    queryFn: async ({ signal }) => {
      if (!eventId || !owner || !services) return null;
      const token = await ownerBearer(services, owner);
      const res = await services.api.readEventDetail(token, eventId, signal);
      return res.status === "success" ? res.data : null;
    },
  });

  const liveEvent = eventQuery.data?.event as
    | Record<string, unknown>
    | undefined;
  const liveTitle =
    typeof liveEvent?.title === "string" ? liveEvent.title : undefined;
  const livePlayMode: EventPlayMode =
    liveEvent?.play_mode === "open" || liveEvent?.playMode === "open"
      ? "open"
      : liveEvent?.play_mode === "collection" ||
          liveEvent?.playMode === "collection"
        ? "collection"
        : initialMode;

  return (
    <UnifiedEventLobbyPage
      key={eventId && liveTitle ? `live-${eventId}` : `mode-${initialMode}`}
      initialMode={livePlayMode}
      initialTitle={liveTitle}
      onStartEvent={
        eventId && owner && services && !isDemo
          ? async () => {
              const token = await ownerBearer(services, owner);
              const res = await services.api.startEventLobby(token, eventId);
              if (res.status === "success") {
                void queryClient.invalidateQueries({
                  queryKey: ["event-detail", eventId],
                });
                void queryClient.invalidateQueries({
                  queryKey: ["active-session", owner.accountId],
                });
                const nextState = String(res.data.state ?? "");
                if (nextState === "drafting") {
                  navigate(`/events/${eventId}/draft`);
                } else if (nextState === "deckbuilding") {
                  navigate(`/events/${eventId}/deckbuild`);
                } else {
                  navigate(`/events/${eventId}/hub`);
                }
                return { ok: true };
              }
              return { ok: false, message: "Could not start event." };
            }
          : undefined
      }
    />
  );
}

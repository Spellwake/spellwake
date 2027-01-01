import { COIN_ICON_SRC } from "../lib/coin-asset";
import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  type ReactElement,
  type RefObject,
} from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useLocation, useNavigate } from "react-router-dom";
import { parseAsString, useQueryStates } from "nuqs";
import type { ActiveSessionResponse } from "@spellwake/application-contracts";
import { Dialog, toast } from "@spellwake/ui";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { tableInviteLocation } from "../data/table-invite";
import {
  preloadImageUrl,
  usePrefetchPublicPlayerIdentities,
} from "../account/player-portrait";
import { useSocialPeople, useSocialStatus } from "../data/social";
import { useDeviceClass } from "../lib/display-scale";
import type {
  ActiveLobbyInviteTarget,
  MessagesView,
} from "../routes/messages/MessagesPanel";
import { useConnectedMessaging } from "./connected-messaging";
import type { MessagingSource } from "./messaging-sources";
import { useConnectedUpdates } from "./connected-updates";
import type { UpdatesSource } from "./updates-source";
import { tradePath } from "../trade/trade-sources";

import { OverlayErrorBoundary } from "../components/OverlayErrorBoundary";
import { loadWithRetry } from "../routes/route-preload";
import * as s from "./messages-overlay.css";

const LazyMessagesPanel = lazy(
  loadWithRetry(() =>
    import("../routes/messages/MessagesPanel").then((m) => ({
      default: m.MessagesPanel,
    })),
  ),
);

const OVERLAY_QUERY_PARSERS = {
  messages: parseAsString,
  player: parseAsString,
};

/** `?messages=` carries what Messages shows: a person, Requests, Find People, or the first friend. */
export function useMessagesParam() {
  const [params, setParams] = useQueryStates(OVERLAY_QUERY_PARSERS);
  const setMessages = useCallback(
    (
      next: string | null,
      options?: Parameters<typeof setParams>[1],
    ) =>
      setParams(
        next !== null ? { messages: next, player: null } : { messages: null },
        options,
      ),
    [setParams],
  );
  return [params.messages, setMessages] as const;
}
const viewOf = (value: string, source: MessagingSource): MessagesView => {
  if (value === "updates") return { kind: "updates" };
  if (value === "requests") return { kind: "requests" };
  if (value === "find") return { kind: "find" };
  if (value !== "open") return { kind: "person", id: value };
  // Opening Messages starts at the first friend, or Find People with none.
  const first = source.status === "ready" ? source.friends[0] : undefined;
  return first ? { kind: "person", id: first.id } : { kind: "find" };
};

function Host({
  value,
  source,
  updates,
  trigger,
  activeLobby,
  onInviteToTable,
  onJoinTable,
}: {
  value: string;
  source: MessagingSource;
  updates: UpdatesSource;
  trigger: RefObject<HTMLElement | null>;
  activeLobby: ActiveLobbyInviteTarget | null;
  onInviteToTable: ((personId: string, personName: string) => Promise<void>) | null;
  onJoinTable?: ((eventId: string) => void) | undefined;
}): ReactElement {
  const [, setValue] = useMessagesParam();
  const [, setOverlayParams] = useQueryStates(OVERLAY_QUERY_PARSERS);
  const navigate = useNavigate();
  const location = useLocation();
  const isPhone = useDeviceClass() === "phone";
  const inLiveSession =
    location.pathname.startsWith("/match") ||
    location.pathname.startsWith("/events/");
  const view = viewOf(value, source);
  const panel = useRef<HTMLDivElement>(null);
  // "open" becomes the first friend once the friends are known, so their thread loads.
  const openedTarget =
    value === "open" && source.status === "ready"
      ? view.kind === "person"
        ? view.id
        : view.kind
      : null;
  useEffect(() => {
    if (openedTarget)
      void setValue(openedTarget, {
        history: "replace",
      });
  }, [openedTarget, setValue]);
  const close = useCallback(() => {
    void setValue(null);
    trigger.current?.focus();
  }, [setValue, trigger]);
  // A press outside the panel or Escape closes it, unless a modal dialog/menu is open above it.
  useEffect(() => {
    if (isPhone) return;
    const onPress = (event: PointerEvent) => {
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) {
        return;
      }
      const target = event.target as Element | null;
      if (
        target &&
        !panel.current?.contains(target) &&
        !trigger.current?.contains(target) &&
        !target.closest(
          "[data-messages-trigger=true], [role=dialog], [role=menu], [data-radix-popper-content-wrapper]",
        )
      )
        close();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      const blockingOverlay = Array.from(
        document.querySelectorAll(
          'dialog[open], [role="dialog"], [role="alertdialog"], [role="menu"]',
        ),
      ).some(
        (el) =>
          el.matches('dialog[open], [role="alertdialog"], [role="menu"]') ||
          !panel.current?.contains(el),
      );
      if (blockingOverlay) {
        return;
      }
      event.preventDefault();
      close();
    };
    document.addEventListener("pointerdown", onPress);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPress);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [isPhone, close, trigger]);
  const handleView = useCallback(
    (next: MessagesView) =>
      void setValue(next.kind === "person" ? next.id : next.kind),
    [setValue],
  );
  const handleTrade = useCallback(
    (personId: string) =>
      void navigate(tradePath(personId), {
        // Back and Done return to this surface with this person's thread open.
        state: { from: `${location.pathname}?messages=${personId}` },
      }),
    [navigate, location.pathname],
  );
  const handleJoin = useCallback(
    (target?: { roomId?: string; eventId?: string }) => {
      if (target?.eventId) {
        if (onJoinTable) {
          onJoinTable(target.eventId);
          return;
        }
        void navigate(
          tableInviteLocation({ eventId: target.eventId, inviteCode: null }),
        );
        return;
      }
      void navigate("/open-play/tables");
    },
    [navigate, onJoinTable],
  );
  const handleOpenProfile = useCallback(
    (personId: string) => void setOverlayParams({ player: personId }),
    [setOverlayParams],
  );
  const body = (
    <Suspense fallback={null}>
      <LazyMessagesPanel
        source={source}
        updates={updates}
        view={view}
        onView={handleView}
        onClose={close}
        onTrade={handleTrade}
        onJoin={handleJoin}
        onOpenProfile={handleOpenProfile}
        activeLobby={activeLobby}
        onInviteToTable={onInviteToTable}
        inLiveSession={inLiveSession}
        presentation={isPhone ? "sheet" : "panel"}
      />
    </Suspense>
  );
  if (isPhone)
    return (
      <Dialog
        open
        title="Messages"
        chrome="bare"
        className={s.drawer}
        onClose={close}
        returnFocusRef={trigger}
      >
        {body}
      </Dialog>
    );
  return <div ref={panel}>{body}</div>;
}

const OTHER_VIEWS = new Set(["updates", "requests", "find", "open"]);
function AccountHost(props: {
  value: string;
  updates: UpdatesSource;
  trigger: RefObject<HTMLElement | null>;
  onJoinTable?: ((eventId: string) => void) | undefined;
}) {
  const { state, services } = useAccount();
  const queryClient = useQueryClient();
  const owner =
    state.status === "ready" &&
    state.session.state !== "needs_registration" &&
    state.session.accountId
      ? { ...state.session, accountId: state.session.accountId }
      : null;
  const view = props.value;
  const source = useConnectedMessaging(OTHER_VIEWS.has(view) ? null : view);
  const readyFriends = source.status === "ready" ? source.friends : null;
  const visibleFriendIds = useMemo(
    () => (readyFriends ? readyFriends.slice(0, 24).map((f) => f.id) : []),
    [readyFriends],
  );
  usePrefetchPublicPlayerIdentities(visibleFriendIds);

  const activeSessionQuery = useQuery<ActiveSessionResponse | null>({
    queryKey: ["my-active-session", owner?.accountId],
    enabled: Boolean(owner && services),
    staleTime: 0,
    refetchOnMount: "always",
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const res = await services.api.readMyActiveSession(
        await ownerBearer(services, owner),
        signal,
      );
      return res.status === "success" ? res.data : null;
    },
  });

  const syncEvent = activeSessionQuery.data?.activeSyncEvent ?? null;
  const activeLobby: ActiveLobbyInviteTarget | null =
    syncEvent && syncEvent.state === "lobby" && syncEvent.isHost
      ? { eventId: syncEvent.eventId, title: syncEvent.title }
      : null;

  const handleInviteToTable = useCallback(
    async (personId: string, personName: string) => {
      if (!services || !activeLobby) return;
      try {
        await services.tableInvites.send(activeLobby.eventId, personId);
        void queryClient.invalidateQueries({ queryKey: ["table-invites-dm"] });
        void queryClient.invalidateQueries({ queryKey: ["table-invite"] });
        toast.success(`Invited ${personName} to ${activeLobby.title}`);
      } catch {
        toast.error("Couldn’t send the invitation.");
      }
    },
    [services, activeLobby, queryClient],
  );

  return (
    <Host
      {...props}
      source={source}
      activeLobby={activeLobby}
      onInviteToTable={activeLobby ? handleInviteToTable : null}
    />
  );
}

/** Messages over whatever screen is open, while the address names it. */
export function MessagesOverlay({
  trigger,
  updates,
  onJoinTable,
}: {
  trigger: RefObject<HTMLElement | null>;
  updates: UpdatesSource;
  onJoinTable?: ((eventId: string) => void) | undefined;
}): ReactElement | null {
  const [value, setValue] = useMessagesParam();
  if (!value) return null;
  return (
    <OverlayErrorBoundary
      resetKey={value}
      label="messages"
      onClose={() => void setValue(null)}
    >
      <AccountHost
        value={value}
        updates={updates}
        trigger={trigger}
        onJoinTable={onJoinTable}
      />
    </OverlayErrorBoundary>
  );
}

/** The account's updates for the header and Messages, read once for both. */
export function useUpdates(
  enrichDetails = true,
  enabled = true,
  onJoinTable?: (eventId: string) => void,
): UpdatesSource {
  return useConnectedUpdates(enrichDetails, enabled, onJoinTable);
}

/**
 * Total unread badge count for the header utility cluster:
 * combines non-DM updates, unread direct messages, and incoming friend requests.
 */
export function useMessagingUnreadCount(
  updates: UpdatesSource,
  enabled = true,
  isMessagesOpen = false,
): number {
  const { state } = useAccount();
  const isConnectedReady =
    enabled &&
    state.status === "ready" &&
    state.session.state !== "needs_registration";
  const status = useSocialStatus(null, isConnectedReady);
  const threads = useSocialPeople(
    "threads",
    "",
    isConnectedReady,
    isMessagesOpen ? 45_000 : 180_000,
  );
  const updatesUnread = updates.status === "ready" ? updates.unread : 0;
  const unreadDms = Number(status.data?.unreadMessages ?? 0);
  const incomingRequests = useMemo(() => {
    const seenPeople = new Set<string>();
    let count = 0;
    for (const page of threads.data?.pages ?? []) {
      for (const person of page.items) {
        if (seenPeople.has(person.id)) continue;
        seenPeople.add(person.id);
        if (person.relationship === "incoming_request") {
          count += 1;
        }
      }
    }
    return count;
  }, [threads.data]);
  useEffect(() => {
    if (!isConnectedReady) return;
    preloadImageUrl(COIN_ICON_SRC);
  }, [isConnectedReady]);
  return updatesUnread + unreadDms + incomingRequests;
}

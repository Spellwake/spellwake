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
import { useLocation, useNavigate } from "react-router-dom";
import { parseAsString, useQueryStates } from "nuqs";
import { Dialog } from "@spellwake/ui";
import { useAccount } from "../auth/AccountProvider";
import {
  preloadImageUrl,
  usePrefetchPublicPlayerIdentities,
} from "../account/player-portrait";
import { useSocialPeople, useSocialStatus } from "../data/social";
import { useDeviceClass } from "../lib/display-scale";
import type { MessagesView } from "../routes/messages/MessagesPanel";
import { useConnectedMessaging } from "./connected-messaging";
import type { MessagingSource } from "./messaging-sources";
import { useConnectedUpdates } from "./connected-updates";
import type { UpdatesSource } from "./updates-source";
import { tradePath } from "../trade/trade-sources";

const LazyMessagesPanel = lazy(() =>
  import("../routes/messages/MessagesPanel").then((m) => ({
    default: m.MessagesPanel,
  })),
);

/** `?messages=` carries what Messages shows: a person, Requests, Find People, or the first friend. */
export function useMessagesParam() {
  const [params, setParams] = useQueryStates({
    messages: parseAsString,
    player: parseAsString,
  });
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
}: {
  value: string;
  source: MessagingSource;
  updates: UpdatesSource;
  trigger: RefObject<HTMLElement | null>;
}): ReactElement {
  const [, setValue] = useMessagesParam();
  const [, setOverlayParams] = useQueryStates({
    messages: parseAsString,
    player: parseAsString,
  });
  const navigate = useNavigate();
  const location = useLocation();
  const isPhone = useDeviceClass() === "phone";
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
  // A press outside the panel closes it, unless a modal dialog (like Public Profile) is open above it.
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
    document.addEventListener("pointerdown", onPress);
    return () => document.removeEventListener("pointerdown", onPress);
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
    (roomId?: string) =>
      void navigate(
        roomId
          ? `/open-play/lobby?room=${encodeURIComponent(roomId)}`
          : "/open-play/lobby",
      ),
    [navigate],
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
}) {
  const view = props.value;
  const source = useConnectedMessaging(OTHER_VIEWS.has(view) ? null : view);
  const readyFriends = source.status === "ready" ? source.friends : null;
  const visibleFriendIds = useMemo(
    () => (readyFriends ? readyFriends.slice(0, 24).map((f) => f.id) : []),
    [readyFriends],
  );
  usePrefetchPublicPlayerIdentities(visibleFriendIds);
  return <Host {...props} source={source} />;
}

/** Messages over whatever screen is open, while the address names it. */
export function MessagesOverlay({
  trigger,
  updates,
}: {
  trigger: RefObject<HTMLElement | null>;
  updates: UpdatesSource;
}): ReactElement | null {
  const [value] = useMessagesParam();
  if (!value) return null;
  return <AccountHost value={value} updates={updates} trigger={trigger} />;
}

/** The account's updates for the header and Messages, read once for both. */
export function useUpdates(enrichDetails = true): UpdatesSource {
  return useConnectedUpdates(enrichDetails);
}

/**
 * Total unread badge count for the header utility cluster:
 * combines non-DM updates, unread direct messages, and incoming friend requests.
 */
export function useMessagingUnreadCount(updates: UpdatesSource): number {
  const { state } = useAccount();
  const isConnectedReady =
    state.status === "ready" && state.session.state !== "needs_registration";
  const status = useSocialStatus(null, isConnectedReady);
  const threads = useSocialPeople("threads", "", isConnectedReady);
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
    preloadImageUrl(`${import.meta.env.BASE_URL}coin.svg`);
  }, [isConnectedReady]);
  return updatesUnread + unreadDms + incomingRequests;
}

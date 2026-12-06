import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { motion } from "motion/react";
import {
  ArrowLeft,
  ArrowLeftRight,
  ArrowUp,
  Ban,
  Bell,
  Check,
  ChevronRight,
  CircleCheck,
  CircleUserRound,
  EllipsisVertical,
  Repeat2,
  Search,
  ShieldCheck,
  Swords,
  Tag,
  Trash2,
  UserPlus,
  UsersRound,
  X,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  ConfirmationDialog,
  designPixels,
  EmptyState,
  NotificationDot,
  TextField,
  toast,
} from "@spellwake/ui";
import type { Portrait as PortraitData } from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import {
  ACTION_LABEL,
  canSend,
  MESSAGE_LIMIT,
  personMenu,
  relationshipLabel,
  type MessagingPerson,
  type MessagingSource,
  type PersonAction,
  type ThreadEvent,
} from "../../messaging/messaging-sources";
import type { UpdatesSource } from "../../messaging/updates-source";
import type { Update, UpdateKind } from "../../messaging/updates";
import { useCommand } from "../account/operation";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import * as s from "./messages.css";

/** What the panel shows: one person's thread, Updates, Requests or Find People. */
export type MessagesView =
  | { kind: "person"; id: string }
  | { kind: "updates" }
  | { kind: "requests" }
  | { kind: "find" };

const exactTimeOf = (iso: string): string =>
  new Date(iso).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });

const GROUP_GAP_MS = 5 * 60 * 1000;
const STAMP_GAP_MS = 15 * 60 * 1000;

/** iOS-style relative timestamp divider for conversation bursts. */
function formatRelativeStamp(iso: string): string {
  const date = new Date(iso);
  const now = new Date();
  const diffMs = now.getTime() - date.getTime();
  const diffMin = Math.floor(diffMs / 60_000);
  if (diffMin < 1) return "Just now";
  if (diffMin < 60) return `${diffMin}m ago`;

  const clock = date.toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
  const startOfToday = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate(),
  ).getTime();
  const startOfMsgDay = new Date(
    date.getFullYear(),
    date.getMonth(),
    date.getDate(),
  ).getTime();
  const dayDiff = Math.round((startOfToday - startOfMsgDay) / 86_400_000);
  if (dayDiff === 0) return `Today ${clock}`;
  if (dayDiff === 1) return `Yesterday ${clock}`;
  const dayLabel = date.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
  return `${dayLabel}, ${clock}`;
}

const COIN_ICON_SRC = `${import.meta.env.BASE_URL}coin.svg`;

/** Renders a player's live portrait artwork + chosen framing (Rank, Patreon, or Default). */
function PersonPortrait({
  personId,
  fallbackPortrait,
  diameter,
}: {
  personId: string;
  fallbackPortrait: PortraitData | null;
  diameter: number;
}): ReactElement {
  const identity = usePublicPlayerIdentity(personId);
  const portrait = identity.portrait ?? fallbackPortrait;
  // While the first cold profile fetch is in flight, hold a quiet circular slot
  // so we never flash the wrong default artwork before swapping to the real portrait.
  if (identity.isLoading && !portrait) {
    const dim = designPixels(diameter);
    return (
      <span
        className={s.portraitPlaceholder}
        style={{ width: dim, height: dim }}
        aria-hidden="true"
      />
    );
  }
  return (
    <Portrait
      portrait={portrait}
      sealId={identity.sealId}
      diameter={diameter}
    />
  );
}

const SOLD_AMOUNT_RE = /^(.*\bsold for )([0-9][0-9,]*)(.*)$/i;

function renderUpdateTitle(update: Update): ReactElement | string {
  if (update.kind !== "sold") return update.text;
  const match = SOLD_AMOUNT_RE.exec(update.text);
  if (!match) return update.text;
  const amount = Number(match[2]!.replaceAll(",", ""));
  if (!Number.isFinite(amount)) return update.text;
  return (
    <>
      <span>{match[1]}</span>
      <span className={s.inlineCoin}>
        <img
          src={COIN_ICON_SRC}
          alt=""
          aria-hidden="true"
          className={s.inlineCoinIcon}
        />
        {amount.toLocaleString()}
      </span>
      {match[3] ? <span>{match[3]}</span> : null}
    </>
  );
}

/**
 * Messages & Notifications (Concept B): obsidian-glass dropdown with a named
 * sidebar (Updates pinned at top, Friends with previews, always-visible
 * Requests + Find footer) and the active thread, updates, requests, or player
 * search on the right.
 */
export function MessagesPanel({
  source,
  updates,
  view,
  onView,
  onClose,
  onTrade,
  onJoin,
  onOpenProfile,
  presentation,
}: {
  source: MessagingSource;
  /** Trade offers, accepted trades, sold listings and game invites. */
  updates: UpdatesSource;
  view: MessagesView;
  onView: (view: MessagesView) => void;
  onClose: () => void;
  /** Opens the trade room with the person a trade card came from. */
  onTrade: (personId: string) => void;
  /** Opens the shared lobby for a game card, targeting its exact room when supplied. */
  onJoin: (roomId?: string) => void;
  /** Opens a player's PublicProfileDialog (`?player=<id>`). */
  onOpenProfile: (personId: string) => void;
  presentation: "panel" | "sheet";
}): ReactElement {
  const ready = source.status === "ready" ? source : null;
  const isSheet = presentation === "sheet";
  const [sheetShowsList, setSheetShowsList] = useState(isSheet);

  useToastFeedback(
    ready?.failure
      ? [
          {
            id: "messages-failure",
            text: ready.failure,
            tone: "error",
            onDismiss: ready.dismissFailure,
          },
        ]
      : [],
  );

  const selectView = (next: MessagesView) => {
    onView(next);
    if (isSheet) setSheetShowsList(false);
  };

  const backButton = isSheet ? (
    <button
      type="button"
      className={s.iconButton}
      aria-label="Back to conversations"
      onClick={() => setSheetShowsList(true)}
    >
      <ArrowLeft aria-hidden="true" />
    </button>
  ) : null;

  const close =
    presentation === "panel" ? (
      <button
        type="button"
        className={s.iconButton}
        aria-label="Close Messages"
        onClick={onClose}
      >
        <X aria-hidden="true" />
      </button>
    ) : (
      <span className={s.closeRoom} aria-hidden="true" />
    );

  const latestUpdatePreview =
    updates.status === "ready" && updates.items.length > 0
      ? updates.items[0]!.text
      : "All caught up";
  const updatesUnread = updates.status === "ready" ? updates.unread : 0;

  const sidebarNode = (
    <nav
      className={isSheet ? s.sidebarSheet : s.sidebar}
      aria-label="Conversations"
    >
      <button
        type="button"
        className={s.sideItem}
        aria-label={
          updatesUnread > 0 ? `Updates, ${updatesUnread} new` : "Updates"
        }
        aria-current={view.kind === "updates" ? "true" : undefined}
        onClick={() => selectView({ kind: "updates" })}
      >
        <span className={s.sideBell} aria-hidden="true">
          <Bell fill="currentColor" strokeWidth={1.6} />
        </span>
        <span className={s.sideMeta}>
          <span className={s.sideName}>Updates</span>
          <span className={s.sideSub} data-unread={updatesUnread > 0}>
            {latestUpdatePreview}
          </span>
        </span>
        {updatesUnread > 0 && <NotificationDot size="sm" />}
      </button>

      <div className={s.sidebarCut} aria-hidden="true" />

      <div className={s.sideScroll} role="list" aria-label="Friends">
        <div className={s.sideSectionLabel}>Friends</div>
        {ready && ready.friends.length > 0 ? (
          ready.friends.map((friend) => {
            const isSelected = view.kind === "person" && view.id === friend.id;
            const subtitle = friend.isBlocked
              ? "Blocked"
              : (friend.preview ?? "Friend");
            return (
              <div key={friend.id} role="listitem">
                <button
                  type="button"
                  className={s.sideItem}
                  aria-label={
                    friend.unread
                      ? `${friend.name}, ${friend.unread} unread`
                      : friend.name
                  }
                  aria-current={isSelected ? "true" : undefined}
                  onClick={() => selectView({ kind: "person", id: friend.id })}
                >
                  <PersonPortrait
                    personId={friend.id}
                    fallbackPortrait={friend.portrait}
                    diameter={38}
                  />
                  <span className={s.sideMeta}>
                    <span className={s.sideName}>{friend.name}</span>
                    <span
                      className={s.sideSub}
                      data-unread={friend.unread > 0}
                    >
                      {subtitle}
                    </span>
                  </span>
                  {friend.unread > 0 && <NotificationDot size="sm" />}
                </button>
              </div>
            );
          })
        ) : (
          <p className={s.sideEmpty}>
            {source.status === "loading" ? "Loading…" : "No friends yet"}
          </p>
        )}
      </div>

      <div className={s.sideFoot}>
        <button
          type="button"
          className={s.sideFootBtn}
          aria-label={
            ready?.attention
              ? `Requests, ${ready.attention} need attention`
              : "Requests"
          }
          aria-current={view.kind === "requests" ? "true" : undefined}
          onClick={() => selectView({ kind: "requests" })}
        >
          <UserPlus aria-hidden="true" />
          <span>Requests</span>
          {(ready?.attention ?? 0) > 0 && (
            <NotificationDot
              size="sm"
              placement="corner"
              className={s.footDot}
            />
          )}
        </button>
        <button
          type="button"
          className={s.sideFootBtn}
          aria-label="Find People"
          aria-current={view.kind === "find" ? "true" : undefined}
          onClick={() => selectView({ kind: "find" })}
        >
          <Search aria-hidden="true" />
          <span>Find</span>
        </button>
      </div>
    </nav>
  );

  const content = !ready ? (
    <div className={s.main}>
      <div className={s.head}>
        {backButton}
        <div className={s.headText}>
          <h2 className={s.title}>Messages</h2>
        </div>
        {close}
      </div>
      <p className={s.empty} role="status">
        {source.status === "loading" ? (
          <span className={s.spinner} aria-hidden="true" />
        ) : source.status === "signed-out" ? (
          "Sign in to see your messages."
        ) : source.status === "unregistered" ? (
          "Choose a username to start messaging."
        ) : (
          "Couldn’t load messages."
        )}
      </p>
    </div>
  ) : view.kind === "updates" ? (
    <UpdatesList updates={updates} back={backButton} close={close} />
  ) : view.kind === "requests" ? (
    <RequestsList
      source={ready}
      onOpenProfile={onOpenProfile}
      onOpenThread={(id) => selectView({ kind: "person", id })}
      back={backButton}
      close={close}
    />
  ) : view.kind === "find" ? (
    <FindPeople
      source={ready}
      onOpen={(id) => selectView({ kind: "person", id })}
      back={backButton}
      close={close}
    />
  ) : (
    <Thread
      source={ready}
      back={backButton}
      close={close}
      onTrade={onTrade}
      onJoin={onJoin}
      onOpenProfile={onOpenProfile}
    />
  );

  return (
    <div
      className={presentation === "panel" ? s.panel : s.sheet}
      role={presentation === "panel" ? "dialog" : undefined}
      aria-label={presentation === "panel" ? "Messages" : undefined}
      onKeyDown={(event) => {
        if (event.key === "Escape" && presentation === "panel") {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      {isSheet ? (
        sheetShowsList ? (
          sidebarNode
        ) : (
          content
        )
      ) : (
        <>
          {sidebarNode}
          {content}
        </>
      )}
    </div>
  );
}

const UPDATE_ICON: Record<UpdateKind, ReactElement> = {
  "trade-offer": <ArrowLeftRight strokeWidth={2.2} aria-hidden="true" />,
  "trade-accepted": <CircleCheck fill="currentColor" stroke="#14120e" strokeWidth={1.8} aria-hidden="true" />,
  sold: <Tag fill="currentColor" strokeWidth={1.6} aria-hidden="true" />,
  "game-invite": <Swords strokeWidth={2.2} aria-hidden="true" />,
  other: <Bell fill="currentColor" strokeWidth={1.6} aria-hidden="true" />,
};

const UPDATE_HINT: Partial<Record<UpdateKind, string>> = {
  "trade-offer": "Open trade",
  "trade-accepted": "Open trade",
  sold: "View listings",
  "game-invite": "Join table",
};

function UpdateRow({
  update,
  onOpen,
}: {
  update: Update;
  onOpen: ((update: Update) => void) | null;
}): ReactElement {
  const hint = UPDATE_HINT[update.kind];
  const inner = (
    <>
      <span className={s.updateIcon} data-new={update.isNew}>
        {UPDATE_ICON[update.kind]}
      </span>
      <span className={s.rowBody}>
        <span className={s.rowName}>{renderUpdateTitle(update)}</span>
        {hint && onOpen && <span className={s.rowLine}>{hint}</span>}
      </span>
      <span className={s.rowTrail}>
        {update.isNew && <NotificationDot size="sm" />}
        {hint && onOpen && <ChevronRight aria-hidden="true" />}
      </span>
    </>
  );
  return hint && onOpen ? (
    <button type="button" className={s.row} onClick={() => onOpen(update)}>
      {inner}
    </button>
  ) : (
    <div className={`${s.row} ${s.rowStill}`}>{inner}</div>
  );
}

function UpdatesList({
  updates,
  back,
  close,
}: {
  updates: UpdatesSource;
  back: ReactElement | null;
  close: ReactElement;
}): ReactElement {
  const ready = updates.status === "ready" ? updates : null;
  const markSeen = ready?.markSeen;
  const unread = ready?.unread ?? 0;

  useEffect(() => {
    if (markSeen && unread > 0) markSeen();
  }, [markSeen, unread]);

  useToastFeedback(
    ready?.notice ? [{ id: "updates-notice", text: ready.notice }] : [],
  );

  return (
    <div className={s.main}>
      <div className={s.head}>
        {back}
        <div className={s.headText}>
          <h2 className={s.title} tabIndex={-1}>
            Updates
          </h2>
        </div>
        {ready && ready.items.length > 0 && (
          <button
            type="button"
            className={s.clearButton}
            onClick={ready.clearAll}
          >
            Clear
          </button>
        )}
        {close}
      </div>
      {!ready ? (
        <div className={s.empty} role="status">
          {updates.status === "loading" ? (
            <span className={s.spinner} aria-hidden="true" />
          ) : (
            <span>Couldn’t load updates.</span>
          )}
        </div>
      ) : ready.items.length === 0 ? (
        <div className={s.empty}>
          <EmptyState title="No updates" illustration="updates" />
        </div>
      ) : (
        <ul className={s.list}>
          {ready.items.map((update) => (
            <li key={update.id}>
              <UpdateRow update={update} onOpen={ready.open} />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/**
 * Requests: incoming friend requests offer inline Accept / Decline directly on
 * the row; clicking anywhere else on a request card opens the player's public
 * profile. Retained non-friend conversations open their thread.
 */
function RequestsList({
  source,
  onOpenProfile,
  onOpenThread,
  back,
  close,
}: {
  source: Extract<MessagingSource, { status: "ready" }>;
  onOpenProfile: (id: string) => void;
  onOpenThread: (id: string) => void;
  back: ReactElement | null;
  close: ReactElement;
}): ReactElement {
  const [busyId, setBusyId] = useState<string | null>(null);

  const handleAction = async (
    personId: string,
    action: "accept" | "decline" | "cancel",
  ) => {
    if (busyId) return;
    setBusyId(personId);
    try {
      const outcome = await source.act(personId, action);
      if (outcome.status === "fail") {
        toast.error(outcome.message);
      }
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className={s.main}>
      <div className={s.head}>
        {back}
        <div className={s.headText}>
          <h2 className={s.title} tabIndex={-1}>
            Requests
          </h2>
        </div>
        {close}
      </div>
      {source.requests.length === 0 ? (
        <div className={s.empty}>
          <EmptyState title="No pending requests" illustration="conversation" />
        </div>
      ) : (
        <ul className={s.list}>
          {source.requests.map((person) => {
            const isIncoming = person.relationship === "incoming";
            const isOutgoing = person.relationship === "outgoing";
            const isBusy = busyId !== null;
            const subtitle = isIncoming
              ? "Wants to be friends"
              : isOutgoing
                ? "Request sent"
                : (person.preview ?? relationshipLabel(person));

            if (isIncoming || isOutgoing) {
              return (
                <li key={person.id}>
                  <div className={s.requestRow}>
                    <button
                      type="button"
                      className={s.requestIdentity}
                      onClick={() => onOpenProfile(person.id)}
                    >
                      <PersonPortrait
                        personId={person.id}
                        fallbackPortrait={person.portrait}
                        diameter={40}
                      />
                      <span className={s.rowBody}>
                        <span className={s.rowName}>{person.name}</span>
                        <span className={s.rowLine}>{subtitle}</span>
                      </span>
                    </button>
                    <span className={s.cardActions}>
                      {isIncoming ? (
                        <>
                          <button
                            type="button"
                            className={s.pillGhost}
                            disabled={isBusy}
                            onClick={() =>
                              void handleAction(person.id, "decline")
                            }
                          >
                            Decline
                          </button>
                          <button
                            type="button"
                            className={s.pillPrimary}
                            disabled={isBusy}
                            onClick={() =>
                              void handleAction(person.id, "accept")
                            }
                          >
                            Accept
                          </button>
                        </>
                      ) : (
                        <button
                          type="button"
                          className={s.pillGhost}
                          disabled={isBusy}
                          onClick={() => void handleAction(person.id, "cancel")}
                        >
                          Cancel
                        </button>
                      )}
                    </span>
                  </div>
                </li>
              );
            }

            return (
              <li key={person.id}>
                <PersonRow
                  person={person}
                  line={subtitle}
                  onOpen={onOpenThread}
                />
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

function PersonRow({
  person,
  line,
  onOpen,
}: {
  person: MessagingPerson;
  line: string | null;
  onOpen: (id: string) => void;
}): ReactElement {
  return (
    <button type="button" className={s.row} onClick={() => onOpen(person.id)}>
      <PersonPortrait
        personId={person.id}
        fallbackPortrait={person.portrait}
        diameter={40}
      />
      <span className={s.rowBody}>
        <span className={s.rowName}>{person.name}</span>
        {line && <span className={s.rowLine}>{line}</span>}
      </span>
      <span className={s.rowTrail}>
        {person.unread > 0 && <NotificationDot size="sm" />}
        <ChevronRight aria-hidden="true" />
      </span>
    </button>
  );
}

/** One search for discoverable players. Choosing one opens their thread. */
function FindPeople({
  source,
  onOpen,
  back,
  close,
}: {
  source: Extract<MessagingSource, { status: "ready" }>;
  onOpen: (id: string) => void;
  back: ReactElement | null;
  close: ReactElement;
}): ReactElement {
  const { search } = source;
  const listRef = useRef<HTMLUListElement>(null);
  useScrollTopOnChange(listRef, search.query);

  return (
    <div className={s.main}>
      <div className={s.head}>
        {back}
        <div className={s.headText}>
          <h2 className={s.title}>Find People</h2>
        </div>
        {close}
      </div>
      <div className={s.search}>
        <TextField
          type="search"
          label="Search players"
          placeholder="Search players…"
          value={search.query}
          onValueChange={search.setQuery}
          maxLength={64}
          hideLabel
          treatment="compact-form"
          autoFocus
        />
      </div>
      {search.state === "searching" ? (
        <p className={s.empty} role="status">
          <span className={s.spinner} aria-hidden="true" />
        </p>
      ) : search.state === "failed" ? (
        <p className={s.empty}>Players couldn’t be loaded.</p>
      ) : search.state === "idle" ? (
        <div className={s.empty}>
          <span className={s.imprintIcon} aria-hidden="true">
            <UsersRound />
          </span>
        </div>
      ) : search.state === "ready" && search.results.length === 0 ? (
        <div className={s.empty}>
          <EmptyState title="No players found" illustration="players" />
        </div>
      ) : (
        <ul ref={listRef} className={s.list}>
          {search.results.map((person) => (
            <li key={person.id}>
              <PersonRow
                person={person}
                line={relationshipLabel(person) || "Player"}
                onOpen={onOpen}
              />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** The open person's thread: history, inline invite cards, and composer. */
function Thread({
  source,
  back,
  close,
  onTrade,
  onJoin,
  onOpenProfile,
}: {
  source: Extract<MessagingSource, { status: "ready" }>;
  back: ReactElement | null;
  close: ReactElement;
  onTrade: (personId: string) => void;
  onJoin: (roomId?: string) => void;
  onOpenProfile: (personId: string) => void;
}): ReactElement {
  const thread = source.thread;
  const history = useRef<HTMLDivElement>(null);
  const [confirm, setConfirm] = useState<"remove" | "block" | null>(null);
  const command = useCommand();
  const menuTrigger = useRef<HTMLButtonElement>(null);
  const lastEventId = thread?.events[thread.events.length - 1]?.id ?? null;
  const eventCount = thread?.events.length ?? 0;
  const restoreScrollRef = useRef<number | null>(null);

  useEffect(() => {
    restoreScrollRef.current = null;
    history.current?.scrollTo({ top: history.current.scrollHeight });
  }, [lastEventId, thread?.person.id]);

  useLayoutEffect(() => {
    const distanceFromBottom = restoreScrollRef.current;
    const node = history.current;
    if (distanceFromBottom === null || !node) return;
    restoreScrollRef.current = null;
    node.scrollTop = Math.max(0, node.scrollHeight - distanceFromBottom);
  }, [eventCount]);

  useToastFeedback(
    thread && source.delivery.state === "rejected"
      ? [
          {
            id: `dm-delivery-${thread.person.id}`,
            tone: "error",
            text: source.delivery.message,
          },
        ]
      : [],
  );

  if (!thread) {
    return (
      <div className={s.main}>
        <div className={s.head}>
          {back}
          <div className={s.headText}>
            <h2 className={s.title}>Messages</h2>
          </div>
          {close}
        </div>
        <p className={s.empty}>Choose someone to message.</p>
      </div>
    );
  }

  const { person } = thread;
  const act = (action: PersonAction) => {
    void command
      .run(() => source.act(person.id, action))
      .then((outcome) => {
        if (outcome?.status === "fail") toast.error(outcome.message);
      });
  };

  const actionIcon = (action: PersonAction): ReactElement => {
    switch (action) {
      case "add":
        return <UserPlus />;
      case "accept":
        return <Check />;
      case "unblock":
        return <ShieldCheck />;
      case "decline":
      case "cancel":
        return <X />;
      case "remove":
        return <Trash2 />;
      case "block":
        return <Ban />;
    }
  };

  const menuActions = personMenu(person);
  const menuCommands = [
    ...(!person.isDeleted
      ? [
          {
            id: "view-profile",
            label: "View profile",
            leading: <CircleUserRound />,
          },
        ]
      : []),
    ...(person.relationship === "friend" && !person.isBlocked
      ? [
          {
            id: "start-trade",
            label: "Start trade",
            leading: <ArrowLeftRight />,
          },
        ]
      : []),
    ...menuActions.map((action, index) => ({
      id: action,
      label: ACTION_LABEL[action],
      leading: actionIcon(action),
      ...(index === 0 && !person.isDeleted ? { dividerBefore: true } : {}),
      ...(action === "remove" || action === "block"
        ? { tone: "danger" as const }
        : {}),
    })),
  ];

  return (
    <div className={s.main}>
      <div className={s.head}>
        {back}
        {person.isDeleted ? (
          <div className={s.headText}>
            <h2 className={s.title} id="thread-title" tabIndex={-1}>
              {person.name}
            </h2>
            <p className={s.relation}>{relationshipLabel(person)}</p>
          </div>
        ) : (
          <button
            type="button"
            className={s.headProfileBtn}
            onClick={() => onOpenProfile(person.id)}
          >
            <PersonPortrait
              personId={person.id}
              fallbackPortrait={person.portrait}
              diameter={36}
            />
            <span className={s.headText}>
              <h2 className={s.title} id="thread-title" tabIndex={-1}>
                {person.name}
              </h2>
              <p className={s.relation}>
                {person.isBlocked && <Ban size={12} aria-hidden="true" />}
                {relationshipLabel(person)}
              </p>
            </span>
          </button>
        )}
        {menuCommands.length > 0 && (
          <ActionMenu
            label={`${person.name}: actions`}
            commands={menuCommands}
            onCommand={(id) => {
              if (id === "view-profile") {
                onOpenProfile(person.id);
                return;
              }
              if (id === "start-trade") {
                onTrade(person.id);
                return;
              }
              const action = id as PersonAction;
              if (action === "remove" || action === "block") setConfirm(action);
              else act(action);
            }}
            trigger={
              <button
                ref={menuTrigger}
                type="button"
                className={s.iconButton}
                aria-label={`${person.name}: actions`}
              >
                <EllipsisVertical aria-hidden="true" />
              </button>
            }
          />
        )}
        {close}
      </div>

      <div
        className={s.body}
        ref={history}
        aria-label={`Conversation with ${person.name}`}
        role="log"
      >
        {person.relationship === "incoming" && (
          <div className={s.requestCard}>
            <div className={s.cardInfo}>
              <span className={s.cardIcon} aria-hidden="true">
                <UserPlus />
              </span>
              <span>
                <span className={s.cardTitle}>{person.name}</span>
                <span className={s.cardDetail}>Wants to be friends</span>
              </span>
            </div>
            <div className={s.cardActions}>
              <button
                type="button"
                className={s.pillGhost}
                disabled={command.isBusy}
                onClick={() => act("decline")}
              >
                Decline
              </button>
              <button
                type="button"
                className={s.pillPrimary}
                disabled={command.isBusy}
                onClick={() => act("accept")}
              >
                Accept
              </button>
            </div>
          </div>
        )}

        {thread.state === "loading" ? (
          <div className={s.empty} role="status">
            <span className={s.spinner} aria-hidden="true" />
          </div>
        ) : thread.state === "failed" ? (
          <p className={s.empty}>Messages couldn’t be loaded.</p>
        ) : thread.events.length === 0 ? (
          person.relationship !== "incoming" && (
            <div className={s.empty}>
              <EmptyState
                title={
                  person.canContact ? "Start a conversation" : "No messages yet"
                }
                illustration="conversation"
              />
            </div>
          )
        ) : (
          <motion.div
            key={person.id}
            initial={{ opacity: 0.55 }}
            animate={{ opacity: 1 }}
            transition={{ duration: 0.14, ease: "easeOut" }}
          >
            {thread.hasOlder && (
              <p className={s.quiet}>
                <ActionButton
                  treatment="compact-form"
                  onClick={() => {
                    const node = history.current;
                    if (node) {
                      restoreScrollRef.current =
                        node.scrollHeight - node.scrollTop;
                    }
                    thread.loadOlder();
                  }}
                >
                  Earlier messages
                </ActionButton>
              </p>
            )}
            {thread.events.map((event, idx) => {
              const prev = idx > 0 ? thread.events[idx - 1] : null;
              const next =
                idx + 1 < thread.events.length ? thread.events[idx + 1] : null;
              const currMs = new Date(event.sentAt).getTime();
              const prevMs = prev ? new Date(prev.sentAt).getTime() : null;
              const nextMs = next ? new Date(next.sentAt).getTime() : null;
              const showStamp =
                prevMs === null || currMs - prevMs >= STAMP_GAP_MS;

              const samePrev =
                !showStamp &&
                event.kind === "message" &&
                prev?.kind === "message" &&
                prev.isMine === event.isMine &&
                prevMs !== null &&
                currMs - prevMs < GROUP_GAP_MS;
              const sameNext =
                event.kind === "message" &&
                next?.kind === "message" &&
                next.isMine === event.isMine &&
                nextMs !== null &&
                nextMs - currMs < GROUP_GAP_MS;

              const groupPos: "solo" | "first" | "middle" | "last" =
                samePrev && sameNext
                  ? "middle"
                  : samePrev
                    ? "last"
                    : sameNext
                      ? "first"
                      : "solo";

              return (
                <div key={event.id}>
                  {showStamp && (
                    <p className={s.day}>{formatRelativeStamp(event.sentAt)}</p>
                  )}
                  <Event
                    event={event}
                    person={person}
                    groupPos={groupPos}
                    groupedWithNext={sameNext}
                    showAvatar={!sameNext}
                    respond={source.respond}
                    onTrade={onTrade}
                    onJoin={onJoin}
                  />
                </div>
              );
            })}
          </motion.div>
        )}
      </div>

      {person.isBlocked ? (
        <div className={s.statusBar} role="status">
          <span className={s.statusText}>
            <Ban size={15} aria-hidden="true" />
            You blocked {person.name}.
          </span>
          <button
            type="button"
            className={s.pillGhost}
            disabled={command.isBusy}
            onClick={() => act("unblock")}
          >
            Unblock
          </button>
        </div>
      ) : person.isDeleted ? (
        <div className={s.statusBar} role="status">
          <span>This player’s account was deleted.</span>
        </div>
      ) : !person.canContact ? (
        <div className={s.statusBar} role="status">
          <span>You can’t message this player right now.</span>
        </div>
      ) : (
        <>
          {source.delivery.state === "unconfirmed" && (
            <div className={s.statusBar} role="status">
              <span>Couldn’t confirm delivery status.</span>
              <button
                type="button"
                className={s.pillPrimary}
                disabled={source.delivery.isChecking}
                onClick={source.checkDelivery}
              >
                Check delivery
              </button>
            </div>
          )}
          <Composer source={source} person={person} />
        </>
      )}

      <ConfirmationDialog
        open={confirm !== null}
        title={
          confirm === "remove"
            ? `Remove ${person.name}?`
            : `Block ${person.name}?`
        }
        description={
          confirm === "remove"
            ? "You’ll stay able to read your messages."
            : "They won’t be able to message you. Your history stays."
        }
        tone="danger"
        pending={command.isBusy}
        cancelLabel="Cancel"
        confirmLabel={confirm === "remove" ? "Remove friend" : "Block"}
        returnFocusRef={menuTrigger}
        onCancel={() => setConfirm(null)}
        onConfirm={() => {
          if (!confirm) return;
          const action = confirm;
          void command
            .run(() => source.act(person.id, action))
            .then((outcome) => {
              if (outcome?.status === "success") setConfirm(null);
              else if (outcome) toast.error(outcome.message);
            });
        }}
      />
    </div>
  );
}

function Event({
  event,
  person,
  groupPos,
  groupedWithNext,
  showAvatar,
  respond,
  onTrade,
  onJoin,
}: {
  event: ThreadEvent;
  person: MessagingPerson;
  groupPos: "solo" | "first" | "middle" | "last";
  groupedWithNext: boolean;
  showAvatar: boolean;
  respond: Extract<MessagingSource, { status: "ready" }>["respond"];
  onTrade: (personId: string) => void;
  onJoin: (roomId?: string) => void;
}): ReactElement {
  const command = useCommand();
  if (event.kind === "message") {
    return (
      <motion.div
        className={event.isMine ? `${s.message} ${s.mine}` : s.message}
        data-grouped={groupedWithNext ? "true" : undefined}
        initial={{ opacity: 0, y: 5, scale: 0.985 }}
        animate={{ opacity: 1, y: 0, scale: 1 }}
        transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
      >
        {!event.isMine &&
          (showAvatar ? (
            <PersonPortrait
              personId={person.id}
              fallbackPortrait={person.portrait}
              diameter={30}
            />
          ) : (
            <span className={s.avatarSpacer} aria-hidden="true" />
          ))}
        <span
          className={s.bubble}
          data-pos={groupPos}
          title={exactTimeOf(event.sentAt)}
        >
          {event.body}
        </span>
      </motion.div>
    );
  }
  const isOpen = event.state === "open" && !person.isBlocked;
  const outcome =
    event.state === "declined"
      ? "Declined"
      : event.state === "expired"
        ? "Expired"
        : null;
  return (
    <div className={s.card}>
      <div className={s.cardInfo}>
        <span className={s.cardIcon} aria-hidden="true">
          {event.kind === "trade" ? <Repeat2 /> : <UsersRound />}
        </span>
        <span>
          <span className={s.cardTitle}>
            {event.kind === "trade" ? "Trade offer" : "Game invite"}
          </span>
          <span className={s.cardDetail}>
            {event.kind === "game" ? event.detail : "Open trade room"}
          </span>
        </span>
      </div>
      {outcome ? (
        <p className={s.cardOutcome}>{outcome}</p>
      ) : (
        <div className={s.cardActions}>
          <button
            type="button"
            className={s.pillGhost}
            disabled={!isOpen || !respond || command.isBusy}
            onClick={() =>
              respond && void command.run(() => respond(event.id, "decline"))
            }
          >
            Decline
          </button>
          <button
            type="button"
            className={s.pillPrimary}
            disabled={!isOpen}
            onClick={
              event.kind === "trade"
                ? () => onTrade(person.id)
                : () => onJoin(event.roomId)
            }
          >
            {event.kind === "trade" ? "Trade" : "Join"}
          </button>
        </div>
      )}
    </div>
  );
}

/** Enter sends; Shift+Enter adds a line; typing in an IME never sends. */
function Composer({
  source,
  person,
}: {
  source: Extract<MessagingSource, { status: "ready" }>;
  person: MessagingPerson;
}): ReactElement {
  const blocked = !person.canContact;
  const isSending = source.delivery.state === "sending";
  const ready =
    canSend(source.draft) &&
    !blocked &&
    source.delivery.state !== "unconfirmed";

  return (
    <div className={s.composerWrap}>
      <form
        className={s.composer}
        onSubmit={(event) => {
          event.preventDefault();
          if (ready && !isSending) source.send();
        }}
      >
        <textarea
          className={s.textarea}
          aria-label={`Message ${person.name}`}
          placeholder={`Message ${person.name}…`}
          rows={1}
          value={source.draft}
          maxLength={MESSAGE_LIMIT * 2}
          disabled={blocked}
          onChange={(event) => source.setDraft(event.currentTarget.value)}
          onKeyDown={(event) => {
            if (
              event.key === "Enter" &&
              !event.shiftKey &&
              !event.nativeEvent.isComposing
            ) {
              event.preventDefault();
              if (ready && !isSending) source.send();
            }
          }}
        />
        <button
          type="submit"
          className={s.sendButton}
          aria-label="Send"
          disabled={!ready || isSending}
        >
          <ArrowUp aria-hidden="true" />
        </button>
      </form>
    </div>
  );
}

import { COIN_ICON_SRC } from "../../lib/coin-asset";
import {
  memo,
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
  Ban,
  Bell,
  Check,
  ChevronRight,
  CircleCheck,
  CircleUserRound,
  EllipsisVertical,
  MessageSquare,
  Repeat2,
  Search,
  ShieldCheck,
  Swords,
  Tag,
  UserPlus,
  UsersRound,
  X,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  designPixels,
  EmptyState,
  NotificationDot,
  TextField,
  toast,
} from "@spellwake/ui";
import type { PresenceStatus } from "@spellwake/application-contracts";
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
import { useOrientation } from "../../lib/display-scale";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import {
  ChatAvatarTooltip,
  formatRelativeStamp,
  GROUP_GAP_MS,
  MessageBubble,
  MessageComposer,
  MessageSystemDivider,
  STAMP_GAP_MS,
  type MessageGroupPosition,
} from "./MessageThread";
import { recentReportMessageIds } from "../../messaging/report-messages";
import { ReportPlayerDialog } from "../moderation/ReportPlayerDialog";
import * as s from "./messages.css";

/** What the panel shows: one person's thread, Updates, Requests or Find People. */
export type MessagesView =
  | { kind: "person"; id: string }
  | { kind: "updates" }
  | { kind: "requests" }
  | { kind: "find" };

export type ActiveLobbyInviteTarget = {
  eventId: string;
  title: string;
};

const PRESENCE_LABEL: Record<PresenceStatus, string> = {
  online: "Online",
  away: "Away",
  offline: "Offline",
};

/** Renders a player's live portrait artwork + chosen framing (Rank, Patreon, or Default). */
function PersonPortrait({
  personId,
  fallbackPortrait,
  diameter,
  presence = null,
}: {
  personId: string;
  fallbackPortrait: PortraitData | null;
  diameter: number;
  /** Bottom-right presence badge for unblocked mutual friends on chat & friends surfaces only. */
  presence?: PresenceStatus | null;
}): ReactElement {
  const identity = usePublicPlayerIdentity(personId);
  const portrait = identity.portrait ?? fallbackPortrait;
  // While the first cold profile fetch is in flight, hold a quiet circular slot
  // so we never flash the wrong default artwork before swapping to the real portrait.
  const avatar =
    identity.isLoading && !portrait ? (
      <span
        className={s.portraitPlaceholder}
        style={{
          width: designPixels(diameter),
          height: designPixels(diameter),
        }}
        aria-hidden="true"
      />
    ) : (
      <Portrait
        portrait={portrait}
        sealId={identity.sealId}
        diameter={diameter}
        seed={personId}
      />
    );
  if (!presence) return avatar;
  return (
    <span className={s.portraitSlot}>
      {avatar}
      <span
        className={s.presenceDot}
        data-presence={presence}
        aria-hidden="true"
      />
    </span>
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
 * Messages & Notifications in two obsidian tones: a dark rail (Updates pinned at
 * top, Friends with previews, always-visible Requests + Find footer) beside the
 * lighter surface that holds the active thread, updates, requests, or player
 * search. An upright phone shows one of the two at a time.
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
  activeLobby = null,
  onInviteToTable = null,
  inLiveSession = false,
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
  /** Opens the shared lobby for a game or table invite card. */
  onJoin: (target?: { roomId?: string; eventId?: string }) => void;
  /** Opens a player's PublicProfileDialog (`?player=<id>`). */
  onOpenProfile: (personId: string) => void;
  /** Active hosted lobby, when the current player can invite friends directly. */
  activeLobby?: ActiveLobbyInviteTarget | null;
  /** Sends a table invitation to the given friend for `activeLobby`. */
  onInviteToTable?: ((personId: string, personName: string) => Promise<void>) | null;
  /** True while inside a match, table lobby, or tournament hub — disables away-navigation actions. */
  inLiveSession?: boolean;
  presentation: "panel" | "sheet";
}): ReactElement {
  const ready = source.status === "ready" ? source : null;
  const isSheet = presentation === "sheet";
  const [sheetShowsList, setSheetShowsList] = useState(isSheet);
  // A phone on its side is wide enough to keep the rail beside the thread.
  const showsBoth = useOrientation() === "landscape" || !isSheet;
  const pane = showsBoth ? "both" : sheetShowsList ? "list" : "content";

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

  const backButton = !showsBoth ? (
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
      className={showsBoth ? s.sidebar : s.sidebarSheet}
      aria-label="Conversations"
    >
      {/* On its side a phone has no height to spare, and the drawer is named already. */}
      {!(isSheet && showsBoth) && (
        <header className={s.head}>
          <div className={s.headText}>
            <h2 className={s.title}>Messages</h2>
          </div>
          {isSheet && close}
        </header>
      )}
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
            const friendPresence =
              !friend.isBlocked && !friend.isDeleted
                ? (friend.presence ?? null)
                : null;
            const ariaParts = [
              friend.name,
              friendPresence ? PRESENCE_LABEL[friendPresence] : null,
              friend.unread ? `${friend.unread} unread` : null,
            ].filter(Boolean);
            return (
              <div key={friend.id} role="listitem">
                <button
                  type="button"
                  className={s.sideItem}
                  aria-label={ariaParts.join(", ")}
                  aria-current={isSelected ? "true" : undefined}
                  onClick={() => selectView({ kind: "person", id: friend.id })}
                >
                  <PersonPortrait
                    personId={friend.id}
                    fallbackPortrait={friend.portrait}
                    diameter={38}
                    presence={friendPresence}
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
        ) : source.status === "loading" ? (
          <p className={s.sideEmpty}>Loading…</p>
        ) : (
          <div className={s.sideEmptyState}>
            <EmptyState
              illustration="players"
              size="compact"
              title="No friends yet"
            />
          </div>
        )}
      </div>

      <div className={s.sideFoot}>
        <button
          type="button"
          className={s.sideFootBtn}
          aria-label={
            ready?.attention
              ? ready.attention === 1
                ? "Requests, 1 needs attention"
                : `Requests, ${ready.attention} need attention`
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
          {!showsBoth && <h2 className={s.title}>Messages</h2>}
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
    <UpdatesList
      updates={updates}
      inLiveSession={inLiveSession}
      back={backButton}
      close={close}
    />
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
      onOpenProfile={onOpenProfile}
      onOpenThread={(id) => selectView({ kind: "person", id })}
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
      activeLobby={activeLobby}
      onInviteToTable={onInviteToTable}
      inLiveSession={inLiveSession}
    />
  );

  return (
    <div
      className={presentation === "panel" ? s.panel : s.sheet}
      role={presentation === "panel" ? "dialog" : undefined}
      aria-label={presentation === "panel" ? "Messages" : undefined}
      data-messages-pane={pane}
      onKeyDown={(event) => {
        if (event.key === "Escape" && presentation === "panel") {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      {pane !== "content" && sidebarNode}
      {pane !== "list" && content}
    </div>
  );
}

const UPDATE_ICON: Record<UpdateKind, ReactElement> = {
  "trade-offer": <ArrowLeftRight strokeWidth={2.2} aria-hidden="true" />,
  "trade-accepted": <CircleCheck fill="currentColor" stroke="#14120e" strokeWidth={1.8} aria-hidden="true" />,
  sold: <Tag fill="currentColor" strokeWidth={1.6} aria-hidden="true" />,
  "game-invite": <Swords strokeWidth={2.2} aria-hidden="true" />,
  "crucible-update": <Bell fill="currentColor" strokeWidth={1.6} aria-hidden="true" />,
  other: <Bell fill="currentColor" strokeWidth={1.6} aria-hidden="true" />,
};

const UPDATE_HINT: Partial<Record<UpdateKind, string>> = {
  "trade-offer": "Open trade",
  sold: "View listings",
  "game-invite": "Join table",
  "crucible-update": "View Crucible",
};

function UpdateRow({
  update,
  onOpen,
}: {
  update: Update;
  onOpen: ((update: Update) => void) | null;
}): ReactElement {
  const ended = update.inviteStatusLabel ?? null;
  const hint = ended ?? UPDATE_HINT[update.kind];
  const clickable = Boolean(!ended && UPDATE_HINT[update.kind] && onOpen);
  const inner = (
    <>
      <span className={s.updateIcon} data-new={update.isNew}>
        {UPDATE_ICON[update.kind]}
      </span>
      <span className={s.rowBody}>
        <span className={s.rowName}>{renderUpdateTitle(update)}</span>
        {hint && (ended || onOpen) && <span className={s.rowLine}>{hint}</span>}
      </span>
      <span className={s.rowTrail}>
        {update.isNew && <NotificationDot size="sm" />}
        {clickable && <ChevronRight aria-hidden="true" />}
      </span>
    </>
  );
  return clickable && onOpen ? (
    <button type="button" className={s.row} onClick={() => onOpen(update)}>
      {inner}
    </button>
  ) : (
    <div className={`${s.row} ${s.rowStill}`}>{inner}</div>
  );
}

function UpdatesList({
  updates,
  inLiveSession,
  back,
  close,
}: {
  updates: UpdatesSource;
  inLiveSession: boolean;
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
              <UpdateRow
                update={update}
                onOpen={inLiveSession ? null : ready.open}
              />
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

/** One search for discoverable players. Clicking a player opens their profile; quick icons add/message directly. */
function FindPeople({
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
  const { search } = source;
  const listRef = useRef<HTMLUListElement>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  useScrollTopOnChange(listRef, search.query);

  const handleAction = async (personId: string, action: "add" | "accept") => {
    setBusyId(personId);
    try {
      const outcome = await source.act(personId, action);
      if (outcome.status === "fail") toast.error(outcome.message);
    } finally {
      setBusyId(null);
    }
  };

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
        <div className={s.empty}>
          <p>Players couldn’t be loaded.</p>
          {search.retry && (
            <ActionButton treatment="compact-form" onClick={search.retry}>
              Try again
            </ActionButton>
          )}
        </div>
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
          {search.results.map((person) => {
            const isBusy = busyId === person.id;
            const subtitle =
              person.relationship === "none" &&
              !person.isBlocked &&
              !person.isDeleted
                ? null
                : relationshipLabel(person) || null;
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
                      {subtitle && <span className={s.rowLine}>{subtitle}</span>}
                    </span>
                  </button>
                  <span className={s.cardActions}>
                    {person.isBlocked ? null : person.relationship === "none" ? (
                      <button
                        type="button"
                        className={s.findActionBtn}
                        disabled={busyId !== null}
                        aria-label={`Add ${person.name} as friend`}
                        title="Add friend"
                        onClick={() => void handleAction(person.id, "add")}
                      >
                        <UserPlus size={16} aria-hidden="true" />
                      </button>
                    ) : person.relationship === "incoming" ? (
                      <button
                        type="button"
                        className={s.pillPrimary}
                        disabled={busyId !== null}
                        onClick={() => void handleAction(person.id, "accept")}
                      >
                        {isBusy ? "…" : "Accept"}
                      </button>
                    ) : person.relationship === "friend" ? (
                      <button
                        type="button"
                        className={s.findActionBtn}
                        aria-label={`Message ${person.name}`}
                        title="Message"
                        onClick={() => onOpenThread(person.id)}
                      >
                        <MessageSquare size={16} aria-hidden="true" />
                      </button>
                    ) : null}
                  </span>
                </div>
              </li>
            );
          })}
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
  activeLobby,
  onInviteToTable,
  inLiveSession,
}: {
  source: Extract<MessagingSource, { status: "ready" }>;
  back: ReactElement | null;
  close: ReactElement;
  onTrade: (personId: string) => void;
  onJoin: (target?: { roomId?: string; eventId?: string }) => void;
  onOpenProfile: (personId: string) => void;
  activeLobby: ActiveLobbyInviteTarget | null;
  onInviteToTable: ((personId: string, personName: string) => Promise<void>) | null;
  inLiveSession: boolean;
}): ReactElement {
  const thread = source.thread;
  const history = useRef<HTMLDivElement>(null);
  const command = useCommand();
  const menuTrigger = useRef<HTMLButtonElement>(null);
  const [reportOpen, setReportOpen] = useState(false);
  const lastEventId = thread?.events[thread.events.length - 1]?.id ?? null;
  const eventCount = thread?.events.length ?? 0;
  const restoreScrollRef = useRef<number | null>(null);

  // The composer, trade cards and fonts can settle after the thread mounts.
  // Follow that layout until the reader scrolls up or asks for older messages.
  useLayoutEffect(() => {
    restoreScrollRef.current = null;
    const node = history.current;
    if (!node) return;
    let anchored = true;
    const follow = () => {
      if (anchored && restoreScrollRef.current === null) {
        node.scrollTop = node.scrollHeight;
      }
    };
    const track = () => {
      anchored = node.scrollHeight - node.scrollTop - node.clientHeight <= 2;
    };
    follow();
    const resize = new ResizeObserver(follow);
    resize.observe(node);
    for (const child of node.children) resize.observe(child);
    node.addEventListener("scroll", track);
    return () => {
      resize.disconnect();
      node.removeEventListener("scroll", track);
    };
  }, [thread?.person.id, thread?.state, lastEventId]);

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
            {back && <h2 className={s.title}>Messages</h2>}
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
      case "block":
        return <Ban />;
    }
  };

  // Remove friend and Block live on the player's public profile so they can't be misclicked next to Start trade.
  const menuActions = personMenu(person).filter(
    (action) => action !== "remove" && action !== "block",
  );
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
          ...(activeLobby && onInviteToTable
            ? [
                {
                  id: "invite-to-table",
                  label: "Invite to table",
                  leading: <UserPlus />,
                },
              ]
            : []),
          {
            id: "start-trade",
            label: "Start trade",
            leading: <ArrowLeftRight />,
            disabled: inLiveSession,
            ...(inLiveSession ? { detail: "Unavailable during session" } : {}),
          },
        ]
      : []),
    ...menuActions.map((action, index) => ({
      id: action,
      label: ACTION_LABEL[action],
      leading: actionIcon(action),
      ...(index === 0 && !person.isDeleted ? { dividerBefore: true } : {}),
    })),
    ...(!person.isDeleted
      ? [
          {
            id: "report-player",
            label: "Report player",
            leading: <Ban />,
            dividerBefore: menuActions.length === 0,
          },
        ]
      : []),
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
              presence={
                person.relationship === "friend" &&
                !person.isBlocked &&
                !person.isDeleted
                  ? (person.presence ?? null)
                  : null
              }
            />
            <span className={s.headText}>
              <h2 className={s.title} id="thread-title" tabIndex={-1}>
                {person.name}
              </h2>
              <p className={s.relation}>
                {person.isBlocked && <Ban size={12} aria-hidden="true" />}
                {person.relationship === "friend" &&
                  !person.isBlocked &&
                  !person.isDeleted &&
                  person.presence && (
                    <>
                      <span
                        className={s.presenceText}
                        data-presence={person.presence}
                      >
                        {PRESENCE_LABEL[person.presence]}
                      </span>
                      <span aria-hidden="true">·</span>
                    </>
                  )}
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
              if (id === "invite-to-table") {
                void onInviteToTable?.(person.id, person.name);
                return;
              }
              if (id === "start-trade") {
                onTrade(person.id);
                return;
              }
              if (id === "report-player") {
                setReportOpen(true);
                return;
              }
              const action = id as PersonAction;
              act(action);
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
                    <MessageSystemDivider>
                      {formatRelativeStamp(event.sentAt)}
                    </MessageSystemDivider>
                  )}
                  <Event
                    event={event}
                    person={person}
                    groupPos={groupPos}
                    groupedWithNext={sameNext}
                    showAvatar={!sameNext}
                    respond={source.respond}
                    currentUsername={source.currentUsername}
                    toggleReaction={source.toggleReaction}
                    onTrade={onTrade}
                    onJoin={onJoin}
                    inLiveSession={inLiveSession}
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

      {reportOpen && !person.isDeleted && (
        <ReportPlayerDialog
          open={reportOpen}
          reportedAccountId={person.id}
          reportedUsername={person.name}
          sourceSurface="direct_message"
          recentMessageIds={recentReportMessageIds(
            thread.events,
            (ev) => ev.kind === "message" && !ev.isMine,
          )}
          onBlockSeparately={
            !person.isBlocked ? () => act("block") : undefined
          }
          onClose={() => setReportOpen(false)}
        />
      )}

    </div>
  );
}

const Event = memo(function Event({
  event,
  person,
  groupPos,
  groupedWithNext,
  showAvatar,
  respond,
  currentUsername,
  toggleReaction,
  onTrade,
  onJoin,
  inLiveSession,
}: {
  event: ThreadEvent;
  person: MessagingPerson;
  groupPos: MessageGroupPosition;
  groupedWithNext: boolean;
  showAvatar: boolean;
  respond: Extract<MessagingSource, { status: "ready" }>["respond"];
  currentUsername?: string | null | undefined;
  toggleReaction?:
    | Extract<MessagingSource, { status: "ready" }>["toggleReaction"]
    | undefined;
  onTrade: (personId: string) => void;
  onJoin: (target?: { roomId?: string; eventId?: string }) => void;
  inLiveSession: boolean;
}): ReactElement {
  const command = useCommand();
  if (event.kind === "message") {
    return (
      <MessageBubble
        body={event.body}
        isMine={event.isMine}
        groupPos={groupPos}
        groupedWithNext={groupedWithNext}
        reactions={event.reactions}
        currentUsername={currentUsername}
        onToggleReaction={
          toggleReaction && !person.isBlocked
            ? (emoji) => toggleReaction(event.id, emoji)
            : undefined
        }
        avatar={
          !event.isMine && showAvatar ? (
            <ChatAvatarTooltip label={person.name}>
              <PersonPortrait
                personId={person.id}
                fallbackPortrait={person.portrait}
                diameter={30}
              />
            </ChatAvatarTooltip>
          ) : undefined
        }
      />
    );
  }
  const isMine = Boolean(event.isMine);
  const isTableInvite = event.kind === "game" && Boolean(event.eventId);
  const isOpen = event.state === "open" && !person.isBlocked;
  const outcome =
    event.state === "completed"
      ? "Complete"
      : event.state === "joined"
        ? "Joined"
        : event.state === "full"
          ? "Table full"
          : event.state === "started"
            ? "Started"
            : event.state === "canceled"
              ? "Cancelled"
              : event.state === "declined"
                ? "Declined"
                : event.state === "expired"
                  ? "Expired"
                  : null;
  const cardTitle =
    event.kind === "trade"
      ? event.state === "completed"
        ? "Trade complete"
        : event.state === "open"
          ? isMine
            ? "Trade open"
            : `${person.name} wants to trade`
          : "Trade"
      : event.state === "open"
        ? isMine
          ? isTableInvite
            ? "Table invite sent"
            : "Game invite sent"
          : isTableInvite
            ? `${person.name} invited you to a table`
            : `${person.name} invited you to a game`
        : isTableInvite
          ? "Table invite"
          : "Game invite";
  const cardDetail =
    event.kind === "game"
      ? event.detail
      : event.state === "open"
        ? "Open trade room"
        : `With ${person.name}`;
  const showHostInvitedBadge =
    !outcome && event.kind === "game" && isMine && inLiveSession;
  const primaryLabel =
    event.kind === "trade"
      ? "Open trade"
      : isTableInvite
        ? isMine
          ? "Open table"
          : "Join table"
        : "Join";
  const cardBody = (
    <div className={isMine ? s.cardMine : s.cardTheirs}>
      <div className={s.cardInfo}>
        <span className={s.cardIcon} aria-hidden="true">
          {event.kind === "trade" ? <Repeat2 /> : <Swords />}
        </span>
        <span>
          <span className={s.cardTitle}>{cardTitle}</span>
          <span className={s.cardDetail}>{cardDetail}</span>
        </span>
      </div>
      {outcome || showHostInvitedBadge ? (
        <p className={s.cardOutcome}>{outcome ?? "Invited"}</p>
      ) : (
        <div className={s.cardActions}>
          {respond && !isMine && (
            <button
              type="button"
              className={s.pillGhost}
              disabled={!isOpen || command.isBusy}
              onClick={() =>
                void command.run(() => respond(event.id, "decline"))
              }
            >
              Decline
            </button>
          )}
          <button
            type="button"
            className={s.pillPrimary}
            disabled={!isOpen || inLiveSession}
            title={inLiveSession ? "Leave your current session first" : undefined}
            onClick={
              event.kind === "trade"
                ? () => onTrade(person.id)
                : () =>
                    onJoin({
                      ...(event.eventId ? { eventId: event.eventId } : {}),
                      ...(event.roomId ? { roomId: event.roomId } : {}),
                    })
            }
          >
            {primaryLabel}
          </button>
        </div>
      )}
    </div>
  );
  if (isMine) {
    return <div className={s.cardMineRow}>{cardBody}</div>;
  }
  return (
    <div className={s.cardIncomingRow}>
      <PersonPortrait
        personId={person.id}
        fallbackPortrait={person.portrait}
        diameter={30}
      />
      {cardBody}
    </div>
  );
});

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
  const canSubmit =
    canSend(source.draft) && source.delivery.state !== "unconfirmed";

  return (
    <MessageComposer
      label={`Message ${person.name}`}
      placeholder={`Message ${person.name}…`}
      value={source.draft}
      maxLength={MESSAGE_LIMIT * 2}
      disabled={blocked}
      canSubmit={canSubmit}
      isSending={isSending}
      onChange={source.setDraft}
      onSend={source.send}
    />
  );
}

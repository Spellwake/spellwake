import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import {
  ArrowRight,
  Check,
  ChevronLeft,
  Copy,
  EllipsisVertical,
  Plus,
  UserPlus,
} from "@spellwake/ui/icons";
import type { EventVisibility } from "@spellwake/application-contracts";
import {
  ActionButton,
  ActionMenu,
  Checkbox,
  CoinAmount,
  ConfirmationDialog,
  Dialog,
  EmptyState,
  SelectMenu,
  TabBar,
  TextField,
  toast,
  type MenuCommand,
  type SelectOption,
} from "@spellwake/ui";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import { CountdownPill } from "../../components/CountdownPill";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import {
  exactTimeOf,
  formatRelativeStamp,
  GROUP_GAP_MS,
  MessageBubble,
  MessageComposer,
  MessageSystemDivider,
  STAMP_GAP_MS,
} from "../messages/MessageThread";
import { TableSeatAvatar } from "./TableAvatar";
import {
  cardSourceLabel,
  limitedOwnershipLabel,
  lobbyExpiryMs,
  structureLabel,
  tableProfileLabel,
  totalEntryCoins,
  totalPrizePoolCoins,
  type TableChatMessage,
  type TableLentDeck,
  type TableParticipantPreview,
  type TableSummary,
} from "./tables-types";
import * as s from "./table-lobby.css";

const LOGO_SRC = `${import.meta.env.BASE_URL}logo.svg`;
const COUNTDOWN_TOTAL_MS = 5000;

export interface LobbyDeckOption {
  id: string;
  revisionId: string;
  name: string;
  formatId: string | null;
  formatName: string | null;
  lentByHost?: boolean;
}

const VISIBILITY_OPTIONS: readonly SelectOption[] = [
  { value: "open", label: "Open" },
  { value: "friends_only", label: "Friends" },
  { value: "invite_only", label: "Private" },
];

function visibilityLabel(v: EventVisibility): string {
  if (v === "open") return "Open";
  if (v === "friends_only") return "Friends";
  return "Private";
}

function ChatAvatar({ accountId }: { accountId: string | null }): ReactElement {
  const { portrait, sealId } = usePublicPlayerIdentity(accountId);
  return <Portrait portrait={portrait} sealId={sealId} diameter={28} />;
}

export function TableLobbyView({
  table,
  selfAccountId,
  participants,
  lentDecks,
  messages,
  formatName,
  ownDecks,
  busyAction,
  sendingMessage,
  onUpdateVisibility,
  onSelectDeck,
  onToggleReady,
  onTriggerCountdown,
  onCancelCountdown,
  onStart,
  onLeave,
  onCancel,
  onAddBot,
  onKickParticipant,
  onSwitchTeam,
  onSetLentDecks,
  onSendMessage,
}: {
  table: TableSummary;
  selfAccountId: string | null;
  participants: readonly TableParticipantPreview[];
  lentDecks: readonly TableLentDeck[];
  messages: readonly TableChatMessage[];
  formatName: string | null;
  ownDecks: readonly LobbyDeckOption[];
  busyAction: string | null;
  sendingMessage: boolean;
  onUpdateVisibility: (visibility: EventVisibility) => void;
  onSelectDeck: (deckRevisionId: string | null) => void;
  onToggleReady: (nextReady: boolean) => void;
  onTriggerCountdown: () => void;
  onCancelCountdown: () => void;
  onStart: () => void;
  onLeave: () => void;
  onCancel: () => void;
  onAddBot: () => void;
  onKickParticipant: (participantId: string) => void;
  onSwitchTeam: (participantId: string, nextTeam: string) => void;
  onSetLentDecks: (participantId: string, deckIds: readonly string[]) => void;
  onSendMessage: (body: string) => void;
}): ReactElement {
  const isHost = table.isHost;
  const isConstructed = table.cardSource === "constructed";
  const canLend = isHost && table.playMode === "open" && isConstructed;
  const isTeamMode =
    table.isTwoHeadedGiant ||
    table.tableProfileKey === "two_headed_giant" ||
    table.tableProfileKey === "three_headed_giant" ||
    table.tableProfileKey === "emperor";

  const [sideTab, setSideTab] = useState<"chat" | "rules">("chat");
  const [lastSeenMsgCount, setLastSeenMsgCount] = useState(messages.length);
  const [search, setSearch] = useState("");
  const [chatDraft, setChatDraft] = useState("");
  const [confirmExit, setConfirmExit] = useState(false);
  const [inviteOpen, setInviteOpen] = useState(false);
  const [lendTarget, setLendTarget] = useState<TableParticipantPreview | null>(
    null,
  );
  const [lendSelection, setLendSelection] = useState<Set<string>>(new Set());
  const [nowMs, setNowMs] = useState(() => Date.now());
  const autoStartedRef = useRef(false);
  const chatScrollRef = useRef<HTMLDivElement>(null);

  const countdownEndMs = table.countdownEndsAt
    ? Date.parse(table.countdownEndsAt)
    : null;
  const isCountingDown =
    countdownEndMs !== null && Number.isFinite(countdownEndMs);
  const remainingCountdownMs = isCountingDown
    ? Math.max(0, countdownEndMs - nowMs)
    : 0;
  const remainingCountdownSec = Math.ceil(remainingCountdownMs / 1000);
  const progressPct = isCountingDown
    ? Math.max(
        0,
        Math.min(
          100,
          ((COUNTDOWN_TOTAL_MS - remainingCountdownMs) / COUNTDOWN_TOTAL_MS) *
            100,
        ),
      )
    : 0;

  useEffect(() => {
    const intervalMs = isCountingDown ? 100 : 1000;
    const id = window.setInterval(() => setNowMs(Date.now()), intervalMs);
    return () => window.clearInterval(id);
  }, [isCountingDown]);

  // Fire start automatically when the 5s server countdown reaches 0 (host triggers once).
  useEffect(() => {
    if (!isCountingDown) {
      autoStartedRef.current = false;
      return;
    }
    if (
      isHost &&
      remainingCountdownMs <= 0 &&
      !autoStartedRef.current &&
      table.state === "lobby"
    ) {
      autoStartedRef.current = true;
      onStart();
    }
  }, [isCountingDown, isHost, onStart, remainingCountdownMs, table.state]);

  useEffect(() => {
    if (sideTab === "chat") {
      setLastSeenMsgCount(messages.length);
      const el = chatScrollRef.current;
      if (el) el.scrollTop = el.scrollHeight;
    }
  }, [messages.length, sideTab]);

  const unreadChat = sideTab !== "chat" && messages.length > lastSeenMsgCount;

  const selfParticipant = useMemo(
    () =>
      participants.find(
        (p) => p.isSelf || (selfAccountId && p.accountId === selfAccountId),
      ) ?? null,
    [participants, selfAccountId],
  );

  // Eligible decks for the local player: own format-matching decks + host-lent decks (Open Play)
  const eligibleDecks = useMemo<LobbyDeckOption[]>(() => {
    const ownFiltered = ownDecks.filter(
      (d) => !table.formatId || !d.formatId || d.formatId === table.formatId,
    );
    const lentForSelf = selfParticipant
      ? lentDecks
          .filter((ld) => ld.participantId === selfParticipant.id)
          .map(
            (ld): LobbyDeckOption => ({
              id: ld.deckId,
              revisionId: ld.deckRevisionId,
              name: `${ld.deckName} (Lent by ${table.hostUsername})`,
              formatId: table.formatId,
              formatName,
              lentByHost: true,
            }),
          )
      : [];
    const seen = new Set(ownFiltered.map((d) => d.revisionId));
    return [
      ...ownFiltered,
      ...lentForSelf.filter((ld) => !seen.has(ld.revisionId)),
    ];
  }, [
    formatName,
    lentDecks,
    ownDecks,
    selfParticipant,
    table.formatId,
    table.hostUsername,
  ]);

  const deckOptions = useMemo<SelectOption[]>(
    () =>
      eligibleDecks.map((d) => ({
        value: d.revisionId,
        label: d.name,
      })),
    [eligibleDecks],
  );

  const selectedDeckRevId = selfParticipant?.deckRevisionId ?? "";

  // Auto-select first eligible deck once on mount if seated in Constructed with none selected.
  const autoPickedDeckRef = useRef(false);
  useEffect(() => {
    if (
      !autoPickedDeckRef.current &&
      isConstructed &&
      selfParticipant &&
      !selfParticipant.deckRevisionId &&
      eligibleDecks[0]
    ) {
      autoPickedDeckRef.current = true;
      onSelectDeck(eligibleDecks[0].revisionId);
    }
  }, [eligibleDecks, isConstructed, onSelectDeck, selfParticipant]);

  const lentCountByParticipant = useMemo(() => {
    const map = new Map<string, string[]>();
    for (const ld of lentDecks) {
      const list = map.get(ld.participantId) ?? [];
      list.push(ld.deckId);
      map.set(ld.participantId, list);
    }
    return map;
  }, [lentDecks]);

  const filteredParticipants = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return participants;
    return participants.filter((p) => p.username.toLowerCase().includes(q));
  }, [participants, search]);

  const filledCount = participants.length;
  const openSeats = Math.max(0, table.targetSeats - filledCount);
  const readyCount = participants.filter(
    (p) => p.controllerKind === "ai" || Boolean(p.isReady),
  ).length;
  const allSeatedReady =
    filledCount > 0 &&
    participants.every((p) => p.controllerKind === "ai" || Boolean(p.isReady));
  const hasMinPlayers = filledCount >= Math.max(2, table.minSeats);
  const selfIsReady = Boolean(selfParticipant?.isReady);
  const canReadySelf = Boolean(
    selfParticipant && (!isConstructed || Boolean(selectedDeckRevId)),
  );
  const canStartNow =
    isHost && hasMinPlayers && allSeatedReady && table.state === "lobby";

  const expiresMs = lobbyExpiryMs(table);
  const entryCoins = totalEntryCoins(table);
  const prizePoolCoins = totalPrizePoolCoins(table);
  const ownershipText = !isConstructed
    ? limitedOwnershipLabel(table.limitedOwnership)
    : null;
  const fundingText =
    table.packFundingMode === "host_funded"
      ? "Host funds packs"
      : table.packFundingMode === "player_funded"
        ? "Own packs"
        : "Free Open Play";

  const senderNameByAccountId = useMemo(() => {
    const map = new Map<string, string>();
    if (table.hostAccountId) map.set(table.hostAccountId, table.hostUsername);
    for (const p of participants) {
      if (p.accountId) map.set(p.accountId, p.username);
    }
    return map;
  }, [participants, table.hostAccountId, table.hostUsername]);

  function openLendDialog(participant: TableParticipantPreview) {
    setLendTarget(participant);
    setLendSelection(new Set(lentCountByParticipant.get(participant.id) ?? []));
  }

  function handleCopyInviteLink() {
    const url = `${window.location.origin}/events/${table.id}`;
    void navigator.clipboard?.writeText(url).then(
      () => toast.success("Invite link copied."),
      () => toast.error("Could not copy invite link."),
    );
  }

  function handleSendChat() {
    const trimmed = chatDraft.trim();
    if (!trimmed) return;
    onSendMessage(trimmed);
    setChatDraft("");
  }

  const rulesSummaryLine = [
    table.playMode === "open" ? "Open Play" : "Collection",
    isConstructed
      ? (formatName ?? "Constructed")
      : cardSourceLabel(table.cardSource),
    structureLabel(table.tournamentStructure, table.totalRounds),
  ].join(" · ");

  return (
    <section className={s.page} aria-label={table.title}>
      {/* Lean, Mobile-Safe Top Header */}
      <header className={s.header}>
        <div className={s.headerLeft}>
          <ActionButton
            treatment="compact-form"
            icon={<ChevronLeft size={15} aria-hidden="true" />}
            onClick={() => setConfirmExit(true)}
          >
            Tables
          </ActionButton>
          <h1 className={s.headerTitle}>{table.title}</h1>
          {expiresMs !== null && (
            <CountdownPill label="Closes in" targetMs={expiresMs} nowMs={nowMs} />
          )}
        </div>

        <div className={s.headerRight}>
          {isHost ? (
            <div className={s.visibilitySelectWrap}>
              <SelectMenu
                label="Visibility"
                value={table.visibility}
                options={VISIBILITY_OPTIONS}
                disabled={busyAction === "visibility"}
                onValueChange={(v) => onUpdateVisibility(v as EventVisibility)}
              />
            </div>
          ) : (
            <span className={s.visibilityPill}>
              {visibilityLabel(table.visibility)}
            </span>
          )}

          <ActionButton
            treatment="compact-form"
            icon={<UserPlus size={14} aria-hidden="true" />}
            onClick={() => setInviteOpen(true)}
          >
            Invite
          </ActionButton>
        </div>
      </header>

      {/* Main 416px Split-Stage Grid (Mirrors TradePage) */}
      <div className={s.split}>
        <div className={s.leftColumn}>
          {/* 1. Slim Single-Row Loadout Bar */}
          <section
            className={s.loadoutCard}
            aria-label={isConstructed ? "Deck selection" : "Limited packs"}
          >
            {table.hostIsSpectator && isHost ? (
              <div className={s.loadoutLeft}>
                <span className={s.loadoutLabel}>Spectating · Host</span>
              </div>
            ) : isConstructed ? (
              <div className={s.loadoutLeft}>
                <span className={s.deckBoxSlot} aria-hidden="true">
                  <img
                    src={LOGO_SRC}
                    alt=""
                    className={s.deckBoxLogo}
                    draggable={false}
                  />
                </span>
                <span className={s.loadoutLabel}>Deck</span>
                <div className={s.deckSelectWrap}>
                  {deckOptions.length > 0 ? (
                    <SelectMenu
                      label="Select deck"
                      value={selectedDeckRevId}
                      options={deckOptions}
                      disabled={busyAction === "deck" || isCountingDown}
                      onValueChange={(revId) => onSelectDeck(revId)}
                    />
                  ) : (
                    <span className={s.limitedSub}>
                      No eligible {formatName ?? "format"} deck
                    </span>
                  )}
                </div>
              </div>
            ) : (
              <>
                <div className={s.loadoutLeft}>
                  <span className={s.deckBoxSlot} aria-hidden="true">
                    <img
                      src={LOGO_SRC}
                      alt=""
                      className={s.deckBoxLogo}
                      draggable={false}
                    />
                  </span>
                  <div className={s.limitedSummaryText}>
                    <span className={s.limitedTitle}>
                      {table.packMixLabel ||
                        table.setName ||
                        cardSourceLabel(table.cardSource)}
                      {table.requiredProductQty > 0
                        ? ` · ${table.requiredProductQty} packs per seat`
                        : ""}
                    </span>
                    <span className={s.limitedSub}>
                      {[fundingText, ownershipText].filter(Boolean).join(" · ")}
                    </span>
                  </div>
                </div>
                {entryCoins > 0 && (
                  <div className={s.loadoutRight}>
                    <CoinAmount amount={entryCoins} iconSrc={COIN_ICON_SRC} />
                  </div>
                )}
              </>
            )}
          </section>

          {/* 2. Fixed-Column Seats Board Card */}
          <section className={s.boardCard} aria-label="Table seats">
            <div className={s.boardHeader}>
              <span className={s.boardHeading}>
                Seats · {filledCount} / {table.targetSeats} · {readyCount} ready
              </span>
              <div className={s.rosterSearchWrap}>
                <TextField
                  label="Search players"
                  hideLabel
                  treatment="compact-form"
                  type="search"
                  placeholder="Search…"
                  value={search}
                  onValueChange={setSearch}
                />
              </div>
            </div>

            <div className={s.rosterScroll}>
              {filteredParticipants.map((p, idx) => {
                const isSelf =
                  p.isSelf ||
                  Boolean(selfAccountId && p.accountId === selfAccountId);
                const seatIsHost =
                  Boolean(p.accountId) && p.accountId === table.hostAccountId;
                const seatReady =
                  p.controllerKind === "ai" || Boolean(p.isReady);
                const lentCount =
                  lentCountByParticipant.get(p.id)?.length ?? 0;

                const menuCommands: MenuCommand[] = [];
                if (canLend && p.controllerKind === "human" && !isSelf) {
                  menuCommands.push({
                    id: "lend",
                    label:
                      lentCount > 0
                        ? `Lend deck (${lentCount})…`
                        : "Lend deck…",
                  });
                }
                if (isHost && !isSelf) {
                  menuCommands.push({
                    id: "kick",
                    label:
                      p.controllerKind === "ai"
                        ? "Remove bot"
                        : "Kick from table",
                    danger: true,
                  });
                }

                const nextTeam = p.teamRef === "team_b" ? "team_a" : "team_b";
                const teamLabel = p.teamRef === "team_b" ? "Team B" : "Team A";

                return (
                  <div
                    key={p.id}
                    className={s.seatRow}
                    data-self={isSelf ? "true" : undefined}
                    data-teams={isTeamMode ? "true" : undefined}
                  >
                    <span className={s.seatIndex}>{idx + 1}</span>

                    <div className={s.seatIdentity}>
                      <TableSeatAvatar
                        accountId={p.accountId}
                        isBot={p.controllerKind === "ai"}
                        diameter={36}
                      />
                      <span className={s.seatName}>
                        {isSelf ? "You" : p.username}
                      </span>
                      {seatIsHost && <span className={s.hostTag}>Host</span>}
                      {canLend && !isSelf && lentCount > 0 && (
                        <span className={s.lentTag}>Lent {lentCount}</span>
                      )}
                    </div>

                    {isTeamMode && (
                      <div className={s.teamCell}>
                        <ActionButton
                          treatment="compact-form"
                          disabled={
                            (!isSelf && !isHost) ||
                            busyAction === `team:${p.id}` ||
                            isCountingDown
                          }
                          onClick={() => onSwitchTeam(p.id, nextTeam)}
                        >
                          {teamLabel}
                        </ActionButton>
                      </div>
                    )}

                    <div className={s.statusCell}>
                      <span
                        className={s.statusPill}
                        data-ready={seatReady ? "true" : undefined}
                      >
                        {seatReady ? "Ready" : "Not ready"}
                      </span>
                    </div>

                    <div className={s.menuCell}>
                      {menuCommands.length > 0 && (
                        <ActionMenu
                          label={`Actions for ${p.username}`}
                          trigger={
                            <ActionButton
                              treatment="compact-form"
                              className={s.iconActionButton}
                              aria-label={`Actions for ${p.username}`}
                            >
                              <EllipsisVertical size={15} aria-hidden="true" />
                            </ActionButton>
                          }
                          commands={menuCommands}
                          onCommand={(cmdId) => {
                            if (cmdId === "lend") openLendDialog(p);
                            else if (cmdId === "kick") onKickParticipant(p.id);
                          }}
                        />
                      )}
                    </div>
                  </div>
                );
              })}

              {openSeats > 0 && !search.trim() && (
                <div
                  className={s.seatRow}
                  data-teams={isTeamMode ? "true" : undefined}
                >
                  <span className={s.seatIndex}>{filledCount + 1}</span>

                  <div className={s.seatIdentity}>
                    <span className={s.seatOpenCircle} aria-hidden="true">
                      <Plus size={14} />
                    </span>
                    <span className={s.seatOpenLabel}>
                      {openSeats === 1
                        ? "Open seat"
                        : `${openSeats} open seats`}
                    </span>
                  </div>

                  {isTeamMode && <div className={s.teamCell} />}

                  <div className={s.statusCell}>
                    {isHost && table.allowAiBots ? (
                      <ActionButton
                        treatment="compact-form"
                        pending={busyAction === "bot"}
                        disabled={isCountingDown}
                        onClick={onAddBot}
                      >
                        + Bot
                      </ActionButton>
                    ) : (
                      <span className={s.statusPill}>Open</span>
                    )}
                  </div>

                  <div className={s.menuCell}>
                    <ActionButton
                      treatment="compact-form"
                      className={s.iconActionButton}
                      aria-label="Invite to open seat"
                      onClick={() => setInviteOpen(true)}
                    >
                      <Plus size={14} aria-hidden="true" />
                    </ActionButton>
                  </div>
                </div>
              )}
            </div>

            {/* Fixed-Height Footer Bar (Zero-Shift 5-Second Countdown) */}
            <div className={s.footerBar} role="status" aria-live="polite">
              <span
                className={s.footerSummary}
                data-counting={isCountingDown ? "true" : undefined}
              >
                {isCountingDown
                  ? `Starting in ${Math.max(1, remainingCountdownSec)}s…`
                  : filledCount < 2
                    ? "Need at least 1 other player or bot to start"
                    : rulesSummaryLine}
              </span>

              <div className={s.footerActions}>
                {isCountingDown ? (
                  <ActionButton
                    treatment="compact-form"
                    pending={busyAction === "countdown" || busyAction === "ready"}
                    onClick={() =>
                      isHost ? onCancelCountdown() : onToggleReady(false)
                    }
                  >
                    Cancel ({Math.max(1, remainingCountdownSec)}s)
                  </ActionButton>
                ) : (
                  <>
                    {selfParticipant && (
                      <ActionButton
                        treatment="compact-form"
                        emphasis={selfIsReady ? "neutral" : "primary"}
                        pending={busyAction === "ready"}
                        disabled={!canReadySelf && !selfIsReady}
                        icon={
                          selfIsReady ? (
                            <Check size={14} aria-hidden="true" />
                          ) : undefined
                        }
                        onClick={() => onToggleReady(!selfIsReady)}
                      >
                        {selfIsReady ? "Ready" : "Ready up"}
                      </ActionButton>
                    )}

                    {isHost && (
                      <ActionButton
                        emphasis="primary"
                        treatment="form"
                        pending={
                          busyAction === "countdown" || busyAction === "start"
                        }
                        disabled={!canStartNow}
                        onClick={onTriggerCountdown}
                      >
                        <span>Start now</span>
                        <ArrowRight size={15} aria-hidden="true" />
                      </ActionButton>
                    )}
                  </>
                )}
              </div>

              {isCountingDown && (
                <div className={s.countdownTrack} aria-hidden="true">
                  <div
                    className={s.countdownFill}
                    style={{ width: `${progressPct}%` }}
                  />
                </div>
              )}
            </div>
          </section>
        </div>

        {/* Right 416px Dual-Mode Panel: Chat | Rules (Exact TradePage Pattern) */}
        <aside className={s.sidePanel} aria-label="Table tools">
          <div className={s.sideTabHeader}>
            <TabBar
              label="Table panel"
              layout="stretch"
              bordered={false}
              value={sideTab}
              onValueChange={setSideTab}
              tabs={[
                {
                  value: "chat",
                  label: "Chat",
                  dot: unreadChat ? "gold" : undefined,
                  dotLabel: unreadChat ? "Unread messages" : undefined,
                },
                {
                  value: "rules",
                  label: "Rules",
                },
              ]}
            />
          </div>

          {sideTab === "chat" ? (
            <div className={s.chatPanel}>
              <div ref={chatScrollRef} className={s.chatScroll}>
                {messages.length === 0 ? (
                  <EmptyState
                    title="No messages yet"
                    illustration="conversation"
                  />
                ) : (
                  messages.map((msg, idx) => {
                    if (msg.kind === "system") {
                      return (
                        <MessageSystemDivider key={msg.id}>
                          {msg.body}
                        </MessageSystemDivider>
                      );
                    }
                    const isMine = Boolean(
                      selfAccountId && msg.senderAccountId === selfAccountId,
                    );
                    const prev = idx > 0 ? messages[idx - 1] : null;
                    const next =
                      idx + 1 < messages.length ? messages[idx + 1] : null;
                    const currMs = Date.parse(msg.createdAt);
                    const prevMs = prev ? Date.parse(prev.createdAt) : null;
                    const nextMs = next ? Date.parse(next.createdAt) : null;
                    const showStamp =
                      prevMs === null || currMs - prevMs >= STAMP_GAP_MS;
                    const samePrev =
                      !showStamp &&
                      prev?.kind === "message" &&
                      prev.senderAccountId === msg.senderAccountId &&
                      prevMs !== null &&
                      currMs - prevMs < GROUP_GAP_MS;
                    const sameNext =
                      next?.kind === "message" &&
                      next.senderAccountId === msg.senderAccountId &&
                      nextMs !== null &&
                      nextMs - currMs < GROUP_GAP_MS;
                    const groupPos =
                      samePrev && sameNext
                        ? "middle"
                        : samePrev
                          ? "last"
                          : sameNext
                            ? "first"
                            : "solo";
                    const senderName =
                      (msg.senderAccountId
                        ? senderNameByAccountId.get(msg.senderAccountId)
                        : null) ?? "Player";

                    return (
                      <div key={msg.id}>
                        {showStamp && (
                          <MessageSystemDivider>
                            {formatRelativeStamp(msg.createdAt)}
                          </MessageSystemDivider>
                        )}
                        <MessageBubble
                          body={msg.body}
                          isMine={isMine}
                          groupPos={groupPos}
                          groupedWithNext={sameNext}
                          title={`${senderName} · ${exactTimeOf(msg.createdAt)}`}
                          avatar={
                            !isMine && !sameNext ? (
                              <ChatAvatar accountId={msg.senderAccountId} />
                            ) : undefined
                          }
                        />
                      </div>
                    );
                  })
                )}
              </div>

              <MessageComposer
                label="Message table"
                placeholder="Message table…"
                value={chatDraft}
                maxLength={500}
                canSubmit={chatDraft.trim().length > 0}
                isSending={sendingMessage}
                onChange={setChatDraft}
                onSend={handleSendChat}
              />
            </div>
          ) : (
            <div className={s.rulesBody}>
              <dl className={s.rulesLedger}>
                <div className={s.rulesRow}>
                  <dt className={s.rulesKey}>Host</dt>
                  <dd className={s.rulesVal}>{table.hostUsername}</dd>
                </div>
                <div className={s.rulesRow}>
                  <dt className={s.rulesKey}>Mode</dt>
                  <dd className={s.rulesVal}>
                    {table.playMode === "open"
                      ? "Open Play"
                      : "Collection Play"}
                  </dd>
                </div>
                <div className={s.rulesRow}>
                  <dt className={s.rulesKey}>
                    {isConstructed ? "Format" : "Event"}
                  </dt>
                  <dd className={s.rulesVal}>
                    {isConstructed
                      ? [
                          formatName ?? "Constructed",
                          table.commanderBracket !== null
                            ? `B${table.commanderBracket}`
                            : null,
                        ]
                          .filter(Boolean)
                          .join(" · ")
                      : cardSourceLabel(table.cardSource)}
                  </dd>
                </div>
                <div className={s.rulesRow}>
                  <dt className={s.rulesKey}>Structure</dt>
                  <dd className={s.rulesVal}>
                    {tableProfileLabel(table.tableProfileKey)} ·{" "}
                    {structureLabel(
                      table.tournamentStructure,
                      table.totalRounds,
                    )}
                  </dd>
                </div>
                <div className={s.rulesRow}>
                  <dt className={s.rulesKey}>Seats</dt>
                  <dd className={s.rulesVal}>
                    {table.targetSeats} seats (Min {Math.max(2, table.minSeats)})
                  </dd>
                </div>
                {!isConstructed && (
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>Packs</dt>
                    <dd className={s.rulesVal}>
                      {table.packMixLabel || table.setName || fundingText}
                    </dd>
                  </div>
                )}
                {!isConstructed && ownershipText && (
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>Ownership</dt>
                    <dd className={s.rulesVal}>
                      {fundingText} · {ownershipText}
                    </dd>
                  </div>
                )}
                {entryCoins > 0 && (
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>Entry fee</dt>
                    <dd className={s.rulesVal}>
                      <CoinAmount amount={entryCoins} iconSrc={COIN_ICON_SRC} />
                    </dd>
                  </div>
                )}
                {prizePoolCoins > 0 && (
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>Prize pool</dt>
                    <dd className={s.rulesVal}>
                      <CoinAmount
                        amount={prizePoolCoins}
                        iconSrc={COIN_ICON_SRC}
                      />
                    </dd>
                  </div>
                )}
                {isConstructed && (
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>Deck lending</dt>
                    <dd className={s.rulesVal}>
                      {table.playMode === "open"
                        ? "Host can lend per seat"
                        : "Off (Collection Play)"}
                    </dd>
                  </div>
                )}
                <div className={s.rulesRow}>
                  <dt className={s.rulesKey}>Variants</dt>
                  <dd className={s.rulesVal}>
                    {[
                      table.planechaseEnabled ? "Planechase" : null,
                      table.conspiracyEnabled ? "Conspiracy" : null,
                      table.rangeOfInfluence !== null
                        ? `Range ${table.rangeOfInfluence}`
                        : null,
                      table.hostIsSpectator ? "Host spectates" : null,
                    ]
                      .filter(Boolean)
                      .join(" · ") || "Standard rules"}
                  </dd>
                </div>
              </dl>

              <p className={s.rulesFootnote}>
                Rules are locked while the lobby is live.
              </p>
            </div>
          )}
        </aside>
      </div>

      {/* Invite Dialog (Always-Available Copy Invite Link) */}
      <Dialog
        open={inviteOpen}
        onClose={() => setInviteOpen(false)}
        title="Invite to table"
      >
        <div className={s.hostModalBody}>
          <ActionButton
            emphasis="primary"
            treatment="form"
            icon={<Copy size={15} aria-hidden="true" />}
            onClick={handleCopyInviteLink}
          >
            Copy invite link
          </ActionButton>
          <span className={s.modalHint}>
            Anyone with the link can join according to your visibility setting (
            {visibilityLabel(table.visibility)}).
          </span>
        </div>
      </Dialog>

      {/* Open Play Per-Seat Deck Lending Dialog */}
      <Dialog
        open={lendTarget !== null}
        onClose={() => setLendTarget(null)}
        title={lendTarget ? `Lend deck to ${lendTarget.username}` : "Lend deck"}
      >
        <div className={s.hostModalBody}>
          <span className={s.modalHint}>
            Checked decks appear in {lendTarget?.username}&apos;s deck selector
            for this table.
          </span>
          <div className={s.checklist}>
            {ownDecks.length === 0 ? (
              <EmptyState title="No Open Play decks to lend" />
            ) : (
              ownDecks.map((deck) => {
                const checked = lendSelection.has(deck.id);
                return (
                  <div key={deck.id} className={s.checkRow}>
                    <div>
                      <div className={s.checkRowTitle}>{deck.name}</div>
                      {deck.formatName && (
                        <div className={s.checkRowSub}>{deck.formatName}</div>
                      )}
                    </div>
                    <Checkbox
                      label={`Lend ${deck.name}`}
                      checked={checked}
                      onCheckedChange={(next) => {
                        setLendSelection((prev) => {
                          const copy = new Set(prev);
                          if (next) copy.add(deck.id);
                          else copy.delete(deck.id);
                          return copy;
                        });
                      }}
                    />
                  </div>
                );
              })
            )}
          </div>
          <div className={s.modalFooter}>
            <ActionButton
              treatment="compact-form"
              onClick={() => setLendTarget(null)}
            >
              Cancel
            </ActionButton>
            <ActionButton
              emphasis="primary"
              treatment="form"
              pending={busyAction === "lend"}
              onClick={() => {
                if (!lendTarget) return;
                onSetLentDecks(lendTarget.id, Array.from(lendSelection));
                setLendTarget(null);
              }}
            >
              Save
            </ActionButton>
          </div>
        </div>
      </Dialog>

      {/* Leave / Cancel Confirmation Dialog */}
      <ConfirmationDialog
        open={confirmExit}
        title={isHost ? "Cancel this table?" : "Leave this table?"}
        description={
          isHost
            ? "All seated players return to Tables and any held entry fees or packs are released."
            : "Your seat opens up and any held entry fee or packs are released."
        }
        cancelLabel="Stay"
        confirmLabel={isHost ? "Cancel table" : "Leave table"}
        tone="danger"
        onCancel={() => setConfirmExit(false)}
        onConfirm={() => {
          setConfirmExit(false);
          if (isHost) onCancel();
          else onLeave();
        }}
      />
    </section>
  );
}

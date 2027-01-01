import { useEligibleDecks, useFormatName } from "../pools/pool-data";
import {
  useContext,
  useEffect,
  useMemo,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { GlobalUtilities } from "../../components/shell/global-utilities";
import { GlobalUtilityCluster } from "../../components/shell/GlobalUtilityCluster";
import { lobbyDeck } from "../../match/table-intro";
import { usePageTitle } from "../../atoms/page-title";
import { publicLineup } from "../../match/table-lineup";
import { blocksReadiness } from "./lobby-countdown";
import { MatchLoadingScreen } from "../match/MatchLoadingScreen";
import { CardFace } from "../cards/CardFace";
import { parseBorderColor } from "../../cosmetics/card-foils";
import { LobbyLineup } from "./LobbyLineup";
import { LobbyAllowance } from "./LobbyAllowance";
import { canUseAdvanced, canUseBasic, hasIncomingMessage, teamIssue } from "./table-lineup";
import * as c from "./lineup.css";
import { TableInviteDialog } from "./TableInviteDialog";
import { TableDeckPicker } from "./TableDeckPicker";
import { parseAsString, useQueryState } from "nuqs";
import {
  ChevronLeft,
  ChevronDown,
  Users,
  Scroll,
  MessageSquare,
  Lock,
  X,
  UserPlus,
} from "@spellwake/ui/icons";
import {
  CubeBoxStill,
  type BoxAppearance,
} from "@spellwake/deck-box";
import type {
  AiQuotaStatus,
  EventVisibility,
} from "@spellwake/application-contracts";
import {
  classifyMtgjsonProductLine,
  resolveSealedModelKind,
  type SealedProductLine,
  type SealedProductModelKind,
} from "@spellwake/sealed-products";
import {
  ActionButton,
  ActionMenu,
  CoinAmount,
  ConfirmationDialog,
  EmptyState,
  PacksIcon,
  NotificationDot,
  type MenuCommand,
} from "@spellwake/ui";
import { DeckThumbnail } from "../../components/DeckThumbnail";
import { LendDeckDialog } from "./LendDeckDialog";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import { CountdownPill } from "../../components/CountdownPill";
import { SetBadge } from "../../components/SetBadge";
import { StageEmpty } from "../../components/StageEmpty";
import { TreatmentTagList } from "../../components/TreatmentTagList";
import { formatPrintingTreatmentTags } from "../../cosmetics/card-foils";
import { scryfallImage } from "../../data/scryfall-images";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { toEventCardZoomCard } from "./event-card-inspection";
import { EventMediaZoomOverlay, useOriginZoom } from "./EventMediaZoom";
import {
  ChatAvatarTooltip,
  MessageConversation,
  type ConversationMessage,
} from "../messages/MessageThread";
import { useMessageReactions } from "../messages/use-message-reactions";
import { recentReportMessageIds } from "../../messaging/report-messages";
import { ReportPlayerDialog } from "../moderation/ReportPlayerDialog";
import { SealedProductStill } from "../packs/SealedProductStill";
import { CoinPayoutRowsView, medalForRank } from "./PrizeBreakdown";
import * as prizeCss from "./prize-breakdown.css";
import {
  cardSourceLabel,
  computeCoinPayoutRows,
  effectivePrizePoolSeats,
  lobbyExpiryMs,
  resolveTablePayoutModel,
  structureLabel,
  tableProfileLabel,
  totalPrizePoolCoins,
  type TableChatMessage,
  type TableLentDeck,
  type TableParticipantPreview,
  type TablePrizeSlot,
  type TableSummary,
} from "./tables-types";
import * as s from "./table-lobby.css";

const COUNTDOWN_TOTAL_MS = 5000;

function LobbyStartCountdownLabel({
  countdownEndMs,
}: {
  countdownEndMs: number;
}): ReactElement {
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    setNowMs(Date.now());
    const id = window.setInterval(() => setNowMs(Date.now()), 200);
    return () => window.clearInterval(id);
  }, [countdownEndMs]);
  const remainingSec = Math.ceil((countdownEndMs - nowMs) / 1000);
  return (
    <span
      className={c.countdown}
      role="status"
      aria-live="polite"
    >
      {remainingSec > 0 ? `Starting in ${remainingSec}` : "Starting…"}
    </span>
  );
}

function LobbyStartCountdownBar({
  countdownEndMs,
}: {
  countdownEndMs: number;
}): ReactElement {
  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    setNowMs(Date.now());
    const id = window.setInterval(() => setNowMs(Date.now()), 100);
    return () => window.clearInterval(id);
  }, [countdownEndMs]);
  const remainingMs = Math.max(0, countdownEndMs - nowMs);
  const progressPct = Math.max(
    0,
    Math.min(
      100,
      ((COUNTDOWN_TOTAL_MS - remainingMs) / COUNTDOWN_TOTAL_MS) * 100,
    ),
  );
  return (
    <div className={s.countdownTrack} aria-hidden="true">
      <div className={s.countdownFill} style={{ width: `${progressPct}%` }} />
    </div>
  );
}

export interface LobbyDeckOption {
  id: string;
  revisionId: string;
  name: string;
  formatId: string | null;
  formatName: string | null;
  showcaseArtUrl?: string | null;
  appearance?: BoxAppearance;
  hasIssues?: boolean;
  issueMessage?: string | null;
  lentByHost?: boolean;
}

const VISIBILITY_OPTIONS: readonly { value: EventVisibility; label: string }[] =
  [
    { value: "open", label: "Open" },
    { value: "friends_only", label: "Friends" },
    { value: "invite_only", label: "Private" },
  ];

function visibilityLabel(v: EventVisibility): string {
  if (v === "open") return "Open";
  if (v === "friends_only") return "Friends";
  return "Private";
}

function rankOrdinal(rank: number): string {
  if (rank === 1) return "1st";
  if (rank === 2) return "2nd";
  if (rank === 3) return "3rd";
  return `${rank}th`;
}

function ChatAvatar({
  accountId,
  senderName,
  onOpenProfile,
}: {
  accountId: string | null;
  senderName: string;
  onOpenProfile?: (accountId: string) => void;
}): ReactElement {
  const { portrait, sealId } = usePublicPlayerIdentity(accountId);
  const canOpen = Boolean(accountId && onOpenProfile);
  const label = senderName.trim() || "Player";
  return (
    <ChatAvatarTooltip
      label={label}
      className={canOpen ? s.chatAvatarBtn : undefined}
      ariaHasPopup={canOpen ? "dialog" : undefined}
      ariaLabel={
        canOpen
          ? senderName
            ? `View ${senderName}’s profile`
            : "View profile"
          : label
      }
      onClick={
        accountId && onOpenProfile ? () => onOpenProfile(accountId) : undefined
      }
    >
      <Portrait
        portrait={portrait}
        sealId={sealId}
        diameter={30}
        seed={accountId}
      />
    </ChatAvatarTooltip>
  );
}

export function TableLobbyView({
  table,
  selfAccountId,
  participants,
  lentDecks,
  prizeSlots = [],
  messages,
  formatName,
  ownDecks,
  busyAction,
  launchFailed = false,
  admissionIssue,
  rejectedDeckIssues,
  preferredDeckId,
  findingDeck = false,
  checkingDecks = false,
  sendingMessage,
  quota,
  checkingQuota,
  onRetryQuota,
  onUpdateVisibility,
  onSelectDeck,
  onToggleReady,
  readyIntent,
  onStart,
  onLeave,
  onCancel,
  onAddBot,
  onSetBotTier,
  onKickParticipant,
  onDesignateEmperor,
  onSwitchTeam,
  onSetLentDecks,
  onSendMessage,
}: {
  table: TableSummary;
  selfAccountId: string | null;
  participants: readonly TableParticipantPreview[];
  lentDecks: readonly TableLentDeck[];
  prizeSlots?: readonly TablePrizeSlot[];
  messages: readonly TableChatMessage[];
  formatName: string | null;
  ownDecks: readonly LobbyDeckOption[];
  busyAction: string | null;
  launchFailed?: boolean;
  admissionIssue?: string | null;
  rejectedDeckIssues?: Readonly<Record<string, string>>;
  preferredDeckId?: string | null;
  findingDeck?: boolean;
  checkingDecks?: boolean;
  sendingMessage: boolean;
  quota: AiQuotaStatus | null;
  checkingQuota: boolean;
  onRetryQuota: () => void;
  onUpdateVisibility: (visibility: EventVisibility) => void;
  onSelectDeck: (deckRevisionId: string | null) => void;
  onToggleReady: (nextReady: boolean) => void;
  readyIntent: boolean | null;
  onStart: () => void;
  onLeave: () => void;
  onCancel: () => void;
  onAddBot: (
    seatIndex: number,
    tier: "normal" | "advanced",
    teamRef: string | null,
  ) => void;
  onSetBotTier: (
    participant: TableParticipantPreview,
    nextTier: "normal" | "advanced",
  ) => void;
  onKickParticipant: (participantId: string) => void;
  onDesignateEmperor: (participantId: string) => void;
  onSwitchTeam: (participantId: string, nextTeam: string) => void;
  onSetLentDecks: (
    participantId: string,
    deckIds: readonly string[],
  ) => Promise<boolean>;
  onSendMessage: (body: string) => Promise<boolean>;
}): ReactElement {
  const isHost = table.isHost;
  usePageTitle(table.title.trim() || null);
  const isSystemFlight = table.origin !== "player";
  const hasGlobalUtilities = useContext(GlobalUtilities) !== null;
  const isConstructed = table.cardSource === "constructed";
  const isCube =
    table.cardSource === "cube_draft" || table.cardSource === "cube_sealed";
  const cubePackCount = table.cubePackCount ?? null;
  const cubePackSize = table.cubePackSize ?? null;
  const cubePicksPerPass = table.cubePicksPerPass ?? null;
  const cubeMinDeckSize = table.cubeMinDeckSize ?? null;
  const cubeStartingLife = table.cubeStartingLife ?? null;
  const cubeTypeLabel = table.isCommanderCube
    ? "Commander Cube"
    : "Standard Cube";
  const cubePackSegment =
    cubePackCount !== null && cubePackSize !== null
      ? `${cubePackCount}×${cubePackSize}`
      : null;
  const cubeRulesSummary = [
    cubePackSegment,
    table.cardSource !== "cube_sealed" && cubePicksPerPass !== null
      ? `Pick ${cubePicksPerPass}`
      : null,
    cubeMinDeckSize !== null ? `${cubeMinDeckSize}-card` : null,
    cubeStartingLife !== null ? `${cubeStartingLife} life` : null,
  ]
    .filter(Boolean)
    .join(" · ");
  const canLend = isHost && table.playMode === "open" && isConstructed;
  const isArchenemy = table.tableProfileKey === "archenemy";
  const isTeamMode =
    table.isTwoHeadedGiant ||
    table.tableProfileKey === "two_headed_giant" ||
    table.tableProfileKey === "three_headed_giant" ||
    table.tableProfileKey === "emperor" ||
    isArchenemy;
  const isLargeTournament = table.targetSeats > 8;

  const [, setProfilePlayerId] = useQueryState("player", parseAsString);
  const openPlayerProfile = (accountId: string) => {
    void setProfilePlayerId(accountId);
  };

  const draft =
    table.cardSource === "booster_draft" || table.cardSource === "cube_draft";
  const blind =
    draft &&
    table.playMode === "collection" &&
    (isSystemFlight || table.visibility === "open");
  const assigned =
    draft &&
    (table.state === "drafting" || table.state === "running") &&
    (participants.some((p) => p.podIndex != null) ||
      Boolean(table.ownPodSeats?.length));
  const showBots =
    isHost && table.allowAiBots && !isSystemFlight && table.state === "lobby";
  const advanced = canUseAdvanced(quota);
  const basicAvailable = canUseBasic(quota);
  const [tool, setTool] = useState<"chat" | "rules" | "pack" | null>(null);
  const sideTab = blind && tool === "chat" ? null : tool;
  const [unreadChat, setUnread] = useState(false);
  const previousMessages = useRef(messages);
  const lastTrigger = useRef<HTMLElement | null>(null);
  const position = useRef<{
    scroll: number;
    lastId: string | undefined;
  } | null>(null);
  function closePanel() {
    setTool(null);
    lastTrigger.current?.focus({ preventScroll: true });
  }
  function togglePanel(next: NonNullable<typeof tool>, trigger: HTMLElement) {
    if (sideTab === next) {
      closePanel();
      return;
    }
    lastTrigger.current = trigger;
    setTool(next);
    if (next === "chat") setUnread(false);
  }
  const [chatDraft, setChatDraft] = useState("");
  const [confirmExit, setConfirmExit] = useState(false);
  const [kickTarget, setKickTarget] = useState<TableParticipantPreview | null>(
    null,
  );
  const [inviteOpen, setInviteOpen] = useState(false);
  const [lendTarget, setLendTarget] = useState<TableParticipantPreview | null>(
    null,
  );
  const zoom = useOriginZoom({ resetKey: table.id });

  const renderPackTile = (pack: (typeof packBreakdown.guaranteed)[number]) => (
    <div key={pack.key} className={s.lobbyPackCard}>
      <span className={s.lobbyPackQtyCorner}>×{pack.quantity}</span>
      <button
        type="button"
        className={s.packStillButton}
        aria-label={`Inspect ${pack.title}`}
        onClick={(e) =>
          zoom.openSealed(
            {
              setCode: pack.setCode,
              setName: pack.setName,
              title: pack.title,
              productLine: pack.productLine,
              modelKind: pack.modelKind,
            },
            e.currentTarget,
            { sourceKey: `rules-pack:${pack.key}` },
          )
        }
      >
        <SealedProductStill
          className={s.packStillBox}
          setCode={pack.setCode}
          setName={pack.setName}
          title={pack.title}
          productLine={pack.productLine}
          modelKind={pack.modelKind}
        />
      </button>
      <span className={s.packMiniName} title={pack.title}>
        {pack.title}
      </span>
    </div>
  );

  const [reportTarget, setReportTarget] = useState<{
    accountId: string;
    username: string;
    surface: "lobby_seat" | "lobby_chat";
  } | null>(null);
  const autoStartedForEndMsRef = useRef<number | null>(null);
  const onStartRef = useRef(onStart);
  onStartRef.current = onStart;
  const chatScrollRef = useRef<HTMLDivElement>(null);

  const countdownEndMs = table.countdownEndsAt
    ? Date.parse(table.countdownEndsAt)
    : null;
  const [expiredDeadline, setExpiredDeadline] = useState<number | null>(null);
  const isCountingDown =
    !isSystemFlight &&
    readyIntent !== false &&
    table.state === "lobby" &&
    countdownEndMs !== null &&
    Number.isFinite(countdownEndMs);
  const launching =
    busyAction === "start" ||
    (table.state === "running" &&
      table.tournamentStructure === "single_match") ||
    (isHost && isCountingDown && expiredDeadline === countdownEndMs);

  // Fire start automatically when the 5s server countdown reaches 0 (host triggers once per countdown).
  useEffect(() => {
    if (!isCountingDown || countdownEndMs === null) {
      autoStartedForEndMsRef.current = null;
      return;
    }
    if (
      busyAction ||
      launchFailed ||
      autoStartedForEndMsRef.current === countdownEndMs
    ) {
      return;
    }
    // PostgreSQL timestamps have finer precision than the JS millisecond clock;
    // include a 350ms skew buffer so the initial /start call doesn't fire early.
    const delayMs = Math.max(0, countdownEndMs + 350 - Date.now());
    const timer = window.setTimeout(() => {
      setExpiredDeadline(countdownEndMs);
      if (
        !isHost ||
        launchFailed ||
        autoStartedForEndMsRef.current === countdownEndMs
      )
        return;
      autoStartedForEndMsRef.current = countdownEndMs;
      onStartRef.current();
    }, delayMs);
    return () => window.clearTimeout(timer);
  }, [
    busyAction,
    countdownEndMs,
    isCountingDown,
    isHost,
    launchFailed,
    table.state,
  ]);

  useEffect(() => {
    if (
      sideTab !== "chat" &&
      !blind &&
      hasIncomingMessage(previousMessages.current, messages, selfAccountId)
    )
      setUnread(true);
    previousMessages.current = messages;
  }, [sideTab, blind, messages, selfAccountId]);
  const lastId = messages.at(-1)?.id;
  useLayoutEffect(() => {
    if (sideTab !== "chat") return;
    const log = chatScrollRef.current;
    if (!log) return;
    log.scrollTop =
      position.current && position.current.lastId === lastId
        ? position.current.scroll
        : log.scrollHeight;
    return () => {
      position.current = { scroll: log.scrollTop, lastId };
    };
  }, [sideTab, lastId]);
  useEffect(() => {
    if (!sideTab) return;
    if (sideTab === "chat")
      chatScrollRef.current?.parentElement
        ?.querySelector("textarea")
        ?.focus({ preventScroll: true });
    const dismiss = (e: KeyboardEvent) => {
      if (
        e.key === "Escape" &&
        !e.defaultPrevented &&
        !document.querySelector(
          'dialog[open],[role="menu"],[role="listbox"],[role="dialog"]',
        ) &&
        !zoom.isOpen
      )
        closePanel();
    };
    window.addEventListener("keydown", dismiss);
    return () => window.removeEventListener("keydown", dismiss);
  }, [sideTab, zoom.isOpen]);
  const fallback = useRef<string | null>(null);
  useEffect(() => {
    const bot = participants.find(
      (p) => p.controllerKind === "ai" && p.aiTier === "advanced",
    );
    if (!showBots || quota?.remainingToday !== 0 || !basicAvailable || !bot) {
      fallback.current = null;
      return;
    }
    if (
      busyAction ||
      isCountingDown ||
      checkingQuota ||
      fallback.current === bot.id
    )
      return;
    fallback.current = bot.id;
    onSetBotTier(bot, "normal");
  }, [
    showBots,
    quota,
    basicAvailable,
    participants,
    busyAction,
    isCountingDown,
    checkingQuota,
    onSetBotTier,
  ]);

  const selfParticipant = useMemo(
    () =>
      participants.find(
        (p) => p.isSelf || (selfAccountId && p.accountId === selfAccountId),
      ) ?? null,
    [participants, selfAccountId],
  );

  // Eligible decks for the local player: own format-matching decks + host-lent decks (Open Play)
  const displayFormat = useFormatName(table, formatName);
  const eligibility = useEligibleDecks(table.cardPoolId, ownDecks);
  const compatible = eligibility.decks;
  const eligibleDecks = useMemo<LobbyDeckOption[]>(() => {
    const ownFiltered = compatible.filter(
      (d) => !table.formatId || !d.formatId || d.formatId === table.formatId,
    );
    const lentForSelf = selfParticipant
      ? lentDecks
          .filter((ld) => ld.participantId === selfParticipant.id)
          .map((ld): LobbyDeckOption => {
            const rejectedIssue = rejectedDeckIssues?.[ld.deckRevisionId] ?? null;
            return {
              id: ld.deckId,
              revisionId: ld.deckRevisionId,
              name: `${ld.deckName} (Lent by ${table.hostUsername})`,
              formatId: table.formatId,
              formatName,
              lentByHost: true,
              ...(rejectedIssue
                ? { hasIssues: true, issueMessage: rejectedIssue }
                : {}),
            };
          })
      : [];
    const seen = new Set(ownFiltered.map((d) => d.revisionId));
    return [
      ...ownFiltered,
      ...lentForSelf.filter((ld) => !seen.has(ld.revisionId)),
    ];
  }, [
    formatName,
    lentDecks,
    compatible,
    rejectedDeckIssues,
    selfParticipant,
    table.formatId,
    table.hostUsername,
  ]);

  const retrying =
    table.state === "running" && launching && !table.activeMatchId;
  const cancelTable = isHost && !retrying;
  const isSpectatorViewer = !selfParticipant && !cancelTable;
  const reactionsController = useMessageReactions("event", {
    contextKey: table.id,
  });
  const serverReactionsById = useMemo(
    () => new Map(messages.map((m) => [m.id, m.reactions])),
    [messages],
  );
  const locked =
    Boolean(busyAction) ||
    isCountingDown ||
    launching ||
    table.state !== "lobby";

  const selectedDeckRevId = selfParticipant?.deckRevisionId ?? "";

  // Prefer an explicit deck passed from the shelf Play action; otherwise
  // auto-select the first eligible issue-free deck when entering a lobby.
  const preferredDeck = preferredDeckId
    ? eligibleDecks.find((d) => d.id === preferredDeckId && !d.hasIssues)
    : undefined;
  const fallbackDeck =
    !preferredDeckId || !findingDeck
      ? eligibleDecks.find((d) => !d.hasIssues)
      : undefined;
  const initialDeck = preferredDeck ?? fallbackDeck;
  const autoPickedTableRef = useRef<string | null>(null);
  useEffect(() => {
    if (!selfParticipant) return;
    if (selfParticipant.deckRevisionId) {
      autoPickedTableRef.current = table.id;
      return;
    }
    if (
      !locked &&
      autoPickedTableRef.current !== table.id &&
      isConstructed &&
      !eligibility.pending &&
      !eligibility.error &&
      !checkingDecks &&
      initialDeck
    ) {
      autoPickedTableRef.current = table.id;
      onSelectDeck(initialDeck.revisionId);
    }
  }, [
    checkingDecks,
    eligibility.error,
    eligibility.pending,
    initialDeck,
    isConstructed,
    locked,
    onSelectDeck,
    selfParticipant,
    table.id,
  ]);

  const { lentIdsByParticipant, loanNames } = useMemo(() => {
    const ids = new Map<string, string[]>();
    const names = new Map<string, string[]>();
    for (const loan of lentDecks) {
      const { participantId, deckId, deckName } = loan;
      const deckIds = ids.get(participantId) ?? [];
      const deckNames = names.get(participantId) ?? [];
      deckIds.push(deckId);
      deckNames.push(deckName);
      ids.set(participantId, deckIds);
      names.set(participantId, deckNames);
    }
    return { lentIdsByParticipant: ids, loanNames: names };
  }, [lentDecks]);

  const filledCount = blind
    ? Math.max(
        table.occupiedSeats?.length ?? 0,
        participants.length,
        table.filledSeats,
      )
    : participants.length;
  const openSeats = Math.max(0, table.targetSeats - filledCount);
  const hostStartsBotDuel =
    canLend &&
    table.hostIsSpectator &&
    table.tournamentStructure === "single_match" &&
    formatName === "Crucible" &&
    table.targetSeats === 2 &&
    participants.length === 2 &&
    participants.every((seat) => seat.controllerKind === "ai");
  const selfIsReady = readyIntent ?? Boolean(selfParticipant?.isReady);
  const readinessBlocked = blocksReadiness(busyAction);
  const autoDeck =
    !selectedDeckRevId &&
    !checkingDecks &&
    selfParticipant &&
    (autoPickedTableRef.current !== table.id || busyAction === "deck")
      ? initialDeck
      : null;
  const selectingDeck =
    !selectedDeckRevId &&
    (findingDeck || eligibility.pending || checkingDecks || Boolean(autoDeck));
  const selectedDeck =
    autoDeck ?? eligibleDecks.find((d) => d.revisionId === selectedDeckRevId);
  const canReadySelf = Boolean(
    !teamIssue(table.tableProfileKey, participants) &&
    selfParticipant &&
    (!isConstructed ||
      (!checkingDecks &&
        selectedDeckRevId &&
        selectedDeck &&
        !selectedDeck.hasIssues &&
        !eligibility.error)),
  );
  const displayedAdmissionIssue =
    admissionIssue ??
    (isConstructed && !checkingDecks && selectedDeck?.hasIssues
      ? (selectedDeck.issueMessage ?? null)
      : null);
  useToastFeedback(
    displayedAdmissionIssue
      ? [
          {
            id: `table-admission-${table.id}-${displayedAdmissionIssue}`,
            tone: "error",
            text: displayedAdmissionIssue,
          },
        ]
      : [],
  );
  const startsMs = table.startsAt ? Date.parse(table.startsAt) : null;
  const expiresMs = lobbyExpiryMs(table);
  const prizePoolCoins = totalPrizePoolCoins(table);
  const hasPrizes = prizeSlots.length > 0 || prizePoolCoins > 0;

  const seenSenderNamesRef = useRef<{
    tableId: string;
    names: Map<string, string>;
  }>({
    tableId: table.id,
    names: new Map(),
  });
  const senderNameByAccountId = useMemo(() => {
    if (seenSenderNamesRef.current.tableId !== table.id) {
      seenSenderNamesRef.current = { tableId: table.id, names: new Map() };
    }
    const cache = seenSenderNamesRef.current.names;
    if (table.hostAccountId && table.hostUsername) {
      cache.set(table.hostAccountId, table.hostUsername);
    }
    for (const p of participants) {
      if (p.accountId && p.username) cache.set(p.accountId, p.username);
    }
    return new Map(cache);
  }, [participants, table.id, table.hostAccountId, table.hostUsername]);

  async function handleSendChat() {
    const trimmed = chatDraft.trim();
    if (!trimmed || sendingMessage) return;
    if (await onSendMessage(trimmed))
      setChatDraft((current) => (current === chatDraft ? "" : current));
  }

  function commandsForParticipant(
    p: TableParticipantPreview,
    isSelf: boolean,
  ): MenuCommand[] {
    const cmds: MenuCommand[] = [];
    const lentCount = lentIdsByParticipant.get(p.id)?.length ?? 0;
    if (
      canLend &&
      !isSelf &&
      busyAction !== "start" &&
      (table.state === "lobby" || (p.controllerKind === "ai" && launching))
    ) {
      cmds.push({
        id: "lend",
        label: "Lend deck",
        ...(lentCount > 0 ? { badge: String(lentCount) } : {}),
      });
    }
    // After a failed single-match launch only a bot's loan can be corrected.
    if (table.state !== "lobby") return cmds;
    if (
      isHost &&
      table.tableProfileKey === "emperor" &&
      p.teamRef &&
      !p.isEmperor
    ) {
      cmds.push({ id: "emperor", label: "Make Emperor" });
    }
    if (showBots && p.controllerKind === "ai") {
      cmds.unshift({
        ...(p.aiTier !== "advanced" && !advanced
          ? {
              disabled: true,
              detail: quota
                ? "Daily limit reached"
                : "Check your allowance to enable",
            }
          : p.aiTier === "advanced" && !basicAvailable
            ? {
                disabled: true,
                detail: "Cooling down until tomorrow",
              }
            : {}),
        id: "toggle-bot-tier",
        label:
          p.aiTier === "advanced"
            ? "Switch to Basic Bot"
            : "Switch to Advanced Bot",
      });
    }
    if (isHost && !isSelf) {
      cmds.push({
        id: "kick",
        label: p.controllerKind === "ai" ? "Remove bot" : "Kick",
        danger: true,
        dividerBefore: true,
      });
    }
    // Only human seats can be reported; never expose report actions for AI bots or self.
    if (!isSelf && p.controllerKind !== "ai" && p.accountId) {
      cmds.push({
        id: "report",
        label: "Report player",
        dividerBefore: !isHost,
      });
    }
    return cmds;
  }

  const constructedMeta = isConstructed
    ? [
        displayFormat &&
        displayFormat.trim().toLowerCase() !== table.title.trim().toLowerCase()
          ? displayFormat
          : null,
        table.commanderBracket !== null ? `B${table.commanderBracket}` : null,
      ]
        .filter(Boolean)
        .join(" · ")
    : null;
  const headerMetaLine = [
    table.playMode === "open" ? "Open Play" : "Collection",
    isConstructed
      ? constructedMeta
      : cardSourceLabel(table.cardSource),
    !isConstructed
      ? structureLabel(table.tournamentStructure, table.totalRounds)
      : null,
    table.isRanked ? "Ranked" : null,
  ]
    .filter(Boolean)
    .join(" · ");

  const shortRules =
    isConstructed &&
    !hasPrizes &&
    !table.planechaseEnabled &&
    table.rangeOfInfluence === null &&
    !table.hostIsSpectator;
  const waitingForDraft = isSystemFlight && !isConstructed;
  const canInvite = Boolean(
    !assigned &&
      table.state === "lobby" &&
      (isHost ||
        (selfParticipant &&
          (isSystemFlight || table.visibility === "open"))),
  );
  const visibilityContent = (
    <>
      <span className={c.visibilityLabel}>
        {VISIBILITY_OPTIONS.map((o) => {
          const active = o.value === table.visibility;
          return (
            <span
              key={o.value}
              className={c.visibilityText}
              data-hidden={!active ? "true" : undefined}
              aria-hidden={!active || undefined}
            >
              {o.label}
            </span>
          );
        })}
      </span>
      {isHost && <ChevronDown size={13} aria-hidden="true" />}
    </>
  );

  // Resolve visual pack assets being drafted / opened in Limited (multi-pack mix or single set),
  // aggregating duplicate pack entries and splitting into guaranteed (`floor(qty / seats)`)
  // and shuffled pool (`qty % seats`) packs.
  const isSealedEvent =
    table.cardSource === "sealed_deck" ||
    table.cardSource === "prerelease_sealed" ||
    table.cardSource === "cube_sealed";
  const packBreakdown = useMemo(() => {
    type PackVisual = {
      key: string;
      setCode: string;
      setName: string;
      title: string;
      quantity: number;
      totalQuantity: number;
      productLine: SealedProductLine;
      modelKind: SealedProductModelKind;
    };
    const empty = {
      guaranteed: [] as PackVisual[],
      randomPool: [] as PackVisual[],
      guaranteedCountPerPlayer: 0,
      randomTotalPacks: 0,
      randomCountPerPlayer: 0,
      totalPodPacks: 0,
    };
    if (isConstructed || isCube) return empty;
    const seats = Math.max(1, table.targetSeats);
    const resolveModel = (
      title: string,
      productLine: string | null,
      modelKind: string | null,
    ) => {
      const line =
        (productLine as SealedProductLine | null) ??
        classifyMtgjsonProductLine(undefined, undefined, title);
      const model =
        (modelKind as SealedProductModelKind | null) ??
        resolveSealedModelKind(line, title);
      return { line, model };
    };

    const rawEntries: Array<{
      key: string;
      setCode: string;
      setName: string;
      title: string;
      podQuantity: number;
      productLine: SealedProductLine;
      modelKind: SealedProductModelKind;
    }> = [];

    if (table.packMix && table.packMix.length > 0) {
      const byKey = new Map<string, (typeof rawEntries)[number]>();
      for (const entry of table.packMix) {
        const key = entry.sealedProductId || `${entry.setCode}:${entry.title}`;
        const podQty =
          entry.perPlayerQuantity != null
            ? Math.max(1, entry.perPlayerQuantity) * seats
            : Math.max(1, entry.quantity);
        const existing = byKey.get(key);
        if (existing) {
          existing.podQuantity += podQty;
        } else {
          const { line, model } = resolveModel(
            entry.title,
            entry.productLine,
            entry.physicalModelKind,
          );
          const item = {
            key,
            setCode: entry.setCode,
            setName: entry.setName ?? entry.title,
            title: entry.title,
            podQuantity: podQty,
            productLine: line,
            modelKind: model,
          };
          byKey.set(key, item);
          rawEntries.push(item);
        }
      }
    } else if (table.setCode && table.requiredProductQty > 0) {
      const title =
        table.requiredProductTitle ||
        table.setName ||
        cardSourceLabel(table.cardSource);
      const { line, model } = resolveModel(
        title,
        table.requiredProductLine ?? null,
        table.requiredProductModelKind ?? null,
      );
      const perPlayer = table.requiredProductQty;
      rawEntries.push({
        key: table.requiredSealedProductId ?? table.setCode,
        setCode: table.setCode.toUpperCase(),
        setName: table.setName ?? title,
        title,
        podQuantity: perPlayer * seats,
        productLine: line,
        modelKind: model,
      });
    }

    const guaranteed: PackVisual[] = [];
    const randomPool: PackVisual[] = [];
    for (const item of rawEntries) {
      const perSeat = Math.floor(item.podQuantity / seats);
      const rem = item.podQuantity % seats;
      if (perSeat > 0) {
        guaranteed.push({
          key: `${item.key}-g`,
          setCode: item.setCode,
          setName: item.setName,
          title: item.title,
          quantity: perSeat,
          totalQuantity: perSeat * seats,
          productLine: item.productLine,
          modelKind: item.modelKind,
        });
      }
      if (rem > 0) {
        randomPool.push({
          key: `${item.key}-r`,
          setCode: item.setCode,
          setName: item.setName,
          title: item.title,
          quantity: rem,
          totalQuantity: rem,
          productLine: item.productLine,
          modelKind: item.modelKind,
        });
      }
    }

    const guaranteedCountPerPlayer = guaranteed.reduce(
      (sum, p) => sum + p.quantity,
      0,
    );
    const randomTotalPacks = randomPool.reduce((sum, p) => sum + p.quantity, 0);
    const randomCountPerPlayer = Math.floor(randomTotalPacks / seats);
    const totalPodPacks = rawEntries.reduce((sum, p) => sum + p.podQuantity, 0);
    return {
      guaranteed,
      randomPool,
      guaranteedCountPerPlayer,
      randomTotalPacks,
      randomCountPerPlayer,
      totalPodPacks,
    };
  }, [
    isConstructed,
    isCube,
    table.cardSource,
    table.packMix,
    table.requiredProductLine,
    table.requiredProductModelKind,
    table.requiredProductQty,
    table.requiredProductTitle,
    table.requiredSealedProductId,
    table.setCode,
    table.setName,
    table.targetSeats,
  ]);
  const hasPackAssets =
    packBreakdown.guaranteed.length > 0 || packBreakdown.randomPool.length > 0;

  const singlePack =
    packBreakdown.guaranteed.length === 1 &&
    packBreakdown.randomPool.length === 0
      ? packBreakdown.guaranteed[0]
      : undefined;
  const simpleDraft =
    !!singlePack &&
    draft &&
    !hasPrizes &&
    !isCube &&
    !table.planechaseEnabled &&
    !table.hostIsSpectator &&
    table.rangeOfInfluence === null;
  const lendable = compatible.filter(
    (d) => !table.formatId || d.formatId === table.formatId,
  );
  const roomLabel = isLargeTournament ? "Event" : "Table";
  if (
    table.tournamentStructure === "single_match" &&
    selfAccountId &&
    !blind &&
    !launchFailed &&
    // After a reload the host may be the only actor who can resume an
    // interrupted opening. Never cover that action with an idle loader.
    (busyAction === "start" ||
      table.activeMatchId ||
      (!isHost && table.state === "running"))
  ) {
    return (
      <>
        <MatchLoadingScreen
          lineup={publicLineup(table.title, selfAccountId, participants)}
          deck={lobbyDeck(selectedDeck)}
          {...(!table.activeMatchId
            ? {
                onLeave: () => setConfirmExit(true),
                leaveLabel: cancelTable ? "Cancel table" : "Leave table",
              }
            : {})}
        />
        <ConfirmationDialog
          open={confirmExit}
          title={cancelTable ? "Cancel this table?" : "Leave this table?"}
          description={
            cancelTable
              ? "All seated players return to Tables and any held entry fees or packs are released."
              : retrying
                ? "You will drop from this event."
                : "Your seat opens up and any held entry fee or packs are released."
          }
          cancelLabel="Stay"
          confirmLabel={cancelTable ? "Cancel table" : "Leave table"}
          tone="danger"
          onCancel={() => setConfirmExit(false)}
          onConfirm={() => {
            setConfirmExit(false);
            if (cancelTable) onCancel();
            else onLeave();
          }}
        />
      </>
    );
  }
  const rulesTitle = hasPrizes ? "Rules & Prizes" : "Rules";
  return (
    <section className={c.page} aria-label={table.title} data-open={!!sideTab}>
      <header className={c.header}>
        {!assigned && (
          <>
            <button
              type="button"
              className={c.back}
              onClick={() =>
                isSpectatorViewer ? onLeave() : setConfirmExit(true)
              }
            >
              <ChevronLeft size={16} />
              {cancelTable ? "Cancel" : isSpectatorViewer ? "Back" : "Leave"}
            </button>
            <i className={c.divider} />
          </>
        )}
        <div className={c.titleGroup}>
          <div className={c.titleRow}>
            <h1 title={table.title}>{table.title}</h1>
          </div>
          <span className={c.subtitle}>{headerMetaLine}</span>
        </div>
        <div className={c.count}>
          <Users size={16} />
          {filledCount} / {table.targetSeats}
        </div>
        <div className={c.controls}>
          {!assigned &&
            table.state === "lobby" &&
            !launching &&
            (expiresMs !== null ||
              (isSystemFlight &&
                startsMs !== null &&
                Number.isFinite(startsMs))) && (
              <>
                <CountdownPill
                  compactClock
                  className={c.timer}
                  label={isSystemFlight ? "Starts in" : "Closes in"}
                  targetMs={expiresMs ?? startsMs!}
                />
                <i className={c.divider} />
              </>
            )}
          {isSystemFlight && canInvite && (
            <div className={c.accessSplit}>
              <button
                type="button"
                className={c.accessSplitPart}
                disabled={locked}
                onClick={() => setInviteOpen(true)}
              >
                <UserPlus size={16} aria-hidden="true" />
                <span>Invite</span>
              </button>
            </div>
          )}
          {!isSystemFlight &&
            !assigned &&
            (isHost && table.state === "lobby" ? (
              <div className={c.accessSplit}>
                <ActionMenu
                  label="Table visibility"
                  disabled={locked}
                  trigger={
                    <button
                      type="button"
                      className={c.accessSplitPart}
                      aria-label={
                        "Table visibility, " + visibilityLabel(table.visibility)
                      }
                    >
                      {visibilityContent}
                    </button>
                  }
                  commands={VISIBILITY_OPTIONS.map((o) => ({
                    id: o.value,
                    label: o.label,
                    current: table.visibility === o.value,
                  }))}
                  onCommand={(id) => {
                    const opt = VISIBILITY_OPTIONS.find((o) => o.value === id);
                    if (opt && opt.value !== table.visibility)
                      onUpdateVisibility(opt.value);
                  }}
                />
                <span className={c.accessSplitSeam} aria-hidden="true" />
                <button
                  type="button"
                  className={c.accessSplitPart}
                  disabled={locked}
                  onClick={() => setInviteOpen(true)}
                >
                  <UserPlus size={16} aria-hidden="true" />
                  <span>Invite</span>
                </button>
              </div>
            ) : isHost ? (
              <ActionMenu
                label="Table visibility"
                disabled={locked}
                trigger={
                  <button
                    type="button"
                    className={c.privacy}
                    aria-label={
                      "Table visibility, " + visibilityLabel(table.visibility)
                    }
                  >
                    {visibilityContent}
                  </button>
                }
                commands={VISIBILITY_OPTIONS.map((o) => ({
                  id: o.value,
                  label: o.label,
                  current: table.visibility === o.value,
                }))}
                onCommand={(id) => {
                  const opt = VISIBILITY_OPTIONS.find((o) => o.value === id);
                  if (opt && opt.value !== table.visibility)
                    onUpdateVisibility(opt.value);
                }}
              />
            ) : canInvite ? (
              <div className={c.accessSplit}>
                <span className={c.accessSplitLabel}>{visibilityContent}</span>
                <span className={c.accessSplitSeam} aria-hidden="true" />
                <button
                  type="button"
                  className={c.accessSplitPart}
                  disabled={locked}
                  onClick={() => setInviteOpen(true)}
                >
                  <UserPlus size={16} aria-hidden="true" />
                  <span>Invite</span>
                </button>
              </div>
            ) : (
              <span className={c.privacy}>{visibilityContent}</span>
            ))}
          {blind && (
            <span className={c.privacy}>
              <Lock size={15} />
              Blind draft
            </span>
          )}
          {hasGlobalUtilities && (
            <div className={c.utilities}>
              <GlobalUtilityCluster />
            </div>
          )}
        </div>
      </header>
      <LobbyLineup
        table={table}
        players={participants}
        self={selfParticipant}
        blind={blind}
        assigned={assigned}
        teamMode={isTeamMode}
        locked={locked}
        selectingDeck={selectingDeck}
        allowLoanRetry={table.state === "running" && launching && !busyAction}
        canAdd={
          showBots &&
          (!table.hostIsSpectator ||
            formatName === "Commander" ||
            (formatName === "Crucible" && table.targetSeats === 2) ||
            openSeats > 1 ||
            participants.some((seat) => seat.controllerKind !== "ai")) &&
          (!blind || table.allReady !== undefined)
        }
        advanced={advanced}
        basicAvailable={basicAvailable}
        checking={checkingQuota}
        onProfile={openPlayerProfile}
        onAdd={onAddBot}
        onJoin={onSwitchTeam}
        commands={commandsForParticipant}
        loans={loanNames}
        onCommand={(p, id) => {
          if (id === "emperor") onDesignateEmperor(p.id);
          else if (id === "lend") setLendTarget(p);
          else if (id === "toggle-bot-tier")
            onSetBotTier(p, p.aiTier === "advanced" ? "normal" : "advanced");
          else if (id === "kick") {
            if (p.controllerKind === "ai") onKickParticipant(p.id);
            else setKickTarget(p);
          } else if (
            id === "report" &&
            p.controllerKind !== "ai" &&
            p.accountId
          ) {
            setReportTarget({
              accountId: p.accountId,
              username: p.username,
              surface: "lobby_seat",
            });
          }
        }}
      />
      {showBots && (
        <LobbyAllowance
          quota={quota}
          checking={checkingQuota}
          retry={onRetryQuota}
        />
      )}
      <div className={c.dock}>
        {(table.hostIsSpectator && isHost) ||
        (!selfParticipant && isConstructed) ? (
          <div className={s.loadoutLeft}>
            <span className={s.loadoutLabel}>
              {table.hostIsSpectator && isHost
                ? "Spectating as Host"
                : "Spectating"}
            </span>
          </div>
        ) : isConstructed ? (
          <div className={s.loadoutLeft}>
            <div
              className={c.deck}
              data-empty={!selectedDeck ? "true" : undefined}
            >
              {selectedDeck && (
                <DeckThumbnail deck={selectedDeck} className={c.deckStill} />
              )}
              <div className={c.deckChoice} title={selectedDeck?.name}>
                {eligibility.error ? (
                  <ActionButton
                    treatment="compact-form"
                    onClick={() => void eligibility.retry()}
                  >
                    Retry deck check
                  </ActionButton>
                ) : eligibility.pending || checkingDecks ? (
                  <span role="status">Checking decks…</span>
                ) : (
                  <TableDeckPicker
                    inLobby
                    decks={eligibleDecks}
                    value={selectedDeckRevId || autoDeck?.revisionId || ""}
                    disabled={
                      locked &&
                      !(
                        retrying &&
                        isHost &&
                        table.playMode === "open" &&
                        !busyAction
                      )
                    }
                    onChange={onSelectDeck}
                  />
                )}
              </div>
            </div>
          </div>
        ) : isCube ? (
          <div className={s.loadoutLeft}>
            <CubeBoxStill
              faceArt={table.cubeFaceArtUrl ?? null}
              assetBaseUrl={import.meta.env.BASE_URL}
              className={s.cubeDockStill}
            />
            <div className={s.limitedSummaryText}>
              <span className={s.limitedTitle}>
                {table.cubeName ?? cardSourceLabel(table.cardSource)}
              </span>
              <span className={s.limitedSub}>
                {[
                  table.cubeCardCount ? `${table.cubeCardCount} cards` : null,
                  cubeTypeLabel,
                  cubePackSegment
                    ? table.cardSource === "cube_sealed"
                      ? `${cubePackSegment} sealed`
                      : cubePicksPerPass !== null
                        ? `${cubePackSegment} (pick ${cubePicksPerPass})`
                        : cubePackSegment
                    : null,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </div>
          </div>
        ) : (
          <div className={s.loadoutLeft}>
            {singlePack ? (
              <button
                type="button"
                className={c.pack}
                aria-label={"Inspect " + singlePack.title}
                aria-expanded={sideTab === "pack"}
                onClick={(e) => togglePanel("pack", e.currentTarget)}
              >
                <span className={c.packStill}>
                  <SealedProductStill
                    setCode={singlePack.setCode}
                    setName={singlePack.setName}
                    title={singlePack.title}
                    productLine={singlePack.productLine}
                    modelKind={singlePack.modelKind}
                  />
                </span>
                <span className={c.summary}>
                  <span>
                    {singlePack.setName} <ChevronDown size={14} />
                  </span>
                  <small>
                    {singlePack.quantity}×{" "}
                    {singlePack.title.replace(singlePack.setName, "").trim() ||
                      "Booster"}{" "}
                    each
                  </small>
                </span>
              </button>
            ) : hasPackAssets ? (
              <>
                <div className={s.dockPackStrip}>
                  {packBreakdown.guaranteed.slice(0, 3).map((pack) => (
                    <button
                      key={pack.key}
                      type="button"
                      className={s.dockPackThumbBtn}
                      aria-label={`Inspect ${pack.title}`}
                      title={`${pack.quantity}× ${pack.title} guaranteed per player`}
                      onClick={(e) => {
                        zoom.openSealed(
                          {
                            setCode: pack.setCode,
                            setName: pack.setName,
                            title: pack.title,
                            productLine: pack.productLine,
                            modelKind: pack.modelKind,
                          },
                          e.currentTarget,
                          { sourceKey: `dock-guaranteed:${pack.key}` },
                        );
                      }}
                    >
                      <SealedProductStill
                        className={s.packStillBox}
                        setCode={pack.setCode}
                        setName={pack.setName}
                        title={pack.title}
                        productLine={pack.productLine}
                        modelKind={pack.modelKind}
                      />
                      <span className={s.dockPackQtyBadge}>
                        ×{pack.quantity}
                      </span>
                    </button>
                  ))}
                  {packBreakdown.guaranteed.length > 0 &&
                    packBreakdown.randomPool.length > 0 && (
                      <span className={s.dockPackDivider} aria-hidden="true" />
                    )}
                  {packBreakdown.randomPool.slice(0, 2).map((pack) => (
                    <button
                      key={pack.key}
                      type="button"
                      className={s.dockPackThumbBtn}
                      aria-label={`Inspect ${pack.title}`}
                      title={`${pack.quantity}× ${pack.title} in shuffled pool`}
                      onClick={(e) => {
                        zoom.openSealed(
                          {
                            setCode: pack.setCode,
                            setName: pack.setName,
                            title: pack.title,
                            productLine: pack.productLine,
                            modelKind: pack.modelKind,
                          },
                          e.currentTarget,
                          { sourceKey: `dock-random:${pack.key}` },
                        );
                      }}
                    >
                      <SealedProductStill
                        className={s.packStillBox}
                        setCode={pack.setCode}
                        setName={pack.setName}
                        title={pack.title}
                        productLine={pack.productLine}
                        modelKind={pack.modelKind}
                      />
                    </button>
                  ))}
                  {packBreakdown.randomPool.length > 2 && (
                    <span className={s.dockPackMoreBadge}>
                      +{packBreakdown.randomPool.length - 2}
                    </span>
                  )}
                </div>
                <div className={s.limitedSummaryText}>
                  <span className={s.limitedTitle}>
                    {packBreakdown.randomPool.length === 0
                      ? packBreakdown.guaranteed.length === 1
                        ? `${packBreakdown.guaranteed[0]!.quantity}× ${packBreakdown.guaranteed[0]!.title}`
                        : `${packBreakdown.guaranteedCountPerPlayer} packs per player`
                      : packBreakdown.guaranteed.length === 0
                        ? packBreakdown.randomCountPerPlayer > 0
                          ? `${packBreakdown.randomCountPerPlayer} random packs`
                          : `${packBreakdown.randomTotalPacks} in shuffled pool`
                        : packBreakdown.randomCountPerPlayer === 0
                          ? packBreakdown.guaranteed.length === 1
                            ? `${packBreakdown.guaranteed[0]!.quantity}× ${packBreakdown.guaranteed[0]!.setName} + shuffled`
                            : `${packBreakdown.guaranteedCountPerPlayer} set + shuffled`
                          : packBreakdown.guaranteed.length === 1
                            ? `${packBreakdown.guaranteed[0]!.quantity}× ${packBreakdown.guaranteed[0]!.setName} + ${packBreakdown.randomCountPerPlayer} random`
                            : `${packBreakdown.guaranteedCountPerPlayer} set + ${packBreakdown.randomCountPerPlayer} random`}
                  </span>
                  <span className={s.limitedSub}>
                    {packBreakdown.randomPool.length > 0
                      ? `Per player · ${packBreakdown.totalPodPacks}-pack pod pool`
                      : isSealedEvent
                        ? "Per player · Sealed pool"
                        : "Per player · Booster draft"}
                  </span>
                </div>
              </>
            ) : (
              <>
                <span className={s.deckBoxSlot} aria-hidden="true">
                  <PacksIcon />
                </span>
                <div className={s.limitedSummaryText}>
                  <span className={s.limitedTitle}>
                    {table.packMixLabel || cardSourceLabel(table.cardSource)}
                  </span>
                </div>
              </>
            )}
          </div>
        )}

        {(assigned ||
          waitingForDraft ||
          launching ||
          (isCountingDown && countdownEndMs !== null) ||
          hostStartsBotDuel ||
          selfParticipant) && (
          <>
            <i className={c.divider} />
            <div className={c.actions}>
              {assigned || waitingForDraft ? (
                <div className={c.waiting} role="status">
                  <strong>
                    {assigned
                      ? "Draft starting"
                      : openSeats
                        ? "Waiting for " +
                          openSeats +
                          (openSeats === 1 ? " player" : " players")
                        : "Starting soon"}
                  </strong>
                  <small>
                    {assigned
                      ? "Preparing pack 1"
                      : draft
                        ? "Pods assigned at start"
                        : "Sealed pool"}
                  </small>
                </div>
              ) : launching ? (
                isHost ? (
                  <>
                    <ActionButton
                      emphasis="primary"
                      treatment="form"
                      className={c.ready}
                      pending={busyAction === "start"}
                      disabled={Boolean(busyAction)}
                      onClick={onStart}
                    >
                      {busyAction === "start"
                        ? "Starting…"
                        : launchFailed
                          ? "Retry start"
                          : "Resume start"}
                    </ActionButton>
                    {launchFailed &&
                      table.state === "lobby" &&
                      (selfParticipant || hostStartsBotDuel) && (
                        <ActionButton
                          treatment="form"
                          className={c.stop}
                          disabled={readinessBlocked}
                          onClick={() => onToggleReady(false)}
                        >
                          <span className={c.stopIcon} aria-hidden="true" />
                          Stop
                        </ActionButton>
                      )}
                  </>
                ) : (
                  <span className={s.footerSummary} role="status">
                    Waiting for host…
                  </span>
                )
              ) : isCountingDown && countdownEndMs !== null ? (
                <>
                  <LobbyStartCountdownLabel countdownEndMs={countdownEndMs} />
                  {(selfParticipant || hostStartsBotDuel) && (
                    <ActionButton
                      treatment="form"
                      className={c.stop}
                      disabled={readinessBlocked}
                      onClick={() => onToggleReady(false)}
                    >
                      <span className={c.stopIcon} aria-hidden="true" />
                      Stop
                    </ActionButton>
                  )}
                </>
              ) : hostStartsBotDuel ? (
                <ActionButton
                  treatment="form"
                  className={c.ready}
                  disabled={readinessBlocked || readyIntent !== null}
                  onClick={() => onToggleReady(true)}
                >
                  Start game
                </ActionButton>
              ) : selfParticipant ? (
                <ActionButton
                  treatment="form"
                  className={c.ready}
                  emphasis={selfIsReady ? "neutral" : "primary"}
                  disabled={readinessBlocked || (!canReadySelf && !selfIsReady)}
                  onClick={() => onToggleReady(!selfIsReady)}
                >
                  {selfIsReady ? "Unready" : "Ready"}
                </ActionButton>
              ) : null}
            </div>
          </>
        )}

        {!launching && isCountingDown && countdownEndMs !== null && (
          <LobbyStartCountdownBar countdownEndMs={countdownEndMs} />
        )}
      </div>
      <nav className={c.tools} aria-label="Table tools">
        {!blind && (
          <button
            type="button"
            className={c.tool}
            aria-expanded={sideTab === "chat"}
            aria-label={unreadChat ? "Chat, unread messages" : "Chat"}
            onClick={(e) => togglePanel("chat", e.currentTarget)}
          >
            <span className={c.bell}>
              <MessageSquare size={18} />
              {unreadChat && <NotificationDot size="md" placement="corner" />}
            </span>
            Chat
          </button>
        )}
        <button
          type="button"
          className={c.tool}
          aria-expanded={sideTab === "rules"}
          onClick={(e) => togglePanel("rules", e.currentTarget)}
        >
          <Scroll size={18} />
          {rulesTitle}
        </button>
      </nav>
      {sideTab && (
        <aside
          className={c.panel}
          data-short={sideTab === "rules" && (shortRules || simpleDraft)}
          data-pack={sideTab === "pack"}
          aria-labelledby="table-panel-title"
        >
          <header className={c.panelHeader}>
            <h2 id="table-panel-title">
              {sideTab === "chat"
                ? roomLabel + " chat"
                : sideTab === "pack"
                  ? singlePack?.title
                  : rulesTitle}
            </h2>
            {sideTab === "chat" &&
              (() => {
                const senders = Array.from(
                  messages
                    .filter(
                      (m) =>
                        m.kind === "message" &&
                        Boolean(m.senderAccountId) &&
                        m.senderAccountId !== selfAccountId,
                    )
                    .reduce((acc, m) => {
                      if (m.senderAccountId && !acc.has(m.senderAccountId)) {
                        acc.set(
                          m.senderAccountId,
                          senderNameByAccountId.get(m.senderAccountId) ??
                            "Player",
                        );
                      }
                      return acc;
                    }, new Map<string, string>())
                    .entries(),
                );
                if (senders.length === 0) return null;
                return (
                  <ActionMenu
                    label="Report chat sender"
                    commands={senders.map(([accountId, username]) => ({
                      id: accountId,
                      label: `Report ${username}`,
                    }))}
                    onCommand={(id) => {
                      const found = senders.find(([aid]) => aid === id);
                      if (found) {
                        setReportTarget({
                          accountId: found[0],
                          username: found[1],
                          surface: "lobby_chat",
                        });
                      }
                    }}
                    trigger={
                      <button
                        type="button"
                        style={{ width: "auto", padding: "0 12px" }}
                        aria-label="Report player from lobby chat"
                      >
                        Report
                      </button>
                    }
                  />
                );
              })()}
            <button type="button" aria-label="Close panel" onClick={closePanel}>
              <X size={18} />
            </button>
          </header>
          {sideTab === "pack" && singlePack ? (
            <div className={c.inspect}>
              <button
                type="button"
                className={c.product}
                aria-label={"Zoom " + singlePack.title}
                onClick={(e) =>
                  zoom.openSealed(
                    {
                      setCode: singlePack.setCode,
                      setName: singlePack.setName,
                      title: singlePack.title,
                      productLine: singlePack.productLine,
                      modelKind: singlePack.modelKind,
                    },
                    e.currentTarget,
                    { sourceKey: `panel-pack:${singlePack.key}` },
                  )
                }
              >
                <SealedProductStill
                  setCode={singlePack.setCode}
                  setName={singlePack.setName}
                  title={singlePack.title}
                  productLine={singlePack.productLine}
                  modelKind={singlePack.modelKind}
                />
              </button>
              {singlePack.quantity} packs per player
            </div>
          ) : sideTab === "chat" ? (
            <div className={s.chatPanel}>
              <MessageConversation
                scrollRef={chatScrollRef}
                ariaLabel={roomLabel + " chat"}
                showSenderNames
                currentUsername={reactionsController.currentUsername}
                onToggleReaction={
                  !isSpectatorViewer && reactionsController.canReact
                    ? (messageId, emoji) => {
                        void reactionsController.toggleReaction(
                          messageId,
                          emoji,
                          serverReactionsById.get(messageId),
                        );
                      }
                    : undefined
                }
                messages={messages
                  .filter(
                    (msg) =>
                      !(
                        !isCountingDown &&
                        msg.kind === "system" &&
                        msg.body.startsWith("All players ready")
                      ),
                  )
                  .map((msg): ConversationMessage => {
                    const senderName =
                      (msg.senderAccountId
                        ? senderNameByAccountId.get(msg.senderAccountId)
                        : null) ?? "";
                    return {
                      id: msg.id,
                      kind: msg.kind === "system" ? "system" : "message",
                      body: msg.body,
                      createdAt: msg.createdAt,
                      senderKey: msg.senderAccountId ?? msg.id,
                      senderName,
                      isMine: Boolean(
                        selfAccountId && msg.senderAccountId === selfAccountId,
                      ),
                      ...(msg.kind !== "system"
                        ? {
                            reactions: reactionsController.resolveReactions(
                              msg.id,
                              msg.reactions,
                            ),
                          }
                        : {}),
                    };
                  })}
                empty={
                  <StageEmpty>
                    <EmptyState
                      title="No messages yet"
                      illustration="conversation"
                      size="compact"
                    />
                  </StageEmpty>
                }
                renderAvatar={(msg) => (
                  <ChatAvatar
                    accountId={
                      messages.find((m) => m.id === msg.id)?.senderAccountId ??
                      null
                    }
                    senderName={msg.senderName ?? ""}
                    onOpenProfile={openPlayerProfile}
                  />
                )}
                composer={
                  isSpectatorViewer
                    ? null
                    : {
                        label: "Message " + roomLabel.toLowerCase(),
                        placeholder: "Message " + roomLabel.toLowerCase() + "…",
                        value: chatDraft,
                        maxLength: 500,
                        canSubmit: chatDraft.trim().length > 0,
                        isSending: sendingMessage,
                        onChange: setChatDraft,
                        onSend: handleSendChat,
                      }
                }
                footer={
                  isSpectatorViewer ? (
                    <p
                      className={s.modalFooter}
                      style={{
                        margin: 0,
                        padding: "10px 14px",
                        fontSize: "12.5px",
                        color: "rgba(232, 224, 210, 0.56)",
                        justifyContent: "center",
                        textAlign: "center",
                      }}
                    >
                      Only seated players can post in table chat.
                    </p>
                  ) : undefined
                }
              />
            </div>
          ) : simpleDraft && singlePack ? (
            <div className={s.rulesBody}>
              <dl className={s.rulesLedger}>
                {[
                  ["Format", cardSourceLabel(table.cardSource)],
                  ["Set", singlePack.setName],
                  ["Packs per player", String(singlePack.quantity)],
                  [
                    "Structure",
                    structureLabel(
                      table.tournamentStructure,
                      table.totalRounds,
                    ),
                  ],
                  [
                    "Players",
                    assigned ? filledCount : "Up to " + table.targetSeats,
                  ],
                  [
                    "Pods",
                    assigned && !blind
                      ? String(
                          new Set(participants.map((p) => p.podIndex)).size,
                        )
                      : table.targetSeats <= 8
                        ? "1 × " + table.targetSeats + " players"
                        : assigned
                          ? "Assigned"
                          : "Assigned at start",
                  ],
                ].map(([label, value]) => (
                  <div key={label} className={s.rulesRow}>
                    <dt className={s.rulesKey}>{label}</dt>
                    <dd className={s.rulesVal}>{value}</dd>
                  </div>
                ))}
              </dl>
            </div>
          ) : (
            <div className={s.rulesBody}>
              {packBreakdown.guaranteed.length > 0 && (
                <div className={s.rulesSection}>
                  <span className={s.rulesSectionTitle}>
                    {packBreakdown.randomPool.length > 0
                      ? "Guaranteed per player"
                      : isSealedEvent
                        ? "Sealed Pool"
                        : "Draft Packs"}
                  </span>
                  <div className={s.lobbyPackGrid}>
                    {packBreakdown.guaranteed.map(renderPackTile)}
                  </div>
                </div>
              )}

              {packBreakdown.randomPool.length > 0 && (
                <div className={s.rulesSection}>
                  <span className={s.rulesSectionTitle}>
                    Shuffled pool · {packBreakdown.randomTotalPacks} packs
                    {packBreakdown.randomCountPerPlayer > 0
                      ? ` (${packBreakdown.randomCountPerPlayer} per player)`
                      : ""}
                  </span>
                  <div className={s.lobbyPackGrid}>
                    {packBreakdown.randomPool.map(renderPackTile)}
                  </div>
                </div>
              )}

              {isCube && table.cubeName && (
                <div className={s.rulesSection}>
                  <span className={s.rulesSectionTitle}>Cube</span>
                  <div className={s.cubeShowcaseCard}>
                    <CubeBoxStill
                      faceArt={table.cubeFaceArtUrl ?? null}
                      assetBaseUrl={import.meta.env.BASE_URL}
                      className={s.cubeShowcaseStill}
                    />
                    <div className={s.cubeShowcaseInfo}>
                      <span
                        className={s.cubeShowcaseName}
                        title={table.cubeName}
                      >
                        {table.cubeName}
                      </span>
                      <span className={s.limitedSub}>
                        {[
                          table.cubeCardCount
                            ? `${table.cubeCardCount} cards`
                            : null,
                          cubeTypeLabel,
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </span>
                      {cubeRulesSummary && (
                        <span className={s.limitedSub}>{cubeRulesSummary}</span>
                      )}
                    </div>
                  </div>
                </div>
              )}

              {hasPrizes &&
                (() => {
                  const payoutModel = resolveTablePayoutModel(table);
                  const payoutSeats = effectivePrizePoolSeats(table);
                  const coinRows = computeCoinPayoutRows({
                    prizePoolCoins,
                    targetSeats: payoutSeats,
                    payoutModel,
                    groupTiedRanks: true,
                  });
                  const isVariableSystemSwiss =
                    isSystemFlight && payoutModel === "swiss_place";
                  const houseBonus = table.systemHouseBonusCoins ?? 0;
                  const prizeHeaderMeta =
                    prizePoolCoins <= 0 ? null : isVariableSystemSwiss ? (
                      houseBonus > 0 ? (
                        <>
                          <span>{payoutSeats} players · +</span>
                          <img
                            src={COIN_ICON_SRC}
                            alt="Coins"
                            className={prizeCss.prizeMetaCoinIcon}
                          />
                          <span>{houseBonus.toLocaleString()} / player</span>
                        </>
                      ) : (
                        <span>{payoutSeats} players</span>
                      )
                    ) : payoutModel === "record_pod" ||
                      payoutModel === "pod_winner" ||
                      payoutModel === "team_winner" ? (
                      <span>{payoutSeats}-player pod</span>
                    ) : null;
                  const sortedSlots = [...prizeSlots].sort(
                    (a, b) => a.targetRank - b.targetRank,
                  );

                  return (
                    <div className={s.rulesSection}>
                      <div className={prizeCss.prizeHeader}>
                        <span className={s.rulesSectionTitle}>Prizes</span>
                        {prizeHeaderMeta && (
                          <span className={prizeCss.prizeMeta}>
                            {prizeHeaderMeta}
                          </span>
                        )}
                      </div>
                      <div className={s.lobbyPrizeList}>
                        {sortedSlots.map((slot) => {
                          if (slot.assetKind === "coin") {
                            return (
                              <div key={slot.id} className={s.lobbyPrizeRow}>
                                <span
                                  className={prizeCss.prizeBadge}
                                  data-medal={medalForRank(slot.targetRank)}
                                >
                                  {rankOrdinal(slot.targetRank)}
                                </span>
                                <CoinAmount
                                  amount={slot.quantity}
                                  iconSrc={COIN_ICON_SRC}
                                  className={s.lobbyPrizeCoinValue}
                                />
                              </div>
                            );
                          }
                          const faceUrl = slot.externalPrintingRef
                            ? scryfallImage(slot.externalPrintingRef, "normal")
                            : null;
                          const tags =
                            slot.assetKind === "card"
                              ? formatPrintingTreatmentTags({
                                  finish: slot.finish,
                                  promoTypes: slot.promoTypes,
                                  frameEffects: slot.frameEffects,
                                  borderColor: slot.borderColor,
                                  fullArt: slot.fullArt,
                                })
                              : [];
                          const sealedLine =
                            slot.assetKind === "sealed_product"
                              ? ((slot.productLine as SealedProductLine | null) ??
                                classifyMtgjsonProductLine(
                                  undefined,
                                  undefined,
                                  slot.label,
                                ))
                              : null;
                          const sealedModel = sealedLine
                            ? ((slot.physicalModelKind as SealedProductModelKind | null) ??
                              resolveSealedModelKind(sealedLine, slot.label))
                            : null;
                          return (
                            <div key={slot.id} className={s.lobbyPrizeRow}>
                              <span
                                className={prizeCss.prizeBadge}
                                data-medal={medalForRank(slot.targetRank)}
                              >
                                {rankOrdinal(slot.targetRank)}
                              </span>
                              {slot.assetKind === "card" && faceUrl ? (
                                <button
                                  type="button"
                                  className={s.lobbyPrizeThumbBtn}
                                  aria-label={`Inspect ${slot.label}`}
                                  onClick={(e) => {
                                    zoom.openCard(
                                      toEventCardZoomCard({
                                        name: slot.label,
                                        faceUrl,
                                        backUrl: slot.backImageRef ?? null,
                                        externalPrintingRef:
                                          slot.externalPrintingRef ?? null,
                                        finish: slot.finish,
                                        setCode: slot.setCode,
                                        collectorNumber:
                                          slot.collectorNumber ?? null,
                                        layout: slot.layout ?? null,
                                        typeLine: slot.typeLine ?? null,
                                        oracleText: slot.oracleText ?? null,
                                        serialNumber: slot.serialNumber ?? null,
                                        promoTypes: slot.promoTypes,
                                        frameEffects: slot.frameEffects,
                                        borderColor: slot.borderColor,
                                        fullArt: slot.fullArt,
                                        squareCorners: slot.squareCorners,
                                      }),
                                      e.currentTarget,
                                      { sourceKey: `prize-card:${slot.id}` },
                                    );
                                  }}
                                >
                                  <span className={s.lobbyPrizeThumbImg}>
                                    <CardFace
                                      url={faceUrl}
                                      name={slot.label}
                                      finish={slot.finish}
                                      setCode={slot.setCode}
                                      collectorNumber={slot.collectorNumber ?? null}
                                      layout={slot.layout ?? null}
                                      promoTypes={slot.promoTypes ?? null}
                                      serialNumber={slot.serialNumber ?? null}
                                      borderColor={parseBorderColor(slot.borderColor) ?? null}
                                      squareCorners={slot.squareCorners === true}
                                      hideFinishTag
                                    />
                                  </span>
                                </button>
                              ) : slot.assetKind === "sealed_product" &&
                                sealedLine &&
                                sealedModel &&
                                slot.setCode ? (
                                <button
                                  type="button"
                                  className={s.lobbyPrizeThumbBtn}
                                  aria-label={`Inspect ${slot.label}`}
                                  onClick={(e) =>
                                    zoom.openSealed(
                                      {
                                        setCode: slot.setCode!,
                                        setName: slot.setName ?? slot.label,
                                        title: slot.label,
                                        productLine: sealedLine,
                                        modelKind: sealedModel,
                                      },
                                      e.currentTarget,
                                      { sourceKey: `prize-sealed:${slot.id}` },
                                    )
                                  }
                                >
                                  <SealedProductStill
                                    className={s.packStillBox}
                                    setCode={slot.setCode}
                                    setName={slot.setName ?? slot.label}
                                    title={slot.label}
                                    productLine={sealedLine}
                                    modelKind={sealedModel}
                                  />
                                </button>
                              ) : slot.setCode ? (
                                <SetBadge
                                  setCode={slot.setCode}
                                  setName={slot.setName ?? slot.label}
                                  size="sm"
                                />
                              ) : null}
                              <div className={s.lobbyPrizeInfo}>
                                <span
                                  className={s.lobbyPrizeName}
                                  title={slot.label}
                                >
                                  {slot.label}
                                </span>
                                {tags.length > 0 && (
                                  <TreatmentTagList tags={tags} />
                                )}
                              </div>
                              <span className={s.lobbyPrizeQty}>
                                ×{slot.quantity}
                              </span>
                            </div>
                          );
                        })}
                        <CoinPayoutRowsView
                          rows={coinRows}
                          showCoins
                          showSharePercent={isVariableSystemSwiss}
                        />
                      </div>
                    </div>
                  );
                })()}

              <div className={s.rulesSection}>
                {!shortRules && (
                  <span className={s.rulesSectionTitle}>Table Rules</span>
                )}
                <dl className={s.rulesLedger}>
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>Play Mode</dt>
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
                            displayFormat ?? "Constructed",
                            table.commanderBracket !== null
                              ? `B${table.commanderBracket}`
                              : null,
                          ]
                            .filter(Boolean)
                            .join(" · ")
                        : cardSourceLabel(table.cardSource)}
                    </dd>
                  </div>
                  {table.tableProfileKey && (
                    <div className={s.rulesRow}>
                      <dt className={s.rulesKey}>Game Mode</dt>
                      <dd className={s.rulesVal}>
                        {tableProfileLabel(table.tableProfileKey)}
                      </dd>
                    </div>
                  )}
                  <div className={s.rulesRow}>
                    <dt className={s.rulesKey}>Structure</dt>
                    <dd className={s.rulesVal}>
                      {structureLabel(
                        table.tournamentStructure,
                        table.totalRounds,
                      )}
                    </dd>
                  </div>
                  {(table.planechaseEnabled ||
                    table.rangeOfInfluence !== null ||
                    table.hostIsSpectator) && (
                    <div className={s.rulesRow}>
                      <dt className={s.rulesKey}>Modifiers</dt>
                      <dd className={s.rulesVal}>
                        {[
                          table.planechaseEnabled ? "Planechase" : null,
                          table.rangeOfInfluence !== null
                            ? `Range ${table.rangeOfInfluence}`
                            : null,
                          table.hostIsSpectator ? "Host spectates" : null,
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </dd>
                    </div>
                  )}
                </dl>
              </div>
            </div>
          )}
        </aside>
      )}

      {inviteOpen && canInvite && !isCountingDown && (
        <TableInviteDialog
          key={table.visibility}
          table={table}
          participants={participants}
          onClose={() => setInviteOpen(false)}
        />
      )}

      {lendTarget && (
        <LendDeckDialog
          key={lendTarget.id}
          username={lendTarget.username}
          decks={lendable}
          lentIds={lentIdsByParticipant.get(lendTarget.id) ?? []}
          pending={busyAction === "lend"}
          disabled={
            Boolean(busyAction) ||
            (locked && !(launching && lendTarget.controllerKind === "ai"))
          }
          onSave={(ids) => onSetLentDecks(lendTarget.id, ids)}
          onClose={() => setLendTarget(null)}
        />
      )}

      {/* Leave / Cancel Confirmation Dialog */}
      <ConfirmationDialog
        open={confirmExit}
        title={cancelTable ? "Cancel this table?" : "Leave this table?"}
        description={
          cancelTable
            ? "All seated players return to Tables and any held entry fees or packs are released."
            : retrying
              ? "You will drop from this event."
              : "Your seat opens up and any held entry fee or packs are released."
        }
        cancelLabel="Stay"
        confirmLabel={cancelTable ? "Cancel table" : "Leave table"}
        tone="danger"
        onCancel={() => setConfirmExit(false)}
        onConfirm={() => {
          setConfirmExit(false);
          if (cancelTable) onCancel();
          else onLeave();
        }}
      />

      <ConfirmationDialog
        open={kickTarget !== null}
        title={kickTarget ? `Kick ${kickTarget.username}?` : "Kick player?"}
        description="They will be removed from this table and any held entry fee or packs will be released."
        cancelLabel="Stay"
        confirmLabel="Kick"
        tone="danger"
        onCancel={() => setKickTarget(null)}
        onConfirm={() => {
          const target = kickTarget;
          setKickTarget(null);
          if (target) onKickParticipant(target.id);
        }}
      />

      {reportTarget && (
        <ReportPlayerDialog
          open
          reportedAccountId={reportTarget.accountId}
          reportedUsername={reportTarget.username}
          sourceSurface={reportTarget.surface}
          eventId={table.id}
          recentMessageIds={recentReportMessageIds(
            messages,
            (ev) =>
              ev.kind === "message" &&
              ev.senderAccountId === reportTarget.accountId,
          )}
          onClose={() => setReportTarget(null)}
        />
      )}

      <EventMediaZoomOverlay zoom={zoom} />
    </section>
  );
}

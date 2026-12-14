import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { Navigate, useNavigate, useParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import {
  ActionButton,
  ActionMenu,
  ConfirmationDialog,
  EmptyState,
  TabBar,
  Tooltip,
  toast,
} from "@spellwake/ui";
import {
  LogOut,
  MoreVertical,
  Pencil,
  Trophy,
} from "@spellwake/ui/icons";
import type { EventTournamentStructure } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { TaskHeader } from "../../components/shell/TaskHeader";
import { StageEmpty } from "../../components/StageEmpty";
import {
  BuilderListPane,
  focusBuilderEntry,
  useBuilderArrowNavigation,
  type BuilderListGroup,
  type BuilderListItem,
} from "../../components/builder";
import {
  CardZoomOverlay,
  type CardZoomCard,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import {
  MessageConversation,
  type ConversationMessage,
} from "../messages/MessageThread";
import type { EventCard, HubStandingRow } from "./event-types";
import { activeEventPath, matchPath } from "./event-paths";
import { CoinPayoutRowsView, medalForRank } from "./PrizeBreakdown";
import { TableSeatAvatar } from "./TableAvatar";
import {
  computeCoinPayoutRows,
  effectivePrizePoolSeats,
  parseChatMessage,
  parseParticipant,
  parseTableSummary,
  resolveTablePayoutModel,
  totalPrizePoolCoins,
  type CoinPayoutRow,
} from "./tables-types";
import {
  parseHubDeckCards,
  parseHubPairings,
  parseHubStandings,
  resolveHubRoundProgress,
  type HubPairingRow,
} from "./tournament-hub-data";
import * as b from "../builder/builder.css";
import * as s from "./tournament-hub.css";

type HubStructure = EventTournamentStructure;
type HubRoundState = "paired" | "bye" | "round_done" | "eliminated" | "waiting" | "complete";
type MainBoardTab = "standings" | "pairings";
type SidePanelTab = "prizes" | "chat" | "deck";
type MobileHubPane = "event" | "info";
type DeckGroupBy = "mana" | "type" | "color";
type DeckSortBy = "mana" | "name";
type DeckViewMode = "list" | "cards";

type ChatItem = {
  id: string;
  sender: string;
  isMine: boolean;
  createdAt: string;
  body: string;
};

const STRUCTURE_LABELS: Record<HubStructure, string> = {
  single_match: "Single Match",
  swiss: "Swiss",
  single_elimination: "Single Elimination",
  round_robin: "Round Robin",
  multiplayer_pods: "Commander Pods",
};

const DECK_GROUP_OPTIONS: readonly { value: DeckGroupBy; label: string }[] = [
  { value: "mana", label: "Mana value" },
  { value: "type", label: "Type" },
  { value: "color", label: "Color" },
];

const DECK_SORT_OPTIONS: readonly { value: DeckSortBy; label: string }[] = [
  { value: "mana", label: "Mana value" },
  { value: "name", label: "Name" },
];

const MANA_GROUP_ORDER = ["1 or less", "2", "3", "4", "5", "6+", "Lands"];
const TYPE_GROUP_ORDER = [
  "Creatures",
  "Planeswalkers",
  "Instants",
  "Sorceries",
  "Artifacts",
  "Enchantments",
  "Lands",
  "Other",
];
const COLOR_GROUP_ORDER = [
  "White",
  "Blue",
  "Black",
  "Red",
  "Green",
  "Multicolor",
  "Colorless",
  "Lands",
];
const COLOR_LABEL: Record<string, string> = {
  W: "White",
  U: "Blue",
  B: "Black",
  R: "Red",
  G: "Green",
  M: "Multicolor",
  C: "Colorless",
  L: "Lands",
};

function formatClock(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  const m = Math.floor(safe / 60);
  const sec = safe % 60;
  return `${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}

function formatRecord(wins: number, losses: number, draws: number): string {
  return draws > 0 ? `${wins}–${losses}–${draws}` : `${wins}–${losses}`;
}

function primaryTypeOf(typeLine: string): string {
  const lower = typeLine.toLowerCase();
  if (lower.includes("creature")) return "Creatures";
  if (lower.includes("planeswalker")) return "Planeswalkers";
  if (lower.includes("instant")) return "Instants";
  if (lower.includes("sorcery")) return "Sorceries";
  if (lower.includes("artifact")) return "Artifacts";
  if (lower.includes("enchantment")) return "Enchantments";
  if (lower.includes("land")) return "Lands";
  return "Other";
}

function manaGroupOf(card: EventCard): string {
  if (card.typeLine.toLowerCase().includes("land")) return "Lands";
  if (card.manaValue <= 1) return "1 or less";
  if (card.manaValue >= 6) return "6+";
  return String(card.manaValue);
}

function groupDeckCards(
  cards: readonly EventCard[],
  section: "main" | "sideboard",
  groupBy: DeckGroupBy,
  sortBy: DeckSortBy,
): readonly BuilderListGroup<BuilderListItem>[] {
  const byName = new Map<string, { sample: EventCard; count: number }>();
  for (const card of cards) {
    const existing = byName.get(card.name);
    if (existing) existing.count += 1;
    else byName.set(card.name, { sample: card, count: 1 });
  }

  const buckets = new Map<string, { sample: EventCard; count: number }[]>();
  for (const item of byName.values()) {
    const label =
      groupBy === "mana"
        ? manaGroupOf(item.sample)
        : groupBy === "type"
          ? primaryTypeOf(item.sample.typeLine)
          : (COLOR_LABEL[item.sample.color] ?? "Other");
    const bucket = buckets.get(label);
    if (bucket) bucket.push(item);
    else buckets.set(label, [item]);
  }

  const order =
    groupBy === "mana"
      ? MANA_GROUP_ORDER
      : groupBy === "type"
        ? TYPE_GROUP_ORDER
        : COLOR_GROUP_ORDER;
  const labels = Array.from(buckets.keys()).sort((a, bLabel) => {
    const ia = order.indexOf(a);
    const ib = order.indexOf(bLabel);
    if (ia !== -1 && ib !== -1) return ia - ib;
    if (ia !== -1) return -1;
    if (ib !== -1) return 1;
    return a.localeCompare(bLabel);
  });

  return labels.map((label) => {
    const list = [...(buckets.get(label) ?? [])].sort((a, bItem) =>
      sortBy === "mana"
        ? a.sample.manaValue - bItem.sample.manaValue ||
          a.sample.name.localeCompare(bItem.sample.name)
        : a.sample.name.localeCompare(bItem.sample.name),
    );
    const count = list.reduce((sum, x) => sum + x.count, 0);
    return {
      label,
      count,
      entries: list.map(({ sample, count: qty }): BuilderListItem => ({
        id: `${section}:${sample.name}`,
        name: sample.name,
        quantity: String(qty),
        removeOnDecrease: false,
        hideStepper: true,
        artUrl: sample.artUrl ?? null,
        faceUrl: sample.faceUrl ?? null,
        subLabel: sample.typeLine,
        cost: sample.cost,
        manaValue: sample.manaValue,
        ariaLabel: `Inspect ${sample.name}, ${qty} copies`,
      })),
    };
  });
}

function defaultCardZoomOrigin(): CardZoomOrigin {
  return { dx: 0, dy: 24, scale: 0.72, width: 340 };
}

/**
 * Multi-round Tournament Hub built on Spellwake's split-stage obsidian design
 * (`TaskHeader`, 416px right rail matching `TableLobbyView`, hairline-divided
 * `StandingsPage` rows with `44px–52px` portraits, `CoinPayoutRowsView`,
 * `MessageBubble`/`MessageComposer`, `BuilderListPane`, and `CardZoomOverlay`).
 */
export function TournamentHubPage(): ReactElement {
  const navigate = useNavigate();
  const { eventId } = useParams();
  const { state: accountState, services } = useAccount();
  const session =
    accountState.status === "ready" &&
    accountState.session.state !== "needs_registration"
      ? accountState.session
      : null;

  const eventDetailQuery = useQuery({
    queryKey: ["event-detail", eventId],
    enabled: Boolean(eventId && services && session),
    refetchInterval: 3000,
    queryFn: async ({ signal }) => {
      if (!services || !session || !eventId) return null;
      const bearer = await ownerBearer(services, session);
      const res = await services.api.readEventDetail(bearer, eventId, signal);
      return res.status === "success" ? res.data : null;
    },
  });

  const rawLiveEvent = (eventDetailQuery.data?.event ?? null) as Record<
    string,
    unknown
  > | null;
  const liveTable = useMemo(
    () => (rawLiveEvent ? parseTableSummary(rawLiveEvent) : null),
    [rawLiveEvent],
  );
  const liveEventState =
    typeof rawLiveEvent?.state === "string" ? rawLiveEvent.state : null;
  const livePlayMode = liveTable?.playMode === "open" ? "open" : "collection";
  const tablesReturnPath =
    livePlayMode === "open" ? "/open-play/tables" : "/collection/tables";

  const [dropped, setDropped] = useState(false);
  const [confirmDropOpen, setConfirmDropOpen] = useState(false);
  const [isDropping, setIsDropping] = useState(false);
  const [clockSeconds, setClockSeconds] = useState<number | null>(null);

  const [mainTab, setMainTab] = useState<MainBoardTab>("standings");
  const [sideTab, setSideTab] = useState<SidePanelTab>("deck");
  const [mobilePane, setMobilePane] = useState<MobileHubPane>("event");

  // Read-only Deck tab state + CardZoomOverlay inspection
  const [deckSection, setDeckSection] = useState<"main" | "sideboard">("main");
  const [deckView, setDeckView] = useState<DeckViewMode>("list");
  const [deckGroupBy, setDeckGroupBy] = useState<DeckGroupBy>("mana");
  const [deckSortBy, setDeckSortBy] = useState<DeckSortBy>("name");
  const [deckCollapsed, setDeckCollapsed] = useState<string[]>([]);
  const [selectedDeckEntry, setSelectedDeckEntry] = useState<string | null>(null);
  const [zoomedCard, setZoomedCard] = useState<{
    card: CardZoomCard;
    origin: CardZoomOrigin;
  } | null>(null);
  const deckScrollRef = useRef<HTMLDivElement>(null);
  const emptySearchRef = useRef<HTMLDivElement>(null);

  // Event Chat state
  const [chatDraft, setChatDraft] = useState("");
  const [isSendingChat, setIsSendingChat] = useState(false);
  const chatScrollRef = useRef<HTMLDivElement>(null);

  const structure: HubStructure | null = liveTable?.tournamentStructure ?? null;

  const isCommanderPods = structure === "multiplayer_pods";
  const isSingleElim = structure === "single_elimination";
  const currentRound: number | null =
    typeof rawLiveEvent?.current_round === "number" &&
    rawLiveEvent.current_round > 0
      ? rawLiveEvent.current_round
      : null;
  const totalRounds: number | null =
    typeof rawLiveEvent?.total_rounds === "number" &&
    rawLiveEvent.total_rounds > 0
      ? rawLiveEvent.total_rounds
      : null;
  const [selectedRound, setSelectedRound] = useState<number>(
    () => currentRound ?? 1,
  );
  const lastSyncedRoundRef = useRef<number | null>(currentRound);
  useEffect(() => {
    if (currentRound !== null && currentRound !== lastSyncedRoundRef.current) {
      lastSyncedRoundRef.current = currentRound;
      setSelectedRound(currentRound);
    }
  }, [currentRound]);

  const rawParticipants = useMemo(
    () =>
      Array.isArray(eventDetailQuery.data?.participants)
        ? (eventDetailQuery.data.participants as Record<string, unknown>[])
        : [],
    [eventDetailQuery.data?.participants],
  );
  const rawPairings = useMemo(
    () =>
      Array.isArray(eventDetailQuery.data?.pairings)
        ? (eventDetailQuery.data.pairings as Record<string, unknown>[])
        : [],
    [eventDetailQuery.data?.pairings],
  );
  const rawPodSeats = useMemo(
    () =>
      Array.isArray(eventDetailQuery.data?.podSeats)
        ? (eventDetailQuery.data.podSeats as Record<string, unknown>[])
        : [],
    [eventDetailQuery.data?.podSeats],
  );
  const rawMyDeck = useMemo(
    () =>
      Array.isArray(eventDetailQuery.data?.myDeck)
        ? (eventDetailQuery.data.myDeck as Record<string, unknown>[])
        : [],
    [eventDetailQuery.data?.myDeck],
  );

  const standings: readonly HubStandingRow[] = useMemo(
    () => parseHubStandings(rawParticipants, session?.accountId ?? null, dropped),
    [dropped, rawParticipants, session?.accountId],
  );

  const allPairings: readonly HubPairingRow[] = useMemo(
    () =>
      parseHubPairings({
        rawParticipants,
        rawPairings,
        rawPodSeats,
        isCommanderPods,
        selfAccountId: session?.accountId ?? null,
      }),
    [isCommanderPods, rawPairings, rawParticipants, rawPodSeats, session?.accountId],
  );

  const roundProgress = useMemo(
    () => resolveHubRoundProgress(allPairings, currentRound),
    [allPairings, currentRound],
  );
  const myCurrentPairing = roundProgress.myCurrentPairing;

  const selfStanding = standings.find((row) => row.isSelf) ?? null;
  const effectiveDropped = dropped || Boolean(selfStanding?.dropped);

  const roundState: HubRoundState | null = useMemo(() => {
    if (liveEventState === "completed") return "complete";
    if (liveEventState !== "running") return null;
    if (myCurrentPairing) {
      if (myCurrentPairing.isBye) return "bye";
      if (myCurrentPairing.state === "completed") return "round_done";
      return "paired";
    }
    if (
      isSingleElim &&
      currentRound !== null &&
      currentRound > 1 &&
      roundProgress.totalCount > 0 &&
      selfStanding
    ) {
      return "eliminated";
    }
    return "waiting";
  }, [
    currentRound,
    isSingleElim,
    liveEventState,
    myCurrentPairing,
    roundProgress.totalCount,
    selfStanding,
  ]);

  const roundNumbers = useMemo(() => {
    const set = new Set<number>();
    for (const p of allPairings) set.add(p.round);
    if (currentRound !== null && set.size > 0) set.add(currentRound);
    return Array.from(set).sort((a, b) => a - b);
  }, [allPairings, currentRound]);

  const activeFilterRound = roundNumbers.includes(selectedRound)
    ? selectedRound
    : (currentRound ?? roundNumbers[roundNumbers.length - 1] ?? 1);

  const pairings = useMemo(
    () => allPairings.filter((p) => p.round === activeFilterRound),
    [activeFilterRound, allPairings],
  );

  const eventTitle = liveTable?.title?.trim() || "";

  const canLeaveEvent =
    effectiveDropped || roundState === "complete" || roundState === "eliminated";
  const isLimitedEvent =
    liveTable?.cardSource === "booster_draft" ||
    liveTable?.cardSource === "cube_draft" ||
    liveTable?.cardSource === "sealed_deck" ||
    liveTable?.cardSource === "prerelease_sealed" ||
    liveTable?.cardSource === "cube_sealed";
  const canEditDeckBetweenRounds = isLimitedEvent && !canLeaveEvent;

  useEffect(() => {
    if (!eventId || !liveEventState) return;
    if (liveEventState === "canceled" || liveEventState === "cancelled") {
      toast("Event was cancelled");
      void navigate(tablesReturnPath, { replace: true });
      return;
    }
    if (liveEventState === "drafting") {
      void navigate(`/events/${eventId}/draft`, { replace: true });
    } else if (liveEventState === "deckbuilding") {
      void navigate(`/events/${eventId}/deckbuild`, { replace: true });
    }
  }, [eventId, liveEventState, navigate, tablesReturnPath]);

  // Warn before closing/reloading the browser tab while seated in an active live event.
  useEffect(() => {
    if (canLeaveEvent) return;
    const warn = (event: BeforeUnloadEvent): void => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [canLeaveEvent]);

  // Static 1-second tick (no rolling animation; turns red at <= 30s).
  useEffect(() => {
    if (canLeaveEvent || clockSeconds === null) return;
    const timer = window.setInterval(() => {
      setClockSeconds((prev) => (prev !== null && prev > 0 ? prev - 1 : prev));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [canLeaveEvent, clockSeconds === null]);

  const prizeRows: readonly CoinPayoutRow[] = useMemo(() => {
    if (!liveTable) return [];
    const poolCoins = totalPrizePoolCoins(liveTable);
    if (poolCoins <= 0) return [];
    return computeCoinPayoutRows({
      prizePoolCoins: poolCoins,
      targetSeats: effectivePrizePoolSeats(liveTable),
      payoutModel: resolveTablePayoutModel(liveTable),
      groupTiedRanks: true,
    });
  }, [liveTable]);

  const chatMessages: readonly ChatItem[] = useMemo(() => {
    const raw = Array.isArray(eventDetailQuery.data?.messages)
      ? (eventDetailQuery.data.messages as Record<string, unknown>[])
      : [];
    const senderNames = new Map<string, string>();
    if (liveTable?.hostAccountId && liveTable.hostUsername) {
      senderNames.set(liveTable.hostAccountId, liveTable.hostUsername);
    }
    const rawParticipants = Array.isArray(eventDetailQuery.data?.participants)
      ? (eventDetailQuery.data.participants as Record<string, unknown>[])
      : [];
    for (const rawPart of rawParticipants) {
      const p = parseParticipant(rawPart);
      if (p.accountId && p.username) senderNames.set(p.accountId, p.username);
    }
    return raw.map((m) => {
      const parsed = parseChatMessage(m);
      const sender =
        (parsed.senderAccountId
          ? senderNames.get(parsed.senderAccountId)
          : null) ??
        (typeof m.sender_username === "string" ? m.sender_username : null) ??
        "";
      return {
        id: parsed.id,
        sender,
        isMine: Boolean(
          session?.accountId && parsed.senderAccountId === session.accountId,
        ),
        createdAt: parsed.createdAt,
        body: parsed.body,
      };
    });
  }, [
    eventDetailQuery.data?.messages,
    eventDetailQuery.data?.participants,
    liveTable?.hostAccountId,
    liveTable?.hostUsername,
    session?.accountId,
  ]);

  useEffect(() => {
    if (sideTab !== "chat") return;
    const el = chatScrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [chatMessages.length, sideTab]);

  const parsedMyDeck = useMemo(() => parseHubDeckCards(rawMyDeck), [rawMyDeck]);
  const deckMainCards: readonly EventCard[] = parsedMyDeck.main;
  const deckSideCards: readonly EventCard[] = parsedMyDeck.sideboard;

  const deckGroups = useMemo(
    () =>
      groupDeckCards(
        deckSection === "main" ? deckMainCards : deckSideCards,
        deckSection,
        deckGroupBy,
        deckSortBy,
      ),
    [deckGroupBy, deckMainCards, deckSection, deckSideCards, deckSortBy],
  );

  const deckEntryById = useMemo(() => {
    const map = new Map<string, BuilderListItem>();
    for (const g of deckGroups) {
      for (const e of g.entries) map.set(e.id, e);
    }
    return map;
  }, [deckGroups]);

  // Same shared keyboard navigation as Deck Builder for both List and Cards views.
  useBuilderArrowNavigation({
    disabled: sideTab !== "deck" || confirmDropOpen || Boolean(zoomedCard),
    view: deckView,
    groups: deckGroups,
    selectedEntryId: selectedDeckEntry,
    deckScrollRef,
    searchWrapRef: emptySearchRef,
    searchListRef: emptySearchRef,
    onExpandGroup: (label) =>
      setDeckCollapsed((prev) => prev.filter((x) => x !== label)),
    onSelectEntry: (entryId) => setSelectedDeckEntry(entryId),
    onHorizontalAction: () => {},
  });

  // Enter opens the selected card in CardZoomOverlay; Enter or Escape closes it and restores focus.
  useEffect(() => {
    if (sideTab !== "deck" || confirmDropOpen) return;
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== "Enter") return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (zoomedCard) {
        event.preventDefault();
        setZoomedCard(null);
        if (selectedDeckEntry) focusBuilderEntry(deckScrollRef, selectedDeckEntry);
        return;
      }
      if (!selectedDeckEntry) return;
      const insideDeck = Boolean(target && deckScrollRef.current?.contains(target));
      const onOtherButton =
        !insideDeck && Boolean(target?.closest("button, a, [role='tab']"));
      if (onOtherButton) return;
      const entry = deckEntryById.get(selectedDeckEntry);
      if (!entry) return;
      event.preventDefault();
      setZoomedCard({
        card: { url: entry.faceUrl ?? null, name: entry.name },
        origin: defaultCardZoomOrigin(),
      });
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [confirmDropOpen, deckEntryById, selectedDeckEntry, sideTab, zoomedCard]);

  const handleConfirmDrop = async (): Promise<void> => {
    if (!eventId || !services || !session) {
      toast.error("Couldn't drop from event.");
      return;
    }
    setIsDropping(true);
    try {
      const bearer = await ownerBearer(services, session);
      const res = await services.api.dropFromEvent(bearer, eventId);
      if (res.status !== "success") {
        toast.error("Couldn't drop from event.");
        return;
      }
      setDropped(true);
      setConfirmDropOpen(false);
      toast.success("Dropped from event");
    } finally {
      setIsDropping(false);
    }
  };

  const handleSendChat = async (): Promise<void> => {
    const trimmed = chatDraft.trim();
    if (!trimmed || isSendingChat) return;
    if (!eventId || !services || !session) {
      toast.error("Couldn't send message.");
      return;
    }
    setIsSendingChat(true);
    try {
      const bearer = await ownerBearer(services, session);
      const res = await services.api.sendEventChatMessage(bearer, eventId, trimmed);
      if (res.status !== "success") {
        toast.error("Couldn't send message.");
        return;
      }
      await eventDetailQuery.refetch();
      setChatDraft("");
    } finally {
      setIsSendingChat(false);
    }
  };

  // Old bookmarks and in-flight rejoin links may still point at the hub.
  if (eventId && liveEventState === "running" && structure === "single_match") {
    const spectator = Boolean(
      liveTable?.hostIsSpectator &&
        session?.accountId &&
        liveTable.hostAccountId === session.accountId,
    );
    const target = liveTable?.activeMatchId
      ? matchPath(liveTable.activeMatchId, spectator)
      : activeEventPath({ eventId, state: liveEventState, tournamentStructure: structure });
    return <Navigate to={target} replace />;
  }

  const roundSubtitleText = [
    structure ? STRUCTURE_LABELS[structure] : null,
    currentRound !== null && totalRounds !== null
      ? `Round ${currentRound} of ${totalRounds}`
      : currentRound !== null
        ? `Round ${currentRound}`
        : null,
  ]
    .filter(Boolean)
    .join(" · ");

  const heroTitleText = effectiveDropped
    ? "Dropped from Event"
    : roundState === "complete"
      ? "Event Complete"
      : roundState === "eliminated"
        ? "Eliminated"
        : roundState === "paired"
          ? currentRound !== null
            ? isCommanderPods
              ? `Round ${currentRound} · Pod ${myCurrentPairing?.tableNumber ?? 1}`
              : `Round ${currentRound} · Table ${myCurrentPairing?.tableNumber ?? 1}`
            : "Your Match"
          : roundState === "bye"
            ? currentRound !== null
              ? `Round ${currentRound} · Bye`
              : "Round Bye"
            : roundState === "round_done"
              ? currentRound !== null && totalRounds !== null && currentRound < totalRounds
                ? `Waiting for Round ${currentRound + 1}`
                : "Waiting for Round Results"
              : roundState === "waiting"
                ? currentRound !== null
                  ? `Waiting for Round ${currentRound} Pairings`
                  : "Waiting for Pairings"
                : "Waiting for Event";

  const myMatchWinnerState = useMemo(() => {
    if (!myCurrentPairing || myCurrentPairing.state !== "completed") return null;
    if (myCurrentPairing.isDraw) return "draw" as const;
    const selfIdx = myCurrentPairing.players.findIndex((p) => p.isSelf);
    if (selfIdx < 0 || myCurrentPairing.winnerIndex === undefined) return null;
    return myCurrentPairing.winnerIndex === selfIdx ? ("won" as const) : ("lost" as const);
  }, [myCurrentPairing]);

  const roundCompletionPct =
    roundProgress.totalCount > 0
      ? Math.round((roundProgress.completedCount / roundProgress.totalCount) * 100)
      : 0;

  return (
    <section className={b.page} aria-label="Tournament hub">
      <TaskHeader
        back={
          canLeaveEvent
            ? { label: "Tables", onActivate: () => void navigate(tablesReturnPath) }
            : undefined
        }
        title={eventTitle}
        showUtilities
      >
        {roundSubtitleText && (
          <span className={s.roundSubtitle}>{roundSubtitleText}</span>
        )}

        {!canLeaveEvent && clockSeconds !== null && (
          <Tooltip
            text="Time left in round"
            placement="bottom"
            className={b.pointsPill}
            data-over={clockSeconds <= 30 ? "true" : "false"}
            aria-label={`Time remaining ${formatClock(clockSeconds)}`}
          >
            <span>{formatClock(clockSeconds)}</span>
          </Tooltip>
        )}

        {!canLeaveEvent && (
          <ActionMenu
            label="Event actions"
            commands={[
              {
                id: "drop",
                label: "Drop Event",
                leading: <LogOut />,
                danger: true,
              },
            ]}
            onCommand={(cmd) => {
              if (cmd === "drop") setConfirmDropOpen(true);
            }}
            trigger={
              <ActionButton
                treatment="compact-form"
                className={b.iconOnly}
                aria-label="Event actions"
                icon={<MoreVertical />}
              />
            }
          />
        )}
      </TaskHeader>

      <div className={b.workbench}>
        <div className={s.hubPanes} data-hub-pane={mobilePane}>
          {/* Left / Main Stage: Your Match + Standings / Pairings */}
          <div className={s.hubMainCol}>
            {/* Current Round Matchup Card */}
            <section
              className={`${b.pane} ${s.heroPane}`}
              aria-label="Current round"
            >
              <div className={s.heroHead}>
                <div className={s.heroTitleGroup}>
                  <h2 className={s.heroTitle}>{heroTitleText}</h2>
                  {!effectiveDropped &&
                    roundState === "paired" &&
                    myCurrentPairing && (
                      <span
                        className={s.statusPill}
                        data-tone={
                          myCurrentPairing.state === "active"
                            ? "ready"
                            : "warn"
                        }
                      >
                        {myCurrentPairing.status}
                      </span>
                    )}
                </div>
              </div>

              <div className={s.heroBody}>
                {effectiveDropped ? (
                  <>
                    <div className={s.heroMatchup}>
                      <span className={s.seatName}>
                        You dropped from {eventTitle}
                      </span>
                      <p className={s.heroHint}>
                        Remaining rounds are forfeited and your seat is released.
                      </p>
                    </div>
                    <div className={s.heroActions}>
                      <ActionButton
                        treatment="compact-form"
                        emphasis="primary"
                        onClick={() => void navigate(tablesReturnPath)}
                      >
                        Return to Tables
                      </ActionButton>
                    </div>
                  </>
                ) : roundState === "complete" ? (
                  <>
                    <div className={s.completeRow}>
                      <span className={s.placementMedallion}>
                        <Trophy size={24} aria-hidden="true" />
                      </span>
                      <div className={s.seatMeta}>
                        <span className={s.seatName}>
                          {selfStanding?.rank != null
                            ? `Finished #${selfStanding.rank}`
                            : "Event Complete"}
                        </span>
                        <span className={s.seatSub}>
                          {selfStanding?.wins != null && selfStanding.losses != null
                            ? isCommanderPods
                              ? `${selfStanding.matchPoints ?? 0} pts · Event concluded`
                              : `${formatRecord(selfStanding.wins, selfStanding.losses, selfStanding.draws ?? 0)} · Event concluded`
                            : "Event has concluded"}
                        </span>
                      </div>
                    </div>
                    <div className={s.heroActions}>
                      <ActionButton
                        treatment="compact-form"
                        emphasis="primary"
                        onClick={() => void navigate(tablesReturnPath)}
                      >
                        Return to Tables
                      </ActionButton>
                    </div>
                  </>
                ) : roundState === "paired" && myCurrentPairing ? (
                  <>
                    <div className={s.heroMatchup}>
                      {isCommanderPods ? (
                        <div className={s.podSeatGrid}>
                          {myCurrentPairing.players.map((pl, idx) => (
                            <div
                              key={`${pl.participantId}-${idx}`}
                              className={s.podSeatCard}
                              data-self={pl.isSelf ? "true" : undefined}
                            >
                              <TableSeatAvatar
                                accountId={
                                  pl.isSelf ? (session?.accountId ?? null) : null
                                }
                                isBot={pl.isBot}
                                aiTier={pl.aiTier}
                                diameter={38}
                              />
                              <span className={s.playerName}>{pl.name}</span>
                            </div>
                          ))}
                        </div>
                      ) : (
                        <div className={s.versusRow}>
                          {myCurrentPairing.players[0] && (
                            <div className={s.seatItem}>
                              <TableSeatAvatar
                                accountId={
                                  myCurrentPairing.players[0].isSelf
                                    ? (session?.accountId ?? null)
                                    : null
                                }
                                isBot={myCurrentPairing.players[0].isBot}
                                aiTier={myCurrentPairing.players[0].aiTier}
                                diameter={48}
                              />
                              <div className={s.seatMeta}>
                                <span className={s.seatName}>
                                  {myCurrentPairing.players[0].name}
                                </span>
                                <span className={s.seatSub}>
                                  {myCurrentPairing.players[0].isSelf
                                    ? "You"
                                    : myCurrentPairing.players[0].isBot
                                      ? "AI Opponent"
                                      : "Opponent"}
                                </span>
                              </div>
                            </div>
                          )}
                          <span className={s.vsDivider}>vs</span>
                          {myCurrentPairing.players[1] && (
                            <div className={s.seatItem}>
                              <TableSeatAvatar
                                accountId={
                                  myCurrentPairing.players[1].isSelf
                                    ? (session?.accountId ?? null)
                                    : null
                                }
                                isBot={myCurrentPairing.players[1].isBot}
                                aiTier={myCurrentPairing.players[1].aiTier}
                                diameter={48}
                              />
                              <div className={s.seatMeta}>
                                <span className={s.seatName}>
                                  {myCurrentPairing.players[1].name}
                                </span>
                                <span className={s.seatSub}>
                                  {myCurrentPairing.players[1].isSelf
                                    ? "You"
                                    : myCurrentPairing.players[1].isBot
                                      ? "AI Opponent"
                                      : "Opponent"}
                                </span>
                              </div>
                            </div>
                          )}
                        </div>
                      )}
                      {!myCurrentPairing.matchId && (
                        <p className={s.heroHint}>
                          Preparing your match table automatically…
                        </p>
                      )}
                    </div>
                    <div className={s.heroActions}>
                      <ActionButton
                        treatment="compact-form"
                        emphasis="primary"
                        pending={!myCurrentPairing.matchId}
                        disabled={!myCurrentPairing.matchId}
                        onClick={() => {
                          if (!myCurrentPairing.matchId) return;
                          void navigate(
                            matchPath(
                              myCurrentPairing.matchId,
                              false,
                              myCurrentPairing.gameId,
                              null,
                              eventId ?? null,
                            ),
                          );
                        }}
                      >
                        {myCurrentPairing.matchId ? "Join Match" : "Preparing…"}
                      </ActionButton>
                    </div>
                  </>
                ) : roundState === "bye" ? (
                  <div className={s.heroMatchup}>
                    <span className={s.seatName}>Automatic win (2–0)</span>
                    <p className={s.heroHint}>
                      You received a bye this round.{" "}
                      {roundProgress.completedCount} of {roundProgress.totalCount}{" "}
                      tables finished.
                    </p>
                    {roundProgress.totalCount > 0 && (
                      <div className={s.progressTrack}>
                        <div
                          className={s.progressFill}
                          style={{ width: `${roundCompletionPct}%` }}
                        />
                      </div>
                    )}
                  </div>
                ) : roundState === "round_done" ? (
                  <div className={s.heroMatchup}>
                    <span className={s.seatName}>
                      {myMatchWinnerState === "won"
                        ? `You won · ${myCurrentPairing?.status ?? ""}`
                        : myMatchWinnerState === "lost"
                          ? `Match lost · ${myCurrentPairing?.status ?? ""}`
                          : myMatchWinnerState === "draw"
                            ? `Match drawn · ${myCurrentPairing?.status ?? ""}`
                            : "Round match complete"}
                    </span>
                    <p className={s.heroHint}>
                      {roundProgress.completedCount} of {roundProgress.totalCount}{" "}
                      tables finished. Next round begins automatically when all matches conclude.
                    </p>
                    {roundProgress.totalCount > 0 && (
                      <div className={s.progressTrack}>
                        <div
                          className={s.progressFill}
                          style={{ width: `${roundCompletionPct}%` }}
                        />
                      </div>
                    )}
                  </div>
                ) : roundState === "eliminated" ? (
                  <>
                    <div className={s.heroMatchup}>
                      <span className={s.seatName}>Eliminated from bracket</span>
                      <p className={s.heroHint}>
                        You can follow the remaining bracket rounds or return to Tables.
                      </p>
                    </div>
                    <div className={s.heroActions}>
                      <ActionButton
                        treatment="compact-form"
                        emphasis="primary"
                        onClick={() => void navigate(tablesReturnPath)}
                      >
                        Return to Tables
                      </ActionButton>
                    </div>
                  </>
                ) : roundState === "waiting" ? (
                  <div className={s.heroMatchup}>
                    <span className={s.seatName}>
                      {currentRound !== null
                        ? `Waiting for Round ${currentRound} pairings`
                        : "Waiting for pairings"}
                    </span>
                    <p className={s.heroHint}>
                      Pairings will appear here automatically once the round starts.
                    </p>
                  </div>
                ) : (
                  <div className={s.heroMatchup}>
                    <span className={s.seatName}>Waiting for event</span>
                    <p className={s.heroHint}>
                      Status and pairings will appear here automatically once the event begins.
                    </p>
                  </div>
                )}
              </div>
            </section>

            {/* Standings / Pairings (or Bracket) Board */}
            <section
              className={`${b.pane} ${s.mainBoardPane}`}
              aria-label="Tournament standings and pairings"
            >
              <div className={s.paneTabHead}>
                <TabBar
                  label="Tournament board"
                  layout="stretch"
                  layoutId="hub-main-board-tabs"
                  value={mainTab}
                  onValueChange={(v) => setMainTab(v as MainBoardTab)}
                  tabs={[
                    {
                      value: "standings",
                      label: "Standings",
                      count: standings.length,
                    },
                    {
                      value: "pairings",
                      label: isSingleElim ? "Bracket" : "Pairings",
                      count: pairings.length,
                    },
                  ]}
                />
              </div>

              {mainTab === "standings" ? (
                standings.length === 0 ? (
                  <div className={s.prizesWrap}>
                    <StageEmpty>
                      <EmptyState size="compact" title="No standings yet" />
                    </StageEmpty>
                  </div>
                ) : (
                  <>
                    <div className={s.boardHead}>
                      <span className={s.boardHeadLabel}>#</span>
                      <span className={s.boardHeadLabel}>Player</span>
                      <Tooltip
                        text={
                          isCommanderPods
                            ? "5 points for a pod win, 1 for a draw, 0 for a loss."
                            : "Matches won and lost in this event."
                        }
                        placement="top"
                        className={s.boardHeadTrigger}
                      >
                        <span className={s.boardHeadLabel}>
                          {isCommanderPods ? "Points" : "Record"}
                        </span>
                      </Tooltip>
                      <Tooltip
                        text="Average win rate of the opponents you played. Used to break ties."
                        placement="top"
                        className={s.tiebreakHeader}
                      >
                        <span className={s.boardHeadLabel}>Tiebreak</span>
                      </Tooltip>
                    </div>
                    <div className={s.boardBody}>
                      {standings.map((row, idx) => {
                        const isSelf = Boolean(row.isSelf);
                        return (
                          <div
                            key={`${row.playerName}-${idx}`}
                            className={s.standingRow}
                            data-self={isSelf ? "true" : undefined}
                            data-dropped={row.dropped ? "true" : undefined}
                          >
                            <span
                              className={s.rankNum}
                              data-medal={
                                row.rank !== null
                                  ? medalForRank(row.rank)
                                  : undefined
                              }
                            >
                              {row.rank !== null ? row.rank : "—"}
                            </span>
                            <div className={s.playerCell}>
                              <TableSeatAvatar
                                accountId={isSelf ? (session?.accountId ?? null) : null}
                                isBot={Boolean(row.isBot)}
                                aiTier={row.aiTier ?? null}
                                diameter={44}
                              />
                              <span className={s.playerName}>
                                {row.playerName}
                              </span>
                              {isSelf && (
                                <span className={s.quietTag} data-tone="self">
                                  You
                                </span>
                              )}
                              {row.dropped && (
                                <span className={s.quietTag} data-tone="danger">
                                  Dropped
                                </span>
                              )}
                            </div>
                            <span className={s.recordCell}>
                              {isCommanderPods
                                ? row.matchPoints !== null
                                  ? `${row.matchPoints} pts`
                                  : "—"
                                : row.wins !== null && row.losses !== null
                                  ? formatRecord(
                                      row.wins,
                                      row.losses,
                                      row.draws ?? 0,
                                    )
                                  : "—"}
                            </span>
                            <span className={s.tiebreakCell}>
                              {row.omwPct !== null
                                ? `${Math.round(row.omwPct)}%`
                                : "—"}
                            </span>
                          </div>
                        );
                      })}
                    </div>
                  </>
                )
              ) : allPairings.length === 0 ? (
                <div className={s.prizesWrap}>
                  <StageEmpty>
                    <EmptyState
                      size="compact"
                      title={isSingleElim ? "Bracket pending" : "No pairings yet"}
                    />
                  </StageEmpty>
                </div>
              ) : (
                <>
                  <div className={s.roundFilterRow} role="group" aria-label="Round">
                    {roundNumbers.map((r) => {
                      const roundLabel =
                        isSingleElim && totalRounds !== null && r === totalRounds
                          ? "Finals"
                          : isSingleElim &&
                              totalRounds !== null &&
                              totalRounds >= 2 &&
                              r === totalRounds - 1
                            ? "Semifinals"
                            : `Round ${r}`;
                      return (
                        <button
                          key={r}
                          type="button"
                          className={s.roundPill}
                          aria-pressed={activeFilterRound === r}
                          onClick={() => setSelectedRound(r)}
                        >
                          {roundLabel}
                        </button>
                      );
                    })}
                  </div>
                  <div className={s.boardBody}>
                    {pairings.map((p) => {
                      const statusTone =
                        p.status === "Checking in"
                          ? "warn"
                          : p.status === "Playing"
                            ? "ready"
                            : undefined;
                      const statusBadge =
                        p.status === "Checking in" ? (
                          <Tooltip
                            text="Waiting for players to check in before the match starts."
                            placement="left"
                            className={s.statusPill}
                            data-tone="warn"
                          >
                            <span>{p.status}</span>
                          </Tooltip>
                        ) : (
                          <span
                            className={s.statusPill}
                            data-tone={statusTone}
                          >
                            {p.status}
                          </span>
                        );

                      if (isCommanderPods) {
                        return (
                          <div
                            key={p.id}
                            className={s.pairingRow}
                            data-self={p.isSelf ? "true" : undefined}
                            data-pod="true"
                          >
                            <div className={s.pairingPodGrid}>
                              {p.players.map((pl, idx) => (
                                <div
                                  key={`${pl.name}-${idx}`}
                                  className={s.pairingPodSeat}
                                  data-self={pl.isSelf ? "true" : undefined}
                                >
                                  <TableSeatAvatar
                                    accountId={
                                      pl.isSelf ? (session?.accountId ?? null) : null
                                    }
                                    isBot={Boolean(pl.isBot)}
                                    aiTier={pl.aiTier ?? null}
                                    diameter={38}
                                  />
                                  <span className={s.playerName}>
                                    {pl.name}
                                  </span>
                                </div>
                              ))}
                            </div>
                            <div className={s.pairingStatusWrap}>{statusBadge}</div>
                          </div>
                        );
                      }

                      const playerA = p.players[0];
                      const playerB = p.players[1];
                      return (
                        <div
                          key={p.id}
                          className={s.pairingRow}
                          data-self={p.isSelf ? "true" : undefined}
                        >
                          <div className={s.pairingPlayerLeft}>
                            {playerA && (
                              <>
                                <span
                                  className={s.pairingPlayerName}
                                  data-winner={p.winnerIndex === 0 ? "true" : undefined}
                                  data-loser={p.winnerIndex === 1 ? "true" : undefined}
                                >
                                  {playerA.name}
                                </span>
                                <TableSeatAvatar
                                  accountId={
                                    playerA.isSelf
                                      ? (session?.accountId ?? null)
                                      : null
                                  }
                                  isBot={Boolean(playerA.isBot)}
                                  aiTier={playerA.aiTier ?? null}
                                  diameter={46}
                                />
                              </>
                            )}
                          </div>
                          <span className={s.vsDivider}>
                            {p.isBye ? "BYE" : "vs"}
                          </span>
                          <div className={s.pairingPlayerRight}>
                            {playerB ? (
                              <>
                                <TableSeatAvatar
                                  accountId={
                                    playerB.isSelf
                                      ? (session?.accountId ?? null)
                                      : null
                                  }
                                  isBot={Boolean(playerB.isBot)}
                                  aiTier={playerB.aiTier ?? null}
                                  diameter={46}
                                />
                                <span
                                  className={s.pairingPlayerName}
                                  data-winner={p.winnerIndex === 1 ? "true" : undefined}
                                  data-loser={p.winnerIndex === 0 ? "true" : undefined}
                                >
                                  {playerB.name}
                                </span>
                              </>
                            ) : (
                              <span className={s.pairingPlayerName}>—</span>
                            )}
                          </div>
                          <div className={s.pairingStatusWrap}>{statusBadge}</div>
                        </div>
                      );
                    })}
                  </div>
                </>
              )}
            </section>
          </div>

          {/* Right Rail (416px matching TableLobbyView): Prizes | Chat | Deck */}
          <aside
            className={`${b.pane} ${s.hubSideCol}`}
            aria-label="Event details"
          >
            <div className={s.paneTabHead}>
              <TabBar
                label="Event panels"
                layout="stretch"
                layoutId="hub-side-panel-tabs"
                value={sideTab}
                onValueChange={(v) => setSideTab(v as SidePanelTab)}
                tabs={[
                  { value: "deck", label: "Deck" },
                  { value: "chat", label: "Chat", count: chatMessages.length },
                  { value: "prizes", label: "Prizes" },
                ]}
              />
            </div>

            {sideTab === "prizes" ? (
              <div className={s.prizesWrap}>
                {prizeRows.length > 0 ? (
                  <CoinPayoutRowsView rows={prizeRows} showCoins />
                ) : (
                  <StageEmpty>
                    <EmptyState size="compact" title="No coin prizes" />
                  </StageEmpty>
                )}
              </div>
            ) : sideTab === "chat" ? (
              <MessageConversation
                scrollRef={chatScrollRef}
                ariaLabel="Event chat"
                messages={chatMessages.map(
                  (msg): ConversationMessage => ({
                    id: msg.id,
                    body: msg.body,
                    createdAt: msg.createdAt,
                    senderKey: msg.sender,
                    senderName: msg.sender,
                    isMine: msg.isMine,
                  }),
                )}
                empty={
                  <StageEmpty>
                    <EmptyState size="compact" title="No messages yet" />
                  </StageEmpty>
                }
                renderAvatar={() => (
                  <TableSeatAvatar
                    accountId={null}
                    isBot={false}
                    diameter={30}
                  />
                )}
                composer={{
                  label: "Message event pod",
                  placeholder: "Message event pod…",
                  value: chatDraft,
                  maxLength: 500,
                  canSubmit: chatDraft.trim().length > 0,
                  isSending: isSendingChat,
                  onChange: setChatDraft,
                  onSend: () => void handleSendChat(),
                }}
              />
            ) : (
              <div className={s.sideTabBody}>
                <BuilderListPane<BuilderListItem>
                  paneAriaLabel="Locked-in event deck"
                  paneClassName={s.deckTabPane}
                  tabsAriaLabel="Deck sections"
                  scrollAriaLabel="Deck cards"
                  layoutIdPrefix="hub-deck"
                  scrollRef={deckScrollRef}
                  sections={[
                    {
                      id: "main",
                      label: "Main",
                      count: deckMainCards.length,
                    },
                    {
                      id: "sideboard",
                      label: "Sideboard",
                      count: deckSideCards.length,
                    },
                  ]}
                  activeSection={deckSection}
                  onSectionChange={(v) => setDeckSection(v as "main" | "sideboard")}
                  view={deckView}
                  onViewChange={setDeckView}
                  groupBy={deckGroupBy}
                  groupOptions={DECK_GROUP_OPTIONS}
                  onGroupByChange={(v) => setDeckGroupBy(v as DeckGroupBy)}
                  sortBy={deckSortBy}
                  sortOptions={DECK_SORT_OPTIONS}
                  onSortByChange={(v) => setDeckSortBy(v as DeckSortBy)}
                  groups={deckGroups}
                  collapsed={deckCollapsed}
                  onToggleGroup={(label) =>
                    setDeckCollapsed((prev) =>
                      prev.includes(label)
                        ? prev.filter((x) => x !== label)
                        : [...prev, label],
                    )
                  }
                  onExpandGroup={(label) =>
                    setDeckCollapsed((prev) => prev.filter((x) => x !== label))
                  }
                  selectedEntryId={selectedDeckEntry}
                  onSelectEntry={(entry) => {
                    setSelectedDeckEntry(entry.id);
                    setZoomedCard({
                      card: {
                        url: entry.faceUrl ?? null,
                        name: entry.name,
                      },
                      origin: defaultCardZoomOrigin(),
                    });
                  }}
                  onDecreaseEntry={() => {}}
                  onIncreaseEntry={() => {}}
                  emptyTitle="No submitted deck yet"
                />
                {canEditDeckBetweenRounds && eventId && (
                  <div className={s.deckTabFooter}>
                    <ActionButton
                      treatment="compact-form"
                      icon={<Pencil />}
                      onClick={() =>
                        void navigate(
                          `/events/${eventId}/deckbuild?betweenRounds=1`,
                        )
                      }
                    >
                      Edit Deck
                    </ActionButton>
                  </div>
                )}
              </div>
            )}
          </aside>
        </div>
      </div>

      {/* Mobile bottom pill switcher */}
      <nav className={b.paneSwitch} aria-label="Event views">
        {(
          [
            { id: "event", label: "Event" },
            { id: "info", label: "Info" },
          ] as const
        ).map((item) => (
          <button
            key={item.id}
            type="button"
            className={b.paneChoice}
            aria-pressed={mobilePane === item.id}
            onClick={() => setMobilePane(item.id)}
          >
            {item.label}
          </button>
        ))}
      </nav>

      {zoomedCard && (
        <CardZoomOverlay
          card={zoomedCard.card}
          origin={zoomedCard.origin}
          onClose={() => {
            setZoomedCard(null);
            if (selectedDeckEntry) {
              focusBuilderEntry(deckScrollRef, selectedDeckEntry);
            }
          }}
        />
      )}

      <ConfirmationDialog
        open={confirmDropOpen}
        appearance="lobby"
        tone="danger"
        title="Drop event?"
        description="Dropping forfeits all remaining rounds and releases your seat commitment. You will not be able to rejoin this event."
        confirmLabel="Drop Event"
        cancelLabel="Stay in Event"
        onConfirm={() => {
          if (!isDropping) void handleConfirmDrop();
        }}
        onCancel={() => {
          if (!isDropping) setConfirmDropOpen(false);
        }}
      />
    </section>
  );
}

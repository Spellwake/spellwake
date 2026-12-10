import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import {
  ActionButton,
  ActionMenu,
  CoinAmount,
  ConfirmationDialog,
  EmptyState,
  SelectMenu,
  TabBar,
  Tooltip,
  toast,
} from "@spellwake/ui";
import {
  Bot,
  Check,
  LogOut,
  MoreVertical,
  Swords,
  Trophy,
} from "@spellwake/ui/icons";
import type { EventTournamentStructure } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { TaskHeader } from "../../components/shell/TaskHeader";
import {
  BuilderListPane,
  type BuilderListGroup,
  type BuilderListItem,
} from "../../components/builder";
import {
  CardZoomOverlay,
  type CardZoomCard,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import {
  exactTimeOf,
  MessageBubble,
  MessageComposer,
} from "../messages/MessageThread";
import {
  BASIC_LANDS,
  DEMO_COMMANDER_STANDINGS,
  DEMO_LIMITED_MAINBOARD,
  DEMO_LIMITED_SIDEBOARD,
  DEMO_SWISS_STANDINGS,
  demoCardImage,
  type EventCard,
  type HubStandingRow,
} from "./event-demo-data";
import { CoinPayoutRowsView, medalForRank } from "./PrizeBreakdown";
import { TableSeatAvatar } from "./TableAvatar";
import type { CoinPayoutRow } from "./tables-types";
import * as b from "../builder/builder.css";
import * as s from "./tournament-hub.css";

type HubStructure = Exclude<EventTournamentStructure, "single_match">;
type HubRoundState = "checkin" | "waiting" | "bye" | "eliminated" | "complete";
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

type PairingRow = {
  id: string;
  round: number;
  label: string;
  players: readonly { name: string; isSelf?: boolean; isBot?: boolean }[];
  status: string;
  isSelf?: boolean;
};

type BracketMatchData = {
  a: string;
  b: string;
  aScore: string;
  bScore: string;
  winner?: "a" | "b";
  isSelf?: boolean;
};

const STRUCTURE_OPTIONS: readonly { value: HubStructure; label: string }[] = [
  { value: "swiss", label: "Swiss" },
  { value: "single_elimination", label: "Single Elim" },
  { value: "round_robin", label: "Round Robin" },
  { value: "multiplayer_pods", label: "Commander Pods" },
];

const ROUND_STATE_OPTIONS: readonly { value: HubRoundState; label: string }[] = [
  { value: "checkin", label: "Check-In" },
  { value: "waiting", label: "Waiting" },
  { value: "bye", label: "Bye" },
  { value: "eliminated", label: "Eliminated" },
  { value: "complete", label: "Complete" },
];

const STRUCTURE_LABELS: Record<HubStructure, string> = {
  swiss: "Swiss",
  single_elimination: "Single Elim",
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

const DEMO_PRIZE_ROWS: readonly CoinPayoutRow[] = [
  { label: "1st", rank: 1, medal: "gold", isFirst: true, amount: 5200, shareBps: 5000, recipientCount: 1 },
  { label: "2nd", rank: 2, medal: "silver", isFirst: false, amount: 3120, shareBps: 3000, recipientCount: 1 },
  { label: "3rd–4th", rank: 3, medal: "bronze", isFirst: false, amount: 1040, shareBps: 1000, recipientCount: 2 },
];

const DEMO_LIMITED_FULL_MAINBOARD: readonly EventCard[] = [
  ...DEMO_LIMITED_MAINBOARD,
  ...Array.from({ length: 9 }, (_, idx): EventCard => ({
    id: `demo-swamp-${idx + 1}`,
    name: BASIC_LANDS[2]!.name,
    cost: [],
    manaValue: 0,
    color: "L",
    typeLine: "Basic Land — Swamp",
    oracleText: "{T}: Add {B}.",
    rarity: "common",
  })),
  ...Array.from({ length: 8 }, (_, idx): EventCard => ({
    id: `demo-forest-${idx + 1}`,
    name: BASIC_LANDS[4]!.name,
    cost: [],
    manaValue: 0,
    color: "L",
    typeLine: "Basic Land — Forest",
    oracleText: "{T}: Add {G}.",
    rarity: "common",
  })),
];

const DEMO_PAIRINGS_1V1: readonly PairingRow[] = [
  {
    id: "r2-t1",
    round: 2,
    label: "Table 1",
    players: [
      { name: "Aaron", isSelf: true },
      { name: "Morgan" },
    ],
    status: "Check-In",
    isSelf: true,
  },
  {
    id: "r2-t2",
    round: 2,
    label: "Table 2",
    players: [{ name: "Archivist Bot", isBot: true }, { name: "Riley" }],
    status: "Game 2 · 1–0",
  },
  {
    id: "r2-t3",
    round: 2,
    label: "Table 3",
    players: [{ name: "Sam" }, { name: "Alex" }],
    status: "Finished · 2–1",
  },
  {
    id: "r2-t4",
    round: 2,
    label: "Table 4",
    players: [{ name: "Jordan" }, { name: "Vanguard Bot", isBot: true }],
    status: "Finished · 2–0",
  },
  {
    id: "r1-t1",
    round: 1,
    label: "Table 1",
    players: [
      { name: "Aaron", isSelf: true },
      { name: "Sam" },
    ],
    status: "Finished · 2–0",
    isSelf: true,
  },
  {
    id: "r1-t2",
    round: 1,
    label: "Table 2",
    players: [{ name: "Morgan" }, { name: "Alex" }],
    status: "Finished · 2–1",
  },
  {
    id: "r1-t3",
    round: 1,
    label: "Table 3",
    players: [{ name: "Riley" }, { name: "Jordan" }],
    status: "Finished · 2–0",
  },
  {
    id: "r1-t4",
    round: 1,
    label: "Table 4",
    players: [
      { name: "Archivist Bot", isBot: true },
      { name: "Vanguard Bot", isBot: true },
    ],
    status: "Finished · 2–1",
  },
];

const DEMO_PAIRINGS_PODS: readonly PairingRow[] = [
  {
    id: "pod-r2-1",
    round: 2,
    label: "Pod 1",
    players: [
      { name: "Aaron", isSelf: true },
      { name: "Morgan" },
      { name: "Riley" },
      { name: "Archivist Bot", isBot: true },
    ],
    status: "Check-In",
    isSelf: true,
  },
  {
    id: "pod-r2-2",
    round: 2,
    label: "Pod 2",
    players: [
      { name: "Sam" },
      { name: "Alex" },
      { name: "Jordan" },
      { name: "Vanguard Bot", isBot: true },
    ],
    status: "Turn 6 · Live",
  },
  {
    id: "pod-r1-1",
    round: 1,
    label: "Pod 1",
    players: [
      { name: "Aaron", isSelf: true },
      { name: "Sam" },
      { name: "Alex" },
      { name: "Vanguard Bot", isBot: true },
    ],
    status: "Won by Aaron",
    isSelf: true,
  },
];

const DEMO_BRACKET_QF: readonly BracketMatchData[] = [
  { a: "Aaron", b: "Sam", aScore: "2", bScore: "0", winner: "a", isSelf: true },
  { a: "Morgan", b: "Alex", aScore: "2", bScore: "1", winner: "a" },
  { a: "Riley", b: "Jordan", aScore: "2", bScore: "0", winner: "a" },
  { a: "Archivist Bot", b: "Vanguard Bot", aScore: "2", bScore: "1", winner: "a" },
];

const DEMO_CHAT: readonly ChatItem[] = [
  {
    id: "c1",
    sender: "Morgan",
    isMine: false,
    createdAt: new Date(Date.now() - 120_000).toISOString(),
    body: "Glhf everyone, sick Golgari pool",
  },
  {
    id: "c2",
    sender: "Riley",
    isMine: false,
    createdAt: new Date(Date.now() - 60_000).toISOString(),
    body: "Round 1 was super close, ready for R2",
  },
];

function formatClock(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  const m = Math.floor(safe / 60);
  const sec = safe % 60;
  return `${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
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
        artUrl: demoCardImage(sample.name, "art_crop"),
        faceUrl: demoCardImage(sample.name, "normal"),
        subLabel: sample.typeLine,
        cost: sample.cost,
        ariaLabel: `Inspect ${sample.name}, ${qty} copies`,
      })),
    };
  });
}

function defaultCardZoomOrigin(): CardZoomOrigin {
  return { dx: 0, dy: 24, scale: 0.72, width: 340 };
}

/**
 * Multi-round Tournament Hub built on the shared obsidian-glass workbench
 * (`TaskHeader`, `TabBar`, `CoinPayoutRowsView`, `TableSeatAvatar`,
 * `MessageBubble`/`MessageComposer`, `BuilderListPane`, and `CardZoomOverlay`).
 * Locked-in while an event is active — leaving requires an explicit Drop or
 * waiting for event completion.
 */
export function TournamentHubPage(): ReactElement {
  const navigate = useNavigate();
  const { eventId } = useParams();
  const [searchParams] = useSearchParams();
  const isDemo = import.meta.env.DEV && searchParams.get("preview") === "demo";
  const { state: accountState, services } = useAccount();
  const session =
    accountState.status === "ready" &&
    accountState.session.state !== "needs_registration"
      ? accountState.session
      : null;

  const eventDetailQuery = useQuery({
    queryKey: ["event-detail", eventId],
    enabled: Boolean(!isDemo && eventId && services && session),
    refetchInterval: 3000,
    queryFn: async ({ signal }) => {
      if (!services || !session || !eventId) return null;
      const bearer = await ownerBearer(services, session);
      const res = await services.api.readEventDetail(bearer, eventId, signal);
      return res.status === "success" ? res.data : null;
    },
  });

  const liveEvent = (eventDetailQuery.data?.event ?? null) as Record<
    string,
    unknown
  > | null;
  const liveEventState =
    typeof liveEvent?.state === "string" ? liveEvent.state : null;
  const livePlayMode = liveEvent?.playMode === "open" ? "open" : "collection";
  const tablesReturnPath =
    livePlayMode === "open" ? "/open-play/tables" : "/collection/tables";

  const [demoStructure, setDemoStructure] = useState<HubStructure>("swiss");
  const [demoRoundState, setDemoRoundState] = useState<HubRoundState>("checkin");
  const [checkedIn, setCheckedIn] = useState(false);
  const [dropped, setDropped] = useState(false);
  const [confirmDropOpen, setConfirmDropOpen] = useState(false);
  const [isDropping, setIsDropping] = useState(false);
  const [clockSeconds, setClockSeconds] = useState(268);

  const [mainTab, setMainTab] = useState<MainBoardTab>("standings");
  const [sideTab, setSideTab] = useState<SidePanelTab>("prizes");
  const [mobilePane, setMobilePane] = useState<MobileHubPane>("event");
  const [selectedRound, setSelectedRound] = useState<number>(2);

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

  // Event Chat state
  const [localMessages, setLocalMessages] = useState<ChatItem[]>([...DEMO_CHAT]);
  const [chatDraft, setChatDraft] = useState("");
  const [isSendingChat, setIsSendingChat] = useState(false);
  const chatScrollRef = useRef<HTMLDivElement>(null);

  const structure: HubStructure = useMemo(() => {
    if (isDemo) return demoStructure;
    const raw = liveEvent?.tournamentStructure;
    if (
      raw === "swiss" ||
      raw === "single_elimination" ||
      raw === "round_robin" ||
      raw === "multiplayer_pods"
    ) {
      return raw;
    }
    return "swiss";
  }, [demoStructure, isDemo, liveEvent?.tournamentStructure]);

  const roundState: HubRoundState = useMemo(() => {
    if (isDemo) return demoRoundState;
    if (liveEventState === "completed") return "complete";
    return "waiting";
  }, [demoRoundState, isDemo, liveEventState]);

  const isCommanderPods = structure === "multiplayer_pods";
  const isSingleElim = structure === "single_elimination";
  const currentRound =
    !isDemo && typeof liveEvent?.currentRound === "number" && liveEvent.currentRound > 0
      ? liveEvent.currentRound
      : 2;
  const totalRounds =
    !isDemo && typeof liveEvent?.totalRounds === "number" && liveEvent.totalRounds > 0
      ? liveEvent.totalRounds
      : 3;

  const eventTitle =
    !isDemo && typeof liveEvent?.title === "string" && liveEvent.title.trim().length > 0
      ? liveEvent.title
      : isDemo
        ? isCommanderPods
          ? "Commander Bracket 4"
          : "Bloomburrow Draft"
        : "Tournament";

  const canLeaveEvent =
    dropped || roundState === "complete" || roundState === "eliminated";

  // Warn before closing/reloading the browser tab while seated in an active live event.
  useEffect(() => {
    if (isDemo || canLeaveEvent) return;
    const warn = (event: BeforeUnloadEvent): void => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [canLeaveEvent, isDemo]);

  // Static 1-second tick (no rolling animation; turns red at <= 30s).
  useEffect(() => {
    if (canLeaveEvent) return;
    const timer = window.setInterval(() => {
      setClockSeconds((prev) => (prev > 0 ? prev - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [canLeaveEvent]);

  const standings: readonly HubStandingRow[] = useMemo(() => {
    if (isDemo) {
      const base = isCommanderPods
        ? DEMO_COMMANDER_STANDINGS
        : DEMO_SWISS_STANDINGS;
      return base.map((row) =>
        row.isSelf && dropped ? { ...row, dropped: true } : row,
      );
    }
    const participants = Array.isArray(eventDetailQuery.data?.participants)
      ? (eventDetailQuery.data.participants as Record<string, unknown>[])
      : [];
    return participants.map((p, idx): HubStandingRow => {
      const isSelf = Boolean(
        p.isSelf === true ||
          (session?.accountId && p.accountId === session.accountId),
      );
      return {
        rank: idx + 1,
        playerName:
          typeof p.username === "string" && p.username.length > 0
            ? p.username
            : p.controllerKind === "ai"
              ? "AI Bot"
              : `Seat ${idx + 1}`,
        isSelf,
        isBot: p.controllerKind === "ai",
        wins: typeof p.wins === "number" ? p.wins : 0,
        losses: typeof p.losses === "number" ? p.losses : 0,
        draws: typeof p.draws === "number" ? p.draws : 0,
        matchPoints: typeof p.matchPoints === "number" ? p.matchPoints : 0,
        omwPct: typeof p.omwPct === "number" ? p.omwPct : 0,
        noShows: typeof p.noShows === "number" ? p.noShows : 0,
        dropped: p.dropped === true || (isSelf && dropped),
      };
    });
  }, [dropped, eventDetailQuery.data?.participants, isCommanderPods, isDemo, session?.accountId]);

  const pairings = useMemo(() => {
    if (!isDemo) return [];
    const source = isCommanderPods ? DEMO_PAIRINGS_PODS : DEMO_PAIRINGS_1V1;
    return source.filter((p) => p.round === selectedRound);
  }, [isCommanderPods, isDemo, selectedRound]);

  const prizeRows: readonly CoinPayoutRow[] = useMemo(
    () => (isDemo ? DEMO_PRIZE_ROWS : []),
    [isDemo],
  );

  const chatMessages: readonly ChatItem[] = useMemo(() => {
    if (!isDemo) {
      const raw = Array.isArray(eventDetailQuery.data?.messages)
        ? (eventDetailQuery.data.messages as Record<string, unknown>[])
        : [];
      return raw.map((m, idx) => ({
        id: String(m.id ?? idx),
        sender: String(m.senderUsername ?? m.username ?? "Player"),
        isMine: Boolean(
          session?.accountId && m.senderAccountId === session.accountId,
        ),
        createdAt:
          typeof m.createdAt === "string"
            ? m.createdAt
            : new Date().toISOString(),
        body: String(m.body ?? ""),
      }));
    }
    return localMessages;
  }, [eventDetailQuery.data?.messages, isDemo, localMessages, session?.accountId]);

  useEffect(() => {
    if (sideTab !== "chat") return;
    const el = chatScrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [chatMessages.length, sideTab]);

  const deckMainCards = isDemo ? DEMO_LIMITED_FULL_MAINBOARD : [];
  const deckSideCards = isDemo ? DEMO_LIMITED_SIDEBOARD : [];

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

  const selfStanding = standings.find((row) => row.isSelf) ?? standings[0];
  const selfRecordText = selfStanding
    ? isCommanderPods
      ? `${selfStanding.matchPoints} pts`
      : `${selfStanding.wins}–${selfStanding.losses}–${selfStanding.draws}`
    : "";

  const handleCheckIn = (): void => {
    setCheckedIn(true);
    toast.success(
      isCommanderPods
        ? "Checked in to Pod 1 — waiting for table start"
        : "Checked in to Table 1 vs Morgan",
    );
  };

  const handleConfirmDrop = async (): Promise<void> => {
    setIsDropping(true);
    try {
      if (!isDemo && eventId && services && session) {
        const bearer = await ownerBearer(services, session);
        const res = await services.api.dropFromEvent(bearer, eventId);
        if (res.status !== "success") {
          toast.error("Couldn't drop from event.");
          return;
        }
      }
      setDropped(true);
      setConfirmDropOpen(false);
      toast.success("Dropped from event — remaining rounds forfeited");
    } finally {
      setIsDropping(false);
    }
  };

  const handleSendChat = async (): Promise<void> => {
    const trimmed = chatDraft.trim();
    if (!trimmed || isSendingChat) return;
    setIsSendingChat(true);
    try {
      if (!isDemo && eventId && services && session) {
        const bearer = await ownerBearer(services, session);
        const res = await services.api.sendEventChatMessage(bearer, eventId, trimmed);
        if (res.status !== "success") {
          toast.error("Couldn't send message.");
          return;
        }
        await eventDetailQuery.refetch();
      } else {
        setLocalMessages((prev) => [
          ...prev,
          {
            id: `local-${Date.now()}`,
            sender: "Aaron",
            isMine: true,
            createdAt: new Date().toISOString(),
            body: trimmed,
          },
        ]);
      }
      setChatDraft("");
    } finally {
      setIsSendingChat(false);
    }
  };

  const heroTitleText = dropped
    ? "Dropped from Event"
    : roundState === "complete"
      ? "Event Complete"
      : roundState === "eliminated"
        ? "Eliminated · Quarterfinals"
        : roundState === "bye"
          ? `Round ${currentRound} · Bye`
          : roundState === "waiting"
            ? `Waiting for Round ${Math.min(currentRound + 1, totalRounds)}`
            : isCommanderPods
              ? `Round ${currentRound} · Pod 1`
              : `Round ${currentRound} · Table 1`;

  const heroBadgeText = dropped
    ? "Dropped"
    : roundState === "complete"
      ? "Finished"
      : roundState === "eliminated"
        ? "Eliminated"
        : roundState === "bye"
          ? "Automatic Win"
          : roundState === "waiting"
            ? isDemo
              ? "3 / 4 Tables Done"
              : "In Progress"
            : checkedIn
              ? "Checked In"
              : "Check-In Open";

  const heroBadgeTone =
    dropped || roundState === "eliminated"
      ? "danger"
      : roundState === "complete" || checkedIn
        ? "ready"
        : roundState === "checkin"
          ? "warn"
          : undefined;

  return (
    <section className={b.page} aria-label="Tournament hub">
      <TaskHeader
        back={
          canLeaveEvent
            ? { label: "Tables", onActivate: () => void navigate(tablesReturnPath) }
            : undefined
        }
        title={eventTitle}
      >
        {isDemo && (
          <div className={s.demoSelectors}>
            <span className={s.demoSelectWrap}>
              <SelectMenu
                label="Structure"
                value={demoStructure}
                options={STRUCTURE_OPTIONS}
                onValueChange={(v) => {
                  setDemoStructure(v as HubStructure);
                  setCheckedIn(false);
                  setDropped(false);
                }}
              />
            </span>
            <span className={s.demoSelectWrap}>
              <SelectMenu
                label="Round state"
                value={demoRoundState}
                options={ROUND_STATE_OPTIONS}
                onValueChange={(v) => {
                  setDemoRoundState(v as HubRoundState);
                  setCheckedIn(false);
                  setDropped(false);
                }}
              />
            </span>
          </div>
        )}

        <Tooltip
          text={`${STRUCTURE_LABELS[structure]} · Round ${currentRound} of ${totalRounds}`}
          placement="bottom"
          className={`${b.pointsPill} ${s.wideOnlyPill}`}
          data-over="false"
          aria-label={`${STRUCTURE_LABELS[structure]}, Round ${currentRound} of ${totalRounds}`}
        >
          <span>
            {STRUCTURE_LABELS[structure]} · R{currentRound}/{totalRounds}
          </span>
        </Tooltip>

        {selfStanding && (
          <Tooltip
            text={`Current rank #${selfStanding.rank} (${selfRecordText})`}
            placement="bottom"
            className={b.pointsPill}
            data-over="false"
            aria-label={`Rank ${selfStanding.rank}, record ${selfRecordText}`}
          >
            <span>
              #{selfStanding.rank} · {selfRecordText}
            </span>
          </Tooltip>
        )}

        {!canLeaveEvent && (
          <Tooltip
            text={
              roundState === "checkin"
                ? "Remaining check-in time"
                : "Remaining round time"
            }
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
                label: "Drop from Event",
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
          {/* Left / Main Column (~65%): Your Round Hero + Standings/Pairings */}
          <div className={s.hubMainCol}>
            {/* Current Round Hero */}
            <section
              className={`${b.pane} ${s.heroPane}`}
              aria-label="Current round"
            >
              <div className={s.heroHead}>
                <div className={s.heroTitleGroup}>
                  <h2 className={s.heroTitle}>{heroTitleText}</h2>
                  <span className={s.statusPill} data-tone={heroBadgeTone}>
                    {heroBadgeText}
                  </span>
                </div>
              </div>

              <div className={s.heroBody}>
                {dropped ? (
                  <>
                    <div className={s.heroMatchup}>
                      <span className={s.seatName}>
                        You have dropped from {eventTitle}
                      </span>
                      <p className={s.heroHint}>
                        Remaining rounds are forfeited and your seat commitment has been released.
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
                ) : roundState === "eliminated" ? (
                  <>
                    <div className={s.heroMatchup}>
                      <span className={s.seatName}>
                        Eliminated · Final record {selfRecordText || "0–1–0"}
                      </span>
                      <p className={s.heroHint}>
                        You can follow the remaining bracket here or return to Tables anytime.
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
                        <Trophy size={20} aria-hidden="true" />
                      </span>
                      <div className={s.seatMeta}>
                        <span className={s.seatName}>
                          {isDemo
                            ? "1st Place · 3–0–0"
                            : `Final Rank #${selfStanding?.rank ?? 1}`}
                        </span>
                        <span className={s.seatSub}>
                          {isDemo
                            ? "Event payout credited to your account"
                            : "Event has concluded"}
                        </span>
                      </div>
                      {isDemo && (
                        <CoinAmount amount={5200} iconSrc={COIN_ICON_SRC} />
                      )}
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
                      {isDemo
                        ? `Your Round ${currentRound} match is complete`
                        : `Waiting for Round ${currentRound} pairings`}
                    </span>
                    {isDemo && (
                      <div
                        className={s.progressTrack}
                        role="progressbar"
                        aria-valuenow={3}
                        aria-valuemax={4}
                        aria-label="Tables finished"
                      >
                        <div
                          className={s.progressFill}
                          style={{ width: "75%" }}
                        />
                      </div>
                    )}
                    <p className={s.heroHint}>
                      {isDemo
                        ? `3 of 4 tables finished · Round ${Math.min(currentRound + 1, totalRounds)} pairings post automatically when the last match wraps.`
                        : "Pairings will appear automatically as soon as the round starts."}
                    </p>
                  </div>
                ) : roundState === "bye" ? (
                  <div className={s.heroMatchup}>
                    <span className={s.seatName}>
                      {isCommanderPods
                        ? `You received a Round ${currentRound} Bye (pod points awarded)`
                        : `You received a Round ${currentRound} Bye (match win awarded)`}
                    </span>
                    <p className={s.heroHint}>
                      Stay in the event — Round {Math.min(currentRound + 1, totalRounds)} pairings will appear automatically once all active tables finish.
                    </p>
                  </div>
                ) : (
                  <>
                    <div className={s.heroMatchup}>
                      {isCommanderPods ? (
                        <div className={s.podSeatGrid}>
                          {[
                            { name: "Aaron", seat: "Seat 1", self: true, checked: checkedIn },
                            { name: "Morgan", seat: "Seat 2", checked: true },
                            { name: "Riley", seat: "Seat 3", checked: true },
                            { name: "Archivist Bot", seat: "Seat 4", bot: true, checked: true },
                          ].map((p) => (
                            <div
                              key={p.name}
                              className={s.seatChip}
                              data-self={p.self ? "true" : undefined}
                            >
                              <TableSeatAvatar
                                accountId={p.self ? (session?.accountId ?? null) : null}
                                isBot={Boolean(p.bot)}
                                diameter={30}
                              />
                              <div className={s.seatMeta}>
                                <span className={s.seatName}>{p.name}</span>
                                <span className={s.seatSub}>{p.seat}</span>
                              </div>
                              <span
                                className={s.checkDot}
                                data-checked={p.checked ? "true" : undefined}
                                aria-label={p.checked ? "Checked in" : "Pending"}
                              />
                            </div>
                          ))}
                        </div>
                      ) : (
                        <div className={s.versusRow}>
                          <div className={s.seatChip} data-self="true">
                            <TableSeatAvatar
                              accountId={session?.accountId ?? null}
                              isBot={false}
                              diameter={34}
                            />
                            <div className={s.seatMeta}>
                              <span className={s.seatName}>Aaron</span>
                              <span className={s.seatSub}>1–0–0 · Seat 1</span>
                            </div>
                            <span
                              className={s.checkDot}
                              data-checked={checkedIn ? "true" : undefined}
                              aria-label={checkedIn ? "Checked in" : "Pending"}
                            />
                          </div>
                          <span className={s.vsDivider}>vs</span>
                          <div className={s.seatChip}>
                            <TableSeatAvatar
                              accountId={null}
                              isBot={false}
                              diameter={34}
                            />
                            <div className={s.seatMeta}>
                              <span className={s.seatName}>Morgan</span>
                              <span className={s.seatSub}>1–0–0 · Seat 2</span>
                            </div>
                            <span
                              className={s.checkDot}
                              data-checked="true"
                              aria-label="Checked in"
                            />
                          </div>
                        </div>
                      )}
                      <p className={s.heroHint}>
                        {isSingleElim
                          ? "Single Elimination · 1 missed check-in results in automatic drop."
                          : "5-minute check-in window · Match launches as soon as all seats check in."}
                      </p>
                    </div>

                    <div className={s.heroActions}>
                      <ActionButton
                        treatment="compact-form"
                        emphasis="primary"
                        icon={checkedIn ? <Check /> : <Swords />}
                        disabled={checkedIn}
                        onClick={handleCheckIn}
                      >
                        {checkedIn ? "Checked In" : "Check In"}
                      </ActionButton>
                    </div>
                  </>
                )}
              </div>
            </section>

            {/* Standings / Pairings (or Bracket) Pane */}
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
                      ...(isSingleElim ? {} : { count: pairings.length }),
                    },
                  ]}
                />
              </div>

              <div className={s.paneScroll}>
                {mainTab === "standings" ? (
                  standings.length === 0 ? (
                    <EmptyState size="compact" title="No standings yet" />
                  ) : (
                    <>
                      <div className={s.standingsHeaderRow}>
                        <span>#</span>
                        <span>Player</span>
                        <span style={{ textAlign: "right" }}>
                          {isCommanderPods ? "Points" : "Record"}
                        </span>
                        <Tooltip
                          text="Opponents' Match Win % (primary tiebreaker)"
                          placement="top"
                          className={s.tiebreakHeader}
                        >
                          <span>OMW%</span>
                        </Tooltip>
                      </div>
                      {standings.map((row) => {
                        const isSelf = Boolean(row.isSelf);
                        const wld = `${row.wins}–${row.losses}–${row.draws}`;
                        return (
                          <div
                            key={row.playerName}
                            className={s.standingRow}
                            data-self={isSelf ? "true" : undefined}
                            data-dropped={row.dropped ? "true" : undefined}
                          >
                            <span
                              className={s.rankPill}
                              data-medal={medalForRank(row.rank)}
                            >
                              {row.rank}
                            </span>
                            <div className={s.playerCell}>
                              <TableSeatAvatar
                                accountId={isSelf ? (session?.accountId ?? null) : null}
                                isBot={Boolean(row.isBot)}
                                diameter={30}
                              />
                              <span className={s.playerName}>{row.playerName}</span>
                              {isSelf && (
                                <span className={s.quietTag} data-tone="self">
                                  You
                                </span>
                              )}
                              {row.isBot && (
                                <span className={s.quietTag}>
                                  <Bot size={11} aria-hidden="true" />
                                  Bot
                                </span>
                              )}
                              {row.dropped && (
                                <span className={s.quietTag} data-tone="danger">
                                  Dropped
                                </span>
                              )}
                            </div>
                            <div className={s.recordCell}>
                              <span>
                                {isCommanderPods ? `${row.matchPoints} pts` : wld}
                              </span>
                              <span className={s.recordSub}>
                                {isCommanderPods ? wld : `${row.matchPoints} pts`}
                              </span>
                            </div>
                            <span className={s.tiebreakCell}>
                              {row.omwPct.toFixed(1)}%
                            </span>
                          </div>
                        );
                      })}
                    </>
                  )
                ) : isSingleElim ? (
                  !isDemo ? (
                    <EmptyState size="compact" title="Bracket pending" />
                  ) : (
                    <div className={s.bracketGrid}>
                      <div className={s.bracketRoundCol}>
                        <span className={s.bracketRoundTitle}>Quarterfinals</span>
                        <div className={s.bracketMatchStack}>
                          {DEMO_BRACKET_QF.map((m, i) => (
                            <div
                              key={i}
                              className={s.bracketMatch}
                              data-self={m.isSelf ? "true" : undefined}
                            >
                              <div
                                className={s.bracketSlot}
                                data-winner={m.winner === "a" ? "true" : undefined}
                              >
                                <span>{m.a}</span>
                                <span className={s.bracketScore}>{m.aScore}</span>
                              </div>
                              <div
                                className={s.bracketSlot}
                                data-winner={m.winner === "b" ? "true" : undefined}
                              >
                                <span>{m.b}</span>
                                <span className={s.bracketScore}>{m.bScore}</span>
                              </div>
                            </div>
                          ))}
                        </div>
                      </div>

                      <div className={s.bracketRoundCol}>
                        <span className={s.bracketRoundTitle}>Semifinals</span>
                        <div className={s.bracketMatchStack}>
                          <div className={s.bracketMatch} data-self="true">
                            <div className={s.bracketSlot} data-self="true">
                              <span>Aaron</span>
                              <span className={s.bracketScore}>—</span>
                            </div>
                            <div className={s.bracketSlot}>
                              <span>Morgan</span>
                              <span className={s.bracketScore}>—</span>
                            </div>
                          </div>
                          <div className={s.bracketMatch}>
                            <div className={s.bracketSlot}>
                              <span>Riley</span>
                              <span className={s.bracketScore}>1</span>
                            </div>
                            <div className={s.bracketSlot}>
                              <span>Archivist Bot</span>
                              <span className={s.bracketScore}>0</span>
                            </div>
                          </div>
                        </div>
                      </div>

                      <div className={s.bracketRoundCol}>
                        <span className={s.bracketRoundTitle}>Finals</span>
                        <div className={s.bracketMatchStack}>
                          <div className={s.bracketMatch}>
                            <div className={s.bracketSlot}>
                              <span>TBD</span>
                              <span className={s.bracketScore}>—</span>
                            </div>
                            <div className={s.bracketSlot}>
                              <span>TBD</span>
                              <span className={s.bracketScore}>—</span>
                            </div>
                          </div>
                        </div>
                      </div>
                    </div>
                  )
                ) : pairings.length === 0 ? (
                  <EmptyState size="compact" title="No pairings yet" />
                ) : (
                  <>
                    <div className={s.roundFilterRow} role="group" aria-label="Round">
                      {[1, 2].map((r) => (
                        <button
                          key={r}
                          type="button"
                          className={s.roundPill}
                          aria-pressed={selectedRound === r}
                          onClick={() => setSelectedRound(r)}
                        >
                          Round {r}
                        </button>
                      ))}
                    </div>
                    {pairings.map((p) => (
                      <div
                        key={p.id}
                        className={s.pairingCard}
                        data-self={p.isSelf ? "true" : undefined}
                      >
                        <span className={s.pairingTableLabel}>{p.label}</span>
                        <div className={s.pairingPlayers}>
                          {p.players.map((pl, idx) => (
                            <span key={pl.name} className={s.playerCell}>
                              {idx > 0 && !isCommanderPods && (
                                <span className={s.vsDivider}>vs</span>
                              )}
                              <TableSeatAvatar
                                accountId={pl.isSelf ? (session?.accountId ?? null) : null}
                                isBot={Boolean(pl.isBot)}
                                diameter={24}
                              />
                              <span className={s.playerName}>{pl.name}</span>
                            </span>
                          ))}
                        </div>
                        <span className={s.quietTag}>{p.status}</span>
                      </div>
                    ))}
                  </>
                )}
              </div>
            </section>
          </div>

          {/* Right Column (~35%): Tabbed Prizes | Chat | Deck */}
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
                  { value: "prizes", label: "Prizes" },
                  { value: "chat", label: "Chat", count: chatMessages.length },
                  { value: "deck", label: "Deck" },
                ]}
              />
            </div>

            {sideTab === "prizes" ? (
              <div className={s.prizesWrap}>
                {prizeRows.length > 0 ? (
                  <CoinPayoutRowsView
                    rows={prizeRows}
                    showCoins
                    showSharePercent
                    footnote={
                      isCommanderPods
                        ? "TopDeck 5-1-0 scoring · Ties split evenly."
                        : "Paid automatically when the final round concludes."
                    }
                  />
                ) : (
                  <EmptyState size="compact" title="No coin prizes" />
                )}
              </div>
            ) : sideTab === "chat" ? (
              <div className={s.sideTabBody}>
                <div
                  ref={chatScrollRef}
                  className={s.chatList}
                  role="log"
                  aria-label="Event chat"
                >
                  {chatMessages.length === 0 ? (
                    <EmptyState size="compact" title="No messages yet" />
                  ) : (
                    chatMessages.map((msg, idx) => {
                      const prev = chatMessages[idx - 1];
                      const next = chatMessages[idx + 1];
                      const samePrev = Boolean(prev && prev.sender === msg.sender);
                      const sameNext = Boolean(next && next.sender === msg.sender);
                      const groupPos =
                        samePrev && sameNext
                          ? "middle"
                          : samePrev
                            ? "last"
                            : sameNext
                              ? "first"
                              : "solo";
                      return (
                        <MessageBubble
                          key={msg.id}
                          body={msg.body}
                          isMine={msg.isMine}
                          groupPos={groupPos}
                          groupedWithNext={sameNext}
                          title={`${msg.sender} · ${exactTimeOf(msg.createdAt)}`}
                          avatar={
                            !msg.isMine && !sameNext ? (
                              <TableSeatAvatar
                                accountId={null}
                                isBot={false}
                                diameter={26}
                              />
                            ) : undefined
                          }
                        />
                      );
                    })
                  )}
                </div>
                <div className={s.chatComposerWrap}>
                  <MessageComposer
                    label="Message event pod"
                    placeholder="Message event pod…"
                    value={chatDraft}
                    maxLength={500}
                    canSubmit={chatDraft.trim().length > 0}
                    isSending={isSendingChat}
                    onChange={setChatDraft}
                    onSend={() => void handleSendChat()}
                  />
                </div>
              </div>
            ) : (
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
            )}
          </aside>
        </div>
      </div>

      {/* Mobile bottom pill switcher (2-pill Event | Info keeps Round + Standings together) */}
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
          onClose={() => setZoomedCard(null)}
        />
      )}

      <ConfirmationDialog
        open={confirmDropOpen}
        appearance="lobby"
        tone="danger"
        title="Drop from event?"
        description="Dropping forfeits all remaining rounds and releases your seat commitment. You will not be able to rejoin this event."
        confirmLabel="Drop from Event"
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

import {
  Fragment,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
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
  Check,
  LogOut,
  MoreVertical,
  Pencil,
  Swords,
  Trophy,
} from "@spellwake/ui/icons";
import type { EventTournamentStructure } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import {
  botBaseName,
  formatBotName,
  isAdvancedBotTier,
} from "../../lib/bot-names";
import { TaskHeader } from "../../components/shell/TaskHeader";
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
import { AdvancedBotPip, TableSeatAvatar } from "./TableAvatar";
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
import * as b from "../builder/builder.css";
import * as s from "./tournament-hub.css";

type HubStructure = EventTournamentStructure;
type DemoHubStructure = Exclude<EventTournamentStructure, "single_match">;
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
  players: readonly {
    name: string;
    isSelf?: boolean;
    isBot?: boolean;
    aiTier?: "normal" | "advanced" | null;
  }[];
  status: string;
  /** Index into `players` for finished matches so the winner is unmistakable. */
  winnerIndex?: number;
  isSelf?: boolean;
};

const STRUCTURE_OPTIONS: readonly { value: DemoHubStructure; label: string }[] = [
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

const DEMO_PRIZE_ROWS: readonly CoinPayoutRow[] = computeCoinPayoutRows({
  prizePoolCoins: 10_400,
  targetSeats: 8,
  payoutModel: "swiss_place",
  groupTiedRanks: true,
});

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

const DEMO_BOT_1_FULL = formatBotName("demo-bot-1", "advanced");
const DEMO_BOT_2_FULL = formatBotName("demo-bot-2", "normal");
const DEMO_BOT_1_SHORT = botBaseName("demo-bot-1");
const DEMO_BOT_2_SHORT = botBaseName("demo-bot-2");

const DEMO_PAIRINGS_1V1: readonly PairingRow[] = [
  {
    id: "r2-m1",
    round: 2,
    players: [
      { name: "Aaron", isSelf: true },
      { name: "Morgan" },
    ],
    status: "Checking in",
    isSelf: true,
  },
  {
    id: "r2-m2",
    round: 2,
    players: [
      { name: DEMO_BOT_1_FULL, isBot: true, aiTier: "advanced" },
      { name: "Riley" },
    ],
    status: "Playing",
  },
  {
    id: "r2-m3",
    round: 2,
    players: [{ name: "Sam" }, { name: "Alex" }],
    status: "Alex 2–1",
    winnerIndex: 1,
  },
  {
    id: "r2-m4",
    round: 2,
    players: [
      { name: "Jordan" },
      { name: DEMO_BOT_2_FULL, isBot: true, aiTier: "normal" },
    ],
    status: "Jordan 2–0",
    winnerIndex: 0,
  },
  {
    id: "r1-m1",
    round: 1,
    players: [
      { name: "Aaron", isSelf: true },
      { name: "Sam" },
    ],
    status: "Aaron 2–0",
    winnerIndex: 0,
    isSelf: true,
  },
  {
    id: "r1-m2",
    round: 1,
    players: [{ name: "Morgan" }, { name: "Alex" }],
    status: "Morgan 2–1",
    winnerIndex: 0,
  },
  {
    id: "r1-m3",
    round: 1,
    players: [{ name: "Riley" }, { name: "Jordan" }],
    status: "Riley 2–0",
    winnerIndex: 0,
  },
  {
    id: "r1-m4",
    round: 1,
    players: [
      { name: DEMO_BOT_1_FULL, isBot: true, aiTier: "advanced" },
      { name: DEMO_BOT_2_FULL, isBot: true, aiTier: "normal" },
    ],
    status: "2–1",
    winnerIndex: 0,
  },
];

const DEMO_PAIRINGS_PODS: readonly PairingRow[] = [
  {
    id: "pod-r2-1",
    round: 2,
    players: [
      { name: "Aaron", isSelf: true },
      { name: "Morgan" },
      { name: "Riley" },
      { name: DEMO_BOT_1_FULL, isBot: true, aiTier: "advanced" },
    ],
    status: "Checking in",
    isSelf: true,
  },
  {
    id: "pod-r2-2",
    round: 2,
    players: [
      { name: "Sam" },
      { name: "Alex" },
      { name: "Jordan" },
      { name: DEMO_BOT_2_FULL, isBot: true, aiTier: "normal" },
    ],
    status: "Playing",
  },
  {
    id: "pod-r1-1",
    round: 1,
    players: [
      { name: "Aaron", isSelf: true },
      { name: "Sam" },
      { name: "Alex" },
      { name: DEMO_BOT_1_FULL, isBot: true, aiTier: "advanced" },
    ],
    status: "Aaron won",
    isSelf: true,
  },
];

type BracketSlotData = {
  name: string;
  score: string;
  isSelf?: boolean;
  isBot?: boolean;
  aiTier?: "normal" | "advanced" | null;
  isTbd?: boolean;
  accountId?: string | null;
};

type BracketMatchData = {
  id: string;
  a: BracketSlotData;
  b: BracketSlotData;
  winner?: "a" | "b";
  isSelf?: boolean;
};

type BracketRoundData = {
  title: string;
  matches: readonly BracketMatchData[];
};

const BRACKET_SIZE_OPTIONS = [
  { value: "4", label: "4p" },
  { value: "8", label: "8p" },
  { value: "16", label: "16p" },
  { value: "32", label: "32p" },
  { value: "64", label: "64p" },
] as const;

function bracketRoundLabel(matchCount: number): string {
  if (matchCount === 1) return "Finals";
  if (matchCount === 2) return "Semifinals";
  if (matchCount === 4) return "Quarterfinals";
  return `Round of ${matchCount * 2}`;
}

const DEMO_BRACKET_NAMES = [
  "Aaron",
  "Sam",
  "Morgan",
  "Alex",
  "Riley",
  "Jordan",
  DEMO_BOT_1_SHORT,
  DEMO_BOT_2_SHORT,
  "Devon",
  "Casey",
  "Taylor",
  "Quinn",
  "Avery",
  "Skyler",
  "Rowan",
  "Sage",
  "Elliot",
  "Harper",
  "Blake",
  "Drew",
  "Kai",
  "Reese",
  "Parker",
  "Sloane",
  "Emery",
  "Finley",
  "Hayden",
  "Jules",
  "Kendall",
  "Logan",
  "Marlowe",
  "Noel",
] as const;

function buildDemoBracketRounds(
  size: number,
  selfAccountId: string | null,
): readonly BracketRoundData[] {
  const bracketSize = Math.max(4, Math.min(64, size));
  const totalRounds = Math.round(Math.log2(bracketSize));
  const rounds: BracketRoundData[] = [];

  // Round 1: finished matches with Aaron advancing 2-0
  const r1Matches: BracketMatchData[] = [];
  const r1Count = bracketSize / 2;
  for (let i = 0; i < r1Count; i++) {
    const aName =
      i === 0
        ? "Aaron"
        : DEMO_BRACKET_NAMES[(i * 2) % DEMO_BRACKET_NAMES.length] ?? `Player ${i * 2 + 1}`;
    const bName =
      DEMO_BRACKET_NAMES[(i * 2 + 1) % DEMO_BRACKET_NAMES.length] ?? `Player ${i * 2 + 2}`;
    const aIsSelf = i === 0;
    const bScore = i % 2 === 0 ? "0" : "1";
    r1Matches.push({
      id: `r1-${i}`,
      a: {
        name: aName,
        score: "2",
        isSelf: aIsSelf,
        isBot: aName === DEMO_BOT_1_SHORT || aName === DEMO_BOT_2_SHORT,
        aiTier:
          aName === DEMO_BOT_1_SHORT
            ? "advanced"
            : aName === DEMO_BOT_2_SHORT
              ? "normal"
              : null,
        accountId: aIsSelf ? selfAccountId : null,
      },
      b: {
        name: bName,
        score: bScore,
        isBot: bName === DEMO_BOT_1_SHORT || bName === DEMO_BOT_2_SHORT,
        aiTier:
          bName === DEMO_BOT_1_SHORT
            ? "advanced"
            : bName === DEMO_BOT_2_SHORT
              ? "normal"
              : null,
      },
      winner: "a",
      isSelf: aIsSelf,
    });
  }
  rounds.push({
    title: bracketRoundLabel(r1Count),
    matches: r1Matches,
  });

  // Round 2: in-progress / check-in matches populated by Round 1 winners
  let prevMatches = r1Matches;
  for (let r = 1; r < totalRounds; r++) {
    const count = prevMatches.length / 2;
    const matches: BracketMatchData[] = [];
    for (let j = 0; j < count; j++) {
      if (r === 1) {
        const m1 = prevMatches[j * 2];
        const m2 = prevMatches[j * 2 + 1];
        const aWinner = m1?.a;
        const bWinner = m2?.a;
        const isSelfMatch = Boolean(aWinner?.isSelf || bWinner?.isSelf);
        matches.push({
          id: `r${r + 1}-${j}`,
          a: aWinner
            ? {
                ...aWinner,
                score: isSelfMatch ? "—" : j % 2 === 1 ? "1" : "—",
              }
            : { name: "TBD", score: "—", isTbd: true },
          b: bWinner
            ? {
                ...bWinner,
                score: isSelfMatch ? "—" : j % 2 === 1 ? "0" : "—",
              }
            : { name: "TBD", score: "—", isTbd: true },
          isSelf: isSelfMatch,
        });
      } else {
        matches.push({
          id: `r${r + 1}-${j}`,
          a: { name: "TBD", score: "—", isTbd: true },
          b: { name: "TBD", score: "—", isTbd: true },
        });
      }
    }
    rounds.push({
      title: bracketRoundLabel(count),
      matches,
    });
    prevMatches = matches;
  }

  return rounds;
}

function buildLiveBracketRounds(
  targetSeats: number,
  standings: readonly HubStandingRow[],
  selfAccountId: string | null,
): readonly BracketRoundData[] {
  if (standings.length < 2) return [];
  const power = Math.min(
    64,
    Math.max(4, 2 ** Math.ceil(Math.log2(Math.max(2, targetSeats, standings.length)))),
  );
  const totalRounds = Math.round(Math.log2(power));
  const rounds: BracketRoundData[] = [];
  const r1Count = power / 2;
  const r1Matches: BracketMatchData[] = [];
  for (let i = 0; i < r1Count; i++) {
    const pA = standings[i * 2];
    const pB = standings[i * 2 + 1];
    r1Matches.push({
      id: `live-r1-${i}`,
      a: pA
        ? {
            name: pA.playerName,
            score: "—",
            isSelf: Boolean(pA.isSelf),
            isBot: Boolean(pA.isBot),
            aiTier: pA.aiTier ?? null,
            accountId: pA.isSelf ? selfAccountId : null,
          }
        : { name: "Bye", score: "—", isTbd: true },
      b: pB
        ? {
            name: pB.playerName,
            score: "—",
            isSelf: Boolean(pB.isSelf),
            isBot: Boolean(pB.isBot),
            aiTier: pB.aiTier ?? null,
            accountId: pB.isSelf ? selfAccountId : null,
          }
        : { name: "Bye", score: "—", isTbd: true },
      isSelf: Boolean(pA?.isSelf || pB?.isSelf),
    });
  }
  rounds.push({ title: bracketRoundLabel(r1Count), matches: r1Matches });
  let count = r1Count / 2;
  for (let r = 1; r < totalRounds; r++) {
    const matches: BracketMatchData[] = [];
    for (let j = 0; j < count; j++) {
      matches.push({
        id: `live-r${r + 1}-${j}`,
        a: { name: "TBD", score: "—", isTbd: true },
        b: { name: "TBD", score: "—", isTbd: true },
      });
    }
    rounds.push({ title: bracketRoundLabel(count), matches });
    count = Math.max(1, count / 2);
  }
  return rounds;
}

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
    body: "Round 1 was super close, ready for Round 2",
  },
];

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
 * Multi-round Tournament Hub built on Spellwake's split-stage obsidian design
 * (`TaskHeader`, 416px right rail matching `TableLobbyView`, hairline-divided
 * `StandingsPage` rows with `44px–52px` portraits, `CoinPayoutRowsView`,
 * `MessageBubble`/`MessageComposer`, `BuilderListPane`, and `CardZoomOverlay`).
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

  const [demoStructure, setDemoStructure] = useState<DemoHubStructure>("swiss");
  const [demoRoundState, setDemoRoundState] = useState<HubRoundState>("checkin");
  const [demoBracketSize, setDemoBracketSize] = useState<string>("8");
  const [canPanBracket, setCanPanBracket] = useState(false);
  const [isDraggingBracket, setIsDraggingBracket] = useState(false);
  const bracketWrapRef = useRef<HTMLDivElement>(null);
  const bracketDragRef = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
    scrollLeft: number;
    scrollTop: number;
  } | null>(null);
  const [checkedIn, setCheckedIn] = useState(false);
  const [dropped, setDropped] = useState(false);
  const [confirmDropOpen, setConfirmDropOpen] = useState(false);
  const [isDropping, setIsDropping] = useState(false);
  const [clockSeconds, setClockSeconds] = useState<number | null>(() =>
    isDemo ? 268 : null,
  );

  const [mainTab, setMainTab] = useState<MainBoardTab>("standings");
  const [sideTab, setSideTab] = useState<SidePanelTab>("deck");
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
  const emptySearchRef = useRef<HTMLDivElement>(null);

  // Event Chat state
  const [localMessages, setLocalMessages] = useState<ChatItem[]>(() =>
    isDemo ? [...DEMO_CHAT] : [],
  );
  const [chatDraft, setChatDraft] = useState("");
  const [isSendingChat, setIsSendingChat] = useState(false);
  const chatScrollRef = useRef<HTMLDivElement>(null);

  const structure: HubStructure | null = useMemo(() => {
    if (isDemo) return demoStructure;
    return liveTable?.tournamentStructure ?? null;
  }, [demoStructure, isDemo, liveTable?.tournamentStructure]);

  const roundState: HubRoundState = useMemo(() => {
    if (isDemo) return demoRoundState;
    if (liveEventState === "completed") return "complete";
    return "waiting";
  }, [demoRoundState, isDemo, liveEventState]);

  const isCommanderPods = structure === "multiplayer_pods";
  const isSingleElim = structure === "single_elimination";
  const currentRound: number | null = isDemo
    ? 2
    : typeof rawLiveEvent?.current_round === "number" &&
        rawLiveEvent.current_round > 0
      ? rawLiveEvent.current_round
      : null;
  const totalRounds: number | null = isDemo
    ? isSingleElim
      ? Math.round(Math.log2(Number(demoBracketSize) || 8))
      : 3
    : typeof rawLiveEvent?.total_rounds === "number" &&
        rawLiveEvent.total_rounds > 0
      ? rawLiveEvent.total_rounds
      : null;

  const eventTitle = isDemo
    ? isCommanderPods
      ? "Commander Bracket 4"
      : "Bloomburrow Draft"
    : liveTable?.title?.trim() || "";

  const canLeaveEvent =
    dropped || roundState === "complete" || roundState === "eliminated";
  const isLimitedEvent =
    isDemo ||
    liveTable?.cardSource === "booster_draft" ||
    liveTable?.cardSource === "cube_draft" ||
    liveTable?.cardSource === "sealed_deck" ||
    liveTable?.cardSource === "prerelease_sealed" ||
    liveTable?.cardSource === "cube_sealed";
  const canEditDeckBetweenRounds = isLimitedEvent && !canLeaveEvent;

  // Auto-navigate if the live event launches a single match, returns to draft/deckbuild, or is cancelled.
  const liveActiveMatchId = liveTable?.activeMatchId ?? null;
  const isSpectatorHost = Boolean(
    liveTable?.hostIsSpectator &&
      session?.accountId &&
      liveTable.hostAccountId === session.accountId,
  );
  useEffect(() => {
    if (isDemo || !eventId || !liveEventState) return;
    if (liveEventState === "canceled" || liveEventState === "cancelled") {
      toast("Event was cancelled");
      void navigate(tablesReturnPath, { replace: true });
      return;
    }
    if (
      liveEventState === "running" &&
      structure === "single_match" &&
      liveActiveMatchId
    ) {
      void navigate(
        isSpectatorHost
          ? `/spectate/${encodeURIComponent(liveActiveMatchId)}`
          : `/match?match=${encodeURIComponent(liveActiveMatchId)}`,
        { replace: true },
      );
      return;
    }
    if (liveEventState === "drafting") {
      void navigate(`/events/${eventId}/draft`, { replace: true });
    } else if (liveEventState === "deckbuilding") {
      void navigate(`/events/${eventId}/deckbuild`, { replace: true });
    }
  }, [
    eventId,
    isDemo,
    isSpectatorHost,
    liveActiveMatchId,
    liveEventState,
    navigate,
    structure,
    tablesReturnPath,
  ]);

  // Warn before closing/reloading the browser tab while seated in an active live event.
  useEffect(() => {
    if (isDemo || canLeaveEvent) return;
    const warn = (event: BeforeUnloadEvent): void => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [canLeaveEvent, isDemo]);

  // Static 1-second tick (no rolling animation; turns red at <= 30s).
  useEffect(() => {
    if (canLeaveEvent || clockSeconds === null) return;
    const timer = window.setInterval(() => {
      setClockSeconds((prev) => (prev !== null && prev > 0 ? prev - 1 : prev));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [canLeaveEvent, clockSeconds === null]);

  const standings: readonly HubStandingRow[] = useMemo(() => {
    if (isDemo) {
      const base = isCommanderPods
        ? DEMO_COMMANDER_STANDINGS
        : DEMO_SWISS_STANDINGS;
      return base.map((row) => ({
        ...row,
        dropped: Boolean(row.dropped || (row.isSelf && dropped)),
      }));
    }
    const rawParticipants = Array.isArray(eventDetailQuery.data?.participants)
      ? (eventDetailQuery.data.participants as Record<string, unknown>[])
      : [];
    return rawParticipants.map((raw, idx): HubStandingRow => {
      const parsed = parseParticipant(raw);
      const isSelf = Boolean(
        parsed.isSelf ||
          (session?.accountId && parsed.accountId === session.accountId),
      );
      return {
        rank: idx + 1,
        playerName: parsed.username,
        isSelf,
        isBot: parsed.controllerKind === "ai",
        ...(parsed.aiTier ? { aiTier: parsed.aiTier } : {}),
        wins: typeof raw.wins === "number" ? raw.wins : 0,
        losses: typeof raw.losses === "number" ? raw.losses : 0,
        draws: typeof raw.draws === "number" ? raw.draws : 0,
        matchPoints: typeof raw.match_points === "number" ? raw.match_points : 0,
        omwPct: typeof raw.omw_pct === "number" ? raw.omw_pct : 0,
        noShows: typeof raw.no_shows === "number" ? raw.no_shows : 0,
        dropped: raw.dropped === true || (isSelf && dropped),
      };
    });
  }, [dropped, eventDetailQuery.data?.participants, isCommanderPods, isDemo, session?.accountId]);

  const pairings = useMemo(() => {
    if (!isDemo) return [];
    const source = isCommanderPods ? DEMO_PAIRINGS_PODS : DEMO_PAIRINGS_1V1;
    return source.filter((p) => p.round === selectedRound);
  }, [isCommanderPods, isDemo, selectedRound]);

  const prizeRows: readonly CoinPayoutRow[] = useMemo(() => {
    if (isDemo) return DEMO_PRIZE_ROWS;
    if (!liveTable) return [];
    const poolCoins = totalPrizePoolCoins(liveTable);
    if (poolCoins <= 0) return [];
    return computeCoinPayoutRows({
      prizePoolCoins: poolCoins,
      targetSeats: effectivePrizePoolSeats(liveTable),
      payoutModel: resolveTablePayoutModel(liveTable),
      groupTiedRanks: true,
    });
  }, [isDemo, liveTable]);

  const chatMessages: readonly ChatItem[] = useMemo(() => {
    if (!isDemo) {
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
          (parsed.senderAccountId ? senderNames.get(parsed.senderAccountId) : null) ??
          (typeof m.sender_username === "string" ? m.sender_username : null) ??
          "Player";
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
    }
    return localMessages;
  }, [
    eventDetailQuery.data?.messages,
    eventDetailQuery.data?.participants,
    isDemo,
    liveTable?.hostAccountId,
    liveTable?.hostUsername,
    localMessages,
    session?.accountId,
  ]);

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

  useEffect(() => {
    if (!isSingleElim || mainTab !== "pairings") {
      setCanPanBracket(false);
      return;
    }
    const el = bracketWrapRef.current;
    if (!el) return;
    const measure = (): void => {
      setCanPanBracket(
        el.scrollWidth > el.clientWidth + 1 ||
          el.scrollHeight > el.clientHeight + 1,
      );
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [demoBracketSize, isSingleElim, mainTab, standings.length]);

  const selfStanding = standings.find((row) => row.isSelf) ?? standings[0];
  const selfRecordText = selfStanding
    ? isCommanderPods
      ? `${selfStanding.matchPoints} pts`
      : formatRecord(selfStanding.wins, selfStanding.losses, selfStanding.draws)
    : "";

  const handleCheckIn = (): void => {
    setCheckedIn(true);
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
      toast.success("Dropped from event");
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

  const heroTitleText = dropped
    ? "Dropped from Event"
    : roundState === "complete"
      ? "Event Complete"
      : roundState === "eliminated"
        ? "Eliminated"
        : roundState === "bye"
          ? currentRound !== null
            ? `Round ${currentRound} · Bye`
            : "Bye"
          : roundState === "waiting"
            ? structure === "single_match"
              ? "Match in Progress"
              : currentRound !== null && totalRounds !== null
                ? `Waiting for Round ${Math.min(currentRound + 1, totalRounds)}`
                : "Waiting for Pairings"
            : isCommanderPods
              ? currentRound !== null
                ? `Round ${currentRound} · Your Pod`
                : "Your Pod"
              : currentRound !== null
                ? `Round ${currentRound} · Your Match`
                : "Your Match";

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
        {roundSubtitleText && (
          <span className={s.roundSubtitle}>{roundSubtitleText}</span>
        )}

        {isDemo && (
          <div className={s.demoBar} aria-label="Demo preview controls">
            <span className={s.demoLabel}>Demo</span>
            <span className={s.demoSelectWrap}>
              <SelectMenu
                label="Structure"
                value={demoStructure}
                options={STRUCTURE_OPTIONS}
                onValueChange={(v) => {
                  const next = v as DemoHubStructure;
                  setDemoStructure(next);
                  if (next === "multiplayer_pods" && demoRoundState === "eliminated") {
                    setDemoRoundState("checkin");
                  }
                  setCheckedIn(false);
                  setDropped(false);
                }}
              />
            </span>
            {isSingleElim && (
              <span className={s.demoSelectWrap}>
                <SelectMenu
                  label="Bracket size"
                  value={demoBracketSize}
                  options={BRACKET_SIZE_OPTIONS}
                  onValueChange={setDemoBracketSize}
                />
              </span>
            )}
            <span className={s.demoSelectWrap}>
              <SelectMenu
                label="Round state"
                value={demoRoundState}
                options={
                  isCommanderPods
                    ? ROUND_STATE_OPTIONS.filter((o) => o.value !== "eliminated")
                    : ROUND_STATE_OPTIONS
                }
                onValueChange={(v) => {
                  setDemoRoundState(v as HubRoundState);
                  setCheckedIn(false);
                  setDropped(false);
                }}
              />
            </span>
          </div>
        )}

        {!canLeaveEvent && clockSeconds !== null && (
          <Tooltip
            text={
              roundState === "checkin"
                ? "Time left to check in"
                : "Time left in round"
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
                </div>
              </div>

              <div className={s.heroBody}>
                {dropped ? (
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
                ) : roundState === "eliminated" ? (
                  <>
                    <div className={s.heroMatchup}>
                      <span className={s.seatName}>
                        Eliminated ({selfRecordText || "0–1"})
                      </span>
                      <p className={s.heroHint}>
                        You can follow the rest of the bracket here or return to Tables.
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
                          {isDemo
                            ? isCommanderPods
                              ? "1st Place · 10 pts"
                              : "1st Place · 3–0"
                            : `Finished #${selfStanding?.rank ?? 1}`}
                        </span>
                        <span className={s.seatSub}>
                          {isDemo
                            ? "Payout added to your account"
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
                      {isDemo && currentRound !== null
                        ? `Your Round ${currentRound} match is done`
                        : structure === "single_match"
                          ? "Launching match"
                          : currentRound !== null
                            ? `Waiting for Round ${currentRound} pairings`
                            : "Waiting for pairings"}
                    </span>
                    {isDemo && (
                      <div
                        className={s.progressTrack}
                        role="progressbar"
                        aria-valuenow={3}
                        aria-valuemax={4}
                        aria-label="Matches finished"
                      >
                        <div
                          className={s.progressFill}
                          style={{ width: "75%" }}
                        />
                      </div>
                    )}
                    <p className={s.heroHint}>
                      {isDemo && currentRound !== null && totalRounds !== null
                        ? `Round ${Math.min(currentRound + 1, totalRounds)} begins automatically once the last match finishes.`
                        : structure === "single_match"
                          ? "Connecting all seated players to the table."
                          : "Pairings will appear here automatically once the round starts."}
                    </p>
                  </div>
                ) : roundState === "bye" ? (
                  <div className={s.heroMatchup}>
                    <span className={s.seatName}>
                      {isCommanderPods
                        ? "You have a bye this round (pod points awarded)"
                        : "You have a bye this round (automatic win)"}
                    </span>
                    <p className={s.heroHint}>
                      {currentRound !== null && totalRounds !== null
                        ? `Round ${Math.min(currentRound + 1, totalRounds)} pairings will post automatically once all matches finish.`
                        : "Next round pairings will post automatically once all matches finish."}
                    </p>
                  </div>
                ) : (
                  <>
                    <div className={s.heroMatchup}>
                      {isCommanderPods ? (
                        <div className={s.podSeatGrid}>
                          {[
                            { name: "Aaron", self: true, checked: checkedIn },
                            { name: "Morgan", checked: true },
                            { name: "Riley", checked: true },
                            {
                              name: DEMO_BOT_1_FULL,
                              bot: true,
                              aiTier: "advanced" as const,
                              checked: true,
                            },
                          ].map((p, idx) => (
                            <div
                              key={`${p.name}-${idx}`}
                              className={s.podSeatCard}
                              data-self={p.self ? "true" : undefined}
                            >
                              <TableSeatAvatar
                                accountId={p.self ? (session?.accountId ?? null) : null}
                                isBot={Boolean(p.bot)}
                                aiTier={"aiTier" in p ? p.aiTier : null}
                                diameter={40}
                              />
                              <div className={s.seatMeta}>
                                <span className={s.seatName}>
                                  {p.name}
                                  {p.bot &&
                                    "aiTier" in p &&
                                    isAdvancedBotTier(p.aiTier) && (
                                      <AdvancedBotPip size={11} />
                                    )}
                                </span>
                                <span className={s.seatSub}>
                                  <span
                                    className={s.checkDot}
                                    data-checked={p.checked ? "true" : undefined}
                                    aria-label={p.checked ? "Ready" : "Waiting"}
                                  />
                                  {p.checked ? "Ready" : "Waiting"}
                                </span>
                              </div>
                            </div>
                          ))}
                        </div>
                      ) : (
                        <div className={s.versusRow}>
                          <div className={s.seatItem}>
                            <TableSeatAvatar
                              accountId={session?.accountId ?? null}
                              isBot={false}
                              diameter={50}
                            />
                            <div className={s.seatMeta}>
                              <span className={s.seatName}>Aaron</span>
                              <span className={s.seatSub}>
                                <span
                                  className={s.checkDot}
                                  data-checked={checkedIn ? "true" : undefined}
                                  aria-label={checkedIn ? "Ready" : "Waiting"}
                                />
                                {checkedIn ? "Ready" : "1–0"}
                              </span>
                            </div>
                          </div>
                          <span className={s.vsDivider}>vs</span>
                          <div className={s.seatItem}>
                            <TableSeatAvatar
                              accountId={null}
                              isBot={false}
                              diameter={50}
                            />
                            <div className={s.seatMeta}>
                              <span className={s.seatName}>Morgan</span>
                              <span className={s.seatSub}>
                                <span
                                  className={s.checkDot}
                                  data-checked="true"
                                  aria-label="Ready"
                                />
                                Ready · 1–0
                              </span>
                            </div>
                          </div>
                        </div>
                      )}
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
                      ...(isSingleElim ? {} : { count: pairings.length }),
                    },
                  ]}
                />
              </div>

              {mainTab === "standings" ? (
                standings.length === 0 ? (
                  <div className={s.prizesWrap}>
                    <EmptyState size="compact" title="No standings yet" />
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
                              data-medal={medalForRank(row.rank)}
                            >
                              {row.rank}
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
                                {row.isBot && isAdvancedBotTier(row.aiTier) && (
                                  <AdvancedBotPip size={12} />
                                )}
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
                                ? `${row.matchPoints} pts`
                                : formatRecord(row.wins, row.losses, row.draws)}
                            </span>
                            <span className={s.tiebreakCell}>
                              {Math.round(row.omwPct)}%
                            </span>
                          </div>
                        );
                      })}
                    </div>
                  </>
                )
              ) : isSingleElim ? (
                (() => {
                  const bracketRounds = isDemo
                    ? buildDemoBracketRounds(
                        Number(demoBracketSize) || 8,
                        session?.accountId ?? null,
                      )
                    : buildLiveBracketRounds(
                        liveTable?.targetSeats ?? standings.length,
                        standings,
                        session?.accountId ?? null,
                      );
                  if (bracketRounds.length === 0) {
                    return (
                      <div className={s.prizesWrap}>
                        <EmptyState size="compact" title="Bracket pending" />
                      </div>
                    );
                  }
                  const gridTemplateColumns = bracketRounds
                    .map(() => "212px")
                    .join(" 32px ");
                  return (
                    <div
                      ref={bracketWrapRef}
                      className={s.bracketWrap}
                      data-pannable={canPanBracket ? "true" : undefined}
                      data-dragging={isDraggingBracket ? "true" : undefined}
                      onPointerDown={(event) => {
                        if (event.button !== 0 || !canPanBracket) return;
                        const el = bracketWrapRef.current;
                        if (!el) return;
                        bracketDragRef.current = {
                          pointerId: event.pointerId,
                          startX: event.clientX,
                          startY: event.clientY,
                          scrollLeft: el.scrollLeft,
                          scrollTop: el.scrollTop,
                        };
                        el.setPointerCapture(event.pointerId);
                        setIsDraggingBracket(true);
                      }}
                      onPointerMove={(event) => {
                        const drag = bracketDragRef.current;
                        const el = bracketWrapRef.current;
                        if (!drag || !el || drag.pointerId !== event.pointerId) return;
                        el.scrollLeft = drag.scrollLeft - (event.clientX - drag.startX);
                        el.scrollTop = drag.scrollTop - (event.clientY - drag.startY);
                      }}
                      onPointerUp={(event) => {
                        const drag = bracketDragRef.current;
                        const el = bracketWrapRef.current;
                        if (!drag || drag.pointerId !== event.pointerId) return;
                        bracketDragRef.current = null;
                        if (el?.hasPointerCapture(event.pointerId)) {
                          el.releasePointerCapture(event.pointerId);
                        }
                        setIsDraggingBracket(false);
                      }}
                      onPointerCancel={() => {
                        bracketDragRef.current = null;
                        setIsDraggingBracket(false);
                      }}
                    >
                      <div
                        className={s.bracketGrid}
                        style={{ gridTemplateColumns }}
                      >
                        {bracketRounds.map((round, roundIdx) => {
                          const nextRound = bracketRounds[roundIdx + 1];
                          const matchCount = round.matches.length;
                          const connectorForks = nextRound
                            ? nextRound.matches.length
                            : 0;
                          return (
                            <Fragment key={round.title}>
                              <div className={s.bracketRoundCol}>
                                <span className={s.bracketRoundTitle}>
                                  {round.title}
                                </span>
                                <div className={s.bracketMatchStack}>
                                  {round.matches.map((m) => (
                                    <div
                                      key={m.id}
                                      className={s.bracketMatch}
                                      data-self={m.isSelf ? "true" : undefined}
                                    >
                                      {(["a", "b"] as const).map((side) => {
                                        const slot = m[side];
                                        return (
                                          <div
                                            key={side}
                                            className={s.bracketSlot}
                                            data-winner={
                                              m.winner === side ? "true" : undefined
                                            }
                                            data-self={
                                              slot.isSelf ? "true" : undefined
                                            }
                                          >
                                            <span className={s.bracketSlotPlayer}>
                                              {slot.isTbd ? (
                                                <span
                                                  className={s.bracketTbdDot}
                                                  aria-hidden="true"
                                                />
                                              ) : (
                                                <TableSeatAvatar
                                                  accountId={slot.accountId ?? null}
                                                  isBot={Boolean(slot.isBot)}
                                                  aiTier={slot.aiTier ?? null}
                                                  diameter={24}
                                                />
                                              )}
                                              <span>
                                                {slot.name}
                                                {slot.isBot &&
                                                  isAdvancedBotTier(slot.aiTier) && (
                                                    <AdvancedBotPip size={10} />
                                                  )}
                                              </span>
                                            </span>
                                            <span className={s.bracketScore}>
                                              {slot.score}
                                            </span>
                                          </div>
                                        );
                                      })}
                                    </div>
                                  ))}
                                </div>
                              </div>

                              {nextRound && connectorForks > 0 && (
                                <div
                                  className={s.bracketConnectorCol}
                                  aria-hidden="true"
                                >
                                  <svg
                                    className={s.bracketConnectorSvg}
                                    viewBox="0 0 36 1000"
                                    preserveAspectRatio="none"
                                  >
                                    {Array.from(
                                      { length: connectorForks },
                                      (_, j) => {
                                        const topY =
                                          ((j * 2 + 0.5) / matchCount) * 1000;
                                        const botY =
                                          ((j * 2 + 1.5) / matchCount) * 1000;
                                        const midY =
                                          ((j + 0.5) / connectorForks) * 1000;
                                        const isSelfPath = Boolean(
                                          round.matches[j * 2]?.isSelf ||
                                            round.matches[j * 2 + 1]?.isSelf ||
                                            nextRound.matches[j]?.isSelf,
                                        );
                                        return (
                                          <path
                                            key={j}
                                            d={`M 0 ${topY} H 18 V ${botY} H 0 M 18 ${midY} H 36`}
                                            fill="none"
                                            stroke={
                                              isSelfPath
                                                ? "rgba(242, 222, 176, 0.42)"
                                                : "rgba(255, 255, 255, 0.16)"
                                            }
                                            strokeWidth="1.5"
                                            vectorEffect="non-scaling-stroke"
                                          />
                                        );
                                      },
                                    )}
                                  </svg>
                                </div>
                              )}
                            </Fragment>
                          );
                        })}
                      </div>
                    </div>
                  );
                })()
              ) : pairings.length === 0 ? (
                <div className={s.prizesWrap}>
                  <EmptyState size="compact" title="No pairings yet" />
                </div>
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
                                    {pl.isBot && isAdvancedBotTier(pl.aiTier) && (
                                      <AdvancedBotPip size={11} />
                                    )}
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
                                  {playerA.isBot &&
                                    isAdvancedBotTier(playerA.aiTier) && (
                                      <AdvancedBotPip size={12} />
                                    )}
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
                          <span className={s.vsDivider}>vs</span>
                          <div className={s.pairingPlayerRight}>
                            {playerB && (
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
                                  {playerB.isBot &&
                                    isAdvancedBotTier(playerB.aiTier) && (
                                      <AdvancedBotPip size={12} />
                                    )}
                                </span>
                              </>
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
                  <EmptyState size="compact" title="No coin prizes" />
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
                empty={<EmptyState size="compact" title="No messages yet" />}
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
                {canEditDeckBetweenRounds && (
                  <div className={s.deckTabFooter}>
                    <ActionButton
                      treatment="compact-form"
                      icon={<Pencil />}
                      onClick={() =>
                        void navigate(
                          `/events/${eventId ?? "demo-event"}/deckbuild?betweenRounds=1${isDemo ? "&preview=demo" : ""}`,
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

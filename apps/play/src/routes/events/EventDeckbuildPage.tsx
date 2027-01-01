import { manaGroupOf, primaryTypeOf } from "../../components/builder/card-groups";
import { formatClock } from "./format-clock";
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import {
  useLocation,
  useNavigate,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ActionButton,
  ConfirmationDialog,
  EmptyState,
  QuantityControl,
  Tooltip,
  toast,
} from "@spellwake/ui";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { useAccount } from "../../auth/AccountProvider";
import { usePageTitle } from "../../atoms/page-title";
import { StageEmpty } from "../../components/StageEmpty";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { movePoolCopies, poolKey, type PoolCard } from "./limited-pool";
import { phantomSeatView } from "./phantom";
import { limitedRegistration, parseHubDeckCards, registeredSection } from "./tournament-hub-data";
import { CardSearchPane, type CardSearchItem } from "../../components/CardSearchPane";
import {
  PrintingPicker,
  type PrintingChoice,
} from "../../components/PrintingPicker";
import { eventDetailInterval } from "./lobby-countdown";
import { ownerBearer } from "../../data/account";
import { exportDeckText, type DeckLine } from "../../data/deck-draft";
import { appearanceMetadataFromSelection } from "../../data/spellwake-list-format";
import {
  BuilderInspectorPane,
  BuilderListPane,
  BuilderShell,
  EMPTY_BUILDER_APPEARANCE,
  findNextVisualSelection,
  focusBuilderEntry,
  useBuilderArrowNavigation,
  useBuilderSlashShortcut,
  type BuilderListGroup,
  type BuilderListItem,
  type BuilderPane,
  type BuilderStepperModifiers,
} from "../../components/builder";
import {
  useAccountDefaultSelection,
  useConnectedAppearanceOptions,
} from "../../cosmetics/connected-cosmetics";
import type { DefaultSelection } from "../../cosmetics/cosmetic-sources";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import {
  findBuilderEntryOriginElement,
  toEventCardZoomCard,
  toEventInspectorPreview,
} from "./event-card-inspection";
import { EventMediaZoomOverlay, useOriginZoom } from "./EventMediaZoom";
import type {
  BasicLandSpec,
  EventCard,
  LimitedColor,
} from "./event-types";
import { parseTableSummary } from "./tables-types";
import {
  autoCompleteLimitedDeck,
  suggestBasicsForPool,
  type BasicSymbol,
} from "./limited-mana-suggester";
import * as s from "../builder/builder.css";
import * as surfaces from "./event-surfaces.css";

const BASIC_LANDS: readonly BasicLandSpec[] = [
  { id: "basic-plains", symbol: "W", name: "Plains" },
  { id: "basic-island", symbol: "U", name: "Island" },
  { id: "basic-swamp", symbol: "B", name: "Swamp" },
  { id: "basic-mountain", symbol: "R", name: "Mountain" },
  { id: "basic-forest", symbol: "G", name: "Forest" },
];

type MatchPool = {
  main: PoolCard[];
  side: PoolCard[];
  title: string;
  minimumMain: number;
  fixedSize: boolean;
  pending: boolean;
  clock: ReactNode;
  failure: string | null;
  retryStart: (() => void) | undefined;
  edit: (() => void) | undefined;
  close: () => void;
  submit: (main: readonly PoolCard[]) => void;
};
type LimitedSection = "main" | "sideboard";
type GroupBy = "mana" | "type" | "color";
type SortBy = "mana" | "name";
type ViewMode = "list" | "cards";

const GROUP_OPTIONS: readonly { value: GroupBy; label: string }[] = [
  { value: "mana", label: "Mana value" },
  { value: "type", label: "Type" },
  { value: "color", label: "Color" },
];

const SORT_OPTIONS: readonly { value: SortBy; label: string }[] = [
  { value: "mana", label: "Mana value" },
  { value: "name", label: "Name" },
];

const TYPE_GROUP_ORDER = [
  "Creatures",
  "Planeswalkers",
  "Instants",
  "Sorceries",
  "Artifacts",
  "Enchantments",
  "Lands",
  "Other",
] as const;

const COLOR_GROUP_ORDER = [
  "White",
  "Blue",
  "Black",
  "Red",
  "Green",
  "Multicolor",
  "Colorless",
  "Lands",
] as const;

const COLOR_LABEL: Record<LimitedColor, string> = {
  W: "White",
  U: "Blue",
  B: "Black",
  R: "Red",
  G: "Green",
  M: "Multicolor",
  C: "Colorless",
  L: "Lands",
};

const BASIC_LAND_BY_NAME = new Map<string, BasicLandSpec>(
  BASIC_LANDS.map((land) => [land.name, land]),
);

const MAX_BASIC_COPIES = 30;

const MANA_GROUP_ORDER = [
  "1 or less",
  "2",
  "3",
  "4",
  "5",
  "6+",
  "Lands",
] as const;

type LimitedEntry = {
  poolKey: string;
  id: string;
  section: LimitedSection;
  name: string;
  quantity: number;
  isBasic: boolean;
  basicSymbol?: BasicSymbol;
  cardIds: readonly string[];
  manaValue: number;
  color: LimitedColor;
  typeLine: string;
  cost: readonly string[];
  layout?: string | null;
  faceUrl: string | null;
  backUrl?: string | null;
  artUrl: string | null;
  card?: EventCard;
  printing?: PrintingChoice | null;
};

type LimitedListRow = BuilderListItem & { raw: LimitedEntry };

type BasicSearchRow = CardSearchItem & {
  spec: BasicLandSpec;
  artUrl: string | null;
  printing: PrintingChoice | null;
  registeredCard: EventCard | null;
};

type Selection =
  | { origin: "deck"; entryId: string }
  | { origin: "basic"; symbol: BasicSymbol };

function buildBasicSearchRows(
  printings: Partial<Record<BasicSymbol, PrintingChoice>>,
  defaultFaces: ReadonlyMap<string, string> | undefined,
  registeredBasics: ReadonlyMap<string, EventCard>,
): BasicSearchRow[] {
  return BASIC_LANDS.map((spec) => {
    const printing = printings[spec.symbol] ?? null;
    const registeredCard = registeredBasics.get(spec.name) ?? null;
    const faceUrl =
      printing?.faceUrl ??
      registeredCard?.faceUrl ??
      defaultFaces?.get(spec.name) ??
      null;
    const artUrl = faceUrl
      ? faceUrl.replace(
          /\/(small|normal|large|png|border_crop)\/(front|back)\//,
          "/art_crop/$2/",
        )
      : null;
    return {
      id: spec.id,
      name: spec.name,
      type: `Basic Land — ${spec.name}`,
      artUrl,
      faceUrl,
      cost: [],
      spec,
      printing,
      registeredCard,
    };
  });
}

function groupCardsToEntries(
  cards: readonly EventCard[],
  section: LimitedSection,
): LimitedEntry[] {
  const byName = new Map<string, { sample: EventCard; ids: string[] }>();
  for (const card of cards) {
    const existing = byName.get(poolKey(card));
    if (existing) {
      existing.ids.push(card.id);
    } else {
      byName.set(poolKey(card), { sample: card, ids: [card.id] });
    }
  }
  return Array.from(byName.values(), ({ sample, ids }) => ({
    id: `${section}:${poolKey(sample)}`,
    poolKey: poolKey(sample),
    section,
    name: sample.name,
    quantity: ids.length,
    isBasic: false,
    cardIds: ids,
    manaValue: sample.manaValue,
    color: sample.color,
    typeLine: sample.typeLine,
    cost: sample.cost,
    layout: sample.layout ?? null,
    faceUrl: sample.faceUrl ?? null,
    backUrl: sample.backUrl ?? null,
    artUrl: sample.artUrl ?? null,
    card: sample,
  }));
}

/**
 * Limited Deckbuilding and Bo3 Sideboarding surface built directly on the shared
 * Deck Builder workbench (`BuilderShell`, `BuilderInspectorPane`, `BuilderListPane`,
 * and `CardSearchPane` scoped to basic lands or the registered match pool).
 */
export function EventDeckbuildPage(): ReactElement {
  return <LimitedDeckBuilder />;
}

export function LimitedDeckBuilder({ match }: { match?: MatchPool }): ReactElement {
  const navigate = useNavigate();
  const location = useLocation();
  const params = useParams();
  const eventId = match ? undefined : params.eventId;
  const [searchParams] = useSearchParams();
  const isBetweenRounds = !match && searchParams.get("betweenRounds") === "1";
  const queryClient = useQueryClient();

  const { state: accountState, services } = useAccount();
  const session =
    accountState.status === "ready" &&
    accountState.session.state !== "needs_registration"
      ? accountState.session
      : null;

  const eventDetailQuery = useQuery({
    queryKey: ["event-detail", eventId, session?.accountId ?? "anon"],
    enabled: Boolean(eventId && services && session),
    queryFn: async ({ signal }) => {
      if (!services || !session || !eventId) return null;
      const bearer = await ownerBearer(services, session);
      const res = await services.api.readEventDetail(bearer, eventId, signal);
      if (res.status !== "success") throw new Error("Could not read event.");
      return res.data;
    },
    refetchInterval: ({ state }) => eventDetailInterval(state, state.data?.event),
  });

  const rawLiveEvent = (eventDetailQuery.data?.event ?? null) as Record<
    string,
    unknown
  > | null;
  const phantom = useMemo(() => phantomSeatView(rawLiveEvent?.phantom), [rawLiveEvent]);
  const registration = useMemo(() => isBetweenRounds ? limitedRegistration(rawLiveEvent) : null,
    [isBetweenRounds, rawLiveEvent]);
  const [editing, setEditing] = useState<typeof registration>(null);
  const [isSubmitting, setIsSubmitting] = useState(false);
  const liveTable = useMemo(
    () => (rawLiveEvent ? parseTableSummary(rawLiveEvent) : null),
    [rawLiveEvent],
  );
  const liveEventState =
    typeof rawLiveEvent?.state === "string" ? rawLiveEvent.state : null;
  const liveEventTitle = liveTable?.title.trim() || null;
  usePageTitle(
    match
      ? match.title
      : liveEventTitle
        ? `${liveEventTitle} · Deckbuild`
        : null,
  );
  const isCommanderCube =
    searchParams.get("commander") === "1" ||
    Boolean(liveTable?.isCommanderCube) ||
    Boolean(liveTable?.tableProfileKey?.toLowerCase().includes("commander"));
  const playMode: "open" | "collection" =
    liveTable?.playMode === "open"
      ? "open"
      : liveTable?.playMode === "collection"
        ? "collection"
        : searchParams.get("play") === "collection"
          ? "collection"
          : "open";
  const tablesPath =
    playMode === "open" ? "/open-play/tables" : "/collection/tables";

  const draftedHandoff = match ? { draftedMain: match.main, draftedSide: match.side } : location.state as {
    draftedMain?: EventCard[];
    draftedSide?: EventCard[];
  } | null;
  const hasDraftedHandoff = Boolean(
    !isBetweenRounds && draftedHandoff &&
      ((draftedHandoff.draftedMain?.length ?? 0) > 0 ||
        (draftedHandoff.draftedSide?.length ?? 0) > 0),
  );

  const [secondsLeft, setSecondsLeft] = useState<number | null>(null);
  const [mainboard, setMainboard] = useState<EventCard[]>(() =>
    hasDraftedHandoff ? [...(draftedHandoff?.draftedMain ?? [])] : [],
  );
  const [sideboard, setSideboard] = useState<EventCard[]>(() =>
    hasDraftedHandoff ? [...(draftedHandoff?.draftedSide ?? [])] : [],
  );
  const [basics, setBasics] = useState<Record<BasicSymbol, number>>(() => {
    if (hasDraftedHandoff && !match) {
      const initialMain = draftedHandoff?.draftedMain ?? [];
      return suggestBasicsForPool(initialMain, isCommanderCube ? 60 : 40).basics;
    }
    return { W: 0, U: 0, B: 0, R: 0, G: 0 };
  });
  const [sideBasics, setSideBasics] = useState<Record<BasicSymbol, number>>({
    W: 0,
    U: 0,
    B: 0,
    R: 0,
    G: 0,
  });
  const [basicPrintings, setBasicPrintings] = useState<
    Partial<Record<BasicSymbol, PrintingChoice>>
  >({});
  const [registeredBasics, setRegisteredBasics] = useState<
    ReadonlyMap<string, EventCard>
  >(new Map());
  const [initialBetweenRoundsKey, setInitialBetweenRoundsKey] = useState<string | null>(null);

  const deckSnapshotKey = (
    main: readonly PoolCard[],
    mainBasics: Record<BasicSymbol, number>,
    sbBasics: Record<BasicSymbol, number>,
  ): string =>
    JSON.stringify([
      main.map((c) => c.id).sort(),
      BASIC_LANDS.map((l) => mainBasics[l.symbol]),
      BASIC_LANDS.map((l) => sbBasics[l.symbol]),
    ]);

  // Restore the authoritative pool on refresh or if navigation raced the last pick.
  const loadedPool = useRef<string | null>(null);
  useEffect(() => {
    if (!isBetweenRounds || !eventId || !eventDetailQuery.data || isSubmitting) return;
    if (!registration?.editMinimum || (editing && (editing.round !== registration.round ||
        editing.revisionId !== registration.revisionId))) {
      toast("Deck editing closed. Returning to the tournament.");
      void navigate(`/events/${eventId}/hub`, {
        replace: true,
        state: { bypassUnsavedGuard: true },
      });
      return;
    }
    // Polls must never replace the player's in-progress edits.
    if (editing) return;
    const cards = parseHubDeckCards(eventDetailQuery.data.myDeck);
    const main = registeredSection(cards.main);
    const side = registeredSection(cards.sideboard);
    const basicMeta = new Map<string, EventCard>();
    for (const card of [...cards.sideboard, ...cards.main]) {
      if (BASIC_LAND_BY_NAME.has(card.name)) basicMeta.set(card.name, card);
    }
    setRegisteredBasics(basicMeta);
    setMainboard(main.pool);
    setSideboard(side.pool);
    setBasics(main.basics);
    setSideBasics(side.basics);
    setInitialBetweenRoundsKey(deckSnapshotKey(main.pool, main.basics, side.basics));
    setEditing(registration);
  }, [editing, eventDetailQuery.data, eventId, isBetweenRounds, isSubmitting, navigate, registration]);
  useEffect(() => {
    if (isBetweenRounds || !phantom || !eventId || loadedPool.current === eventId || liveEventState !== "deckbuilding") return;
    loadedPool.current = eventId;
    const sideIds = new Set(draftedHandoff?.draftedSide?.map((c) => c.id));
    setMainboard(phantom.pool.filter((c) => !sideIds.has(c.id)));
    setSideboard(phantom.pool.filter((c) => sideIds.has(c.id)));
    setBasics({ W: 0, U: 0, B: 0, R: 0, G: 0 });
  }, [phantom, eventId, liveEventState, draftedHandoff, isBetweenRounds]);

  const basicDefIdsQuery = useQuery({
    queryKey: ["limited-basic-land-defs", session?.accountId],
    enabled: Boolean(!match && !isBetweenRounds && session && services),
    staleTime: 30 * 60_000,
    queryFn: async ({
      signal,
    }): Promise<{
      defs: Partial<Record<BasicSymbol, string>>;
      faces: Map<string, string>;
    }> => {
      if (!session || !services) return { defs: {}, faces: new Map() };
      const bearer = await ownerBearer(services, session);
      const defs: Partial<Record<BasicSymbol, string>> = {};
      const faces = new Map<string, string>();
      await Promise.all(
        BASIC_LANDS.map(async (land) => {
          const res = await services.api.searchCardsRich(
            bearer,
            { query: land.name, limit: 8, uniqueCards: true },
            signal,
          );
          if (res.status !== "success") return;
          const exact = res.data.items.find(
            (item) => item.name.toLowerCase() === land.name.toLowerCase(),
          );
          if (exact) {
            defs[land.symbol] = exact.definitionId;
            if (exact.imageUrl) faces.set(land.name, exact.imageUrl);
          }
        }),
      );
      return { defs, faces };
    },
  });
  const basicDefIds = basicDefIdsQuery.data?.defs ?? {};
  const defaultBasicFaces = basicDefIdsQuery.data?.faces;

  const [section, setSection] = useState<LimitedSection>("main");
  const [view, setView] = useState<ViewMode>("list");
  const [groupBy, setGroupBy] = useState<GroupBy>("mana");
  const [sortBy, setSortBy] = useState<SortBy>("name");
  const [collapsed, setCollapsed] = useState<string[]>([]);
  const [pane, setPane] = useState<BuilderPane>("deck");
  const [basicQuery, setBasicQuery] = useState("");
  const [quantityDraft, setQuantityDraft] = useState<string | null>(null);
  const [quantityError, setQuantityError] = useState<string | null>(null);
  const [isShellModalOpen, setIsShellModalOpen] = useState(false);
  const [isDropping, setIsDropping] = useState(false);
  const [confirmDrop, setConfirmDrop] = useState(false);

  useToastFeedback(
    quantityError
      ? [{ id: "deck-quantity", tone: "error", text: quantityError }]
      : [],
  );
  useToastFeedback(
    match?.failure
      ? [
          {
            id: `sideboard-failure-${match.failure}`,
            tone: "error",
            text: match.failure,
          },
        ]
      : [],
  );
  const autoSubmittedRef = useRef(false);

  const handleDropFromEvent = async (): Promise<void> => {
    if (!services || !session || !eventId || isDropping) return;
    setIsDropping(true);
    try {
      const bearer = await ownerBearer(services, session);
      const res = await services.api.dropFromEvent(bearer, eventId);
      if (res.status === "success") {
        toast("Dropped from event");
        void navigate(tablesPath, { replace: true });
      } else {
        toast.error("Couldn’t drop from this event.");
      }
    } finally {
      setIsDropping(false);
    }
  };
  const accountDefaults = useAccountDefaultSelection();
  const [appearanceOverride, setAppearanceOverride] =
    useState<DefaultSelection | null>(null);
  const appearance =
    appearanceOverride ?? accountDefaults.defaults ?? EMPTY_BUILDER_APPEARANCE;
  const appearanceOptions = useConnectedAppearanceOptions();

  const deckScrollRef = useRef<HTMLDivElement>(null);
  const searchWrapRef = useRef<HTMLDivElement>(null);
  const searchListRef = useRef<HTMLDivElement>(null);

  useScrollTopOnChange(deckScrollRef, `${section}|${groupBy}|${sortBy}`);

  useEffect(() => {
    if (secondsLeft === null) return;
    const timer = window.setInterval(() => {
      setSecondsLeft((prev) => (prev !== null && prev > 0 ? prev - 1 : prev));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [secondsLeft === null]);

  const allBasicSearchRows = useMemo(
    () => buildBasicSearchRows(basicPrintings, defaultBasicFaces, registeredBasics),
    [basicPrintings, defaultBasicFaces, registeredBasics],
  );
  const filteredBasicRows = useMemo(() => {
    const q = basicQuery.trim().toLowerCase();
    if (!q) return allBasicSearchRows;
    return allBasicSearchRows.filter(
      (row) =>
        row.name.toLowerCase().includes(q) ||
        row.spec.symbol.toLowerCase() === q,
    );
  }, [allBasicSearchRows, basicQuery]);

  const mainEntries = useMemo<LimitedEntry[]>(() => {
    const drafted = groupCardsToEntries(mainboard, "main");
    const basicEntries: LimitedEntry[] = allBasicSearchRows.filter(
      ({ spec }) => basics[spec.symbol] > 0,
    ).map(({ spec: land, faceUrl, artUrl, printing, registeredCard }) => {
      return {
        id: `main:basic:${land.symbol}`,
        section: "main",
        name: land.name,
        quantity: basics[land.symbol],
        isBasic: true,
        poolKey: land.name,
        basicSymbol: land.symbol,
        cardIds: [],
        manaValue: 0,
        color: "L",
        typeLine: `Basic Land — ${land.name}`,
        cost: [],
        layout: printing?.layout ?? registeredCard?.layout ?? null,
        faceUrl,
        backUrl: printing?.backUrl ?? registeredCard?.backUrl ?? null,
        artUrl,
        ...(registeredCard && !printing ? { card: registeredCard } : {}),
        printing,
      };
    });
    return [...drafted, ...basicEntries];
  }, [mainboard, basics, allBasicSearchRows]);

  const sideEntries = useMemo<LimitedEntry[]>(() => {
    const drafted = groupCardsToEntries(sideboard, "sideboard");
    const basicEntries: LimitedEntry[] = allBasicSearchRows.filter(
      ({ spec }) => sideBasics[spec.symbol] > 0,
    ).map(({ spec: land, faceUrl, artUrl, printing, registeredCard }) => {
      return {
        id: `sideboard:basic:${land.symbol}`,
        section: "sideboard",
        name: land.name,
        quantity: sideBasics[land.symbol],
        isBasic: true,
        poolKey: land.name,
        basicSymbol: land.symbol,
        cardIds: [],
        manaValue: 0,
        color: "L",
        typeLine: `Basic Land — ${land.name}`,
        cost: [],
        layout: printing?.layout ?? registeredCard?.layout ?? null,
        faceUrl,
        backUrl: printing?.backUrl ?? registeredCard?.backUrl ?? null,
        artUrl,
        ...(registeredCard && !printing ? { card: registeredCard } : {}),
        printing,
      };
    });
    return [...drafted, ...basicEntries];
  }, [sideboard, sideBasics, allBasicSearchRows]);

  const allEntries = useMemo(
    () => [...mainEntries, ...sideEntries],
    [mainEntries, sideEntries],
  );

  const [selection, setSelection] = useState<Selection | null>(() => {
    const first = hasDraftedHandoff ? draftedHandoff?.draftedMain?.[0] : undefined;
    return first ? { origin: "deck", entryId: `main:${poolKey(first)}` } : null;
  });

  const locked = !!(match?.pending || match?.retryStart || isSubmitting || (isBetweenRounds && !editing));
  const activeEntries = section === "main" ? mainEntries : sideEntries;

  const groupedEntries = useMemo<readonly BuilderListGroup<LimitedListRow>[]>(() => {
    const buckets = new Map<string, LimitedEntry[]>();
    for (const entry of activeEntries) {
      const label =
        groupBy === "mana"
          ? manaGroupOf(entry)
          : groupBy === "type"
            ? primaryTypeOf(entry.typeLine)
            : COLOR_LABEL[entry.color];
      const bucket = buckets.get(label);
      if (bucket) bucket.push(entry);
      else buckets.set(label, [entry]);
    }

    const order: readonly string[] =
      groupBy === "mana"
        ? MANA_GROUP_ORDER
        : groupBy === "type"
          ? TYPE_GROUP_ORDER
          : COLOR_GROUP_ORDER;

    const sortedLabels = Array.from(buckets.keys()).sort((a, b) => {
      const ia = order.indexOf(a);
      const ib = order.indexOf(b);
      if (ia !== -1 && ib !== -1) return ia - ib;
      if (ia !== -1) return -1;
      if (ib !== -1) return 1;
      return a.localeCompare(b);
    });

    const mainCountByKey = new Map<string, number>();
    for (const entry of mainEntries) {
      if (!entry.isBasic) mainCountByKey.set(entry.poolKey, entry.quantity);
    }
    const sideCountByKey = new Map<string, number>();
    for (const entry of sideEntries) {
      sideCountByKey.set(entry.poolKey, entry.quantity);
    }

    return sortedLabels.map((label) => {
      const list = [...(buckets.get(label) ?? [])].sort((a, b) => {
        if (sortBy === "mana") {
          return a.manaValue - b.manaValue || a.name.localeCompare(b.name);
        }
        return a.name.localeCompare(b.name);
      });
      const groupCount = list.reduce((sum, item) => sum + item.quantity, 0);
      return {
        label,
        count: groupCount,
        entries: list.map((entry): LimitedListRow => {
          const oppositeCount = entry.isBasic
            ? 0
            : entry.section === "main"
              ? (sideCountByKey.get(entry.poolKey) ?? 0)
              : (mainCountByKey.get(entry.poolKey) ?? 0);
          return {
            id: entry.id,
            name: entry.name,
            ...(entry.card?.flavorName
              ? { flavorName: entry.card.flavorName }
              : entry.printing?.flavorName
                ? { flavorName: entry.printing.flavorName }
                : {}),
            quantity: String(entry.quantity),
            removeOnDecrease: entry.quantity <= 1,
            canIncrease: entry.isBasic
              ? entry.quantity < MAX_BASIC_COPIES
              : oppositeCount > 0,
            hideStepper: locked,
            artUrl: entry.artUrl,
            faceUrl: entry.faceUrl,
            backUrl: entry.backUrl ?? entry.card?.backUrl ?? entry.printing?.backUrl ?? null,
            finish: entry.printing?.finish ?? entry.card?.finish ?? null,
            setCode: entry.printing?.setCode ?? entry.card?.setCode ?? null,
            collectorNumber:
              entry.printing?.collectorNumber ?? entry.card?.collectorNumber ?? null,
            layout: entry.layout ?? entry.printing?.layout ?? entry.card?.layout ?? null,
            promoTypes: entry.printing?.promoTypes ?? entry.card?.promoTypes ?? null,
            serialNumber: entry.card?.serialNumber ?? null,
            borderColor:
              entry.printing?.borderColor ?? entry.card?.borderColor ?? null,
            squareCorners:
              entry.printing?.squareCorners === true ||
              entry.card?.squareCorners === true,
            subLabel: entry.typeLine,
            cost: entry.cost,
            manaValue: entry.manaValue,
            ariaLabel: `Inspect ${entry.name}, ${entry.quantity} in ${entry.section === "main" ? "Main" : "Sideboard"}`,
            raw: entry,
          };
        }),
      };
    });
  }, [activeEntries, groupBy, sortBy, mainEntries, sideEntries, locked]);

  const selectedEntry = useMemo(() => {
    if (selection?.origin !== "deck") return null;
    return allEntries.find((entry) => entry.id === selection.entryId) ?? null;
  }, [selection, allEntries]);

  const selectedBasicRow = useMemo(() => {
    if (selection?.origin !== "basic") return null;
    return (
      allBasicSearchRows.find((row) => row.spec.symbol === selection.symbol) ??
      null
    );
  }, [selection, allBasicSearchRows]);

  const totalBasics =
    basics.W + basics.U + basics.B + basics.R + basics.G;
  const totalSideBasics =
    sideBasics.W + sideBasics.U + sideBasics.B + sideBasics.R + sideBasics.G;
  const totalSideboard = sideboard.length + totalSideBasics;
  const totalMainboard = mainboard.length + totalBasics;
  const nonbasicLandCount = useMemo(
    () =>
      mainboard.filter((c) => c.typeLine.toLowerCase().includes("land")).length,
    [mainboard],
  );
  const spellCount = mainboard.length - nonbasicLandCount;
  const totalLands = nonbasicLandCount + totalBasics;
  const minDeckSize = match?.minimumMain ?? editing?.editMinimum ?? (isCommanderCube ? 60 : 40);
  const isLegalCount = match?.fixedSize
    ? totalMainboard === minDeckSize
    : totalMainboard >= minDeckSize;


  const selectAfterRemoving = (removedId: string, focusRow = false): void => {
    const next = findNextVisualSelection(groupedEntries, removedId);
    if (!next) {
      setSelection(null);
      return;
    }
    setCollapsed((prev) => prev.filter((item) => item !== next.groupLabel));
    setSelection({ origin: "deck", entryId: next.entryId });
    if (focusRow) focusBuilderEntry(deckScrollRef, next.entryId);
  };

  const adjustBasic = (
    symbol: BasicSymbol,
    delta: number,
    focusRow = false,
    targetSection: LimitedSection = "main",
  ): void => {
    setQuantityDraft(null);
    setQuantityError(null);
    const map = targetSection === "main" ? basics : sideBasics;
    const setter = targetSection === "main" ? setBasics : setSideBasics;
    const entryId = `${targetSection}:basic:${symbol}`;
    const current = map[symbol];
    const next = Math.max(0, Math.min(MAX_BASIC_COPIES, current + delta));
    setter((prev) => ({ ...prev, [symbol]: next }));
    if (next === 0 && selection?.origin === "deck" && selection.entryId === entryId) {
      selectAfterRemoving(entryId, focusRow);
    } else if (next > 0 && current === 0) {
      setSection(targetSection);
      setSelection({ origin: "deck", entryId });
    }
  };

  const commitBasicQuantity = (
    symbol: BasicSymbol,
    targetSection: LimitedSection = "main",
  ): void => {
    const map = targetSection === "main" ? basics : sideBasics;
    const setter = targetSection === "main" ? setBasics : setSideBasics;
    const entryId = `${targetSection}:basic:${symbol}`;
    const raw = (quantityDraft ?? String(map[symbol])).trim();
    const parsed = Number.parseInt(raw, 10);
    if (!/^\d+$/.test(raw) || Number.isNaN(parsed) || parsed < 0 || parsed > MAX_BASIC_COPIES) {
      setQuantityError(`Enter a number from 0 to ${MAX_BASIC_COPIES}.`);
      return;
    }
    setQuantityDraft(null);
    setQuantityError(null);
    setter((prev) => ({ ...prev, [symbol]: parsed }));
    if (parsed === 0) {
      selectAfterRemoving(entryId);
    }
  };

  const moveDraftedCopies = (
    key: string,
    from: LimitedSection,
    count: number | "all",
    focusRow = false,
  ): void => {
    if (locked) return;
    const { moved, remaining, exhausted } = movePoolCopies(
      from === "main" ? mainboard : sideboard, key, count,
    );
    if (!moved.length) return;

    if (from === "main") {
      setMainboard(remaining);
      setSideboard((prev) => [...moved, ...prev]);
    } else {
      setSideboard(remaining);
      setMainboard((prev) => [...moved, ...prev]);
    }

    if (exhausted) {
      const removedEntryId = `${from}:${key}`;
      if (selection?.origin === "deck" && selection.entryId === removedEntryId) {
        selectAfterRemoving(removedEntryId, focusRow);
      }
    }
  };

  const commitDraftedQuantity = (entry: LimitedEntry): void => {
    const oppositeSection: LimitedSection =
      entry.section === "main" ? "sideboard" : "main";
    const oppositeCount = (
      oppositeSection === "main" ? mainboard : sideboard
    ).filter((c) => poolKey(c) === entry.poolKey).length;
    const totalOwned = entry.quantity + oppositeCount;

    const raw = (quantityDraft ?? String(entry.quantity)).trim();
    const parsed = Number.parseInt(raw, 10);
    if (!/^\d+$/.test(raw) || Number.isNaN(parsed) || parsed < 0 || parsed > totalOwned) {
      setQuantityError(`Enter a number from 0 to ${totalOwned}.`);
      return;
    }
    setQuantityDraft(null);
    setQuantityError(null);
    const delta = parsed - entry.quantity;
    if (delta < 0) {
      moveDraftedCopies(entry.poolKey, entry.section, -delta);
    } else if (delta > 0) {
      moveDraftedCopies(entry.poolKey, oppositeSection, delta);
    }
  };

  const handleAutoFillBasics = (): void => {
    const suggestion = suggestBasicsForPool(mainboard, minDeckSize);
    setBasics(suggestion.basics);
    if (suggestion.totalBasics === 0) {
      toast("Add spells to Main before suggesting basic lands");
      return;
    }
    if (suggestion.spellDelta > 0) {
      toast.success(
        `Suggested ${suggestion.totalBasics} basic lands (cut ${suggestion.spellDelta} spell${suggestion.spellDelta === 1 ? "" : "s"} for ${minDeckSize})`,
      );
    } else if (suggestion.spellDelta < 0) {
      const need = -suggestion.spellDelta;
      toast.success(
        `Suggested ${suggestion.totalBasics} basic lands (add ${need} spell${need === 1 ? "" : "s"} for ${minDeckSize})`,
      );
    } else {
      toast.success(
        `Suggested ${suggestion.totalBasics} basic lands for ${minDeckSize}-card deck`,
      );
    }
  };

  const handleSubmit = async (): Promise<boolean> => {
    if (!isLegalCount) {
      toast.error(
        `Add at least ${minDeckSize - totalMainboard} more card(s) to reach ${minDeckSize}.`,
      );
      return false;
    }
    if (match) {
      if (match.pending) return false;
      if (match.retryStart) match.retryStart();
      else match.submit(mainboard);
      return true;
    }
    setIsSubmitting(true);
    try {
      if (!eventId) {
        toast.error("No active event.");
        return false;
      }
      if (isBetweenRounds) {
        if (!services || !session || !editing?.editMinimum || isSubmitting) return false;
        const counts = (values: Record<BasicSymbol, number>) =>
          Object.fromEntries(BASIC_LANDS.map((land) => [land.name, values[land.symbol]]));
        try {
          const bearer = await ownerBearer(services, session);
          const result = await services.api.submitTournamentDeck(bearer, eventId, {
            revisionId: editing.revisionId,
            round: editing.round,
            main: mainboard.map((card) => card.id.split(":")[0]!),
            basics: counts(basics),
            sideBasics: counts(sideBasics),
          });
          if (result.status !== "success") {
            toast.error("Deck not saved. Check your cards and round status.");
            void eventDetailQuery.refetch();
            return false;
          }
        } catch {
          toast.error("Could not confirm the save. Try again.");
          return false;
        }
        toast.success("Deck saved");
        void queryClient.invalidateQueries({ queryKey: ["event-detail", eventId] });
        void navigate(`/events/${eventId}/hub`, {
          replace: true,
          state: { bypassUnsavedGuard: true },
        });
        return true;
      }
      if (phantom) {
        if (!services || !session || isSubmitting) return false;
        try {
          const bearer = await ownerBearer(services, session);
          const result = await services.api.submitPhantomAction(
            bearer, eventId, {
              itemIds: mainboard.map((c) => c.id.split("/")[0]!),
              basics: Object.fromEntries(BASIC_LANDS.map((land) => [land.name, basics[land.symbol]])),
            },
          );
          if (result.status !== "success") {
            toast.error("Check your deck and available cards.");
            return false;
          }
        } catch {
          toast.error("Could not confirm your deck.");
          return false;
        }
      } else if (services && session) {
        toast.error("Reconnecting to the event table — try submitting again.");
        void eventDetailQuery.refetch();
        return false;
      }
      toast.success("Deck submitted");
      void navigate(`/events/${eventId}/hub`);
      return true;
    } finally {
      setIsSubmitting(false);
    }
  };

  const handleEntryStep = (
    entry: LimitedEntry,
    direction: "left" | "right",
    modifiers: BuilderStepperModifiers,
    focusRow: boolean,
  ): void => {
    if (entry.isBasic && entry.basicSymbol) {
      adjustBasic(
        entry.basicSymbol,
        direction === "right" ? 1 : -1,
        focusRow,
        entry.section,
      );
      return;
    }
    const moveCount: number | "all" =
      modifiers.shift || modifiers.ctrlOrMeta ? "all" : 1;
    if (direction === "left") {
      moveDraftedCopies(entry.poolKey, entry.section, moveCount, focusRow);
    } else {
      const oppositeSection: LimitedSection =
        entry.section === "main" ? "sideboard" : "main";
      moveDraftedCopies(entry.poolKey, oppositeSection, moveCount, focusRow);
    }
  };

  const zoom = useOriginZoom({
    resetKey: `${section}|${match ? "match" : eventId ?? "local"}`,
  });
  const { openCard: openZoomCard, isOpen: isZoomOpen } = zoom;

  const entryById = useMemo(
    () => new Map(allEntries.map((entry) => [entry.id, entry])),
    [allEntries],
  );

  const zoomCardForEntry = (entry: LimitedEntry) =>
    entry.card
      ? toEventCardZoomCard(entry.card)
      : toEventCardZoomCard({
          name: entry.name,
          faceUrl: entry.faceUrl,
          backUrl: entry.printing?.backUrl ?? entry.backUrl ?? null,
          finish: entry.printing?.finish ?? null,
          setCode: entry.printing?.setCode ?? null,
          collectorNumber: entry.printing?.collectorNumber ?? null,
          layout: entry.printing?.layout ?? entry.layout ?? null,
          typeLine: entry.typeLine,
          promoTypes: entry.printing?.promoTypes ?? null,
        });

  const zoomCardForBasicRow = (row: BasicSearchRow) =>
    row.registeredCard && !row.printing
      ? toEventCardZoomCard(row.registeredCard)
      : toEventCardZoomCard({
          name: row.name,
          faceUrl: row.faceUrl,
          backUrl: row.printing?.backUrl ?? null,
          finish: row.printing?.finish ?? null,
          setCode: row.printing?.setCode ?? null,
          collectorNumber: row.printing?.collectorNumber ?? null,
          layout: row.printing?.layout ?? null,
          typeLine: row.type,
          promoTypes: row.printing?.promoTypes ?? null,
        });

  // Right-click any deck/sideboard entry to inspect directly from its rendered card/row origin.
  useEffect(() => {
    const container = deckScrollRef.current;
    if (!container) return;
    const onContextMenu = (event: MouseEvent): void => {
      const target = event.target as HTMLElement | null;
      const entryEl = target?.closest<HTMLElement>("[data-entry-id]");
      const entryId = entryEl?.dataset.entryId;
      if (!entryEl || !entryId) return;
      const entry = entryById.get(entryId);
      if (!entry) return;
      event.preventDefault();
      setQuantityDraft(null);
      setQuantityError(null);
      setSelection({ origin: "deck", entryId: entry.id });
      openZoomCard(zoomCardForEntry(entry), entryEl, {
        sourceKey: `deck:${entry.id}`,
      });
    };
    container.addEventListener("contextmenu", onContextMenu);
    return () => container.removeEventListener("contextmenu", onContextMenu);
  }, [entryById, openZoomCard]);

  const oppositeSearchEntries = useMemo(
    () =>
      (section === "main" ? sideEntries : mainEntries).filter((entry) =>
        entry.name.toLowerCase().includes(basicQuery.trim().toLowerCase()),
      ),
    [basicQuery, mainEntries, section, sideEntries],
  );

  // Right-click any sideboard/opposite-section or basic-land search row to inspect from its actual DOM origin.
  useEffect(() => {
    const container = searchListRef.current;
    if (!container) return;
    const onContextMenu = (event: MouseEvent): void => {
      const target = event.target as HTMLElement | null;
      const rowEl = target?.closest<HTMLElement>("[data-search-idx]");
      const rawIdx = rowEl?.dataset.searchIdx;
      if (!rowEl || rawIdx === undefined) return;
      const idx = Number.parseInt(rawIdx, 10);
      if (!Number.isInteger(idx) || idx < 0) return;
      if (match) {
        const entry = oppositeSearchEntries[idx];
        if (!entry) return;
        event.preventDefault();
        setQuantityDraft(null);
        setQuantityError(null);
        setSelection({ origin: "deck", entryId: entry.id });
        openZoomCard(zoomCardForEntry(entry), rowEl, {
          sourceKey: `sideboard-search:${entry.id}`,
        });
      } else {
        const row = filteredBasicRows[idx];
        if (!row) return;
        event.preventDefault();
        setQuantityDraft(null);
        setQuantityError(null);
        setSelection({ origin: "basic", symbol: row.spec.symbol });
        openZoomCard(zoomCardForBasicRow(row), rowEl, {
          sourceKey: `basic:${row.id}`,
        });
      }
    };
    container.addEventListener("contextmenu", onContextMenu);
    return () => container.removeEventListener("contextmenu", onContextMenu);
  }, [filteredBasicRows, match, openZoomCard, oppositeSearchEntries]);

  // Keyboard `I` inspects the selected deck/sideboard card directly from its real DOM origin.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.ctrlKey || event.metaKey || event.altKey || event.repeat) return;
      if (event.key.toLowerCase() !== "i") return;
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
      if (
        isShellModalOpen ||
        confirmDrop ||
        isZoomOpen ||
        document.querySelector('[role="dialog"], [role="alertdialog"], dialog[open]')
      ) {
        return;
      }
      if (selectedEntry) {
        const deckEl = findBuilderEntryOriginElement(
          deckScrollRef.current,
          selectedEntry.id,
        );
        const oppIdx = match
          ? oppositeSearchEntries.findIndex((e) => e.id === selectedEntry.id)
          : -1;
        const sourceEl =
          deckEl ??
          (oppIdx >= 0
            ? (searchListRef.current?.querySelector<HTMLElement>(
                `[data-search-idx="${oppIdx}"]`,
              ) ?? null)
            : null);
        event.preventDefault();
        openZoomCard(zoomCardForEntry(selectedEntry), sourceEl, {
          sourceKey: `deck:${selectedEntry.id}`,
        });
      } else if (selectedBasicRow) {
        const basicIdx = filteredBasicRows.findIndex(
          (row) => row.spec.symbol === selectedBasicRow.spec.symbol,
        );
        const sourceEl =
          basicIdx >= 0
            ? (searchListRef.current?.querySelector<HTMLElement>(
                `[data-search-idx="${basicIdx}"]`,
              ) ?? null)
            : null;
        event.preventDefault();
        openZoomCard(zoomCardForBasicRow(selectedBasicRow), sourceEl, {
          sourceKey: `basic:${selectedBasicRow.id}`,
        });
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    confirmDrop,
    filteredBasicRows,
    isShellModalOpen,
    isZoomOpen,
    match,
    openZoomCard,
    oppositeSearchEntries,
    selectedBasicRow,
    selectedEntry,
  ]);

  useBuilderArrowNavigation<LimitedListRow>({
    disabled: isShellModalOpen || isZoomOpen,
    view,
    groups: groupedEntries,
    selectedEntryId: selection?.origin === "deck" ? selection.entryId : null,
    deckScrollRef,
    searchWrapRef,
    searchListRef,
    onExpandGroup: (label) =>
      setCollapsed((prev) => prev.filter((item) => item !== label)),
    onSelectEntry: (entryId) => {
      setQuantityDraft(null);
      setQuantityError(null);
      setSelection({ origin: "deck", entryId });
    },
    onHorizontalAction: (entry, direction, modifiers) =>
      handleEntryStep(entry.raw, direction, modifiers, true),
  });

  useBuilderSlashShortcut({
    searchWrapRef,
    onFocusSearch: () => setPane("search"),
  });

  const inspectorPreview = selectedEntry
    ? selectedEntry.card
      ? toEventInspectorPreview(selectedEntry.card)
      : toEventInspectorPreview({
          name: selectedEntry.name,
          faceUrl: selectedEntry.faceUrl,
          backUrl: selectedEntry.printing?.backUrl ?? selectedEntry.backUrl ?? null,
          finish: selectedEntry.printing?.finish ?? null,
          setCode: selectedEntry.printing?.setCode ?? null,
          collectorNumber: selectedEntry.printing?.collectorNumber ?? null,
          layout: selectedEntry.printing?.layout ?? selectedEntry.layout ?? null,
          typeLine: selectedEntry.typeLine,
          promoTypes: selectedEntry.printing?.promoTypes ?? null,
        })
    : selectedBasicRow
      ? selectedBasicRow.registeredCard && !selectedBasicRow.printing
        ? toEventInspectorPreview(selectedBasicRow.registeredCard)
        : toEventInspectorPreview({
            name: selectedBasicRow.name,
            faceUrl: selectedBasicRow.faceUrl,
            backUrl: selectedBasicRow.printing?.backUrl ?? null,
            finish: selectedBasicRow.printing?.finish ?? null,
            setCode: selectedBasicRow.printing?.setCode ?? null,
            collectorNumber: selectedBasicRow.printing?.collectorNumber ?? null,
            layout: selectedBasicRow.printing?.layout ?? null,
            typeLine: selectedBasicRow.type,
            promoTypes: selectedBasicRow.printing?.promoTypes ?? null,
          })
      : null;

  const inspectorBackdropUrl =
    selectedEntry?.artUrl ?? selectedBasicRow?.artUrl ?? null;

  const getExportText = (): string => {
    const lines: DeckLine[] = [
      ...mainEntries.map(
        (entry): DeckLine => ({
          id: entry.id,
          section: "main",
          name: entry.name,
          quantity: String(entry.quantity),
        }),
      ),
      ...sideEntries.map(
        (entry): DeckLine => ({
          id: entry.id,
          section: "sideboard",
          name: entry.name,
          quantity: String(entry.quantity),
        }),
      ),
    ];
    return exportDeckText(
      lines,
      (line) => {
        const spec = BASIC_LAND_BY_NAME.get(line.name);
        if (!spec) return null;
        const chosen = basicPrintings[spec.symbol];
        if (chosen?.setCode && chosen.collectorNumber) {
          return { set: chosen.setCode.toUpperCase(), number: chosen.collectorNumber };
        }
        return null;
      },
      {
        name: pageTitle,
        format: isCommanderCube ? "Commander Limited" : "Limited",
        appearance: appearanceMetadataFromSelection(appearance),
      },
    );
  };

  useEffect(() => {
    if (secondsLeft === null || secondsLeft > 0 || autoSubmittedRef.current) return;
    autoSubmittedRef.current = true;
    const completed = autoCompleteLimitedDeck(
      mainboard,
      sideboard,
      basics,
      minDeckSize,
    );
    if (completed.addedCount > 0) {
      setMainboard(completed.mainboard);
      setSideboard(completed.sideboard);
      setBasics(completed.basics);
      toast(
        `Time expired. Added ${completed.addedCount} card${completed.addedCount === 1 ? "" : "s"} to reach ${minDeckSize} and submitted.`,
      );
    } else {
      toast("Time expired. Deck auto-submitted.");
    }
    if (eventId) {
      void navigate(`/events/${eventId}/hub`);
    }
  }, [
    secondsLeft,
    isLegalCount,
    mainboard,
    sideboard,
    basics,
    minDeckSize,
    navigate,
    eventId,
  ]);

  // Auto-navigate when the live event advances out of deckbuilding.
  // When editing a Limited deck between rounds (`betweenRounds=1`), stay open while `running`.
  useEffect(() => {
    if (!eventId || !liveEventState) return;
    if (liveEventState === "canceled" || liveEventState === "cancelled") {
      toast("Event was cancelled");
      void navigate(tablesPath, {
        replace: true,
        state: { bypassUnsavedGuard: true },
      });
      return;
    }
    if (
      liveEventState === "completed" ||
      (liveEventState === "running" && !isBetweenRounds)
    ) {
      void navigate(`/events/${eventId}/hub`, {
        replace: true,
        state: { bypassUnsavedGuard: true },
      });
    }
  }, [eventId, isBetweenRounds, liveEventState, navigate, tablesPath]);

  if (isBetweenRounds && !editing) {
    return (
      <StageEmpty>
        {eventDetailQuery.isError || (!eventDetailQuery.isPending && !eventDetailQuery.data) ? (
          <EmptyState
            illustration="packs"
            title="Couldn’t load registered deck"
            action={
              <div style={{ display: "flex", gap: "10px", justifyContent: "center" }}>
                <ActionButton
                  treatment="compact-form"
                  onClick={() => void navigate(tablesPath)}
                >
                  Back to tables
                </ActionButton>
                <ActionButton
                  treatment="compact-form"
                  emphasis="primary"
                  onClick={() => void eventDetailQuery.refetch()}
                >
                  Retry
                </ActionButton>
              </div>
            }
          />
        ) : (
          <EmblemLoader label="Loading registered deck" />
        )}
      </StageEmpty>
    );
  }

  const isBetweenRoundsDirty =
    isBetweenRounds &&
    initialBetweenRoundsKey !== null &&
    deckSnapshotKey(mainboard, basics, sideBasics) !== initialBetweenRoundsKey;

  const pageTitle =
    match ? match.title : editing ? `Edit deck for Round ${editing.round + 1}` : liveEventTitle
        ? [
            liveEventTitle,
            phantom?.label &&
            phantom.label.trim().toLowerCase() !== liveEventTitle.trim().toLowerCase()
              ? phantom.label
              : null,
            "Deckbuild",
          ]
            .filter(Boolean)
            .join(" · ")
        : isCommanderCube
          ? "Commander Limited Deckbuild"
          : "Limited Deckbuild";

  return (
    <div className={surfaces.surface}>
      <BuilderShell
        kind="deck"
        isNew={false}
        {...(match
          ? { backLabel: "Result", onBack: match.close }
          : isBetweenRounds
            ? { backLabel: "Event" }
            : {})}
        hideAppearance={!!match || isBetweenRounds}
        shelfPath={eventId ? `/events/${eventId}/hub` : tablesPath}
        name={pageTitle}
        isDirty={isBetweenRoundsDirty}
        isEmpty={totalMainboard === 0 && sideboard.length === 0}
        isSaving={isSubmitting || !!match?.pending}
        saveLabel={
          match
            ? match.retryStart ? "Retry start" : "Submit deck"
            : isBetweenRounds
              ? "Save Deck"
              : "Submit"
        }
        canSave={isLegalCount && (!isBetweenRounds || (!!editing && !locked))}
        paneLabels={{
          deck: "Deck",
          search: match ? (section === "main" ? "Sideboard" : "Main") : "Basic lands",
          inspector: "Card",
        }}
        onSave={handleSubmit}
        headerPills={
          <>
            {match?.clock}
            {match && (match.retryStart ? (
              <ActionButton treatment="compact-form" onClick={match.edit} disabled={match.pending}>
                Edit sideboard
              </ActionButton>
            ) : (
              <ActionButton treatment="compact-form" disabled={locked} onClick={() => {
                setMainboard(match.main);
                setSideboard(match.side);
                setSelection(null);
                setQuantityDraft(null);
                setQuantityError(null);
              }}>Reset</ActionButton>
            ))}
            <Tooltip
              text={
                match ? `Keep ${match.fixedSize ? "exactly" : "at least"} ${minDeckSize} cards in Main.` :
                isLegalCount
                  ? `${spellCount} spells and ${totalLands} lands (${totalBasics} basic).`
                  : `Add ${minDeckSize - totalMainboard} more card(s) to reach ${minDeckSize}.`
              }
              placement="bottom"
              className={surfaces.statusPill}
              data-over={isLegalCount ? "false" : "true"}
              aria-label={`Deck size ${totalMainboard} of ${minDeckSize} ${match?.fixedSize ? "required" : "minimum"}`}
            >
              <span>
                {totalMainboard} / {minDeckSize}
              </span>
            </Tooltip>
            {secondsLeft !== null && (
              <Tooltip
                text={
                  "Remaining deckbuilding time"
                }
                placement="bottom"
                className={surfaces.statusPill}
                data-over={secondsLeft <= 30 ? "true" : "false"}
                aria-label={`Time remaining ${formatClock(secondsLeft)}`}
              >
                <span>{formatClock(secondsLeft)}</span>
              </Tooltip>
            )}
            {!match && !isBetweenRounds && eventId && (
              <ActionButton
                treatment="compact-form"
                disabled={isDropping || isSubmitting}
                onClick={() => setConfirmDrop(true)}
              >
                {isDropping ? "Dropping…" : "Drop"}
              </ActionButton>
            )}
          </>
        }
        extraDialogs={
          <ConfirmationDialog
            open={confirmDrop}
            appearance="lobby"
            title="Drop from event?"
            description="You will forfeit your seat and leave this event."
            cancelLabel="Stay"
            confirmLabel="Drop"
            tone="danger"
            onCancel={() => setConfirmDrop(false)}
            onConfirm={() => {
              setConfirmDrop(false);
              void handleDropFromEvent();
            }}
          />
        }
        appearance={appearance}
        appearanceOptions={match ? null : appearanceOptions}
        onAppearanceChange={setAppearanceOverride}
        showcaseCardFaceUrl={mainEntries[0]?.faceUrl ?? null}
        {...(!match && { getExportText })}
        pane={pane}
        onPaneChange={setPane}
        onModalOpenChange={setIsShellModalOpen}
      >
        <BuilderInspectorPane
          ariaLabel="Selected card"
          backdropUrl={inspectorBackdropUrl}
          hasSelection={Boolean(selectedEntry || selectedBasicRow)}
          preview={inspectorPreview}
          fallbackName={selectedEntry?.name ?? selectedBasicRow?.name ?? null}
        >
          {selectedEntry ? (
            selectedEntry.isBasic && selectedEntry.basicSymbol ? (
              <>
                <QuantityControl
                  label={`${selectedEntry.name} in ${selectedEntry.section === "main" ? "Main" : "Sideboard"}`}
                  size="md"
                  value={String(selectedEntry.quantity)}
                  canDecrease
                  canIncrease={selectedEntry.quantity < MAX_BASIC_COPIES}
                  removeOnDecrease={selectedEntry.quantity <= 1}
                  edit={{
                    draft: quantityDraft ?? String(selectedEntry.quantity),
                    onChange: (text) => {
                      setQuantityDraft(text);
                      setQuantityError(null);
                    },
                    onCommit: () =>
                      commitBasicQuantity(
                        selectedEntry.basicSymbol!,
                        selectedEntry.section,
                      ),
                    onCancel: () => {
                      setQuantityDraft(null);
                      setQuantityError(null);
                    },
                    ...(quantityError ? { error: quantityError } : {}),
                  }}
                  onDecrease={() =>
                    adjustBasic(
                      selectedEntry.basicSymbol!,
                      -1,
                      false,
                      selectedEntry.section,
                    )
                  }
                  onIncrease={() =>
                    adjustBasic(
                      selectedEntry.basicSymbol!,
                      1,
                      false,
                      selectedEntry.section,
                    )
                  }
                />
                {!isBetweenRounds && basicDefIds[selectedEntry.basicSymbol] && (
                  <PrintingPicker
                    definitionId={basicDefIds[selectedEntry.basicSymbol]}
                    selectedPrintingId={
                      basicPrintings[selectedEntry.basicSymbol]?.printingId ?? null
                    }
                    currentFaceUrl={selectedEntry.faceUrl}
                    mode={playMode}
                    onSelect={(choice) =>
                      setBasicPrintings((prev) => ({
                        ...prev,
                        [selectedEntry.basicSymbol!]: choice,
                      }))
                    }
                  />
                )}
              </>
            ) : (
              (() => {
                const oppositeSection: LimitedSection =
                  selectedEntry.section === "main" ? "sideboard" : "main";
                const destination = oppositeSection === "main" ? "Main" : "Sideboard";
                const oppositeCount = (
                  oppositeSection === "main" ? mainboard : sideboard
                ).filter((c) => poolKey(c) === selectedEntry.poolKey).length;
                return (
                  <>
                    <QuantityControl
                      label={`${selectedEntry.name} in ${selectedEntry.section === "main" ? "Main" : "Sideboard"}`}
                      size="md"
                      value={String(selectedEntry.quantity)}
                      canDecrease={!locked}
                      canIncrease={!locked && oppositeCount > 0}
                      removeOnDecrease={selectedEntry.quantity <= 1}
                      edit={{
                        draft: quantityDraft ?? String(selectedEntry.quantity),
                        onChange: (text) => {
                          setQuantityDraft(text);
                          setQuantityError(null);
                        },
                        onCommit: () => commitDraftedQuantity(selectedEntry),
                        onCancel: () => {
                          setQuantityDraft(null);
                          setQuantityError(null);
                        },
                        ...(quantityError ? { error: quantityError } : {}),
                      }}
                      onDecrease={() =>
                        moveDraftedCopies(
                          selectedEntry.poolKey,
                          selectedEntry.section,
                          1,
                        )
                      }
                      onIncrease={() =>
                        moveDraftedCopies(
                          selectedEntry.poolKey,
                          oppositeSection,
                          1,
                        )
                      }
                    />
                    <div className={s.moves}>
                      <ActionButton
                        treatment="compact-form"
                        aria-label={`Move every copy to ${destination}`}
                        disabled={locked}
                        onClick={() =>
                          moveDraftedCopies(
                            selectedEntry.poolKey,
                            selectedEntry.section,
                            "all",
                          )
                        }
                      >
                        {destination}
                      </ActionButton>
                    </div>
                  </>
                );
              })()
            )
          ) : selectedBasicRow ? (
            <>
              <div className={s.moves}>
                <ActionButton
                  treatment="compact-form"
                  disabled={basics[selectedBasicRow.spec.symbol] >= MAX_BASIC_COPIES}
                  onClick={() =>
                    adjustBasic(selectedBasicRow.spec.symbol, 1, false, "main")
                  }
                >
                  Add to Main
                </ActionButton>
                <ActionButton
                  treatment="compact-form"
                  disabled={
                    sideBasics[selectedBasicRow.spec.symbol] >= MAX_BASIC_COPIES
                  }
                  onClick={() =>
                    adjustBasic(
                      selectedBasicRow.spec.symbol,
                      1,
                      false,
                      "sideboard",
                    )
                  }
                >
                  Add to Sideboard
                </ActionButton>
              </div>
              {!isBetweenRounds && basicDefIds[selectedBasicRow.spec.symbol] && (
                <PrintingPicker
                  definitionId={basicDefIds[selectedBasicRow.spec.symbol]}
                  selectedPrintingId={
                    basicPrintings[selectedBasicRow.spec.symbol]?.printingId ??
                    null
                  }
                  currentFaceUrl={selectedBasicRow.faceUrl}
                  mode={playMode}
                  onSelect={(choice) =>
                    setBasicPrintings((prev) => ({
                      ...prev,
                      [selectedBasicRow.spec.symbol]: choice,
                    }))
                  }
                />
              )}
            </>
          ) : null}
        </BuilderInspectorPane>

        <BuilderListPane<LimitedListRow>
          paneAriaLabel="Limited deck"
          tabsAriaLabel="Deck sections"
          scrollAriaLabel="Deck cards"
          layoutIdPrefix="limited-deck"
          scrollRef={deckScrollRef}
          sections={[
            { id: "main", label: "Main", count: totalMainboard },
            { id: "sideboard", label: "Sideboard", count: totalSideboard },
          ]}
          activeSection={section}
          onSectionChange={(next) => {
            const target = next as LimitedSection;
            setSection(target);
            if (match) {
              setBasicQuery("");
              const first = (target === "main" ? mainEntries : sideEntries)[0];
              setSelection(first ? { origin: "deck", entryId: first.id } : null);
            }
            setQuantityDraft(null);
            setQuantityError(null);
          }}
          view={view}
          onViewChange={setView}
          groupBy={groupBy}
          groupOptions={GROUP_OPTIONS}
          onGroupByChange={(value) => setGroupBy(value as GroupBy)}
          sortBy={sortBy}
          sortOptions={SORT_OPTIONS}
          onSortByChange={(value) => setSortBy(value as SortBy)}
          groups={groupedEntries}
          collapsed={collapsed}
          onToggleGroup={(label) =>
            setCollapsed((prev) =>
              prev.includes(label)
                ? prev.filter((item) => item !== label)
                : [...prev, label],
            )
          }
          onExpandGroup={(label) =>
            setCollapsed((prev) => prev.filter((item) => item !== label))
          }
          selectedEntryId={
            selection?.origin === "deck" ? selection.entryId : null
          }
          onSelectEntry={(entry) => {
            setQuantityDraft(null);
            setQuantityError(null);
            setSelection({ origin: "deck", entryId: entry.id });
            setPane("inspector");
          }}
          onDecreaseEntry={(entry, modifiers) =>
            handleEntryStep(
              entry.raw,
              "left",
              modifiers ?? { shift: false, ctrlOrMeta: false },
              false,
            )
          }
          onIncreaseEntry={(entry, modifiers) =>
            handleEntryStep(
              entry.raw,
              "right",
              modifiers ?? { shift: false, ctrlOrMeta: false },
              false,
            )
          }
          emptyTitle={
            section === "main" ? "No cards in Main" : "No cards in Sideboard"
          }
          defaultCurveExpanded
        />

        {match ? (
          <CardSearchPane
            ariaLabel={section === "main" ? "Sideboard" : "Main deck"}
            emptyTitle={basicQuery ? "No matching cards" : section === "main" ? "No cards in Sideboard" : "No cards in Main"}
            query={basicQuery}
            onQueryChange={setBasicQuery}
            filters={null}
            state="ready"
            results={oppositeSearchEntries.map((entry) => ({
              ...entry,
              type: `${entry.quantity} × ${entry.typeLine || entry.name}`,
            }))}
            selectedId={selection?.origin === "deck" ? selection.entryId : null}
            searchWrapRef={searchWrapRef}
            searchListRef={searchListRef}
            addLabel={(entry) => `Move one ${entry.name} to ${section === "main" ? "Main" : "Sideboard"}`}
            addBlock={(_entry, destination = section) => locked || destination !== section
              ? "Unavailable" : null}
            onSelect={(entry, source) => {
              setQuantityDraft(null);
              setQuantityError(null);
              setSelection({ origin: "deck", entryId: entry.id });
              if (source === "click") setPane("inspector");
            }}
            onAdd={(entry, destination = section) => {
              if (destination === section) moveDraftedCopies(entry.poolKey, entry.section, 1);
            }}
          />
        ) : (
        <CardSearchPane<BasicSearchRow>
          ariaLabel="Card search"
          emptyTitle="No matching cards"
          headerExtra={
            <>
              {mainboard.length > 0 && (
                <ActionButton
                  treatment="compact-form"
                  onClick={() => {
                    setSideboard((prev) => [...prev, ...mainboard]);
                    setMainboard([]);
                    setBasics({ W: 0, U: 0, B: 0, R: 0, G: 0 });
                    toast("Moved all cards to Sideboard");
                  }}
                >
                  Move all to sideboard
                </ActionButton>
              )}
              <ActionButton
                treatment="compact-form"
                onClick={handleAutoFillBasics}
              >
                Auto-suggest lands
              </ActionButton>
            </>
          }
          query={basicQuery}
          onQueryChange={setBasicQuery}
          filters={null}
          state="ready"
          results={filteredBasicRows}
          selectedId={
            selection?.origin === "basic"
              ? (BASIC_LANDS.find((l) => l.symbol === selection.symbol)?.id ??
                null)
              : null
          }
          searchWrapRef={searchWrapRef}
          searchListRef={searchListRef}
          addLabel={(card) =>
            `Add ${card.name} to ${section === "main" ? "Main" : "Sideboard"}`
          }
          addBlock={(card, destination = section) =>
            (destination === "main"
              ? basics[card.spec.symbol]
              : sideBasics[card.spec.symbol]) >= MAX_BASIC_COPIES
              ? `Maximum ${MAX_BASIC_COPIES} copies of ${card.name}.`
              : null
          }
          onSelect={(card, source) => {
            setQuantityDraft(null);
            setQuantityError(null);
            setSelection({ origin: "basic", symbol: card.spec.symbol });
            if (source === "click") setPane("inspector");
          }}
          onAdd={(card, destination = section) => {
            if (destination === "considering") return;
            adjustBasic(card.spec.symbol, 1, false, destination);
          }}
        />
        )}
        <EventMediaZoomOverlay zoom={zoom} />
      </BuilderShell>
    </div>
  );
}

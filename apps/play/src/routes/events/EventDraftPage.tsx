import { manaGroupOf, primaryTypeOf } from "../../components/builder/card-groups";
import { formatClock } from "./format-clock";
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useNavigate, useParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import {
  ActionButton,
  ConfirmationDialog,
  EmptyState,
  QuantityControl,
  Tooltip,
  toast,
} from "@spellwake/ui";
import { StageEmpty } from "../../components/StageEmpty";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { ArrowLeft, ArrowRight } from "@spellwake/ui/icons";
import { useAccount } from "../../auth/AccountProvider";
import { phantomSeatView } from "./phantom";
import { eventDetailInterval } from "./lobby-countdown";
import { ownerBearer } from "../../data/account";
import {
  BuilderInspectorPane,
  BuilderListPane,
  BuilderShell,
  findNextVisualSelection,
  focusBuilderEntry,
  type BuilderListGroup,
  type BuilderListItem,
  type BuilderPane,
  type BuilderStepperModifiers,
} from "../../components/builder";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { usePageTitle } from "../../atoms/page-title";
import { CardFace } from "../cards/CardFace";
import {
  eventCardPoolKey,
  findBuilderEntryOriginElement,
  toEventCardZoomCard,
  toEventInspectorPreview,
} from "./event-card-inspection";
import { EventMediaZoomOverlay, useOriginZoom } from "./EventMediaZoom";
import type { EventCard, LimitedColor } from "./event-types";
import { parseParticipant, parseTableSummary } from "./tables-types";
import * as s from "../builder/builder.css";
import * as surfaces from "./event-surfaces.css";

type DraftPickMode = "one_pick" | "two_pick" | "pick_and_burn";
type PoolSection = "main" | "sideboard";
type GroupBy = "mana" | "type" | "color";
type SortBy = "name" | "mana";
type ViewMode = "list" | "cards";

const GROUP_OPTIONS: readonly { value: GroupBy; label: string }[] = [
  { value: "mana", label: "Mana value" },
  { value: "type", label: "Type" },
  { value: "color", label: "Color" },
];

const SORT_OPTIONS: readonly { value: SortBy; label: string }[] = [
  { value: "name", label: "Name" },
  { value: "mana", label: "Mana value" },
];

const MANA_GROUP_ORDER = [
  "1 or less",
  "2",
  "3",
  "4",
  "5",
  "6+",
  "Lands",
] as const;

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

type PoolEntry = {
  id: string;
  poolKey: string;
  section: PoolSection;
  name: string;
  quantity: number;
  manaValue: number;
  color: LimitedColor;
  typeLine: string;
  cost: readonly string[];
  faceUrl: string | null;
  artUrl: string | null;
  card: EventCard;
};

type PoolListRow = BuilderListItem & { raw: PoolEntry };

type InspectedTarget =
  | { origin: "pack"; cardId: string }
  | { origin: "pool"; entryId: string };

function groupPoolToEntries(
  cards: readonly EventCard[],
  section: PoolSection,
): PoolEntry[] {
  const byKey = new Map<
    string,
    { key: string; sample: EventCard; count: number }
  >();
  for (const card of cards) {
    const key = eventCardPoolKey(card);
    const existing = byKey.get(key);
    if (existing) {
      existing.count += 1;
    } else {
      byKey.set(key, { key, sample: card, count: 1 });
    }
  }
  return Array.from(byKey.values(), ({ key, sample, count }) => ({
    id: `${section}:${key}`,
    poolKey: key,
    section,
    name: sample.name,
    quantity: count,
    manaValue: sample.manaValue,
    color: sample.color,
    typeLine: sample.typeLine,
    cost: sample.cost,
    faceUrl: sample.faceUrl ?? null,
    artUrl: sample.artUrl ?? null,
    card: sample,
  }));
}

/**
 * Event Booster / Cube Draft surface built directly on the shared builder
 * components (`BuilderShell`, `BuilderInspectorPane`, `BuilderListPane`, and
 * `builder.css.ts`) inside the event surface, so Drafting and Limited Deckbuilding share one continuous
 * visual language on desktop and mobile.
 */
export function EventDraftPage(): ReactElement {
  const navigate = useNavigate();
  const { eventId } = useParams();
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
      if (res.status !== "success") {
        throw new Error(
          res.status === "error"
            ? res.message
            : "Could not reach the draft table.",
        );
      }
      return res.data;
    },
    refetchInterval: ({ state }) => eventDetailInterval(state, state.data?.event),
  });

  const rawLiveEvent = (eventDetailQuery.data?.event ?? null) as Record<
    string,
    unknown
  > | null;
  const phantom = useMemo(() => phantomSeatView(rawLiveEvent?.phantom), [rawLiveEvent]);
  const liveTable = useMemo(
    () => (rawLiveEvent ? parseTableSummary(rawLiveEvent) : null),
    [rawLiveEvent],
  );
  const liveEventTitle = liveTable?.title.trim() || "";
  usePageTitle(
    liveEventTitle
      ? /draft/i.test(liveEventTitle)
        ? liveEventTitle
        : `${liveEventTitle} · Draft`
      : null,
  );
  const liveEventState =
    typeof rawLiveEvent?.state === "string" ? rawLiveEvent.state : null;
  const livePlayMode = liveTable?.playMode === "open" ? "open" : "collection";
  const tablesPath =
    livePlayMode === "open" ? "/open-play/tables" : "/collection/tables";
  const rawParticipants = Array.isArray(eventDetailQuery.data?.participants)
    ? (eventDetailQuery.data.participants as Record<string, unknown>[])
    : [];
  const activeSeats = rawParticipants
    .filter((p) => p.dropped !== true)
    .map(parseParticipant);
  const totalSeats: number | null =
    activeSeats.length > 0
      ? activeSeats.length
      : (liveTable?.targetSeats ?? null);

  const [packNumber, setPackNumber] = useState<number | null>(null);
  const [pickNumber, setPickNumber] = useState<number | null>(null);
  const totalPacks = phantom?.packCount ?? 3;
  const pickMode: DraftPickMode = phantom
    ? phantom.burnRequired
      ? "pick_and_burn"
      : phantom.picksRequired >= 2
        ? "two_pick"
        : "one_pick"
    : "one_pick";
  const [secondsLeft, setSecondsLeft] = useState<number | null>(null);
  const [packVersion, setPackVersion] = useState(0);

  const [packCards, setPackCards] = useState<EventCard[]>([]);
  const [poolMain, setPoolMain] = useState<EventCard[]>([]);
  const [poolSide, setPoolSide] = useState<EventCard[]>([]);

  const [selectedPickIds, setSelectedPickIds] = useState<string[]>([]);
  const [selectedBurnId, setSelectedBurnId] = useState<string | null>(null);
  const [inspected, setInspected] = useState<InspectedTarget | null>(null);

  const [poolSection, setPoolSection] = useState<PoolSection>("main");
  const [poolView, setPoolView] = useState<ViewMode>("list");
  const [groupBy, setGroupBy] = useState<GroupBy>("mana");
  const [sortBy, setSortBy] = useState<SortBy>("name");
  const [collapsed, setCollapsed] = useState<string[]>([]);
  const [pane, setPane] = useState<BuilderPane>("deck");
  const [isConfirming, setIsConfirming] = useState(false);
  const [isDropping, setIsDropping] = useState(false);
  const [confirmDrop, setConfirmDrop] = useState(false);

  const isSeated = activeSeats.some(
    (p) => p.isSelf || (session?.accountId && p.accountId === session.accountId),
  );

  async function handleDropFromDraft(): Promise<void> {
    if (!services || !session || !eventId || isDropping) return;
    setIsDropping(true);
    try {
      const bearer = await ownerBearer(services, session);
      const res = await services.api.dropFromEvent(bearer, eventId);
      if (res.status === "success") {
        toast("Dropped from draft");
        void navigate(tablesPath, { replace: true });
      } else {
        toast.error("Couldn’t drop from this draft.");
      }
    } finally {
      setIsDropping(false);
    }
  }

  // A background poll must not reset the selected card or move cards the
  // drafter parked in the sideboard.
  const shownPick = useRef("");
  useEffect(() => {
    if (!phantom) return;
    const key = [eventId, phantom.packId, phantom.pickNumber, phantom.pool.length].join(":");
    if (shownPick.current === key) return;
    shownPick.current = key;
    setPackNumber(phantom.packNumber);
    setPickNumber(phantom.pickNumber);
    setPackCards(phantom.pack);
    setSelectedPickIds([]);
    setSelectedBurnId(null);
    setInspected(phantom.pack[0] ? { origin: "pack", cardId: phantom.pack[0].id } : null);
    const sideIds = new Set(poolSide.map((c) => c.id));
    setPoolMain(phantom.pool.filter((c) => !sideIds.has(c.id)));
  }, [eventId, phantom, poolSide]);

  const poolScrollRef = useRef<HTMLDivElement>(null);
  const packGridRef = useRef<HTMLDivElement>(null);
  const passingLeft = packNumber !== null ? packNumber % 2 === 1 : true;
  const zoom = useOriginZoom({
    resetKey: `${packNumber ?? ""}|${pickNumber ?? ""}|${packVersion}`,
  });

  useScrollTopOnChange(poolScrollRef, `${poolSection}|${groupBy}|${sortBy}`);

  useEffect(() => {
    if (secondsLeft === null) return;
    const timer = window.setInterval(() => {
      setSecondsLeft((prev) => (prev !== null && prev > 0 ? prev - 1 : prev));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [secondsLeft === null]);

  const mainEntries = useMemo(
    () => groupPoolToEntries(poolMain, "main"),
    [poolMain],
  );
  const sideEntries = useMemo(
    () => groupPoolToEntries(poolSide, "sideboard"),
    [poolSide],
  );
  const allPoolEntries = useMemo(
    () => [...mainEntries, ...sideEntries],
    [mainEntries, sideEntries],
  );
  const activePoolEntries =
    poolSection === "main" ? mainEntries : sideEntries;

  const groupedPoolEntries = useMemo<readonly BuilderListGroup<PoolListRow>[]>(() => {
    const buckets = new Map<string, PoolEntry[]>();
    for (const entry of activePoolEntries) {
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
    for (const entry of mainEntries) mainCountByKey.set(entry.poolKey, entry.quantity);
    const sideCountByKey = new Map<string, number>();
    for (const entry of sideEntries) sideCountByKey.set(entry.poolKey, entry.quantity);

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
        entries: list.map((entry): PoolListRow => {
          const oppositeCount =
            entry.section === "main"
              ? (sideCountByKey.get(entry.poolKey) ?? 0)
              : (mainCountByKey.get(entry.poolKey) ?? 0);
          return {
            id: entry.id,
            name: entry.name,
            ...(entry.card.flavorName ? { flavorName: entry.card.flavorName } : {}),
            quantity: String(entry.quantity),
            removeOnDecrease: entry.quantity <= 1,
            canIncrease: oppositeCount > 0,
            hideStepper: false,
            artUrl: entry.artUrl,
            faceUrl: entry.faceUrl,
            subLabel: entry.typeLine,
            cost: entry.cost,
            manaValue: entry.manaValue,
            ariaLabel: `Inspect ${entry.name}, ${entry.quantity} in ${entry.section === "main" ? "Main" : "Sideboard"}`,
            raw: entry,
          };
        }),
      };
    });
  }, [activePoolEntries, groupBy, sortBy, mainEntries, sideEntries]);

  const inspectedPackCard = useMemo(() => {
    if (inspected?.origin !== "pack") return null;
    return packCards.find((c) => c.id === inspected.cardId) ?? null;
  }, [inspected, packCards]);

  const inspectedPoolEntry = useMemo(() => {
    if (inspected?.origin !== "pool") return null;
    return allPoolEntries.find((e) => e.id === inspected.entryId) ?? null;
  }, [inspected, allPoolEntries]);

  const canConfirm =
    (pickMode === "one_pick" && selectedPickIds.length === 1) ||
    (pickMode === "two_pick" &&
      selectedPickIds.length === Math.min(2, packCards.length)) ||
    (pickMode === "pick_and_burn" &&
      selectedPickIds.length === 1 &&
      (packCards.length === 1 || selectedBurnId !== null));

  const handlePackCardClick = (card: EventCard): void => {
    setInspected({ origin: "pack", cardId: card.id });

    if (pickMode === "one_pick") {
      setSelectedPickIds([card.id]);
      setSelectedBurnId(null);
      return;
    }

    if (pickMode === "two_pick") {
      setSelectedBurnId(null);
      setSelectedPickIds((prev) => {
        if (prev.includes(card.id)) return prev.filter((id) => id !== card.id);
        if (prev.length >= 2) return [prev[1]!, card.id];
        return [...prev, card.id];
      });
      return;
    }

    // pick_and_burn: first click sets Pick, second distinct click sets Burn.
    if (selectedPickIds[0] === card.id) {
      setSelectedPickIds([]);
      return;
    }
    if (selectedBurnId === card.id) {
      setSelectedBurnId(null);
      return;
    }
    if (selectedPickIds.length === 0) {
      setSelectedPickIds([card.id]);
    } else {
      setSelectedBurnId(card.id);
    }
  };

  const commitSelection = async (
    overridePickIds?: string[],
    overrideBurnId?: string | null,
  ): Promise<boolean> => {
    const picks = overridePickIds ?? selectedPickIds;
    const burn = overrideBurnId !== undefined ? overrideBurnId : selectedBurnId;
    if (picks.length === 0) return false;

    setIsConfirming(true);
    try {
      const isLiveServerDraft = Boolean(eventId && services && session);
      if (phantom) {
        if (!services || !session || !eventId || isConfirming) return false;
        try {
          const bearer = await ownerBearer(services, session);
          const choice = {
            itemIds: picks,
            ...(burn ? { burnItemId: burn } : {}),
          };
          const result = await services.api.submitPhantomAction(bearer, eventId, choice);
          if (result.status !== "success" || !("pickedCount" in result.data) ||
              result.data.pickedCount !== choice.itemIds.length ||
              result.data.burnedCount !== Number(phantom.burnRequired)) {
            toast.error("Pick unavailable. Refreshing the pack.");
            return false;
          }
          setPackCards([]);
          setSelectedPickIds([]);
          setSelectedBurnId(null);
          return true;
        } catch {
          toast.error("Could not confirm the pick.");
          return false;
        } finally {
          await eventDetailQuery.refetch();
        }
      }
      if (isLiveServerDraft) {
        toast.error("Reconnecting to the draft table. Please try again.");
        void eventDetailQuery.refetch();
        return false;
      }
      const pickedCards = packCards.filter((c) => picks.includes(c.id));
      const removedIds = new Set<string>([...picks, ...(burn ? [burn] : [])]);
      const remaining = packCards.filter((c) => !removedIds.has(c.id));

      const nextMain =
        poolSection === "sideboard" ? poolMain : [...pickedCards, ...poolMain];
      const nextSide =
        poolSection === "sideboard" ? [...pickedCards, ...poolSide] : poolSide;

      if (poolSection === "sideboard") {
        setPoolSide(nextSide);
      } else {
        setPoolMain(nextMain);
      }

      if (remaining.length === 0) {
        if (packNumber !== null && packNumber < totalPacks) {
          setPackNumber((p) => (p !== null ? p + 1 : null));
          setPickNumber(1);
          setPackCards([]);
          setPackVersion((v) => v + 1);
          setInspected(null);
          setSelectedPickIds([]);
          setSelectedBurnId(null);
          setSecondsLeft(null);
        } else {
          toast.success("Draft complete");
          void navigate(
            eventId ? `/events/${eventId}/deckbuild` : tablesPath,
            { state: { draftedMain: nextMain, draftedSide: nextSide } },
          );
        }
        return true;
      }

      setPackCards(remaining);
      setPickNumber((n) => (n !== null ? n + 1 : null));
      setPackVersion((v) => v + 1);
      setInspected(
        remaining[0] ? { origin: "pack", cardId: remaining[0].id } : null,
      );
      setSelectedPickIds(remaining[0] ? [remaining[0].id] : []);
      setSelectedBurnId(null);

      const pickNames = pickedCards.map((c) => c.name).join(" + ");
      if (burn) {
        const burnedCard = packCards.find((c) => c.id === burn);
        toast.success(
          `Picked ${pickNames} · Burned ${burnedCard?.name ?? "card"}`,
        );
      } else {
        toast.success(`Picked ${pickNames}`);
      }
      return true;
    } finally {
      setIsConfirming(false);
    }
  };

  // Auto-pick when the pick clock hits 00:00.
  useEffect(() => {
    if (secondsLeft === null || secondsLeft > 0 || packCards.length === 0) return;
    const fallbackPicks =
      selectedPickIds.length > 0
        ? selectedPickIds
        : [packCards[0]!.id];
    const fallbackBurn =
      pickMode === "pick_and_burn" && packCards.length > 1
        ? (selectedBurnId ??
          packCards.find((c) => !fallbackPicks.includes(c.id))?.id ??
          null)
        : null;
    toast("Time expired. Card auto-picked.");
    void commitSelection(fallbackPicks, fallbackBurn);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [secondsLeft]);

  const movePoolCopies = (
    key: string,
    from: PoolSection,
    count: number | "all",
    focusRow = false,
  ): void => {
    const sourceList = from === "main" ? poolMain : poolSide;
    const matches = sourceList.filter((card) => eventCardPoolKey(card) === key);
    if (matches.length === 0) return;

    const takeCount =
      count === "all" ? matches.length : Math.min(count, matches.length);
    const movingIds = new Set(matches.slice(0, takeCount).map((c) => c.id));
    const moved = matches.slice(0, takeCount);
    const remaining = sourceList.filter((c) => !movingIds.has(c.id));

    if (from === "main") {
      setPoolMain(remaining);
      setPoolSide((prev) => [...moved, ...prev]);
    } else {
      setPoolSide(remaining);
      setPoolMain((prev) => [...moved, ...prev]);
    }

    if (takeCount === matches.length) {
      const removedId = `${from}:${key}`;
      if (inspected?.origin === "pool" && inspected.entryId === removedId) {
        const next = findNextVisualSelection(groupedPoolEntries, removedId);
        if (next) {
          setCollapsed((prev) => prev.filter((item) => item !== next.groupLabel));
          setInspected({ origin: "pool", entryId: next.entryId });
          if (focusRow) focusBuilderEntry(poolScrollRef, next.entryId);
        } else {
          setInspected(
            packCards[0] ? { origin: "pack", cardId: packCards[0].id } : null,
          );
        }
      }
    }
  };

  const handlePoolStep = (
    entry: PoolEntry,
    direction: "left" | "right",
    modifiers: BuilderStepperModifiers,
  ): void => {
    const moveCount: number | "all" =
      modifiers.shift || modifiers.ctrlOrMeta ? "all" : 1;
    if (direction === "left") {
      movePoolCopies(entry.poolKey, entry.section, moveCount);
    } else {
      const opposite: PoolSection =
        entry.section === "main" ? "sideboard" : "main";
      movePoolCopies(entry.poolKey, opposite, moveCount);
    }
  };

  const poolEntryById = useMemo(
    () => new Map(allPoolEntries.map((entry) => [entry.id, entry])),
    [allPoolEntries],
  );

  const { openCard: openZoomCard, isOpen: isZoomOpen } = zoom;

  // Right-click any pool entry to inspect directly from its rendered card/row origin.
  useEffect(() => {
    const container = poolScrollRef.current;
    if (!container) return;
    const onContextMenu = (event: MouseEvent): void => {
      const target = event.target as HTMLElement | null;
      const entryEl = target?.closest<HTMLElement>("[data-entry-id]");
      const entryId = entryEl?.dataset.entryId;
      if (!entryEl || !entryId) return;
      const entry = poolEntryById.get(entryId);
      if (!entry) return;
      event.preventDefault();
      setInspected({ origin: "pool", entryId: entry.id });
      openZoomCard(toEventCardZoomCard(entry.card), entryEl, {
        sourceKey: `pool:${entry.id}`,
      });
    };
    container.addEventListener("contextmenu", onContextMenu);
    return () => container.removeEventListener("contextmenu", onContextMenu);
  }, [openZoomCard, poolEntryById]);

  // Keyboard `I` inspects the currently selected pack or pool card from its real DOM rect.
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
        confirmDrop ||
        isZoomOpen ||
        document.querySelector('[role="dialog"], [role="alertdialog"], dialog[open]')
      ) {
        return;
      }
      if (inspectedPackCard) {
        const escaped =
          typeof CSS !== "undefined" && typeof CSS.escape === "function"
            ? CSS.escape(inspectedPackCard.id)
            : inspectedPackCard.id.replace(/["\\]/g, "\\$&");
        const sourceEl =
          packGridRef.current?.querySelector<HTMLElement>(
            `[data-pack-card-id="${escaped}"]`,
          ) ?? null;
        event.preventDefault();
        openZoomCard(toEventCardZoomCard(inspectedPackCard), sourceEl, {
          sourceKey: `pack:${inspectedPackCard.id}`,
        });
      } else if (inspectedPoolEntry) {
        const sourceEl = findBuilderEntryOriginElement(
          poolScrollRef.current,
          inspectedPoolEntry.id,
        );
        event.preventDefault();
        openZoomCard(toEventCardZoomCard(inspectedPoolEntry.card), sourceEl, {
          sourceKey: `pool:${inspectedPoolEntry.id}`,
        });
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [confirmDrop, inspectedPackCard, inspectedPoolEntry, isZoomOpen, openZoomCard]);

  const inspectorPreview = inspectedPackCard
    ? toEventInspectorPreview(inspectedPackCard)
    : inspectedPoolEntry
      ? toEventInspectorPreview(inspectedPoolEntry.card)
      : null;

  const inspectorBackdropUrl = inspectedPackCard
    ? (inspectedPackCard.artUrl ?? null)
    : (inspectedPoolEntry?.artUrl ?? null);

  // Auto-navigate when the live event advances out of drafting.
  useEffect(() => {
    if (!eventId || !liveEventState) return;
    if (liveEventState === "canceled" || liveEventState === "cancelled") {
      toast("Event was cancelled");
      void navigate(tablesPath, { replace: true });
      return;
    }
    if (liveEventState === "deckbuilding") {
      void navigate(`/events/${eventId}/deckbuild`, {
        replace: true,
        state: { draftedMain: poolMain, draftedSide: poolSide },
      });
    } else if (liveEventState === "running" || liveEventState === "completed") {
      void navigate(`/events/${eventId}/hub`, { replace: true });
    }
  }, [eventId, liveEventState, navigate, poolMain, poolSide, tablesPath]);

  useToastFeedback(
    eventDetailQuery.isError &&
      Boolean(eventId && services && session) &&
      packCards.length > 0
      ? [
          {
            id: "draft-reconnecting",
            tone: "error",
            text: "Reconnecting to the draft table…",
          },
        ]
      : [],
  );

  if (!liveTable && eventDetailQuery.isError) {
    return (
      <StageEmpty>
        <EmptyState
          illustration="packs"
          title="Couldn’t load draft"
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
      </StageEmpty>
    );
  }

  return (
    <div className={surfaces.surface}>
      <BuilderShell
        kind="deck"
        isNew={false}
        shelfPath={tablesPath}
        name={
          phantom &&
          phantom.label.trim().toLowerCase() !== liveEventTitle.trim().toLowerCase()
            ? [liveEventTitle, phantom.label].join(" · ")
            : liveEventTitle
        }
        isDirty={false}
        isEmpty={poolMain.length === 0 && poolSide.length === 0}
        isSaving={isConfirming}
        saveLabel="Confirm pick"
        canSave={canConfirm}
        hideAppearance
        paneLabels={{
          deck: `Pack (${packCards.length})`,
          search: `Pool (${poolMain.length + poolSide.length})`,
          inspector: "Card",
        }}
        onSave={() => commitSelection()}
        headerPills={
          <>
            {totalSeats !== null && (
              <Tooltip
                text={`${totalSeats} seats in this draft pod`}
                placement="bottom"
                className={surfaces.statusPill}
                data-over="false"
                aria-label={`${totalSeats} seats in this draft pod`}
              >
                <span>{totalSeats}-seat pod</span>
              </Tooltip>
            )}
            {secondsLeft !== null && (
              <Tooltip
                text="Remaining pick time"
                placement="bottom"
                className={surfaces.statusPill}
                data-over={secondsLeft <= 30 ? "true" : "false"}
                aria-label={`Time remaining ${formatClock(secondsLeft)}`}
              >
                <span>{formatClock(secondsLeft)}</span>
              </Tooltip>
            )}
            {isSeated && (
              <ActionButton
                treatment="compact-form"
                disabled={isDropping}
                onClick={() => setConfirmDrop(true)}
              >
                {isDropping ? "Dropping…" : "Drop"}
              </ActionButton>
            )}
          </>
        }
        appearance={null}
        appearanceOptions={null}
        pane={pane}
        onPaneChange={setPane}
        extraDialogs={
          <ConfirmationDialog
            open={confirmDrop}
            appearance="lobby"
            title="Drop from draft?"
            description="You will forfeit your seat and any remaining picks in this draft."
            cancelLabel="Stay"
            confirmLabel="Drop"
            tone="danger"
            onCancel={() => setConfirmDrop(false)}
            onConfirm={() => {
              setConfirmDrop(false);
              void handleDropFromDraft();
            }}
          />
        }
      >
        {/* Left: Shared BuilderInspectorPane */}
        <BuilderInspectorPane
          ariaLabel="Selected card"
          backdropUrl={inspectorBackdropUrl}
          hasSelection={Boolean(inspectedPackCard || inspectedPoolEntry)}
          preview={inspectorPreview}
          fallbackName={inspectedPackCard?.name ?? inspectedPoolEntry?.name ?? null}
        >
          {inspectedPackCard ? (
            <div className={s.moves}>
              <ActionButton
                treatment="compact-form"
                emphasis="primary"
                disabled={!canConfirm || isConfirming}
                onClick={() => void commitSelection()}
              >
                Confirm pick
              </ActionButton>
              {pickMode === "pick_and_burn" && packCards.length > 1 && (
                <ActionButton
                  treatment="compact-form"
                  onClick={() => {
                    if (selectedBurnId === inspectedPackCard.id) {
                      setSelectedBurnId(null);
                    } else {
                      setSelectedBurnId(inspectedPackCard.id);
                      setSelectedPickIds((prev) =>
                        prev.filter((id) => id !== inspectedPackCard.id),
                      );
                    }
                  }}
                >
                  {selectedBurnId === inspectedPackCard.id
                    ? "Clear burn"
                    : "Mark burn"}
                </ActionButton>
              )}
            </div>
          ) : inspectedPoolEntry ? (
            (() => {
              const oppositeSection: PoolSection =
                inspectedPoolEntry.section === "main" ? "sideboard" : "main";
              const oppositeCount = (
                oppositeSection === "main" ? poolMain : poolSide
              ).filter((c) => eventCardPoolKey(c) === inspectedPoolEntry.poolKey).length;
              return (
                <>
                  <QuantityControl
                    label={`${inspectedPoolEntry.name} in ${inspectedPoolEntry.section === "main" ? "Main" : "Sideboard"}`}
                    size="md"
                    value={String(inspectedPoolEntry.quantity)}
                    canDecrease
                    canIncrease={oppositeCount > 0}
                    removeOnDecrease={inspectedPoolEntry.quantity <= 1}
                    onDecrease={() =>
                      movePoolCopies(
                        inspectedPoolEntry.poolKey,
                        inspectedPoolEntry.section,
                        1,
                      )
                    }
                    onIncrease={() =>
                      movePoolCopies(inspectedPoolEntry.poolKey, oppositeSection, 1)
                    }
                  />
                  <div className={s.moves}>
                    <ActionButton
                      treatment="compact-form"
                      aria-label={`Move every copy to ${inspectedPoolEntry.section === "main" ? "Sideboard" : "Main"}`}
                      onClick={() =>
                        movePoolCopies(
                          inspectedPoolEntry.poolKey,
                          inspectedPoolEntry.section,
                          "all",
                        )
                      }
                    >
                      {inspectedPoolEntry.section === "main"
                        ? "Sideboard"
                        : "Main"}
                    </ActionButton>
                  </div>
                </>
              );
            })()
          ) : null}
        </BuilderInspectorPane>

        {/* Center: Active Pack Stage (same obsidian glass pane as Deck/Limited) */}
        <section className={`${s.pane} ${s.deckPane}`} aria-label="Active pack">
          <div className={surfaces.packHead}>
            {eventDetailQuery.isError &&
              Boolean(eventId && services && session) &&
              !packCards.length && (
                <span role="status">Reconnecting to the draft table…</span>
              )}
            {!eventDetailQuery.isError && phantom && !packCards.length && (
              <span>Waiting for the next pack…</span>
            )}
            {packNumber !== null && pickNumber !== null && packCards.length > 0 && (
              <>
                <h2 className={surfaces.packTitle}>
                  Pack {packNumber} of {totalPacks} · Pick {pickNumber}
                </h2>
                <span className={surfaces.passing}>
                  {passingLeft ? (
                    <ArrowLeft size={15} aria-hidden="true" />
                  ) : (
                    <ArrowRight size={15} aria-hidden="true" />
                  )}
                  {passingLeft ? "Passing left" : "Passing right"}
                </span>
              </>
            )}
          </div>

          <div className={surfaces.packScroll} role="region" aria-label="Pack cards">
            <AnimatePresence mode="wait" initial={false}>
              <motion.div
                ref={packGridRef}
                key={`${packNumber}-${pickNumber}-${packVersion}`}
                className={surfaces.packGrid}
                initial={{ opacity: 0, x: passingLeft ? 24 : -24 }}
                animate={{ opacity: 1, x: 0 }}
                exit={{ opacity: 0, x: passingLeft ? -24 : 24 }}
                transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
              >
                {packCards.map((card) => {
                  const pickIndex = selectedPickIds.indexOf(card.id);
                  const isPicked = pickIndex >= 0;
                  const isBurned = selectedBurnId === card.id;
                  const badgeText = isBurned
                    ? "Burn"
                    : isPicked
                      ? pickMode === "two_pick"
                        ? `Pick ${pickIndex + 1}`
                        : "Pick"
                      : null;
                  return (
                    <button
                      key={card.id}
                      type="button"
                      className={surfaces.packCard}
                      data-pack-card-id={card.id}
                      data-selected={isPicked || undefined}
                      data-burn={isBurned || undefined}
                      aria-label={`${card.name}${badgeText ? `, marked ${badgeText}` : ""}`}
                      aria-pressed={isPicked || isBurned}
                      onClick={() => handlePackCardClick(card)}
                      onContextMenu={(event) => {
                        event.preventDefault();
                        setInspected({ origin: "pack", cardId: card.id });
                        zoom.openCard(toEventCardZoomCard(card), event.currentTarget, {
                          sourceKey: `pack:${card.id}`,
                        });
                      }}
                      onDoubleClick={() => {
                        if (pickMode === "one_pick") {
                          void commitSelection([card.id], null);
                        } else if (
                          pickMode === "two_pick" &&
                          selectedPickIds.length === 1 &&
                          selectedPickIds[0] !== card.id
                        ) {
                          void commitSelection([selectedPickIds[0]!, card.id], null);
                        }
                      }}
                    >
                      <CardFace
                        url={card.faceUrl ?? null}
                        name={card.name}
                        finish={card.finish}
                        setCode={card.setCode}
                        layout={card.layout}
                        collectorNumber={card.collectorNumber}
                        promoTypes={card.promoTypes}
                        neonColor={card.neonColor}
                        patternKind={card.patternKind}
                        serialNumber={card.serialNumber}
                        borderColor={card.borderColor}
                        squareCorners={card.squareCorners}
                        hideFinishTag
                        loading="eager"
                      />
                      {badgeText && (
                        <span
                          className={surfaces.packBadge}
                          data-tone={isBurned ? "burn" : "pick"}
                        >
                          {badgeText}
                        </span>
                      )}
                    </button>
                  );
                })}
              </motion.div>
            </AnimatePresence>
          </div>
        </section>

        {/* Right: Shared BuilderListPane for Drafted Pool (Main / Sideboard) */}
        <BuilderListPane<PoolListRow>
          paneAriaLabel="Drafted pool"
          paneClassName={s.searchPane}
          tabsAriaLabel="Drafted pool sections"
          scrollAriaLabel="Drafted cards"
          layoutIdPrefix="draft-pool"
          scrollRef={poolScrollRef}
          sections={[
            { id: "main", label: "Main", count: poolMain.length },
            { id: "sideboard", label: "Sideboard", count: poolSide.length },
          ]}
          activeSection={poolSection}
          onSectionChange={(next) => setPoolSection(next as PoolSection)}
          view={poolView}
          onViewChange={setPoolView}
          groupBy={groupBy}
          groupOptions={GROUP_OPTIONS}
          onGroupByChange={(value) => setGroupBy(value as GroupBy)}
          sortBy={sortBy}
          sortOptions={SORT_OPTIONS}
          onSortByChange={(value) => setSortBy(value as SortBy)}
          groups={groupedPoolEntries}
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
            inspected?.origin === "pool" ? inspected.entryId : null
          }
          onSelectEntry={(entry) => {
            setInspected({ origin: "pool", entryId: entry.id });
            setPane("inspector");
          }}
          onDecreaseEntry={(entry, modifiers) =>
            handlePoolStep(
              entry.raw,
              "left",
              modifiers ?? { shift: false, ctrlOrMeta: false },
            )
          }
          onIncreaseEntry={(entry, modifiers) =>
            handlePoolStep(
              entry.raw,
              "right",
              modifiers ?? { shift: false, ctrlOrMeta: false },
            )
          }
          emptyTitle={
            poolSection === "main"
              ? "No cards drafted yet"
              : "No cards in Sideboard"
          }
        />
        <EventMediaZoomOverlay zoom={zoom} />
      </BuilderShell>
    </div>
  );
}

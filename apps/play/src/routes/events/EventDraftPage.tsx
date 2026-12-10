import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import {
  ActionButton,
  QuantityControl,
  SelectMenu,
  Tooltip,
  toast,
} from "@spellwake/ui";
import { ArrowLeft, ArrowRight } from "@spellwake/ui/icons";
import { useAccount } from "../../auth/AccountProvider";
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
import {
  DEMO_DRAFTED_POOL,
  DEMO_PACK_CARDS,
  demoCardImage,
  type EventCard,
  type LimitedColor,
} from "./event-demo-data";
import * as s from "../builder/builder.css";

type DraftPickMode = "one_pick" | "two_pick" | "pick_and_burn";
type PoolSection = "main" | "sideboard";
type GroupBy = "mana" | "type" | "color";
type SortBy = "name" | "mana";
type ViewMode = "list" | "cards";

const PICK_MODE_OPTIONS: readonly { value: DraftPickMode; label: string }[] = [
  { value: "one_pick", label: "1-Pick" },
  { value: "two_pick", label: "2-Pick" },
  { value: "pick_and_burn", label: "Pick + Burn" },
];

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

function manaGroupOf(card: { manaValue: number; typeLine: string }): string {
  if (card.typeLine.toLowerCase().includes("land")) return "Lands";
  if (card.manaValue <= 1) return "1 or less";
  if (card.manaValue >= 6) return "6+";
  return String(card.manaValue);
}

type PoolEntry = {
  id: string;
  section: PoolSection;
  name: string;
  quantity: number;
  manaValue: number;
  color: LimitedColor;
  typeLine: string;
  cost: readonly string[];
  faceUrl: string;
  artUrl: string;
};

type PoolListRow = BuilderListItem & { raw: PoolEntry };

type InspectedTarget =
  | { origin: "pack"; cardId: string }
  | { origin: "pool"; entryId: string };

function groupPoolToEntries(
  cards: readonly EventCard[],
  section: PoolSection,
): PoolEntry[] {
  const byName = new Map<string, { sample: EventCard; count: number }>();
  for (const card of cards) {
    const existing = byName.get(card.name);
    if (existing) {
      existing.count += 1;
    } else {
      byName.set(card.name, { sample: card, count: 1 });
    }
  }
  return Array.from(byName.values(), ({ sample, count }) => ({
    id: `${section}:${sample.name}`,
    section,
    name: sample.name,
    quantity: count,
    manaValue: sample.manaValue,
    color: sample.color,
    typeLine: sample.typeLine,
    cost: sample.cost,
    faceUrl: demoCardImage(sample.name, "normal"),
    artUrl: demoCardImage(sample.name, "art_crop"),
  }));
}

/**
 * Event Booster / Cube Draft surface built directly on the shared builder
 * components (`BuilderShell`, `BuilderInspectorPane`, `BuilderListPane`, and
 * `builder.css.ts`) so Drafting and Limited Deckbuilding share one continuous
 * visual language on desktop and mobile.
 */
export function EventDraftPage(): ReactElement {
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
  const liveEventTitle =
    typeof liveEvent?.title === "string" && liveEvent.title.trim().length > 0
      ? liveEvent.title
      : isDemo
        ? "Bloomburrow Draft"
        : "Limited Draft";
  const liveEventState =
    typeof liveEvent?.state === "string" ? liveEvent.state : null;
  const livePlayMode = liveEvent?.playMode === "open" ? "open" : "collection";
  const liveParticipants = Array.isArray(eventDetailQuery.data?.participants)
    ? (eventDetailQuery.data.participants as Record<string, unknown>[])
    : [];
  const activeSeats = liveParticipants.filter((p) => p.dropped !== true);
  const totalSeats = isDemo
    ? 8
    : activeSeats.length > 0
      ? activeSeats.length
      : typeof liveEvent?.targetSeats === "number"
        ? liveEvent.targetSeats
        : 8;
  const readySeats = isDemo
    ? 6
    : activeSeats.filter((p) => p.ready === true || p.deckSubmitted === true)
        .length;

  const [packNumber, setPackNumber] = useState(1);
  const [pickNumber, setPickNumber] = useState(4);
  const [pickMode, setPickMode] = useState<DraftPickMode>("one_pick");
  const [secondsLeft, setSecondsLeft] = useState(42);
  const [packVersion, setPackVersion] = useState(0);

  const [packCards, setPackCards] = useState<EventCard[]>(() => [
    ...DEMO_PACK_CARDS,
  ]);
  const [poolMain, setPoolMain] = useState<EventCard[]>(() => [
    ...DEMO_DRAFTED_POOL,
  ]);
  const [poolSide, setPoolSide] = useState<EventCard[]>([]);

  const [selectedPickIds, setSelectedPickIds] = useState<string[]>(() =>
    DEMO_PACK_CARDS[0] ? [DEMO_PACK_CARDS[0].id] : [],
  );
  const [selectedBurnId, setSelectedBurnId] = useState<string | null>(null);
  const [inspected, setInspected] = useState<InspectedTarget | null>(() =>
    DEMO_PACK_CARDS[0]
      ? { origin: "pack", cardId: DEMO_PACK_CARDS[0].id }
      : null,
  );

  const [poolSection, setPoolSection] = useState<PoolSection>("main");
  const [poolView, setPoolView] = useState<ViewMode>("list");
  const [groupBy, setGroupBy] = useState<GroupBy>("mana");
  const [sortBy, setSortBy] = useState<SortBy>("name");
  const [collapsed, setCollapsed] = useState<string[]>([]);
  const [pane, setPane] = useState<BuilderPane>("deck");
  const [isConfirming, setIsConfirming] = useState(false);

  const poolScrollRef = useRef<HTMLDivElement>(null);
  const passingLeft = packNumber % 2 === 1;

  useScrollTopOnChange(poolScrollRef, `${poolSection}|${groupBy}|${sortBy}`);

  useEffect(() => {
    const timer = window.setInterval(() => {
      setSecondsLeft((prev) => (prev > 0 ? prev - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, []);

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

    const mainCountByName = new Map<string, number>();
    for (const entry of mainEntries) mainCountByName.set(entry.name, entry.quantity);
    const sideCountByName = new Map<string, number>();
    for (const entry of sideEntries) sideCountByName.set(entry.name, entry.quantity);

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
              ? (sideCountByName.get(entry.name) ?? 0)
              : (mainCountByName.get(entry.name) ?? 0);
          return {
            id: entry.id,
            name: entry.name,
            quantity: String(entry.quantity),
            removeOnDecrease: entry.quantity <= 1,
            canIncrease: oppositeCount > 0,
            hideStepper: false,
            artUrl: entry.artUrl,
            faceUrl: entry.faceUrl,
            subLabel: entry.typeLine,
            cost: entry.cost,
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

  const handleModeSwitch = (nextMode: DraftPickMode): void => {
    setPickMode(nextMode);
    setSelectedPickIds(packCards[0] ? [packCards[0].id] : []);
    setSelectedBurnId(
      nextMode === "pick_and_burn" && packCards[1] ? packCards[1].id : null,
    );
  };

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
        if (packNumber < 3) {
          setPackNumber((p) => p + 1);
          setPickNumber(1);
          setPackCards([...DEMO_PACK_CARDS]);
          setPackVersion((v) => v + 1);
          setInspected(
            DEMO_PACK_CARDS[0]
              ? { origin: "pack", cardId: DEMO_PACK_CARDS[0].id }
              : null,
          );
          setSelectedPickIds(
            DEMO_PACK_CARDS[0] ? [DEMO_PACK_CARDS[0].id] : [],
          );
          setSelectedBurnId(null);
          setSecondsLeft(45);
          toast.success(`Pack ${packNumber + 1} opened`);
        } else {
          toast.success("Draft complete — opening Limited Deckbuilder");
          void navigate(
            `/events/${eventId ?? "demo-event"}/deckbuild${isDemo ? "?preview=demo" : ""}`,
            { state: { draftedMain: nextMain, draftedSide: nextSide } },
          );
        }
        return true;
      }

      setPackCards(remaining);
      setPickNumber((n) => n + 1);
      setPackVersion((v) => v + 1);
      setInspected(
        remaining[0] ? { origin: "pack", cardId: remaining[0].id } : null,
      );
      setSelectedPickIds(remaining[0] ? [remaining[0].id] : []);
      setSelectedBurnId(null);
      setSecondsLeft(42);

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
    if (secondsLeft > 0 || packCards.length === 0) return;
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
    toast("Time expired — auto-picked");
    void commitSelection(fallbackPicks, fallbackBurn);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [secondsLeft]);

  const movePoolCopies = (
    name: string,
    from: PoolSection,
    count: number | "all",
    focusRow = false,
  ): void => {
    const sourceList = from === "main" ? poolMain : poolSide;
    const matches = sourceList.filter((card) => card.name === name);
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
      const removedId = `${from}:${name}`;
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
      movePoolCopies(entry.name, entry.section, moveCount);
    } else {
      const opposite: PoolSection =
        entry.section === "main" ? "sideboard" : "main";
      movePoolCopies(entry.name, opposite, moveCount);
    }
  };

  const inspectorPreview = inspectedPackCard
    ? {
        url: demoCardImage(inspectedPackCard.name, "normal"),
        name: inspectedPackCard.name,
        hideFinishTag: true,
      }
    : inspectedPoolEntry
      ? {
          url: inspectedPoolEntry.faceUrl,
          name: inspectedPoolEntry.name,
          hideFinishTag: true,
        }
      : null;

  const inspectorBackdropUrl = inspectedPackCard
    ? demoCardImage(inspectedPackCard.name, "art_crop")
    : (inspectedPoolEntry?.artUrl ?? null);

  // Auto-navigate when the live event advances out of drafting.
  useEffect(() => {
    if (isDemo || !eventId || !liveEventState) return;
    if (liveEventState === "cancelled") {
      toast("Event was cancelled");
      void navigate(
        livePlayMode === "open" ? "/open-play/tables" : "/collection/tables",
        { replace: true },
      );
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
  }, [eventId, isDemo, liveEventState, livePlayMode, navigate, poolMain, poolSide]);

  return (
    <BuilderShell
      kind="deck"
      isNew={false}
      backLabel="Lobby"
      shelfPath={`/events/${eventId ?? "demo-event"}`}
      name={liveEventTitle}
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
          <Tooltip
            text={`${readySeats} of ${totalSeats} seats have picked`}
            placement="bottom"
            className={s.pointsPill}
            data-over="false"
            aria-label={`${readySeats} of ${totalSeats} seats have picked`}
          >
            <span>
              {readySeats}/{totalSeats} ready
            </span>
          </Tooltip>
          <Tooltip
            text="Remaining pick time"
            placement="bottom"
            className={s.pointsPill}
            data-over={secondsLeft <= 30 ? "true" : "false"}
            aria-label={`Time remaining ${formatClock(secondsLeft)}`}
          >
            <span>{formatClock(secondsLeft)}</span>
          </Tooltip>
        </>
      }
      appearance={null}
      appearanceOptions={null}
      pane={pane}
      onPaneChange={setPane}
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
            ).filter((c) => c.name === inspectedPoolEntry.name).length;
            return (
              <>
                <QuantityControl
                  label={`${inspectedPoolEntry.name} in ${inspectedPoolEntry.section === "main" ? "Main" : "Sideboard"}`}
                  treatment="joined"
                  value={String(inspectedPoolEntry.quantity)}
                  canDecrease
                  canIncrease={oppositeCount > 0}
                  removeOnDecrease={inspectedPoolEntry.quantity <= 1}
                  onDecrease={() =>
                    movePoolCopies(
                      inspectedPoolEntry.name,
                      inspectedPoolEntry.section,
                      1,
                    )
                  }
                  onIncrease={() =>
                    movePoolCopies(inspectedPoolEntry.name, oppositeSection, 1)
                  }
                />
                <div className={s.moves}>
                  <ActionButton
                    treatment="compact-form"
                    aria-label={`Move every copy to ${inspectedPoolEntry.section === "main" ? "Sideboard" : "Main"}`}
                    onClick={() =>
                      movePoolCopies(
                        inspectedPoolEntry.name,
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
        <div className={s.draftPackHead}>
          <div className={s.draftPackMeta}>
            <span>
              Pack {packNumber} of 3 · Pick {pickNumber}
            </span>
            <span className={s.draftPassTag}>
              {passingLeft ? (
                <ArrowLeft size={13} aria-hidden="true" />
              ) : (
                <ArrowRight size={13} aria-hidden="true" />
              )}
              {passingLeft ? "Passing Left" : "Passing Right"}
            </span>
          </div>
          {isDemo && (
            <span className={s.sortBox}>
              <SelectMenu
                label="Pick mode"
                value={pickMode}
                options={PICK_MODE_OPTIONS}
                onValueChange={(value) =>
                  handleModeSwitch(value as DraftPickMode)
                }
              />
            </span>
          )}
        </div>

        <div className={s.draftPackScroll} role="region" aria-label="Pack cards">
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              key={`${packNumber}-${pickNumber}-${packVersion}`}
              className={s.draftPackGrid}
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
                    className={s.draftCardBtn}
                    data-selected={isPicked || undefined}
                    data-burn={isBurned || undefined}
                    aria-label={`${card.name}${badgeText ? `, marked ${badgeText}` : ""}`}
                    aria-pressed={isPicked || isBurned}
                    onClick={() => handlePackCardClick(card)}
                    onDoubleClick={() => {
                      if (pickMode === "one_pick") {
                        void commitSelection([card.id], null);
                      }
                    }}
                  >
                    <img
                      className={s.draftCardImg}
                      src={demoCardImage(card.name, "normal")}
                      alt={card.name}
                      loading="eager"
                      decoding="async"
                    />
                    {badgeText && (
                      <span
                        className={s.draftCardBadge}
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
    </BuilderShell>
  );
}

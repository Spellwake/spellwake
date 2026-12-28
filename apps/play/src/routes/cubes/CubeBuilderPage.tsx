import { primaryTypeOf } from "../../components/builder/card-groups";
import {
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { Plus, SlidersHorizontal, Tag, X } from "@spellwake/ui/icons";
import {
  ActionButton,
  EmptyState,
  QuantityControl,
  SelectMenu,
  isLongOptionList,
  TextField,
  Tooltip,
  toast,
} from "@spellwake/ui";
import {
  isUnlimitedBasicLandPrinting,
  unlimitedBasicLandForName,
  type CubeMode,
  type CubeRules,
} from "@spellwake/application-contracts";
import type {
  AppearanceOptions,
  DefaultSelection,
} from "../../cosmetics/cosmetic-sources";
import type { CardBorderColor } from "../../cosmetics/card-foils";
import { useWholeInventory } from "../../collection/connected-inventory";
import { useConnectedCards } from "../../collection/connected-cards";
import { usePageTitle } from "../../atoms/page-title";
import { CardSearchPane } from "../../components/CardSearchPane";
import type { MtgColorFilterValue } from "../../components/ColorSelector";
import {
  BuilderInspectorPane,
  BuilderListPane,
  BuilderShell,
  buildBuilderZoomCard,
  findNextVisualSelection,
  focusBuilderEntry,
  useBuilderArrowNavigation,
  useBuilderSlashShortcut,
  type BuilderListGroup,
  type BuilderListItem,
  type BuilderPane,
  type BuilderStepperModifiers,
  type InspectorCardPreview,
} from "../../components/builder";
import {
  CardZoomOverlay,
  type CardZoomCard,
} from "../cards/CardZoomOverlay";
import { IssueTooltipList } from "../../components/stage/ObjectShelfLayout";
import {
  PrintingPicker,
  type PrintingChoice,
} from "../../components/PrintingPicker";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { TaskHeader } from "../../components/shell/TaskHeader";
import { useShellLayout } from "../../lib/display-scale";
import { toArtCropUrl } from "../../data/scryfall-images";
import { formatCubeExportText } from "../../data/spellwake-list-format";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { CubeDraftRulesDialog } from "./CubeDraftRulesDialog";
import * as s from "../builder/builder.css";

const MIN_PLAYABLE_CARDS = 180;
const CONSIDERING_TAG = "__considering";

const isConsideringEntry = (entry: CubeEntry): boolean =>
  entry.tags.includes(CONSIDERING_TAG);

type CubeSection = "main" | "considering";
type GroupBy = "type" | "name" | "color" | "mana" | "tag";
type SortBy = "name" | "mana";
type ViewMode = "list" | "cards";

const GROUP_OPTIONS: readonly { value: GroupBy; label: string }[] = [
  { value: "type", label: "Type" },
  { value: "name", label: "Name" },
  { value: "color", label: "Color" },
  { value: "mana", label: "Mana value" },
  { value: "tag", label: "Tag" },
];

const SORT_OPTIONS: readonly { value: SortBy; label: string }[] = [
  { value: "name", label: "Name" },
  { value: "mana", label: "Mana value" },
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
] as const;

export type CubeCard = {
  definitionId: string;
  printingId: string | null;
  name: string;
  /** Optional alternate printing / flavor name (Godzilla reskin or Universes Within title). */
  flavorName?: string | null;
  type: string;
  rules?: string | null;
  manaValue: number;
  colors: readonly string[];
  cost: readonly string[];
  faceUrl: string | null;
  backUrl?: string | null;
  finish?: string | null;
  layout?: string | null;
  promoTypes?: readonly string[] | null;
  serialNumber?: string | null;
  borderColor?: CardBorderColor | null;
  squareCorners?: boolean;
  setCode?: string | null;
  collectorNumber?: string | null;
  isUniversesBeyond?: boolean;
};

export type CubeEntry = {
  id: string;
  definitionId: string;
  printingId: string | null;
  name: string;
  quantity: number;
  tags: string[];
  card?: CubeCard | undefined;
};

export type CubeSearchSource = {
  query: string;
  setQuery: (value: string) => void;
  color: MtgColorFilterValue;
  setColor: (value: MtgColorFilterValue) => void;
  type: string;
  setType: (value: string) => void;
  state: "idle" | "loading" | "ready" | "failed";
  results: readonly CubeCard[];
};

export type CubeBuilderData = {
  id: string;
  mode: CubeMode;
  name: string;
  description: string | null;
  faceDefinitionId: string | null;
  facePrintingId: string | null;
  appearance: DefaultSelection | null;
  rules: CubeRules;
  entries: readonly CubeEntry[];
};

export type CubeBuilderSource =
  | { status: "loading" }
  | { status: "missing" }
  | { status: "unavailable"; retry?: () => void }
  | {
      status: "ready";
      cube: CubeBuilderData;
      appearanceOptions: AppearanceOptions | null;
      search: CubeSearchSource;
      save: (draft: {
        name: string;
        description: string | null;
        faceDefinitionId: string | null;
        facePrintingId: string | null;
        appearance: DefaultSelection | null;
        rules: CubeRules;
        entries: readonly CubeEntry[];
      }) => Promise<{ ok: true } | { ok: false; message: string }>;
      duplicate:
        | ((
            name: string,
          ) => Promise<
            { ok: true; cubeId: string } | { ok: false; message: string }
          >)
        | null;
      archive:
        | (() => Promise<{ ok: true } | { ok: false; message: string }>)
        | null;
    };

type CubeDraftSnapshot = {
  name: string;
  faceDefinitionId: string | null;
  facePrintingId: string | null;
  appearance: DefaultSelection | null;
  rules: CubeRules;
  entries: CubeEntry[];
};

function colorBucketOf(colors: readonly string[]): string {
  if (colors.length === 0) return "Colorless";
  if (colors.length > 1) return "Multicolor";
  switch (colors[0]) {
    case "W":
      return "White";
    case "U":
      return "Blue";
    case "B":
      return "Black";
    case "R":
      return "Red";
    case "G":
      return "Green";
    default:
      return "Colorless";
  }
}

function compareGroupLabels(a: string, b: string, groupBy: GroupBy): number {
  if (groupBy === "type") {
    const ia = TYPE_GROUP_ORDER.indexOf(
      a as (typeof TYPE_GROUP_ORDER)[number],
    );
    const ib = TYPE_GROUP_ORDER.indexOf(
      b as (typeof TYPE_GROUP_ORDER)[number],
    );
    if (ia >= 0 && ib >= 0) return ia - ib;
  }
  if (groupBy === "color") {
    const ia = COLOR_GROUP_ORDER.indexOf(
      a as (typeof COLOR_GROUP_ORDER)[number],
    );
    const ib = COLOR_GROUP_ORDER.indexOf(
      b as (typeof COLOR_GROUP_ORDER)[number],
    );
    if (ia >= 0 && ib >= 0) return ia - ib;
  }
  return a.localeCompare(b);
}

function groupEntries(
  entries: readonly CubeEntry[],
  groupBy: GroupBy,
  sortBy: SortBy,
): { label: string; entries: CubeEntry[] }[] {
  const buckets = new Map<string, CubeEntry[]>();
  const push = (label: string, entry: CubeEntry) => {
    const existing = buckets.get(label);
    if (existing) existing.push(entry);
    else buckets.set(label, [entry]);
  };
  for (const entry of entries) {
    if (groupBy === "type") {
      push(primaryTypeOf(entry.card?.type ?? ""), entry);
    } else if (groupBy === "name") {
      push("All cards", entry);
    } else if (groupBy === "color") {
      push(colorBucketOf(entry.card?.colors ?? []), entry);
    } else if (groupBy === "mana") {
      const mv = entry.card?.manaValue ?? 0;
      push(mv >= 6 ? "6+" : String(mv), entry);
    } else {
      const visibleTags = entry.tags.filter((t) => t !== CONSIDERING_TAG);
      const tag = visibleTags[0] ?? "Untagged";
      push(tag, entry);
    }
  }
  return [...buckets.entries()]
    .map(([label, list]) => ({
      label,
      entries: [...list].sort((a, b) =>
        sortBy === "mana"
          ? (a.card?.manaValue ?? 0) - (b.card?.manaValue ?? 0) ||
            a.name.localeCompare(b.name)
          : a.name.localeCompare(b.name),
      ),
    }))
    .sort((a, b) => compareGroupLabels(a.label, b.label, groupBy));
}

function serializeCubeEntries(entries: readonly CubeEntry[]): string {
  return JSON.stringify(
    entries.map((e) => ({
      definitionId: e.definitionId,
      printingId: e.printingId,
      quantity: e.quantity,
      tags: e.tags,
    })),
  );
}

function isUnlimitedBasicEntry(entry: {
  name: string;
  card?: CubeCard | undefined;
}): boolean {
  if (unlimitedBasicLandForName(entry.name) === null) return false;
  if (!entry.card?.setCode || !entry.card?.collectorNumber) return true;
  return isUnlimitedBasicLandPrinting({
    setCode: entry.card.setCode,
    collectorNumber: entry.card.collectorNumber,
    finish: "nonfoil",
  });
}


/**
 * Cube builder built on the shared BuilderShell, BuilderInspectorPane,
 * BuilderListPane, and CardSearchPane used by DeckBuilderPage, adding
 * Cube-specific Draft Rules, 180-card playability check, and per-card tags.
 */
export function CubeBuilderPage({
  source,
}: {
  source: CubeBuilderSource;
}): ReactElement {
  const navigate = useNavigate();
  const location = useLocation();
  const fallbackShelf =
    new URLSearchParams(location.search).get("mode") === "open"
      ? "/open-play/cubes"
      : "/collection/cubes";
  const leaveCubes = () => {
    if (location.key !== "default") void navigate(-1);
    else void navigate(fallbackShelf);
  };

  if (source.status === "loading") {
    return (
      <section className={s.page} aria-label="Cube builder">
        <div className={s.quiet}>
          <EmblemLoader label="Loading cube" />
        </div>
      </section>
    );
  }

  if (source.status !== "ready") {
    return (
      <section className={s.page} aria-label="Cube builder">
        <TaskHeader
          back={{
            label: "Cubes",
            onActivate: leaveCubes,
          }}
          title="Cube"
        />
        <div className={s.quiet} style={{ flex: 1 }}>
          <EmptyState
            title={
              source.status === "missing"
                ? "Cube not found"
                : "Couldn’t load this cube"
            }
            action={
              source.status === "unavailable" && source.retry ? (
                <ActionButton treatment="compact-form" onClick={source.retry}>
                  Try again
                </ActionButton>
              ) : undefined
            }
          />
        </div>
      </section>
    );
  }

  return <ReadyCubeBuilder key={source.cube.id} source={source} />;
}

function ReadyCubeBuilder({
  source,
}: {
  source: Extract<CubeBuilderSource, { status: "ready" }>;
}): ReactElement {
  const { cube, search } = source;
  const shelfPath =
    cube.mode === "open" ? "/open-play/cubes" : "/collection/cubes";

  const [saved, setSaved] = useState<CubeDraftSnapshot>(() => ({
    name: cube.name,
    faceDefinitionId: cube.faceDefinitionId,
    facePrintingId: cube.facePrintingId,
    appearance: cube.appearance,
    rules: cube.rules,
    entries: [...cube.entries],
  }));
  const [draft, setDraft] = useState<CubeDraftSnapshot>(saved);
  const [isSaving, setIsSaving] = useState(false);

  // Sync newly hydrated entry metadata without marking the cube dirty.
  useEffect(() => {
    const byDef = new Map<string, CubeCard>();
    for (const e of cube.entries) {
      if (e.card) byDef.set(e.definitionId, e.card);
    }
    if (byDef.size === 0) return;
    setDraft((prev) => ({
      ...prev,
      entries: prev.entries.map((entry) => {
        const card = entry.card ?? byDef.get(entry.definitionId);
        if (!card) return entry;
        return entry.card && entry.name === card.name
          ? entry
          : { ...entry, name: card.name, card };
      }),
    }));
  }, [cube.entries]);

  const isDirty = useMemo(
    () =>
      draft.name !== saved.name ||
      draft.faceDefinitionId !== saved.faceDefinitionId ||
      draft.facePrintingId !== saved.facePrintingId ||
      JSON.stringify(draft.appearance) !== JSON.stringify(saved.appearance) ||
      JSON.stringify(draft.rules) !== JSON.stringify(saved.rules) ||
      serializeCubeEntries(draft.entries) !== serializeCubeEntries(saved.entries),
    [draft, saved],
  );

  const collectionInventory = useWholeInventory(cube.mode === "collection");
  const collectionCards = useConnectedCards(cube.mode === "collection");
  const { ownedByPrinting, heldByPrinting, ownedByDefinition } = useMemo(() => {
    const owned = new Map<string, number>();
    const held = new Map<string, number>();
    const byDef = new Map<string, { printingId: string; available: number }[]>();
    if (cube.mode !== "collection") {
      return {
        ownedByPrinting: owned,
        heldByPrinting: held,
        ownedByDefinition: byDef,
      };
    }
    for (const page of collectionInventory.pages) {
      for (const item of page) {
        if (item.asset.kind !== "card") continue;
        const avail = Number(item.available);
        if (Number.isSafeInteger(avail) && avail > 0) {
          owned.set(
            item.asset.printingId,
            (owned.get(item.asset.printingId) ?? 0) + avail,
          );
        }
        const heldCount = Number(item.held);
        if (Number.isSafeInteger(heldCount) && heldCount > 0) {
          held.set(
            item.asset.printingId,
            (held.get(item.asset.printingId) ?? 0) + heldCount,
          );
        }
      }
    }
    if (collectionCards.status === "ready") {
      for (const card of collectionCards.cards) {
        const list: { printingId: string; available: number }[] = [];
        for (const p of card.printings) {
          const avail = owned.get(p.id) ?? 0;
          if (avail > 0) {
            list.push({ printingId: p.id, available: avail });
          }
        }
        if (list.length > 0) {
          byDef.set(card.id, list);
        }
      }
    }
    return {
      ownedByPrinting: owned,
      heldByPrinting: held,
      ownedByDefinition: byDef,
    };
  }, [cube.mode, collectionInventory.pages, collectionCards]);

  // Automatically trim cards no longer owned (or listed on the marketplace) in Collection Cubes.
  useEffect(() => {
    const hasUnboundEntry = draft.entries.some(
      (entry) =>
        !isConsideringEntry(entry) &&
        !isUnlimitedBasicEntry(entry) &&
        !entry.printingId,
    );
    if (
      cube.mode !== "collection" ||
      collectionInventory.isPending ||
      collectionInventory.isAppending ||
      collectionInventory.isExhausted ||
      (hasUnboundEntry && collectionCards.status === "loading")
    ) {
      return;
    }
    const remaining = new Map(ownedByPrinting);
    let removedCopies = 0;
    let removedHeldCopies = 0;
    let removedUnownedCopies = 0;
    let reboundAny = false;
    const nextEntries: CubeEntry[] = [];
    for (const entry of draft.entries) {
      if (isConsideringEntry(entry) || isUnlimitedBasicEntry(entry)) {
        nextEntries.push(entry);
        continue;
      }
      const printingId = entry.printingId ?? null;
      if (!printingId) {
        // Plain-name imports arrive without a printingId; bind them to any owned
        // printing of the same definition before dropping unowned copies.
        const candidates = ownedByDefinition.get(entry.definitionId) ?? [];
        let needed = entry.quantity;
        for (const candidate of candidates) {
          if (needed <= 0) break;
          const avail = remaining.get(candidate.printingId) ?? 0;
          const take = Math.min(needed, avail);
          if (take > 0) {
            remaining.set(candidate.printingId, avail - take);
            needed -= take;
            reboundAny = true;
            nextEntries.push({
              ...entry,
              printingId: candidate.printingId,
              quantity: take,
            });
          }
        }
        if (needed > 0) {
          removedCopies += needed;
          removedUnownedCopies += needed;
        }
        continue;
      }
      const avail = remaining.get(printingId) ?? 0;
      const keep = Math.min(entry.quantity, avail);
      remaining.set(printingId, avail - keep);
      const removed = entry.quantity - keep;
      if (removed > 0) {
        removedCopies += removed;
        const heldHere = heldByPrinting.get(printingId) ?? 0;
        const heldAttr = Math.min(removed, heldHere);
        removedHeldCopies += heldAttr;
        removedUnownedCopies += removed - heldAttr;
      }
      if (keep > 0) {
        nextEntries.push(
          keep === entry.quantity ? entry : { ...entry, quantity: keep },
        );
      }
    }
    if (removedCopies > 0 || reboundAny) {
      setDraft((prev) => ({ ...prev, entries: nextEntries }));
      if (removedCopies === 0) return;
      const noun = (n: number) => (n === 1 ? "card" : "cards");
      if (removedHeldCopies > 0 && removedUnownedCopies === 0) {
        toast(
          `Removed ${removedHeldCopies} marketplace listing ${noun(removedHeldCopies)} from this cube.`,
        );
      } else if (removedHeldCopies > 0 && removedUnownedCopies > 0) {
        toast(
          `Removed ${removedCopies} ${noun(removedCopies)} from this cube (${removedHeldCopies} listed on the marketplace, ${removedUnownedCopies} unowned).`,
        );
      } else {
        toast(
          `Removed ${removedUnownedCopies} unowned ${noun(removedUnownedCopies)} from this cube.`,
        );
      }
    }
  }, [
    cube.mode,
    collectionInventory.isPending,
    collectionInventory.isAppending,
    collectionInventory.isExhausted,
    ownedByPrinting,
    heldByPrinting,
    ownedByDefinition,
    collectionCards.status,
    draft.entries,
  ]);

  const [view, setView] = useState<ViewMode>("list");
  const [groupBy, setGroupBy] = useState<GroupBy>("type");
  const [sortBy, setSortBy] = useState<SortBy>("name");
  const [collapsed, setCollapsed] = useState<string[]>([]);
  const [tagFilter, setTagFilter] = useState<string>("all");
  const [section, setSection] = useState<CubeSection>("main");
  const [pane, setPane] = useState<BuilderPane>("deck");
  const isCompact = useShellLayout() === "compact";
  const [selectedId, setSelectedId] = useState<string | null>(
    cube.entries[0]?.id ?? null,
  );
  const [previewSelectedId, setPreviewSelectedId] = useState<string | null>(
    cube.entries[0]?.id ?? null,
  );
  const [previewSearchCard, setPreviewSearchCard] = useState<CubeCard | null>(
    null,
  );
  const [debouncedSearchCard, setDebouncedSearchCard] =
    useState<CubeCard | null>(null);
  const previewTimerRef = useRef<number | null>(null);
  const lastArrowAtRef = useRef(0);
  useEffect(() => {
    return () => {
      if (previewTimerRef.current !== null) {
        window.clearTimeout(previewTimerRef.current);
      }
    };
  }, []);

  const commitCubeSelection = (
    nextEntryId: string | null,
    nextSearchCard: CubeCard | null,
    fromArrow: boolean,
  ): void => {
    setSelectedId(nextEntryId);
    setPreviewSearchCard(nextSearchCard);
    if (previewTimerRef.current !== null) {
      window.clearTimeout(previewTimerRef.current);
      previewTimerRef.current = null;
    }
    if (!fromArrow) {
      setPreviewSelectedId(nextEntryId);
      setDebouncedSearchCard(nextSearchCard);
      return;
    }
    const now = performance.now();
    const rapid = now - lastArrowAtRef.current < 220;
    lastArrowAtRef.current = now;
    if (!rapid) {
      setPreviewSelectedId(nextEntryId);
      setDebouncedSearchCard(nextSearchCard);
      return;
    }
    previewTimerRef.current = window.setTimeout(() => {
      previewTimerRef.current = null;
      setPreviewSelectedId(nextEntryId);
      setDebouncedSearchCard(nextSearchCard);
    }, 140);
  };
  const [tagInput, setTagInput] = useState("");
  const [tagPopoverOpen, setTagPopoverOpen] = useState(false);
  const tagDockRef = useRef<HTMLDivElement | null>(null);
  const [quantityDraft, setQuantityDraft] = useState<string | null>(null);
  const [quantityError, setQuantityError] = useState<string | null>(null);

  useEffect(() => {
    if (!tagPopoverOpen) return;
    const onPointerDown = (event: PointerEvent): void => {
      if (
        tagDockRef.current &&
        event.target instanceof Node &&
        !tagDockRef.current.contains(event.target)
      ) {
        setTagPopoverOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") setTagPopoverOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [tagPopoverOpen]);
  const [isRulesOpen, setIsRulesOpen] = useState(false);
  const [isShellModalOpen, setIsShellModalOpen] = useState(false);
  const [promotedZoom, setPromotedZoom] = useState<{
    card: CardZoomCard;
    sourceElement: HTMLElement | null;
  } | null>(null);
  const inspectorContainerRef = useRef<HTMLDivElement>(null);

  const [activePrinting, setActivePrinting] = useState<{
    key: string;
    choice: PrintingChoice;
    choices: readonly PrintingChoice[];
  } | null>(null);
  const [choicesByDefId, setChoicesByDefId] = useState<
    Record<string, readonly PrintingChoice[]>
  >({});

  const deckScrollRef = useRef<HTMLDivElement>(null);
  const searchWrapRef = useRef<HTMLDivElement>(null);
  const searchListRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (isCompact) return;
    searchWrapRef.current
      ?.querySelector<HTMLInputElement>("input")
      ?.focus({ preventScroll: true });
  }, [isCompact]);

  useScrollTopOnChange(
    deckScrollRef,
    `${section}|${groupBy}|${sortBy}|${tagFilter}`,
  );

  useBuilderSlashShortcut({
    searchWrapRef,
    onFocusSearch: () => setPane("search"),
  });

  const mainEntries = useMemo(
    () => draft.entries.filter((entry) => !isConsideringEntry(entry)),
    [draft.entries],
  );
  const consideringEntries = useMemo(
    () => draft.entries.filter((entry) => isConsideringEntry(entry)),
    [draft.entries],
  );
  const mainCards = useMemo(
    () => mainEntries.reduce((sum, entry) => sum + entry.quantity, 0),
    [mainEntries],
  );
  const consideringCards = useMemo(
    () => consideringEntries.reduce((sum, entry) => sum + entry.quantity, 0),
    [consideringEntries],
  );
  const isPlayable = mainCards >= MIN_PLAYABLE_CARDS;

  const allTags = useMemo(() => {
    const set = new Set<string>();
    for (const entry of draft.entries) {
      for (const tag of entry.tags) {
        if (tag !== CONSIDERING_TAG) set.add(tag);
      }
    }
    return [...set].sort((a, b) => a.localeCompare(b));
  }, [draft.entries]);

  const deferredTagFilter = useDeferredValue(tagFilter);
  const sectionEntries = section === "main" ? mainEntries : consideringEntries;
  const filteredEntries = useMemo(() => {
    if (deferredTagFilter === "all") return sectionEntries;
    return sectionEntries.filter((entry) =>
      entry.tags.includes(deferredTagFilter),
    );
  }, [sectionEntries, deferredTagFilter]);

  const groups = useMemo(
    () => groupEntries(filteredEntries, groupBy, sortBy),
    [filteredEntries, groupBy, sortBy],
  );

  const mappedSearchResults = useMemo(
    () =>
      search.results.map((card) => ({
        ...card,
        id: card.definitionId,
      })),
    [search.results],
  );

  const selectedEntry = useMemo(
    () => draft.entries.find((entry) => entry.id === selectedId) ?? null,
    [draft.entries, selectedId],
  );
  const previewEntry = useMemo(
    () => draft.entries.find((entry) => entry.id === previewSelectedId) ?? null,
    [draft.entries, previewSelectedId],
  );
  const activeSelectionKey = debouncedSearchCard
    ? `search:${debouncedSearchCard.definitionId}`
    : previewEntry
      ? `entry:${previewEntry.id}`
      : null;
  const resolvedPrinting =
    activeSelectionKey && activePrinting?.key === activeSelectionKey
      ? activePrinting.choice
      : null;

  const inspectedCard: CubeCard | null =
    debouncedSearchCard ?? previewEntry?.card ?? null;

  const selectEntry = (entryId: string | null): void => {
    commitCubeSelection(entryId, null, false);
    setQuantityDraft(null);
    setQuantityError(null);
    if (entryId) setPane("inspector");
  };

  const selectAfterRemoving = (removedId: string, focusRow = false): void => {
    const nextTarget = findNextVisualSelection(groups, removedId);
    if (!nextTarget) {
      commitCubeSelection(null, null, false);
      return;
    }
    setCollapsed((current) =>
      current.includes(nextTarget.groupLabel)
        ? current.filter((l) => l !== nextTarget.groupLabel)
        : current,
    );
    commitCubeSelection(nextTarget.entryId, null, false);
    if (focusRow) {
      focusBuilderEntry(deckScrollRef, nextTarget.entryId);
    }
  };

  const usedCopiesOfPrinting = (
    entries: readonly CubeEntry[],
    printingId: string,
  ): number =>
    entries
      .filter((e) => !isConsideringEntry(e) && e.printingId === printingId)
      .reduce((sum, e) => sum + e.quantity, 0);

  const pickAvailablePrinting = (
    entries: readonly CubeEntry[],
    definitionId: string,
    preferredPrintingId: string | null,
    fallbackCard: CubeCard,
  ): { printingId: string | null; card: CubeCard } | null => {
    if (cube.mode !== "collection" || isUnlimitedBasicEntry({ name: fallbackCard.name, card: fallbackCard })) {
      return { printingId: preferredPrintingId, card: fallbackCard };
    }
    const candidates: readonly PrintingChoice[] =
      choicesByDefId[definitionId] ?? [];
    const ordered: {
      printingId: string;
      owned: number;
      choice?: PrintingChoice;
    }[] = [];
    if (preferredPrintingId) {
      const choice = candidates.find((c) => c.printingId === preferredPrintingId);
      ordered.push({
        printingId: preferredPrintingId,
        owned: choice?.ownedCopies ?? ownedByPrinting.get(preferredPrintingId) ?? 0,
        ...(choice ? { choice } : {}),
      });
    }
    for (const c of candidates) {
      if (c.printingId === preferredPrintingId) continue;
      ordered.push({
        printingId: c.printingId,
        owned: c.ownedCopies ?? ownedByPrinting.get(c.printingId) ?? 0,
        choice: c,
      });
    }
    for (const candidate of ordered) {
      if (usedCopiesOfPrinting(entries, candidate.printingId) < candidate.owned) {
        return {
          printingId: candidate.printingId,
          card: candidate.choice
            ? {
                ...fallbackCard,
                printingId: candidate.choice.printingId,
                flavorName: candidate.choice.flavorName ?? null,
                faceUrl: candidate.choice.faceUrl ?? fallbackCard.faceUrl,
                backUrl:
                  candidate.choice.backUrl ?? fallbackCard.backUrl ?? null,
                setCode: candidate.choice.setCode ?? fallbackCard.setCode ?? null,
                collectorNumber:
                  candidate.choice.collectorNumber ??
                  fallbackCard.collectorNumber ??
                  null,
                layout: candidate.choice.layout ?? fallbackCard.layout ?? null,
                finish: candidate.choice.finish ?? fallbackCard.finish ?? null,
                promoTypes:
                  candidate.choice.promoTypes ??
                  fallbackCard.promoTypes ??
                  null,
              }
            : { ...fallbackCard, printingId: candidate.printingId },
        };
      }
    }
    return null;
  };

  const addCardToCube = (
    card: CubeCard,
    targetSection: CubeSection = section,
  ): void => {
    const chosenPrinting =
      activePrinting?.key === `search:${card.definitionId}`
        ? activePrinting.choice
        : null;
    const baseCard: CubeCard = chosenPrinting
      ? {
          ...card,
          printingId: chosenPrinting.printingId,
          flavorName: chosenPrinting.flavorName ?? null,
          faceUrl: chosenPrinting.faceUrl ?? card.faceUrl,
          backUrl: chosenPrinting.backUrl ?? card.backUrl ?? null,
          setCode: chosenPrinting.setCode ?? card.setCode ?? null,
          collectorNumber:
            chosenPrinting.collectorNumber ?? card.collectorNumber ?? null,
          layout: chosenPrinting.layout ?? card.layout ?? null,
          finish: chosenPrinting.finish ?? card.finish ?? null,
          promoTypes: chosenPrinting.promoTypes ?? card.promoTypes ?? null,
        }
      : card;

    const picked =
      targetSection === "considering"
        ? { printingId: baseCard.printingId, card: baseCard }
        : pickAvailablePrinting(
            draft.entries,
            baseCard.definitionId,
            baseCard.printingId,
            baseCard,
          );
    if (!picked) {
      toast("All owned copies of this card are already in this cube.");
      return;
    }

    const wantConsidering = targetSection === "considering";
    const existing = draft.entries.find(
      (entry) =>
        entry.definitionId === picked.card.definitionId &&
        entry.printingId === picked.printingId &&
        isConsideringEntry(entry) === wantConsidering,
    );
    const nextId = existing ? existing.id : crypto.randomUUID();
    commitCubeSelection(nextId, null, false);
    setDraft((prev) => {
      const prevExisting = prev.entries.find(
        (entry) =>
          entry.definitionId === picked.card.definitionId &&
          entry.printingId === picked.printingId &&
          isConsideringEntry(entry) === wantConsidering,
      );
      if (prevExisting) {
        return {
          ...prev,
          entries: prev.entries.map((entry) =>
            entry.id === prevExisting.id
              ? { ...entry, quantity: Math.min(99, entry.quantity + 1) }
              : entry,
          ),
        };
      }
      const created: CubeEntry = {
        id: nextId,
        definitionId: picked.card.definitionId,
        printingId: picked.printingId,
        name: picked.card.name,
        quantity: 1,
        tags: wantConsidering ? [CONSIDERING_TAG] : [],
        card: picked.card,
      };
      return { ...prev, entries: [...prev.entries, created] };
    });
  };

  const setQuantity = (
    entryId: string,
    nextQty: number,
    focusOnRemove = false,
  ): void => {
    const target = draft.entries.find((e) => e.id === entryId);
    if (!target) return;
    setQuantityDraft(null);
    setQuantityError(null);

    if (nextQty <= 0) {
      const wasSelected = selectedId === entryId;
      setDraft((prev) => ({
        ...prev,
        entries: prev.entries.filter((e) => e.id !== entryId),
      }));
      if (wasSelected) {
        selectAfterRemoving(entryId, focusOnRemove);
      }
      return;
    }

    const clamped = Math.min(99, nextQty);
    if (
      clamped > target.quantity &&
      cube.mode === "collection" &&
      !isConsideringEntry(target) &&
      !isUnlimitedBasicEntry(target) &&
      target.printingId
    ) {
      const owned = ownedByPrinting.get(target.printingId) ?? 0;
      const usedElsewhere =
        usedCopiesOfPrinting(draft.entries, target.printingId) -
        target.quantity;
      const maxForThisPrinting = Math.max(0, owned - usedElsewhere);
      if (clamped > maxForThisPrinting) {
        // Attempt spillover to another owned printing of the same card.
        if (target.card) {
          const spillover = pickAvailablePrinting(
            draft.entries,
            target.definitionId,
            null,
            target.card,
          );
          if (spillover && spillover.printingId !== target.printingId) {
            addCardToCube(spillover.card, "main");
            return;
          }
        }
        toast("All owned copies of this card are already in this cube.");
        return;
      }
    }

    setDraft((prev) => ({
      ...prev,
      entries: prev.entries.map((e) =>
        e.id === entryId ? { ...e, quantity: clamped } : e,
      ),
    }));
  };

  const adjustQuantity = (
    entryId: string,
    delta: number,
    focusOnRemove = false,
  ): void => {
    const target = draft.entries.find((e) => e.id === entryId);
    if (!target) return;
    setQuantity(entryId, target.quantity + delta, focusOnRemove);
  };

  const commitQuantity = (entry: CubeEntry): void => {
    if (quantityDraft === null) return;
    const text = quantityDraft.trim();
    if (!/^[0-9]{1,2}$/.test(text)) {
      setQuantityError("Enter a whole number (0–99).");
      return;
    }
    const next = Number.parseInt(text, 10);
    setQuantity(entry.id, next);
  };

  const moveOneCopySection = (
    entry: CubeEntry,
    targetConsidering: boolean,
    focusOnRemove = false,
  ): void => {
    const removingLast = entry.quantity === 1;
    setDraft((prev) => {
      const decreased = prev.entries
        .map((e) =>
          e.id === entry.id ? { ...e, quantity: e.quantity - 1 } : e,
        )
        .filter((e) => e.quantity > 0);
      const existingTarget = decreased.find(
        (e) =>
          e.definitionId === entry.definitionId &&
          e.printingId === entry.printingId &&
          isConsideringEntry(e) === targetConsidering,
      );
      if (existingTarget) {
        return {
          ...prev,
          entries: decreased.map((e) =>
            e.id === existingTarget.id
              ? { ...e, quantity: Math.min(99, e.quantity + 1) }
              : e,
          ),
        };
      }
      const nextTags = targetConsidering
        ? [...entry.tags.filter((t) => t !== CONSIDERING_TAG), CONSIDERING_TAG]
        : entry.tags.filter((t) => t !== CONSIDERING_TAG);
      return {
        ...prev,
        entries: [
          ...decreased,
          { ...entry, id: crypto.randomUUID(), quantity: 1, tags: nextTags },
        ],
      };
    });
    if (removingLast && selectedId === entry.id) {
      selectAfterRemoving(entry.id, focusOnRemove);
    }
  };

  const addTagToSelected = (rawTag: string): void => {
    const cleaned = rawTag.trim().toLowerCase().slice(0, 32);
    if (!cleaned || cleaned === CONSIDERING_TAG || !selectedEntry) return;
    if (selectedEntry.tags.includes(cleaned)) {
      setTagInput("");
      return;
    }
    setDraft((prev) => ({
      ...prev,
      entries: prev.entries.map((e) =>
        e.id === selectedEntry.id ? { ...e, tags: [...e.tags, cleaned] } : e,
      ),
    }));
    setTagInput("");
  };

  const removeTagFromSelected = (tag: string): void => {
    if (!selectedEntry) return;
    setDraft((prev) => ({
      ...prev,
      entries: prev.entries.map((e) =>
        e.id === selectedEntry.id
          ? { ...e, tags: e.tags.filter((t) => t !== tag) }
          : e,
      ),
    }));
  };

  const handleEntryStep = (
    entry: CubeEntry,
    direction: "left" | "right",
    modifiers: BuilderStepperModifiers,
    focusRow: boolean,
  ): void => {
    if (modifiers.shift || modifiers.ctrlOrMeta) {
      const currentlyConsidering = isConsideringEntry(entry);
      if (direction === "left") {
        moveOneCopySection(entry, !currentlyConsidering, focusRow);
      } else {
        // Pull 1 copy from the opposite section if present.
        const donor = draft.entries.find(
          (e) =>
            e.definitionId === entry.definitionId &&
            e.printingId === entry.printingId &&
            isConsideringEntry(e) === !currentlyConsidering,
        );
        if (donor) {
          moveOneCopySection(donor, currentlyConsidering, false);
        }
      }
      return;
    }
    adjustQuantity(entry.id, direction === "right" ? 1 : -1, focusRow);
  };

  useBuilderArrowNavigation({
    disabled: isRulesOpen || isShellModalOpen,
    view,
    groups,
    selectedEntryId: previewSearchCard ? null : selectedId,
    deckScrollRef,
    searchWrapRef,
    searchListRef,
    onExpandGroup: (label) =>
      setCollapsed((current) =>
        current.includes(label) ? current.filter((l) => l !== label) : current,
      ),
    onSelectEntry: (entryId) => {
      commitCubeSelection(entryId, null, true);
      setQuantityDraft(null);
      setQuantityError(null);
    },
    onHorizontalAction: (entry, direction, modifiers) =>
      handleEntryStep(entry, direction, modifiers, true),
  });

  async function handleSave(): Promise<boolean> {
    if (isSaving) return false;
    setIsSaving(true);
    try {
      const attempt = draft;
      const res = await source.save({
        name: attempt.name.trim() || "Untitled Cube",
        description: cube.description,
        faceDefinitionId:
          attempt.faceDefinitionId ?? effectiveFaceEntry?.definitionId ?? null,
        facePrintingId: attempt.faceDefinitionId
          ? attempt.facePrintingId
          : (effectiveFaceEntry?.printingId ?? null),
        appearance: attempt.appearance,
        rules: attempt.rules,
        entries: attempt.entries,
      });
      if (res.ok) {
        setSaved(attempt);
        return true;
      }
      toast.error(res.message);
      return false;
    } finally {
      setIsSaving(false);
    }
  }

  const effectiveFaceEntry =
    (draft.faceDefinitionId
      ? (draft.entries.find(
          (e) =>
            e.definitionId === draft.faceDefinitionId &&
            (draft.facePrintingId === null ||
              e.printingId === draft.facePrintingId),
        ) ??
        draft.entries.find((e) => e.definitionId === draft.faceDefinitionId))
      : undefined) ??
    draft.entries[0] ??
    null;

  const getExportText = (): string => {
    return formatCubeExportText({
      name: draft.name,
      ...(cube.description ? { description: cube.description } : {}),
      faceCard: effectiveFaceEntry
        ? {
            name: effectiveFaceEntry.name,
            ...(effectiveFaceEntry.card?.setCode &&
            effectiveFaceEntry.card?.collectorNumber
              ? {
                  setCode: effectiveFaceEntry.card.setCode,
                  collectorNumber: effectiveFaceEntry.card.collectorNumber,
                }
              : {}),
          }
        : null,
      rules: draft.rules,
      appearance: draft.appearance,
      entries: draft.entries.map((entry) => ({
        name: entry.name,
        quantity: entry.quantity,
        tags: entry.tags,
        setCode: entry.card?.setCode ?? null,
        collectorNumber: entry.card?.collectorNumber ?? null,
      })),
    });
  };

  const listGroups: BuilderListGroup<BuilderListItem & { raw: CubeEntry }>[] =
    useMemo(
      () =>
        groups.map((group) => ({
          label: group.label,
          count: group.entries.reduce((n, e) => n + e.quantity, 0),
          entries: group.entries.map((entry) => {
            const visibleTags = entry.tags.filter((t) => t !== CONSIDERING_TAG);
            const tagBadge =
              visibleTags.length > 0 ? (
                <Tooltip
                  className={s.rowTagBadge}
                  text={visibleTags.map((t) => `#${t}`).join(", ")}
                  aria-label={`${entry.name} tags: ${visibleTags.join(", ")}`}
                >
                  {visibleTags.length === 1
                    ? `#${visibleTags[0]}`
                    : `#${visibleTags[0]} +${visibleTags.length - 1}`}
                </Tooltip>
              ) : null;
            const artUrl = entry.card?.faceUrl
              ? (toArtCropUrl(entry.card.faceUrl) ?? entry.card.faceUrl)
              : null;
            return {
              id: entry.id,
              name: entry.name,
              ...(entry.card?.flavorName
                ? { flavorName: entry.card.flavorName }
                : {}),
              quantity: String(entry.quantity),
              removeOnDecrease: entry.quantity === 1,
              canIncrease: entry.quantity < 99,
              artUrl,
              faceUrl: entry.card?.faceUrl ?? null,
              backUrl: entry.card?.backUrl ?? null,
              finish: entry.card?.finish ?? null,
              setCode: entry.card?.setCode ?? null,
              collectorNumber: entry.card?.collectorNumber ?? null,
              layout: entry.card?.layout ?? null,
              promoTypes: entry.card?.promoTypes ?? null,
              serialNumber: entry.card?.serialNumber ?? null,
              borderColor: entry.card?.borderColor ?? null,
              squareCorners: entry.card?.squareCorners ?? false,
              subLabel: entry.card?.type ?? "",
              ...(entry.card?.cost ? { cost: entry.card.cost } : {}),
              manaValue: entry.card?.manaValue ?? null,
              statusMark: tagBadge,
              ariaLabel: `Inspect ${entry.name}, ${entry.quantity} in ${section === "main" ? "Main" : "Considering"}`,
              raw: entry,
            };
          }),
        })),
      [groups, section],
    );

  const showcaseCardFaceUrl = effectiveFaceEntry?.card?.faceUrl ?? null;

  const cubeIssues = useMemo(() => {
    const items: string[] = [];
    if (!isPlayable) {
      items.push(
        `Cubes need at least ${MIN_PLAYABLE_CARDS} cards in Main (${mainCards}/${MIN_PLAYABLE_CARDS}).`,
      );
    }
    const poolPerPlayer = draft.rules.packCount * draft.rules.packSize;
    if (poolPerPlayer > 0 && mainCards >= MIN_PLAYABLE_CARDS && mainCards < poolPerPlayer * 2) {
      items.push(
        `Draft rules need at least ${poolPerPlayer * 2} cards in Main for 2 seats (${draft.rules.packCount} × ${draft.rules.packSize} per player).`,
      );
    }
    if (draft.rules.collationMode === "tagged_slots") {
      const slots =
        draft.rules.collationSlots && draft.rules.collationSlots.length > 0
          ? draft.rules.collationSlots
          : [{ tag: null, count: draft.rules.packSize }];
      const slotSum = slots.reduce((acc, slot) => acc + slot.count, 0);
      if (slotSum > draft.rules.packSize) {
        items.push(
          `Pack slots total ${slotSum} cards, which is ${slotSum - draft.rules.packSize} over pack size (${draft.rules.packSize}).`,
        );
      } else if (slotSum < draft.rules.packSize) {
        items.push(
          `Pack slots total ${slotSum} cards, leaving ${draft.rules.packSize - slotSum} unassigned in a ${draft.rules.packSize}-card pack.`,
        );
      }
      const mainEntries = draft.entries.filter((e) => !isConsideringEntry(e));
      const checkedTags = new Set<string>();
      for (const slot of slots) {
        if (!slot.tag || checkedTags.has(slot.tag)) continue;
        checkedTags.add(slot.tag);
        const matchingCount = mainEntries
          .filter((e) => e.tags.includes(slot.tag!))
          .reduce((acc, e) => acc + e.quantity, 0);
        if (matchingCount === 0) {
          items.push(
            `Pack slot #${slot.tag} has no matching cards in Main.`,
          );
        }
      }
    }
    return items;
  }, [isPlayable, mainCards, draft.rules, draft.entries]);

  const inspectorPreview: InspectorCardPreview | null = inspectedCard
    ? {
        url: resolvedPrinting?.faceUrl || inspectedCard.faceUrl || null,
        backUrl: resolvedPrinting?.backUrl ?? inspectedCard.backUrl ?? null,
        name: inspectedCard.name,
        setCode: resolvedPrinting
          ? resolvedPrinting.setCode
          : (inspectedCard.setCode ?? null),
        collectorNumber: resolvedPrinting
          ? resolvedPrinting.collectorNumber
          : (inspectedCard.collectorNumber ?? null),
        layout: resolvedPrinting?.layout ?? inspectedCard.layout ?? null,
        typeLine: inspectedCard.type ?? null,
        rulesText: inspectedCard.rules ?? null,
        finish: resolvedPrinting?.finish || inspectedCard.finish || "Nonfoil",
        promoTypes:
          resolvedPrinting?.promoTypes ?? inspectedCard.promoTypes ?? null,
        serialNumber: inspectedCard.serialNumber ?? null,
        borderColor: inspectedCard.borderColor ?? null,
        ...(inspectedCard.squareCorners ? { squareCorners: true } : {}),
        hideFinishTag: !resolvedPrinting && !inspectedCard.finish,
      }
    : null;

  useEffect(() => {
    if (isRulesOpen || isShellModalOpen || promotedZoom || !inspectorPreview?.url) {
      return;
    }
    const onInspectKey = (event: KeyboardEvent): void => {
      if (
        event.defaultPrevented ||
        event.repeat ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey
      ) {
        return;
      }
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
        document.querySelector(
          '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]',
        )
      ) {
        return;
      }
      event.preventDefault();
      const tileFaceEl =
        !previewSearchCard && selectedId && view === "cards"
          ? (deckScrollRef.current?.querySelector<HTMLElement>(
              `[data-entry-id="${CSS.escape(selectedId)}"] [data-card-face]`,
            ) ?? null)
          : null;
      if (tileFaceEl) {
        setPromotedZoom({
          card: buildBuilderZoomCard(inspectorPreview),
          sourceElement: tileFaceEl,
        });
        return;
      }
      // Delegate to the active inspector CardPreviewStage so it preserves
      // rotation/flip sync and avoids mounting a second live WebGL foil stage.
      const inspectorFrameEl =
        inspectorContainerRef.current?.querySelector<HTMLElement>(
          '[data-card-preview-frame="active"]',
        ) ?? null;
      inspectorFrameEl?.click();
    };
    window.addEventListener("keydown", onInspectKey);
    return () => window.removeEventListener("keydown", onInspectKey);
  }, [
    isRulesOpen,
    isShellModalOpen,
    promotedZoom,
    inspectorPreview,
    previewSearchCard,
    selectedId,
    view,
  ]);

  usePageTitle(draft.name.trim() || (cube.id === "new" ? "New Cube" : null));

  return (
    <BuilderShell
      kind="cube"
      isNew={cube.id === "new"}
      backLabel="Cubes"
      shelfPath={shelfPath}
      name={draft.name}
      onRename={(next) => setDraft((prev) => ({ ...prev, name: next }))}
      isDirty={isDirty}
      isEmpty={
        draft.entries.length === 0 &&
        (cube.id === "new" || saved.entries.length === 0)
      }
      isSaving={isSaving}
      onSave={handleSave}
      onRemove={source.archive}
      onDuplicate={
        source.duplicate
          ? async () => {
              const res = await source.duplicate!(
                `${draft.name} (copy)`.slice(0, 128),
              );
              if (res.ok) toast.success("Cube duplicated.");
              else toast.error(res.message);
            }
          : null
      }
      headerPills={
        cubeIssues.length > 0 ? (
          <Tooltip
            text={cubeIssues.map((item) => `• ${item}`).join("\n")}
            body={<IssueTooltipList items={cubeIssues} />}
            placement="bottom"
            aria-label={`${cubeIssues.length} cube ${cubeIssues.length === 1 ? "issue" : "issues"}: ${cubeIssues.join(" ")}`}
            className={s.pointsPill}
            data-over="true"
          >
            <span>Issues</span>
            <span className={s.issueCount}>{cubeIssues.length}</span>
          </Tooltip>
        ) : null
      }
      wideHeaderControls={
        <ActionButton
          treatment="compact-form"
          icon={<SlidersHorizontal />}
          onClick={() => setIsRulesOpen(true)}
        >
          Draft rules
        </ActionButton>
      }
      compactMenuCommands={[
        {
          id: "rules",
          label: "Draft rules",
          leading: <SlidersHorizontal />,
        },
      ]}
      onCompactMenuCommand={(id) => {
        if (id === "rules") setIsRulesOpen(true);
      }}
      appearance={draft.appearance}
      appearanceOptions={source.appearanceOptions}
      onAppearanceChange={(appearance) =>
        setDraft((prev) => ({ ...prev, appearance }))
      }
      showcaseCardFaceUrl={showcaseCardFaceUrl}
      getExportText={getExportText}
      pane={pane}
      onPaneChange={setPane}
      onModalOpenChange={setIsShellModalOpen}
      extraDialogs={
        <>
          <CubeDraftRulesDialog
            open={isRulesOpen}
            cubeName={draft.name}
            faceArtUrl={showcaseCardFaceUrl}
            mainCardCount={mainCards}
            availableTags={allTags}
            rules={draft.rules}
            onChange={(rules) => setDraft((prev) => ({ ...prev, rules }))}
            onClose={() => setIsRulesOpen(false)}
          />
          <CardZoomOverlay
            card={promotedZoom?.card ?? null}
            origin={null}
            sourceElement={promotedZoom?.sourceElement ?? null}
            onClose={() => setPromotedZoom(null)}
          />
        </>
      }
    >
      <div ref={inspectorContainerRef} style={{ display: "contents" }}>
        <BuilderInspectorPane
        ariaLabel="Card details"
        backdropUrl={resolvedPrinting?.faceUrl || inspectedCard?.faceUrl || null}
        showcase={
          selectedEntry && !previewSearchCard
            ? {
                isActive:
                  draft.faceDefinitionId !== null &&
                  effectiveFaceEntry?.id === selectedEntry.id,
                activeTooltip: "Cube face card",
                inactiveTooltip: "Use as cube face card",
                activeAriaLabel: `${selectedEntry.name} is the cube face card`,
                inactiveAriaLabel: `Set ${selectedEntry.name} as cube face card`,
                onActivate: () =>
                  setDraft((prev) => ({
                    ...prev,
                    faceDefinitionId: selectedEntry.definitionId,
                    facePrintingId: selectedEntry.printingId,
                  })),
              }
            : null
        }
        issueBadge={
          selectedEntry && !previewSearchCard
            ? (() => {
                const entryTags = selectedEntry.tags.filter(
                  (t) => t !== CONSIDERING_TAG,
                );
                const needle = tagInput.trim().replace(/^#/, "").toLowerCase();
                const suggestedTags = allTags.filter(
                  (tag) =>
                    !entryTags.includes(tag) && tag.toLowerCase().includes(needle),
                );
                return (
                  <div ref={tagDockRef} className={s.inspectorTagDock}>
                    {tagPopoverOpen && (
                      <div
                        className={s.inspectorTagPopover}
                        role="dialog"
                        aria-label={`Tags for ${selectedEntry.name}`}
                      >
                        <div className={s.tagPopoverHeader}>
                          <span className={s.tagPopoverTitle}>Tags</span>
                          <span className={s.tagPopoverMeta}>
                            {entryTags.length === 0
                              ? "None"
                              : `${entryTags.length} ${entryTags.length === 1 ? "tag" : "tags"}`}
                          </span>
                        </div>
                        {entryTags.length > 0 && (
                          <div className={s.tagList}>
                            {entryTags.map((tag) => (
                              <span key={tag} className={s.tagPill}>
                                #{tag}
                                <button
                                  type="button"
                                  className={s.tagRemove}
                                  aria-label={`Remove ${tag} tag`}
                                  onClick={() => removeTagFromSelected(tag)}
                                >
                                  <X size={12} aria-hidden="true" />
                                </button>
                              </span>
                            ))}
                          </div>
                        )}
                        <form
                          className={s.tagForm}
                          onSubmit={(event) => {
                            event.preventDefault();
                            addTagToSelected(tagInput);
                          }}
                        >
                          <div className={s.tagInputWrap}>
                            <TextField
                              label="Add tag"
                              placeholder="New tag..."
                              hideLabel
                              treatment="compact-form"
                              value={tagInput}
                              onValueChange={setTagInput}
                              trailing={
                                <button
                                  type="submit"
                                  className={s.tagAddBtn}
                                  aria-label="Add tag"
                                  disabled={tagInput.trim().length === 0}
                                >
                                  <Plus
                                    size={16}
                                    strokeWidth={2.2}
                                    aria-hidden="true"
                                  />
                                </button>
                              }
                            />
                          </div>
                        </form>
                        {suggestedTags.length > 0 && (
                          <div className={s.tagSuggestionsSection}>
                            <span className={s.tagSuggestionsLabel}>
                              In this cube
                            </span>
                            <div className={s.tagList}>
                              {suggestedTags.slice(0, 8).map((tag) => (
                                <button
                                  key={tag}
                                  type="button"
                                  className={s.tagSuggestion}
                                  onClick={() => addTagToSelected(tag)}
                                >
                                  +{tag}
                                </button>
                              ))}
                            </div>
                          </div>
                        )}
                      </div>
                    )}
                    <button
                      type="button"
                      className={s.inspectorTagTrigger}
                      data-empty={entryTags.length === 0 ? "true" : undefined}
                      data-has-tags={entryTags.length > 0 ? "true" : undefined}
                      aria-expanded={tagPopoverOpen}
                      aria-label={
                        entryTags.length > 0
                          ? `Edit tags (${entryTags.join(", ")})`
                          : "Add tags"
                      }
                      title={
                        entryTags.length > 0
                          ? entryTags.map((t) => `#${t}`).join(", ")
                          : "Add tags"
                      }
                      onClick={() => setTagPopoverOpen((open) => !open)}
                    >
                      <Tag size={14} aria-hidden="true" />
                      {entryTags.length > 0 && (
                        <span>
                          {entryTags.length === 1
                            ? `#${entryTags[0]}`
                            : `#${entryTags[0]} +${entryTags.length - 1}`}
                        </span>
                      )}
                    </button>
                  </div>
                );
              })()
            : null
        }
        hasSelection={Boolean(previewSearchCard || selectedEntry)}
        preview={inspectorPreview}
        fallbackName={
          debouncedSearchCard?.name ??
          previewSearchCard?.name ??
          previewEntry?.name ??
          selectedEntry?.name ??
          null
        }
      >
        {selectedEntry && !previewSearchCard ? (
          <>
            <QuantityControl
              label={`${selectedEntry.name} copies`}
              treatment="joined"
              value={String(selectedEntry.quantity)}
              canDecrease
              canIncrease={selectedEntry.quantity < 99}
              removeOnDecrease={selectedEntry.quantity === 1}
              edit={{
                draft: quantityDraft ?? String(selectedEntry.quantity),
                onChange: (text) => {
                  setQuantityDraft(text);
                  setQuantityError(null);
                },
                onCommit: () => commitQuantity(selectedEntry),
                onCancel: () => {
                  setQuantityDraft(null);
                  setQuantityError(null);
                },
                ...(quantityError ? { error: quantityError } : {}),
              }}
              onDecrease={() => adjustQuantity(selectedEntry.id, -1)}
              onIncrease={() => adjustQuantity(selectedEntry.id, 1)}
            />
            {quantityError && (
              <p className={s.fieldError} role="alert">
                {quantityError}
              </p>
            )}
            <div className={s.moves}>
              <ActionButton
                treatment="compact-form"
                aria-label={`Move every copy to ${isConsideringEntry(selectedEntry) ? "Main" : "Considering"}`}
                onClick={() => {
                  const currentlyConsidering =
                    isConsideringEntry(selectedEntry);
                  setDraft((prev) => ({
                    ...prev,
                    entries: prev.entries.map((entry) =>
                      entry.id === selectedEntry.id
                        ? {
                            ...entry,
                            tags: currentlyConsidering
                              ? entry.tags.filter((t) => t !== CONSIDERING_TAG)
                              : [...entry.tags, CONSIDERING_TAG],
                          }
                        : entry,
                    ),
                  }));
                }}
              >
                {isConsideringEntry(selectedEntry) ? "Main" : "Considering"}
              </ActionButton>
            </div>
            {(() => {
              const printingEntry = previewEntry ?? selectedEntry;
              return (
                <PrintingPicker
                  definitionId={printingEntry.definitionId}
                  selectedPrintingId={printingEntry.printingId}
                  currentFaceUrl={inspectedCard?.faceUrl ?? null}
                  mode={cube.mode === "open" ? "open" : "collection"}
                  ownedByPrinting={
                    cube.mode === "collection" ? ownedByPrinting : undefined
                  }
                  onResolveActive={(choice, choices) => {
                    setChoicesByDefId((prev) =>
                      prev[printingEntry.definitionId] === choices
                        ? prev
                        : { ...prev, [printingEntry.definitionId]: choices },
                    );
                    setActivePrinting(
                      choice
                        ? { key: `entry:${printingEntry.id}`, choice, choices }
                        : null,
                    );
                  }}
                  onSelect={(choice, choices) => {
                    setChoicesByDefId((prev) =>
                      prev[printingEntry.definitionId] === choices
                        ? prev
                        : { ...prev, [printingEntry.definitionId]: choices },
                    );
                    if (
                      cube.mode === "collection" &&
                      !isConsideringEntry(printingEntry) &&
                      !isUnlimitedBasicEntry(printingEntry)
                    ) {
                      const owned =
                        choice.ownedCopies ??
                        ownedByPrinting.get(choice.printingId) ??
                        0;
                      const alreadyUsed = usedCopiesOfPrinting(
                        draft.entries.filter((e) => e.id !== printingEntry.id),
                        choice.printingId,
                      );
                      if (alreadyUsed >= owned) {
                        toast(
                          "All owned copies of that printing are already in this cube.",
                        );
                        return;
                      }
                    }
                    const existingTarget = draft.entries.find(
                      (e) =>
                        e.id !== printingEntry.id &&
                        e.definitionId === printingEntry.definitionId &&
                        e.printingId === choice.printingId &&
                        isConsideringEntry(e) ===
                          isConsideringEntry(printingEntry),
                    );
                    const nextSelectedId = existingTarget
                      ? existingTarget.id
                      : printingEntry.id;
                    setActivePrinting({
                      key: `entry:${nextSelectedId}`,
                      choice,
                      choices,
                    });
                    if (existingTarget) {
                      commitCubeSelection(existingTarget.id, null, false);
                    }
                    setDraft((prev) => {
                      const prevTarget = prev.entries.find(
                        (e) =>
                          e.id !== printingEntry.id &&
                          e.definitionId === printingEntry.definitionId &&
                          e.printingId === choice.printingId &&
                          isConsideringEntry(e) ===
                            isConsideringEntry(printingEntry),
                      );
                      if (prevTarget) {
                        return {
                          ...prev,
                          entries: prev.entries
                            .filter((e) => e.id !== printingEntry.id)
                            .map((e) =>
                              e.id === prevTarget.id
                                ? {
                                    ...e,
                                    quantity: Math.min(
                                      99,
                                      e.quantity + printingEntry.quantity,
                                    ),
                                  }
                                : e,
                            ),
                        };
                      }
                      const isActiveFace =
                        prev.faceDefinitionId === printingEntry.definitionId &&
                        (prev.facePrintingId === null ||
                          prev.facePrintingId === printingEntry.printingId);
                      return {
                        ...prev,
                        ...(isActiveFace
                          ? { facePrintingId: choice.printingId }
                          : {}),
                        entries: prev.entries.map((entry) =>
                          entry.id === printingEntry.id
                            ? {
                                ...entry,
                                printingId: choice.printingId,
                                ...(entry.card
                                  ? {
                                      card: {
                                        ...entry.card,
                                        printingId: choice.printingId,
                                        flavorName: choice.flavorName ?? null,
                                        faceUrl:
                                          choice.faceUrl ?? entry.card.faceUrl,
                                        backUrl:
                                          choice.backUrl ??
                                          entry.card.backUrl ??
                                          null,
                                        setCode:
                                          choice.setCode ??
                                          entry.card.setCode ??
                                          null,
                                        collectorNumber:
                                          choice.collectorNumber ??
                                          entry.card.collectorNumber ??
                                          null,
                                        layout:
                                          choice.layout ??
                                          entry.card.layout ??
                                          null,
                                        finish:
                                          choice.finish ??
                                          entry.card.finish ??
                                          null,
                                        promoTypes:
                                          choice.promoTypes ??
                                          entry.card.promoTypes ??
                                          null,
                                      },
                                    }
                                  : {}),
                              }
                            : entry,
                        ),
                      };
                    });
                  }}
                />
              );
            })()}
          </>
        ) : (
          previewSearchCard && (
            <>
              <div className={s.moves}>
                <div className={s.movePair}>
                  <ActionButton
                    treatment="compact-form"
                    onClick={() => addCardToCube(previewSearchCard, "main")}
                  >
                    Add to Main
                  </ActionButton>
                  <ActionButton
                    treatment="compact-form"
                    onClick={() =>
                      addCardToCube(previewSearchCard, "considering")
                    }
                  >
                    Add to Considering
                  </ActionButton>
                </div>
              </div>
              {(() => {
                const printingSearchCard =
                  debouncedSearchCard ?? previewSearchCard;
                return (
                  <PrintingPicker
                    definitionId={printingSearchCard.definitionId}
                    selectedPrintingId={
                      resolvedPrinting?.printingId ??
                      printingSearchCard.printingId
                    }
                    currentFaceUrl={printingSearchCard.faceUrl}
                    mode={cube.mode === "open" ? "open" : "collection"}
                    ownedByPrinting={
                      cube.mode === "collection" ? ownedByPrinting : undefined
                    }
                    onResolveActive={(choice, choices) => {
                      setChoicesByDefId((prev) =>
                        prev[printingSearchCard.definitionId] === choices
                          ? prev
                          : {
                              ...prev,
                              [printingSearchCard.definitionId]: choices,
                            },
                      );
                      setActivePrinting(
                        choice
                          ? {
                              key: `search:${printingSearchCard.definitionId}`,
                              choice,
                              choices,
                            }
                          : null,
                      );
                    }}
                    onSelect={(choice, choices) => {
                      setChoicesByDefId((prev) =>
                        prev[printingSearchCard.definitionId] === choices
                          ? prev
                          : {
                              ...prev,
                              [printingSearchCard.definitionId]: choices,
                            },
                      );
                      setActivePrinting({
                        key: `search:${printingSearchCard.definitionId}`,
                        choice,
                        choices,
                      });
                    }}
                  />
                );
              })()}
            </>
          )
        )}
      </BuilderInspectorPane>
      </div>

      <BuilderListPane
        paneAriaLabel="Cube contents"
        tabsAriaLabel="Cube sections"
        scrollAriaLabel="Cube cards"
        layoutIdPrefix="cube"
        scrollRef={deckScrollRef}
        sections={[
          { id: "main", label: "Main", count: mainCards },
          { id: "considering", label: "Considering", count: consideringCards },
        ]}
        activeSection={section}
        onSectionChange={(sec) => setSection(sec as CubeSection)}
        view={view}
        onViewChange={setView}
        extraFilterControl={
          allTags.length > 0 ? (
            <span className={s.sortBox}>
              <SelectMenu
                label="Filter by tag"
                searchable={isLongOptionList(allTags.length)}
                leadingIcon={<Tag />}
                value={tagFilter}
                options={[
                  { value: "all", label: "All tags" },
                  ...allTags.map((t) => ({ value: t, label: t })),
                ]}
                onValueChange={setTagFilter}
              />
            </span>
          ) : null
        }
        groupBy={groupBy}
        groupOptions={GROUP_OPTIONS}
        onGroupByChange={(next) => setGroupBy(next as GroupBy)}
        sortBy={sortBy}
        sortOptions={SORT_OPTIONS}
        onSortByChange={(next) => setSortBy(next as SortBy)}
        groups={listGroups}
        collapsed={collapsed}
        onToggleGroup={(label) =>
          setCollapsed((current) =>
            current.includes(label)
              ? current.filter((l) => l !== label)
              : [...current, label],
          )
        }
        onExpandGroup={(label) =>
          setCollapsed((current) =>
            current.includes(label)
              ? current.filter((l) => l !== label)
              : current,
          )
        }
        selectedEntryId={previewSearchCard ? null : selectedId}
        onSelectEntry={(item) => selectEntry(item.id)}
        onInspectEntry={(item, sourceElement) => {
          selectEntry(item.id);
          if (!item.faceUrl) return;
          const card = item.raw.card;
          setPromotedZoom({
            card: buildBuilderZoomCard({
              url: item.faceUrl,
              backUrl: item.backUrl ?? card?.backUrl ?? null,
              name: item.name,
              finish: item.finish ?? card?.finish ?? "Nonfoil",
              setCode: item.setCode ?? card?.setCode ?? null,
              collectorNumber:
                item.collectorNumber ?? card?.collectorNumber ?? null,
              layout: item.layout ?? card?.layout ?? null,
              typeLine: card?.type ?? null,
              rulesText: card?.rules ?? null,
              promoTypes: item.promoTypes ?? card?.promoTypes ?? null,
              serialNumber: item.serialNumber ?? card?.serialNumber ?? null,
              borderColor: item.borderColor ?? card?.borderColor ?? null,
              ...(item.squareCorners || card?.squareCorners
                ? { squareCorners: true }
                : {}),
            }),
            sourceElement,
          });
        }}
        onDecreaseEntry={(item, modifiers) =>
          handleEntryStep(
            item.raw,
            "left",
            modifiers ?? { shift: false, ctrlOrMeta: false },
            false,
          )
        }
        onIncreaseEntry={(item, modifiers) =>
          handleEntryStep(
            item.raw,
            "right",
            modifiers ?? { shift: false, ctrlOrMeta: false },
            false,
          )
        }
        emptyTitle={
          sectionEntries.length === 0
            ? section === "considering"
              ? "No cards in Considering"
              : "This cube is empty"
            : "No cards match that tag"
        }
        emptyAction={
          sectionEntries.length > 0 && tagFilter !== "all" ? (
            <ActionButton
              treatment="compact-form"
              onClick={() => setTagFilter("all")}
            >
              Show all cards
            </ActionButton>
          ) : undefined
        }
      />

      <CardSearchPane
        query={search.query}
        onQueryChange={search.setQuery}
        filters={{
          color: search.color,
          onColorChange: search.setColor,
          type: search.type,
          onTypeChange: search.setType,
        }}
        state={search.state}
        results={mappedSearchResults}
        selectedId={previewSearchCard?.definitionId ?? null}
        searchWrapRef={searchWrapRef}
        searchListRef={searchListRef}
        addLabel={(card) => `Add ${card.name} to cube`}
        onSelect={(card, source) => {
          commitCubeSelection(selectedId, card, source === "arrow");
          if (source === "click") setPane("inspector");
        }}
        onAdd={(card, destination = section) =>
          addCardToCube(
            card,
            destination === "sideboard" ? "considering" : destination,
          )
        }
      />
    </BuilderShell>
  );
}

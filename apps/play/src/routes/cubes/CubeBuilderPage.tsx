import {
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useBlocker, useNavigate } from "react-router-dom";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowUpDown,
  Check,
  ChevronDown,
  Copy,
  ImageJelly,
  LayerGroup,
  LayoutList,
  Minus,
  MoreVertical,
  Plus,
  RectangleVertical,
  SlidersHorizontal,
  Tag,
  Trash2,
  Upload,
  X,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  ConfirmationDialog,
  Dialog,
  EmptyState,
  QuantityControl,
  SelectMenu,
  SplitStageBackdrop,
  TextField,
  Tooltip,
  toast,
} from "@spellwake/ui";
import {
  unlimitedBasicLandForName,
  type CubeMode,
  type CubeRules,
} from "@spellwake/application-contracts";
import { useWholeInventory } from "../../collection/connected-inventory";
import { CardCostPips, CardSearchPane } from "../../components/CardSearchPane";
import { WorkbenchEmptyCard } from "../../components/stage";
import { IssueTooltipList } from "../../components/stage/ObjectShelfLayout";
import {
  PrintingPicker,
  type PrintingChoice,
} from "../../components/PrintingPicker";
import { UnsavedChangesDialog } from "../../components/UnsavedChangesDialog";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { TaskHeader } from "../../components/shell/TaskHeader";
import { useShellLayout } from "../../lib/display-scale";
import { saveTextFile, textFileName } from "../../lib/save-text-file";
import { toArtCropUrl } from "../../data/scryfall-images";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import * as s from "../builder/builder.css";

const MIN_PLAYABLE_CARDS = 180;
const CONSIDERING_TAG = "__considering";

const isConsideringEntry = (entry: CubeEntry): boolean =>
  entry.tags.includes(CONSIDERING_TAG);

type CubeSection = "main" | "considering";
type GroupBy = "type" | "name" | "color" | "mana" | "tag";
type SortBy = "name" | "mana";
type ViewMode = "list" | "cards";
type BuilderPane = "deck" | "search" | "inspector";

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

export type CubeCard = {
  definitionId: string;
  printingId: string | null;
  name: string;
  type: string;
  manaValue: number;
  colors: readonly string[];
  cost: readonly string[];
  faceUrl: string | null;
  finish?: string | null;
  promoTypes?: readonly string[] | null;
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
  color: string;
  setColor: (value: string) => void;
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
  rules: CubeRules;
  entries: readonly CubeEntry[];
};

export type CubeBuilderSource =
  | { status: "loading" }
  | { status: "missing" | "unavailable" }
  | {
      status: "ready";
      cube: CubeBuilderData;
      search: CubeSearchSource;
      save: (draft: {
        name: string;
        description: string | null;
        faceDefinitionId: string | null;
        rules: CubeRules;
        entries: readonly CubeEntry[];
      }) => Promise<{ ok: true } | { ok: false; message: string }>;
      archive: () => Promise<{ ok: true } | { ok: false; message: string }>;
      importText: (
        text: string,
      ) => Promise<
        | { ok: true; entries: CubeEntry[] }
        | { ok: false; message: string }
      >;
    };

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
    .sort((a, b) => a.label.localeCompare(b.label));
}

function NumericRuleField({
  label,
  value,
  min,
  max,
  onCommit,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  onCommit: (next: number) => void;
}): ReactElement {
  const [draft, setDraft] = useState(String(value));
  const focusedRef = useRef(false);
  useEffect(() => {
    if (!focusedRef.current) setDraft(String(value));
  }, [value]);

  const commit = (raw: string): void => {
    const parsed = Number.parseInt(raw.trim(), 10);
    if (Number.isNaN(parsed)) {
      setDraft(String(value));
      return;
    }
    const clamped = Math.max(min, Math.min(max, parsed));
    setDraft(String(clamped));
    if (clamped !== value) onCommit(clamped);
  };

  return (
    <div
      onFocus={() => {
        focusedRef.current = true;
      }}
      onBlur={() => {
        focusedRef.current = false;
        commit(draft);
      }}
    >
      <TextField
        label={label}
        type="number"
        treatment="compact-form"
        value={draft}
        onValueChange={(next) => {
          setDraft(next);
          const parsed = Number.parseInt(next.trim(), 10);
          if (!Number.isNaN(parsed) && parsed >= min && parsed <= max) {
            if (parsed !== value) onCommit(parsed);
          }
        }}
      />
    </div>
  );
}

/**
 * Cube builder sharing the exact 3-pane visual grammar, TaskHeader,
 * CardPreviewStage, real catalogue search, and window-level keyboard controls
 * of DeckBuilderPage, with Draft Rules in a modal and per-card tags.
 */
export function CubeBuilderPage({
  source,
}: {
  source: CubeBuilderSource;
}): ReactElement {
  const navigate = useNavigate();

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
            onActivate: () => void navigate("/collection/cubes"),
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
              <ActionButton
                onClick={() => void navigate("/collection/cubes")}
              >
                Back to Cubes
              </ActionButton>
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
  const navigate = useNavigate();
  const { cube, search } = source;
  const shelfPath =
    cube.mode === "open" ? "/open-play/cubes" : "/collection/cubes";

  const [name, setName] = useState(cube.name);
  const [faceDefinitionId, setFaceDefinitionId] = useState<string | null>(
    cube.faceDefinitionId,
  );
  const [rules, setRules] = useState<CubeRules>(cube.rules);
  const [entries, setEntries] = useState<CubeEntry[]>([...cube.entries]);
  const [isDirty, setIsDirty] = useState(false);
  const [isSaving, setIsSaving] = useState(false);

  const collectionInventory = useWholeInventory(cube.mode === "collection");
  const ownedByPrinting = useMemo(() => {
    const map = new Map<string, number>();
    if (cube.mode !== "collection") return map;
    for (const page of collectionInventory.pages) {
      for (const item of page) {
        if (item.asset.kind !== "card") continue;
        const avail = Number(item.available);
        if (!Number.isSafeInteger(avail) || avail <= 0) continue;
        map.set(
          item.asset.printingId,
          (map.get(item.asset.printingId) ?? 0) + avail,
        );
      }
    }
    return map;
  }, [cube.mode, collectionInventory.pages]);

  // Automatically remove or trim cards the player no longer owns in Collection Cubes.
  useEffect(() => {
    if (
      cube.mode !== "collection" ||
      collectionInventory.isPending ||
      collectionInventory.isAppending ||
      collectionInventory.isExhausted
    ) {
      return;
    }
    const remaining = new Map(ownedByPrinting);
    let removedCopies = 0;
    const nextEntries: CubeEntry[] = [];
    for (const entry of entries) {
      if (unlimitedBasicLandForName(entry.name) !== null) {
        nextEntries.push(entry);
        continue;
      }
      const printingId = entry.printingId ?? null;
      if (!printingId) {
        removedCopies += entry.quantity;
        continue;
      }
      const avail = remaining.get(printingId) ?? 0;
      const keep = Math.min(entry.quantity, avail);
      remaining.set(printingId, avail - keep);
      if (keep < entry.quantity) {
        removedCopies += entry.quantity - keep;
      }
      if (keep > 0) {
        nextEntries.push(
          keep === entry.quantity ? entry : { ...entry, quantity: keep },
        );
      }
    }
    if (removedCopies > 0) {
      setEntries(nextEntries);
      setIsDirty(true);
      toast(
        `Removed ${removedCopies} unowned ${removedCopies === 1 ? "card" : "cards"} from this cube.`,
      );
    }
  }, [
    cube.mode,
    collectionInventory.isPending,
    collectionInventory.isAppending,
    collectionInventory.isExhausted,
    ownedByPrinting,
    entries,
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
  const [previewSearchCard, setPreviewSearchCard] = useState<CubeCard | null>(
    null,
  );
  const [tagInput, setTagInput] = useState("");
  const [copiedExport, setCopiedExport] = useState(false);

  const [dialog, setDialog] = useState<
    null | "rules" | "export" | "leave" | "archive"
  >(null);
  const [isArchiving, setIsArchiving] = useState(false);

  const blocker = useBlocker(isDirty);

  const deckScrollRef = useRef<HTMLDivElement>(null);
  const searchWrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (isCompact) return;
    searchWrapRef.current
      ?.querySelector<HTMLInputElement>("input")
      ?.focus({ preventScroll: true });
  }, [isCompact]);
  const searchListRef = useRef<HTMLDivElement>(null);

  useScrollTopOnChange(deckScrollRef, `${section}|${groupBy}|${sortBy}|${tagFilter}`);

  useEffect(() => {
    if (!isDirty) return;
    const warn = (event: BeforeUnloadEvent): void => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [isDirty]);

  // Global "/" shortcut focuses the card search input.
  useEffect(() => {
    const onSlash = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "/" || event.metaKey || event.ctrlKey || event.altKey) {
        return;
      }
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
      event.preventDefault();
      setPane("search");
      const input =
        searchWrapRef.current?.querySelector<HTMLInputElement>("input");
      input?.focus();
      input?.select();
    };
    window.addEventListener("keydown", onSlash);
    return () => window.removeEventListener("keydown", onSlash);
  }, []);

  const mainEntries = useMemo(
    () => entries.filter((entry) => !isConsideringEntry(entry)),
    [entries],
  );
  const consideringEntries = useMemo(
    () => entries.filter((entry) => isConsideringEntry(entry)),
    [entries],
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
    for (const entry of entries) {
      for (const tag of entry.tags) {
        if (tag !== CONSIDERING_TAG) set.add(tag);
      }
    }
    return [...set].sort((a, b) => a.localeCompare(b));
  }, [entries]);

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

  const selectedEntry = useMemo(
    () => entries.find((entry) => entry.id === selectedId) ?? null,
    [entries, selectedId],
  );
  const [activePrinting, setActivePrinting] = useState<{
    key: string;
    choice: PrintingChoice;
  } | null>(null);
  const activeSelectionKey = previewSearchCard
    ? `search:${previewSearchCard.definitionId}`
    : selectedEntry
      ? `entry:${selectedEntry.id}`
      : null;
  const resolvedPrinting =
    activeSelectionKey && activePrinting?.key === activeSelectionKey
      ? activePrinting.choice
      : null;

  const inspectedCard: CubeCard | null =
    previewSearchCard ?? selectedEntry?.card ?? null;

  const markDirty = (): void => setIsDirty(true);

  const addCardToCube = (
    card: CubeCard,
    targetSection: CubeSection = section,
  ): void => {
    const chosenPrinting =
      activePrinting?.key === `search:${card.definitionId}`
        ? activePrinting.choice
        : null;
    const effectiveCard: CubeCard = chosenPrinting
      ? {
          ...card,
          printingId: chosenPrinting.printingId,
          faceUrl: chosenPrinting.faceUrl ?? card.faceUrl,
          finish: chosenPrinting.finish ?? card.finish ?? null,
          promoTypes: chosenPrinting.promoTypes ?? card.promoTypes ?? null,
        }
      : card;
    const definitionId = effectiveCard.definitionId;
    setPreviewSearchCard(null);
    setEntries((current) => {
      const existing = current.find(
        (entry) => entry.definitionId === definitionId,
      );
      if (existing) {
        setSelectedId(existing.id);
        return current.map((entry) =>
          entry.id === existing.id
            ? {
                ...entry,
                quantity: Math.min(99, entry.quantity + 1),
                printingId: effectiveCard.printingId ?? entry.printingId,
                card: effectiveCard,
              }
            : entry,
        );
      }
      const created: CubeEntry = {
        id: definitionId,
        definitionId,
        printingId: effectiveCard.printingId,
        name: effectiveCard.name,
        quantity: 1,
        tags: targetSection === "considering" ? [CONSIDERING_TAG] : [],
        card: effectiveCard,
      };
      setSelectedId(created.id);
      return [...current, created];
    });
    markDirty();
  };

  const setQuantity = (entryId: string, nextQty: number): void => {
    setEntries((current) => {
      const idx = current.findIndex((e) => e.id === entryId);
      if (idx < 0) return current;
      if (nextQty <= 0) {
        const nextList = current.filter((e) => e.id !== entryId);
        if (selectedId === entryId) {
          const fallback = nextList[idx] ?? nextList[idx - 1] ?? null;
          setSelectedId(fallback?.id ?? null);
        }
        return nextList;
      }
      return current.map((e) =>
        e.id === entryId ? { ...e, quantity: Math.min(99, nextQty) } : e,
      );
    });
    markDirty();
  };

  const adjustQuantity = (entryId: string, delta: number): void => {
    const target = entries.find((e) => e.id === entryId);
    if (!target) return;
    setQuantity(entryId, target.quantity + delta);
  };

  const addTagToSelected = (rawTag: string): void => {
    const cleaned = rawTag.trim().toLowerCase().slice(0, 32);
    if (!cleaned || !selectedEntry) return;
    if (selectedEntry.tags.includes(cleaned)) {
      setTagInput("");
      return;
    }
    setEntries((current) =>
      current.map((e) =>
        e.id === selectedEntry.id ? { ...e, tags: [...e.tags, cleaned] } : e,
      ),
    );
    setTagInput("");
    markDirty();
  };

  const removeTagFromSelected = (tag: string): void => {
    if (!selectedEntry) return;
    setEntries((current) =>
      current.map((e) =>
        e.id === selectedEntry.id
          ? { ...e, tags: e.tags.filter((t) => t !== tag) }
          : e,
      ),
    );
    markDirty();
  };

  // Window-level arrow-key controls matching DeckBuilderPage.
  const handleDeckKeyDown = (event: globalThis.KeyboardEvent): void => {
    if (event.defaultPrevented || dialog !== null) return;
    if (
      event.key !== "ArrowDown" &&
      event.key !== "ArrowUp" &&
      event.key !== "ArrowLeft" &&
      event.key !== "ArrowRight"
    ) {
      return;
    }
    const target = event.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.tagName === "SELECT" ||
        target.isContentEditable ||
        target.closest(
          '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [role="tablist"], [role="radiogroup"]',
        ) ||
        searchWrapRef.current?.contains(target) ||
        searchListRef.current?.contains(target))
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
    if (groups.length === 0) return;

    const flat = groups.flatMap((g) => g.entries);
    const focusEntry = (entryId: string) => {
      setPreviewSearchCard(null);
      setSelectedId(entryId);
      window.requestAnimationFrame(() => {
        const el = deckScrollRef.current?.querySelector<HTMLElement>(
          `[data-entry-id="${CSS.escape(entryId)}"]`,
        );
        el?.scrollIntoView({ block: "nearest", inline: "nearest" });
        const btn = el?.querySelector<HTMLButtonElement>("button[aria-pressed]");
        btn?.focus({ preventScroll: true });
      });
    };

    if (view === "list") {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const curIdx = flat.findIndex((e) => e.id === selectedId);
        const delta = event.key === "ArrowDown" ? 1 : -1;
        const nextIdx =
          curIdx < 0
            ? event.key === "ArrowDown"
              ? 0
              : flat.length - 1
            : (curIdx + delta + flat.length) % flat.length;
        const next = flat[nextIdx];
        if (next) focusEntry(next.id);
        return;
      }
      if (selectedId && (event.key === "ArrowLeft" || event.key === "ArrowRight")) {
        event.preventDefault();
        adjustQuantity(selectedId, event.key === "ArrowRight" ? 1 : -1);
      }
      return;
    }

    // Cards view: Up/Down cycles within group stack, Left/Right jumps between groups.
    event.preventDefault();
    const gIdx = groups.findIndex((g) =>
      g.entries.some((e) => e.id === selectedId),
    );
    const cIdx =
      gIdx >= 0
        ? (groups[gIdx]?.entries.findIndex((e) => e.id === selectedId) ?? 0)
        : -1;
    if (gIdx < 0) {
      const first = groups[0]?.entries[0];
      if (first) focusEntry(first.id);
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const group = groups[gIdx]!;
      const delta = event.key === "ArrowDown" ? 1 : -1;
      const next =
        group.entries[(cIdx + delta + group.entries.length) % group.entries.length];
      if (next) focusEntry(next.id);
    } else {
      const delta = event.key === "ArrowRight" ? 1 : -1;
      const nextGroup = groups[(gIdx + delta + groups.length) % groups.length]!;
      const next =
        nextGroup.entries[Math.min(Math.max(cIdx, 0), nextGroup.entries.length - 1)];
      if (next) focusEntry(next.id);
    }
  };
  const keyHandlerRef = useRef(handleDeckKeyDown);
  keyHandlerRef.current = handleDeckKeyDown;
  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) =>
      keyHandlerRef.current(event);
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  async function handleSave(): Promise<boolean> {
    if (isSaving) return false;
    setIsSaving(true);
    try {
      const res = await source.save({
        name: name.trim() || "Untitled Cube",
        description: cube.description,
        faceDefinitionId,
        rules,
        entries,
      });
      if (res.ok) {
        setIsDirty(false);
        toast.success("Cube saved.");
        return true;
      } else {
        toast.error(res.message);
        return false;
      }
    } finally {
      setIsSaving(false);
    }
  }

  async function handleArchive(): Promise<void> {
    if (isArchiving) return;
    setIsArchiving(true);
    try {
      const res = await source.archive();
      if (res.ok) {
        toast.success("Cube deleted.");
        void navigate(shelfPath, { replace: true });
      } else {
        toast.error(res.message);
      }
    } finally {
      setIsArchiving(false);
    }
  }

  const exportText = useMemo(() => {
    const formatEntry = (entry: CubeEntry): string => {
      const prefix = entry.quantity > 1 ? `${entry.quantity} ` : "";
      const visibleTags = entry.tags.filter((t) => t !== CONSIDERING_TAG);
      const suffix =
        visibleTags.length > 0 ? ` [${visibleTags.join(", ")}]` : "";
      return `${prefix}${entry.name}${suffix}`;
    };
    const mainLines = mainEntries.map(formatEntry);
    const consideringLines = consideringEntries.map(formatEntry);
    if (consideringLines.length === 0) return mainLines.join("\n");
    if (mainLines.length === 0) {
      return ["Considering", ...consideringLines].join("\n");
    }
    return [
      "Main",
      ...mainLines,
      "",
      "Considering",
      ...consideringLines,
    ].join("\n");
  }, [mainEntries, consideringEntries]);

  const leave = (): void => {
    // Never keep an empty cube around when navigating back to the shelf (mirrors DeckBuilderPage).
    if (entries.length === 0) {
      void source.archive().finally(() => {
        void navigate(shelfPath, { replace: true });
      });
      return;
    }
    if (isDirty) setDialog("leave");
    else void navigate(shelfPath);
  };

  return (
    <section className={s.page} aria-label="Cube builder">
      <TaskHeader
        back={{ label: "Cubes", onActivate: leave }}
        title={name}
        onRename={(next) => {
          setName(next);
          markDirty();
        }}
      >
        {!isPlayable && (
          <Tooltip
            text={`• Cubes need at least ${MIN_PLAYABLE_CARDS} cards in Main (${mainCards}/${MIN_PLAYABLE_CARDS}).`}
            body={
              <IssueTooltipList
                items={[
                  `Cubes need at least ${MIN_PLAYABLE_CARDS} cards in Main (${mainCards}/${MIN_PLAYABLE_CARDS}).`,
                ]}
              />
            }
            placement="bottom"
            aria-label={`1 cube issue: needs at least ${MIN_PLAYABLE_CARDS} cards in Main (${mainCards} of ${MIN_PLAYABLE_CARDS})`}
            className={s.pointsPill}
            data-over="true"
          >
            <span>Issues</span>
            <span className={s.issueCount}>1</span>
          </Tooltip>
        )}

        <span className={s.wideOnly}>
          <ActionButton
            treatment="compact-form"
            icon={<SlidersHorizontal />}
            onClick={() => setDialog("rules")}
          >
            Draft rules
          </ActionButton>
        </span>

        <ActionButton
          treatment="compact-form"
          emphasis="primary"
          pending={isSaving}
          pendingPlacement="center"
          disabled={!isDirty || isSaving}
          onClick={() => void handleSave()}
        >
          Save
        </ActionButton>

        <ActionMenu
          label="Cube actions"
          commands={[
            ...(isCompact
              ? [
                  {
                    id: "rules",
                    label: "Draft rules",
                    leading: <SlidersHorizontal />,
                  },
                ]
              : []),
            {
              id: "export",
              label: "Export",
              leading: <Upload />,
              disabled: entries.length === 0,
            },
            {
              id: "archive",
              label: "Delete",
              leading: <Trash2 />,
              danger: true,
              disabled: cube.id === "new",
              dividerBefore: true,
            },
          ]}
          onCommand={(id) => {
            if (id === "rules") setDialog("rules");
            else if (id === "export") {
              setCopiedExport(false);
              setDialog("export");
            } else if (id === "archive") setDialog("archive");
          }}
          trigger={
            <ActionButton
              treatment="compact-form"
              className={s.iconOnly}
              aria-label="Cube actions"
              icon={<MoreVertical />}
            />
          }
        />
      </TaskHeader>

      <div className={s.workbench}>
        <div className={s.panes} data-pane={pane}>
          {/* Left pane: Card Inspector + Tags */}
          <section
            className={`${s.pane} ${s.inspectorPane}`}
            aria-label="Card details"
          >
            <SplitStageBackdrop
              artUrl={toArtCropUrl(
                resolvedPrinting?.faceUrl || inspectedCard?.faceUrl || null,
              )}
            />
            {selectedEntry && !previewSearchCard && (
              <Tooltip
                text={
                  faceDefinitionId === selectedEntry.definitionId
                    ? "Cube showcase card"
                    : "Set as cube showcase card"
                }
                placement="right"
                className={s.faceBadge}
                data-active={
                  faceDefinitionId === selectedEntry.definitionId
                    ? "true"
                    : undefined
                }
                aria-label={
                  faceDefinitionId === selectedEntry.definitionId
                    ? `${selectedEntry.name} is the cube showcase card`
                    : `Set ${selectedEntry.name} as cube showcase card`
                }
                aria-pressed={faceDefinitionId === selectedEntry.definitionId}
                onClick={() => {
                  if (faceDefinitionId === selectedEntry.definitionId) return;
                  setFaceDefinitionId(selectedEntry.definitionId);
                  markDirty();
                }}
              >
                {faceDefinitionId === selectedEntry.definitionId ? (
                  <Check aria-hidden="true" />
                ) : (
                  <ImageJelly aria-hidden="true" />
                )}
              </Tooltip>
            )}
            <div className={s.inspector}>
              {inspectedCard ? (
                <div className={s.inspectorCardMotion}>
                  <CardPreviewStage
                    url={
                      resolvedPrinting?.faceUrl ||
                      inspectedCard.faceUrl ||
                      null
                    }
                    name={inspectedCard.name}
                    finish={
                      resolvedPrinting?.finish ||
                      inspectedCard.finish ||
                      "Nonfoil"
                    }
                    promoTypes={
                      resolvedPrinting?.promoTypes ??
                      inspectedCard.promoTypes ??
                      null
                    }
                    hideFinishTag={!resolvedPrinting && !inspectedCard.finish}
                    size="builder"
                  />
                  {selectedEntry && !previewSearchCard ? (
                    <>
                      <QuantityControl
                        label={`${selectedEntry.name} copies`}
                        treatment="joined"
                        value={String(selectedEntry.quantity)}
                        canDecrease
                        canIncrease={selectedEntry.quantity < 99}
                        removeOnDecrease={selectedEntry.quantity === 1}
                        onDecrease={() => adjustQuantity(selectedEntry.id, -1)}
                        onIncrease={() => adjustQuantity(selectedEntry.id, 1)}
                      />
                      <div className={s.moves}>
                        <ActionButton
                          treatment="compact-form"
                          onClick={() => {
                            const currentlyConsidering =
                              isConsideringEntry(selectedEntry);
                            setEntries((prev) =>
                              prev.map((entry) =>
                                entry.id === selectedEntry.id
                                  ? {
                                      ...entry,
                                      tags: currentlyConsidering
                                        ? entry.tags.filter(
                                            (t) => t !== CONSIDERING_TAG,
                                          )
                                        : [...entry.tags, CONSIDERING_TAG],
                                    }
                                  : entry,
                              ),
                            );
                            markDirty();
                          }}
                        >
                          {isConsideringEntry(selectedEntry)
                            ? "Move to Main"
                            : "Move to Considering"}
                        </ActionButton>
                      </div>
                      <PrintingPicker
                        definitionId={selectedEntry.definitionId}
                        selectedPrintingId={selectedEntry.printingId}
                        currentFaceUrl={inspectedCard.faceUrl}
                        mode={cube.mode === "open" ? "open" : "collection"}
                        onResolveActive={(choice) => {
                          setActivePrinting(
                            choice
                              ? { key: `entry:${selectedEntry.id}`, choice }
                              : null,
                          );
                        }}
                        onSelect={(choice) => {
                          setActivePrinting({
                            key: `entry:${selectedEntry.id}`,
                            choice,
                          });
                          setEntries((current) =>
                            current.map((entry) =>
                              entry.id === selectedEntry.id
                                ? {
                                    ...entry,
                                    printingId: choice.printingId,
                                    ...(entry.card
                                      ? {
                                          card: {
                                            ...entry.card,
                                            printingId: choice.printingId,
                                            faceUrl:
                                              choice.faceUrl ??
                                              entry.card.faceUrl,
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
                          );
                          markDirty();
                        }}
                      />

                      {/* Per-card Cube tags */}
                      <div className={s.tagSection}>
                        {selectedEntry.tags.some(
                          (tag) => tag !== CONSIDERING_TAG,
                        ) && (
                          <div className={s.tagList}>
                            {selectedEntry.tags
                              .filter((tag) => tag !== CONSIDERING_TAG)
                              .map((tag) => (
                                <span key={tag} className={s.tagPill}>
                                  {tag}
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
                              placeholder="Add tag (e.g. fixing, aggro)…"
                              hideLabel
                              treatment="compact-form"
                              value={tagInput}
                              onValueChange={setTagInput}
                            />
                          </div>
                        </form>
                      </div>
                    </>
                  ) : (
                    previewSearchCard && (
                      <>
                        <div className={s.moves}>
                          <div className={s.movePair}>
                            <ActionButton
                              treatment="compact-form"
                              onClick={() =>
                                addCardToCube(previewSearchCard, "main")
                              }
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
                        <PrintingPicker
                          definitionId={previewSearchCard.definitionId}
                          selectedPrintingId={
                            resolvedPrinting?.printingId ??
                            previewSearchCard.printingId
                          }
                          currentFaceUrl={previewSearchCard.faceUrl}
                          mode={cube.mode === "open" ? "open" : "collection"}
                          onResolveActive={(choice) => {
                            setActivePrinting(
                              choice
                                ? {
                                    key: `search:${previewSearchCard.definitionId}`,
                                    choice,
                                  }
                                : null,
                            );
                          }}
                          onSelect={(choice) => {
                            setActivePrinting({
                              key: `search:${previewSearchCard.definitionId}`,
                              choice,
                            });
                          }}
                        />
                      </>
                    )
                  )}
                </div>
              ) : (
                <WorkbenchEmptyCard />
              )}
            </div>
          </section>

          {/* Center pane: Cube List / Cards View */}
          <section
            className={`${s.pane} ${s.deckPane}`}
            aria-label="Cube contents"
          >
            <div className={s.deckHead}>
              <div
                className={s.sectionTabs}
                role="tablist"
                aria-label="Cube sections"
                onKeyDown={(event) => {
                  const order: readonly CubeSection[] = ["main", "considering"];
                  const idx = order.indexOf(section);
                  let nextIdx = -1;
                  if (event.key === "ArrowRight")
                    nextIdx = (idx + 1) % order.length;
                  else if (event.key === "ArrowLeft")
                    nextIdx = (idx - 1 + order.length) % order.length;
                  else if (event.key === "Home") nextIdx = 0;
                  else if (event.key === "End") nextIdx = order.length - 1;
                  if (nextIdx < 0) return;
                  event.preventDefault();
                  const nextSec = order[nextIdx]!;
                  setSection(nextSec);
                  const tabs =
                    event.currentTarget.querySelectorAll<HTMLButtonElement>(
                      '[role="tab"]',
                    );
                  tabs[nextIdx]?.focus();
                }}
              >
                {(
                  [
                    ["main", "Main", mainCards],
                    ["considering", "Considering", consideringCards],
                  ] as const
                ).map(([sec, label, count]) => {
                  const isActive = section === sec;
                  return (
                    <button
                      key={sec}
                      type="button"
                      role="tab"
                      aria-selected={isActive}
                      tabIndex={isActive ? 0 : -1}
                      className={s.sectionTab}
                      onClick={() => setSection(sec)}
                    >
                      <span>{label}</span>
                      <span className={s.sectionCount}>{count}</span>
                      {isActive && (
                        <motion.span
                          layoutId="cube-section-indicator"
                          className={s.sectionIndicator}
                          transition={{
                            type: "spring",
                            stiffness: 520,
                            damping: 38,
                          }}
                          aria-hidden="true"
                        />
                      )}
                    </button>
                  );
                })}
              </div>
              <div className={s.deckControls}>
                <div
                  className={s.viewToggle}
                  role="group"
                  aria-label="View mode"
                >
                  {(
                    [
                      ["list", "List", LayoutList],
                      ["cards", "Cards", RectangleVertical],
                    ] as const
                  ).map(([modeValue, label, Icon]) => (
                    <button
                      key={modeValue}
                      type="button"
                      aria-pressed={view === modeValue}
                      className={s.viewChoice}
                      onClick={() => setView(modeValue)}
                    >
                      {view === modeValue && (
                        <motion.span
                          layoutId="cube-view-pill"
                          className={s.viewChoicePill}
                          transition={{
                            type: "spring",
                            stiffness: 480,
                            damping: 36,
                          }}
                          aria-hidden="true"
                        />
                      )}
                      <span className={s.viewChoiceInner}>
                        <Icon aria-hidden="true" />
                        <span className={s.viewLabel}>{label}</span>
                      </span>
                    </button>
                  ))}
                </div>
                {allTags.length > 0 && (
                  <div className={s.sortBox}>
                    <SelectMenu
                      label="Filter by tag"
                      leadingIcon={<Tag />}
                      value={tagFilter}
                      options={[
                        { value: "all", label: "All tags" },
                        ...allTags.map((t) => ({ value: t, label: t })),
                      ]}
                      onValueChange={setTagFilter}
                    />
                  </div>
                )}
                <div className={s.sortBox}>
                  <SelectMenu
                    label="Group"
                    leadingIcon={<LayerGroup />}
                    value={groupBy}
                    options={GROUP_OPTIONS.map((opt) => ({
                      value: opt.value,
                      label: opt.label,
                    }))}
                    onValueChange={(next) => setGroupBy(next as GroupBy)}
                  />
                </div>
                <div className={s.sortBox}>
                  <SelectMenu
                    label="Sort"
                    leadingIcon={<ArrowUpDown />}
                    value={sortBy}
                    options={SORT_OPTIONS.map((opt) => ({
                      value: opt.value,
                      label: opt.label,
                    }))}
                    onValueChange={(next) => setSortBy(next as SortBy)}
                  />
                </div>
              </div>
            </div>

            <div
              ref={deckScrollRef}
              className={s.deckScroll}
              role="region"
              aria-label="Cube cards"
              tabIndex={0}
            >
              <AnimatePresence mode="wait" initial={false}>
                <motion.div
                  key={section}
                  className={s.deckStage}
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
                >
                  {groups.length === 0 ? (
                    <div className={s.quiet}>
                      <EmptyState
                        title={
                          sectionEntries.length === 0
                            ? section === "considering"
                              ? "No cards in Considering"
                              : "This cube is empty"
                            : "No cards match that tag"
                        }
                        {...(sectionEntries.length > 0 && tagFilter !== "all"
                          ? {
                              action: (
                                <ActionButton
                                  treatment="compact-form"
                                  onClick={() => setTagFilter("all")}
                                >
                                  Show all cards
                                </ActionButton>
                              ),
                            }
                          : {})}
                      />
                    </div>
                  ) : view === "list" ? (
                    groups.map((group) => {
                      const isOpen = !collapsed.includes(group.label);
                      return (
                        <section key={group.label} className={s.group}>
                          <button
                            type="button"
                            className={s.groupHead}
                            aria-expanded={isOpen}
                            onClick={() =>
                              setCollapsed((current) =>
                                current.includes(group.label)
                                  ? current.filter((l) => l !== group.label)
                                  : [...current, group.label],
                              )
                            }
                          >
                            <ChevronDown aria-hidden="true" />
                            <span>{group.label}</span>
                            <span className={s.groupCount}>
                              {group.entries.reduce(
                                (n, e) => n + e.quantity,
                                0,
                              )}
                            </span>
                          </button>
                          {isOpen &&
                            group.entries.map((entry) => {
                              const isSelected =
                                !previewSearchCard && selectedId === entry.id;
                              const visibleTags = entry.tags.filter(
                                (t) => t !== CONSIDERING_TAG,
                              );
                              const subLabel =
                                visibleTags.length > 0
                                  ? visibleTags.join(" · ")
                                  : (entry.card?.type ?? "");
                              return (
                                <div
                                  key={entry.id}
                                  data-entry-id={entry.id}
                                  className={s.listRow}
                                  data-selected={isSelected || undefined}
                                >
                                  <button
                                    type="button"
                                    className={s.rowSelect}
                                    aria-label={`Inspect ${entry.name}`}
                                    aria-pressed={isSelected}
                                    onClick={() => {
                                      setPreviewSearchCard(null);
                                      setSelectedId(entry.id);
                                    }}
                                  />
                                  <div
                                    className={s.inlineStepper}
                                    data-inline-stepper=""
                                  >
                                    <button
                                      type="button"
                                      className={s.inlineStepperBtn}
                                      aria-label={
                                        entry.quantity === 1
                                          ? `Remove ${entry.name}`
                                          : `Remove one ${entry.name}`
                                      }
                                      onClick={() =>
                                        adjustQuantity(entry.id, -1)
                                      }
                                    >
                                      {entry.quantity === 1 ? (
                                        <Trash2 aria-hidden="true" />
                                      ) : (
                                        <Minus aria-hidden="true" />
                                      )}
                                    </button>
                                    <span className={s.inlineStepperCount}>
                                      {entry.quantity}
                                    </span>
                                    <button
                                      type="button"
                                      className={s.inlineStepperBtn}
                                      aria-label={`Add one ${entry.name}`}
                                      onClick={() =>
                                        adjustQuantity(entry.id, 1)
                                      }
                                    >
                                      <Plus aria-hidden="true" />
                                    </button>
                                  </div>
                                  {entry.card?.faceUrl ? (
                                    <img
                                      className={s.thumb}
                                      src={
                                        toArtCropUrl(entry.card.faceUrl) ??
                                        entry.card.faceUrl
                                      }
                                      alt=""
                                      loading="eager"
                                      decoding="async"
                                    />
                                  ) : (
                                    <span
                                      className={s.thumb}
                                      aria-hidden="true"
                                    />
                                  )}
                                  <span className={s.cardName}>
                                    {entry.name}
                                  </span>
                                  <span className={s.cardType}>
                                    {subLabel}
                                  </span>
                                  <span className={s.rowEnd}>
                                    <CardCostPips cost={entry.card?.cost} />
                                  </span>
                                </div>
                              );
                            })}
                        </section>
                      );
                    })
                  ) : (
                    <div className={s.tiles}>
                      {groups.map((group) => {
                        const isOpen = !collapsed.includes(group.label);
                        return (
                          <section key={group.label} className={s.tileGroup}>
                            <button
                              type="button"
                              className={s.groupHead}
                              aria-expanded={isOpen}
                              onClick={() =>
                                setCollapsed((current) =>
                                  current.includes(group.label)
                                    ? current.filter((l) => l !== group.label)
                                    : [...current, group.label],
                                )
                              }
                            >
                              <ChevronDown aria-hidden="true" />
                              <span>{group.label}</span>
                              <span className={s.groupCount}>
                                {group.entries.reduce(
                                  (n, e) => n + e.quantity,
                                  0,
                                )}
                              </span>
                            </button>
                            {isOpen && (
                              <div className={s.cardStack}>
                                {group.entries.map((entry) => {
                                  const isSelected =
                                    !previewSearchCard &&
                                    selectedId === entry.id;
                                  return (
                                    <div
                                      key={entry.id}
                                      data-entry-id={entry.id}
                                      className={s.stackCard}
                                      data-selected={isSelected || undefined}
                                    >
                                      <button
                                        type="button"
                                        className={s.rowSelect}
                                        aria-label={`Inspect ${entry.name}`}
                                        aria-pressed={isSelected}
                                        onClick={() => {
                                          setPreviewSearchCard(null);
                                          setSelectedId(entry.id);
                                        }}
                                      />
                                      {entry.card?.faceUrl ? (
                                        <img
                                          className={s.stackCardImg}
                                          src={entry.card.faceUrl}
                                          alt={entry.name}
                                          loading="eager"
                                          decoding="async"
                                        />
                                      ) : (
                                        <span className={s.stackCardFallback}>
                                          {entry.name}
                                        </span>
                                      )}
                                      <span
                                        className={s.stackQtyBadge}
                                        aria-hidden="true"
                                      >
                                        ×{entry.quantity}
                                      </span>
                                      <div className={s.stackQuickControls}>
                                        <button
                                          type="button"
                                          className={s.stackQuickBtn}
                                          aria-label={
                                            entry.quantity === 1
                                              ? `Remove ${entry.name}`
                                              : `Remove one ${entry.name}`
                                          }
                                          onClick={() =>
                                            adjustQuantity(entry.id, -1)
                                          }
                                        >
                                          {entry.quantity === 1 ? (
                                            <Trash2 aria-hidden="true" />
                                          ) : (
                                            <Minus aria-hidden="true" />
                                          )}
                                        </button>
                                        <span
                                          className={s.stackQuickCount}
                                          aria-hidden="true"
                                        >
                                          {entry.quantity}
                                        </span>
                                        <button
                                          type="button"
                                          className={s.stackQuickBtn}
                                          aria-label={`Add one ${entry.name}`}
                                          onClick={() =>
                                            adjustQuantity(entry.id, 1)
                                          }
                                        >
                                          <Plus aria-hidden="true" />
                                        </button>
                                      </div>
                                    </div>
                                  );
                                })}
                              </div>
                            )}
                          </section>
                        );
                      })}
                    </div>
                  )}
                </motion.div>
              </AnimatePresence>
            </div>
          </section>

          {/* Right pane: Shared Card Search */}
          <CardSearchPane
            query={search.query}
            onQueryChange={search.setQuery}
            color={search.color}
            onColorChange={search.setColor}
            type={search.type}
            onTypeChange={search.setType}
            state={search.state}
            results={search.results.map((card) => ({
              ...card,
              id: card.definitionId,
            }))}
            selectedId={previewSearchCard?.definitionId ?? null}
            searchWrapRef={searchWrapRef}
            searchListRef={searchListRef}
            addLabel={(card) => `Add ${card.name} to cube`}
            onSelect={setPreviewSearchCard}
            onAdd={(card) => addCardToCube(card)}
          />
        </div>
      </div>

      {/* Narrow-viewport bottom pane switcher (matches DeckBuilderPage) */}
      <nav className={s.paneSwitch} aria-label="Builder panels">
        {(
          [
            { id: "deck", label: "Cube" },
            { id: "search", label: "Search" },
            { id: "inspector", label: "Card" },
          ] as const
        ).map((choice) => (
          <button
            key={choice.id}
            type="button"
            className={s.paneChoice}
            aria-pressed={choice.id === pane}
            onClick={() => setPane(choice.id)}
          >
            {choice.label}
          </button>
        ))}
      </nav>

      {/* Draft Rules Modal */}
      <Dialog
        open={dialog === "rules"}
        title="Draft rules"
        onClose={() => setDialog(null)}
        actions={
          <ActionButton
            emphasis="primary"
            treatment="compact-form"
            onClick={() => setDialog(null)}
          >
            Done
          </ActionButton>
        }
      >
        <div className={s.rulesStack}>
          <div className={s.rulesSection}>
            <span className={s.rulesLabel}>Cube format</span>
            <div
              role="group"
              aria-label="Cube format"
              className={s.rulesSegment}
            >
              {(
                [
                  [false, "Standard"],
                  [true, "Commander"],
                ] as const
              ).map(([isCmd, label]) => (
                <button
                  key={label}
                  type="button"
                  aria-pressed={rules.isCommanderCube === isCmd}
                  className={s.rulesSegmentBtn}
                  onClick={() => {
                    setRules((prev) => ({
                      ...prev,
                      isCommanderCube: isCmd,
                      packSize: isCmd ? 20 : 15,
                      picksPerPass: isCmd ? 2 : 1,
                      minDeckSize: isCmd ? 60 : 40,
                      startingLife: isCmd ? 40 : 20,
                    }));
                    markDirty();
                  }}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <div className={s.rulesSection}>
            <span className={s.rulesLabel}>Draft method</span>
            <div
              role="group"
              aria-label="Draft method"
              className={s.rulesSegment}
            >
              {(
                [
                  ["booster_draft", "Booster Draft"],
                  ["sealed", "Sealed"],
                ] as const
              ).map(([method, label]) => (
                <button
                  key={method}
                  type="button"
                  aria-pressed={rules.draftMethod === method}
                  className={s.rulesSegmentBtn}
                  onClick={() => {
                    setRules((prev) => ({
                      ...prev,
                      draftMethod: method,
                    }));
                    markDirty();
                  }}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <div className={s.rulesNumberGrid}>
            <NumericRuleField
              label="Packs per player"
              value={rules.packCount}
              min={1}
              max={12}
              onCommit={(packCount) => {
                setRules((prev) => ({ ...prev, packCount }));
                markDirty();
              }}
            />
            <NumericRuleField
              label="Cards per pack"
              value={rules.packSize}
              min={5}
              max={30}
              onCommit={(packSize) => {
                setRules((prev) => ({ ...prev, packSize }));
                markDirty();
              }}
            />
            {rules.draftMethod === "booster_draft" && (
              <>
                <NumericRuleField
                  label="Picks per pass"
                  value={rules.picksPerPass}
                  min={1}
                  max={4}
                  onCommit={(picksPerPass) => {
                    setRules((prev) => ({ ...prev, picksPerPass }));
                    markDirty();
                  }}
                />
                <NumericRuleField
                  label="Burns per pass"
                  value={rules.burnsPerPass}
                  min={0}
                  max={4}
                  onCommit={(burnsPerPass) => {
                    setRules((prev) => ({ ...prev, burnsPerPass }));
                    markDirty();
                  }}
                />
              </>
            )}
            <NumericRuleField
              label="Minimum deck size"
              value={rules.minDeckSize}
              min={30}
              max={100}
              onCommit={(minDeckSize) => {
                setRules((prev) => ({ ...prev, minDeckSize }));
                markDirty();
              }}
            />
            <NumericRuleField
              label="Starting life"
              value={rules.startingLife}
              min={10}
              max={60}
              onCommit={(startingLife) => {
                setRules((prev) => ({ ...prev, startingLife }));
                markDirty();
              }}
            />
          </div>

          <div className={s.rulesSection}>
            <span className={s.rulesLabel}>Basic lands</span>
            <div
              role="group"
              aria-label="Basic lands"
              className={s.rulesSegment}
            >
              {(
                [
                  [true, "Unlimited"],
                  [false, "Drafted only"],
                ] as const
              ).map(([unlimited, label]) => (
                <button
                  key={label}
                  type="button"
                  aria-pressed={rules.unlimitedBasicLands === unlimited}
                  className={s.rulesSegmentBtn}
                  onClick={() => {
                    setRules((prev) => ({
                      ...prev,
                      unlimitedBasicLands: unlimited,
                    }));
                    markDirty();
                  }}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        </div>
      </Dialog>

      {/* Export List Modal (matches DeckBuilderPage) */}
      <Dialog
        open={dialog === "export"}
        title="Export cube"
        onClose={() => setDialog(null)}
        actions={
          <ActionButton
            emphasis="primary"
            treatment="compact-form"
            disabled={!exportText}
            onClick={() => {
              void saveTextFile(
                textFileName(name, "cube"),
                exportText,
              ).then((outcome) => {
                if (outcome === "saved") toast.success("Cube list saved.");
                if (outcome === "failed")
                  toast.error("Couldn't save the file.");
              });
            }}
          >
            Download .txt
          </ActionButton>
        }
      >
        <div className={s.exportBox}>
          <button
            type="button"
            className={s.exportCopy}
            aria-label={copiedExport ? "Copied cube list" : "Copy cube list"}
            data-copied={copiedExport ? "true" : undefined}
            disabled={!exportText}
            onClick={() => {
              void navigator.clipboard.writeText(exportText);
              setCopiedExport(true);
              window.setTimeout(() => setCopiedExport(false), 1800);
            }}
          >
            {copiedExport ? (
              <Check aria-hidden="true" />
            ) : (
              <Copy aria-hidden="true" />
            )}
          </button>
          <textarea
            readOnly
            className={s.exportText}
            aria-label="Cube list"
            value={exportText || "No cards yet."}
            onFocus={(event) => event.currentTarget.select()}
          />
        </div>
      </Dialog>

      {/* Unsaved Changes Confirmation */}
      <UnsavedChangesDialog
        open={dialog === "leave" || blocker.state === "blocked"}
        itemName={name.trim() || "Untitled"}
        isSaving={isSaving}
        onClose={() => {
          setDialog(null);
          if (blocker.state === "blocked") blocker.reset();
        }}
        onDiscard={() => {
          setIsDirty(false);
          if (blocker.state === "blocked") blocker.proceed();
          else void navigate(shelfPath);
        }}
        onSave={() =>
          void handleSave().then((isSaved) => {
            if (!isSaved) {
              setDialog(null);
              if (blocker.state === "blocked") blocker.reset();
              return;
            }
            if (blocker.state === "blocked") blocker.proceed();
            else void navigate(shelfPath);
          })
        }
      />

      {/* Delete Confirmation (matches DeckBuilderPage) */}
      <ConfirmationDialog
        open={dialog === "archive"}
        appearance="lobby"
        tone="danger"
        title="Delete cube?"
        description={`Delete ${name}? This cannot be undone.`}
        cancelLabel="Cancel"
        confirmLabel="Delete"
        onCancel={() => {
          if (!isArchiving) setDialog(null);
        }}
        onConfirm={() => void handleArchive()}
      />
    </section>
  );
}

/**
 * UI_STATUS: NEEDS REWORK — POOR DESIGN (DO NOT USE AS A DESIGN REFERENCE).
 * User review: Clicking the Cubes tab currently drops straight into the full builder inside the
 * shell instead of a Cube Shelf (matching DeckShelfPage's atmospheric 3D boxes) opening into a
 * DeckBuilderPage-quality editor.
 */
import {
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useNavigate } from "react-router-dom";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowUpDown,
  Copy,
  Download,
  LayoutList,
  MagicCard,
  Minus,
  MoreVertical,
  Plus,
  RectangleVertical,
  Settings,
  SlidersHorizontal,
  Tag,
  Trash2,
  Upload,
  X,
} from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  Dialog,
  EmptyState,
  SelectMenu,
  SettingSwitch,
  SplitStageBackdrop,
  TextField,
  Tooltip,
  toast,
} from "@spellwake/ui";
import type { CubeMode, CubeRules } from "@spellwake/application-contracts";
import { ColorSelector } from "../../components/ColorSelector";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { TaskHeader } from "../../components/shell/TaskHeader";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { parseCubeCobraList } from "../../data/cube-importer";
import { toArtCropUrl } from "../../data/scryfall-images";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import * as s from "../builder/builder.css";

const MIN_PLAYABLE_CARDS = 180;

const TYPES = [
  "All types",
  "Creature",
  "Instant",
  "Sorcery",
  "Artifact",
  "Enchantment",
  "Planeswalker",
  "Land",
] as const;

type GroupBy = "type" | "color" | "mana" | "tag";
type ViewMode = "list" | "cards";

const GROUP_OPTIONS: readonly { value: GroupBy; label: string }[] = [
  { value: "type", label: "Type" },
  { value: "color", label: "Color" },
  { value: "mana", label: "Mana value" },
  { value: "tag", label: "Tag" },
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
    } else if (groupBy === "color") {
      push(colorBucketOf(entry.card?.colors ?? []), entry);
    } else if (groupBy === "mana") {
      const mv = entry.card?.manaValue ?? 0;
      push(mv >= 6 ? "6+" : String(mv), entry);
    } else {
      const tag = entry.tags[0] ?? "Untagged";
      push(tag, entry);
    }
  }
  return [...buckets.entries()]
    .map(([label, list]) => ({
      label,
      entries: [...list].sort((a, b) => a.name.localeCompare(b.name)),
    }))
    .sort((a, b) => a.label.localeCompare(b.label));
}

function ManaPips({ cost }: { cost: readonly string[] }): ReactElement | null {
  if (cost.length === 0) return null;
  return (
    <span className={s.cost} aria-hidden="true">
      {cost.map((symbol, index) => (
        <img
          key={`${symbol}-${index}`}
          src={manaSymbolUrl(symbol)}
          alt=""
          width={14}
          height={14}
        />
      ))}
    </span>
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
        <TaskHeader
          back={{ label: "Cubes", onActivate: () => void navigate(-1) }}
          title="Cube"
        />
        <div className={s.quiet} style={{ flex: 1 }}>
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

  const [view, setView] = useState<ViewMode>("list");
  const [groupBy, setGroupBy] = useState<GroupBy>("type");
  const [tagFilter, setTagFilter] = useState<string>("all");
  const [pane, setPane] = useState<"deck" | "search">("deck");
  const [selectedId, setSelectedId] = useState<string | null>(
    cube.entries[0]?.id ?? null,
  );
  const [previewSearchCard, setPreviewSearchCard] = useState<CubeCard | null>(
    null,
  );
  const [tagInput, setTagInput] = useState("");
  const [highlightedSearchIdx, setHighlightedSearchIdx] = useState(0);

  const [dialog, setDialog] = useState<
    null | "rules" | "import" | "export" | "leave" | "archive"
  >(null);
  const [importText, setImportText] = useState("");
  const [isImporting, setIsImporting] = useState(false);
  const [isArchiving, setIsArchiving] = useState(false);

  const deckScrollRef = useRef<HTMLDivElement>(null);
  const searchWrapRef = useRef<HTMLDivElement>(null);
  const searchListRef = useRef<HTMLDivElement>(null);

  useScrollTopOnChange(
    searchListRef,
    `${search.query}|${search.color}|${search.type}`,
  );
  useScrollTopOnChange(deckScrollRef, `${groupBy}|${tagFilter}`);

  useEffect(() => {
    setHighlightedSearchIdx(0);
  }, [search.query, search.results.length]);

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

  const totalCards = useMemo(
    () => entries.reduce((sum, entry) => sum + entry.quantity, 0),
    [entries],
  );
  const isPlayable = totalCards >= MIN_PLAYABLE_CARDS;

  const allTags = useMemo(() => {
    const set = new Set<string>();
    for (const entry of entries) {
      for (const tag of entry.tags) set.add(tag);
    }
    return [...set].sort((a, b) => a.localeCompare(b));
  }, [entries]);

  const deferredTagFilter = useDeferredValue(tagFilter);
  const filteredEntries = useMemo(() => {
    if (deferredTagFilter === "all") return entries;
    return entries.filter((entry) => entry.tags.includes(deferredTagFilter));
  }, [entries, deferredTagFilter]);

  const groups = useMemo(
    () => groupEntries(filteredEntries, groupBy),
    [filteredEntries, groupBy],
  );

  const selectedEntry = useMemo(
    () => entries.find((entry) => entry.id === selectedId) ?? null,
    [entries, selectedId],
  );

  const inspectedCard: CubeCard | null =
    previewSearchCard ?? selectedEntry?.card ?? null;

  const markDirty = (): void => setIsDirty(true);

  const addCardToCube = (card: CubeCard): void => {
    const definitionId = card.definitionId;
    setPreviewSearchCard(null);
    setEntries((current) => {
      const existing = current.find(
        (entry) => entry.definitionId === definitionId,
      );
      if (existing) {
        setSelectedId(existing.id);
        return current.map((entry) =>
          entry.id === existing.id
            ? { ...entry, quantity: Math.min(99, entry.quantity + 1), card }
            : entry,
        );
      }
      const created: CubeEntry = {
        id: definitionId,
        definitionId,
        printingId: card.printingId,
        name: card.name,
        quantity: 1,
        tags: [],
        card,
      };
      setSelectedId(created.id);
      return [...current, created];
    });
    markDirty();
  };

  const adjustQuantity = (entryId: string, delta: number): void => {
    setEntries((current) => {
      const idx = current.findIndex((e) => e.id === entryId);
      if (idx < 0) return current;
      const target = current[idx]!;
      const nextQty = target.quantity + delta;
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

  async function handleSave(): Promise<void> {
    if (isSaving) return;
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
      } else {
        toast.error(res.message);
      }
    } finally {
      setIsSaving(false);
    }
  }

  async function handleImport(): Promise<void> {
    if (!importText.trim() || isImporting) return;
    setIsImporting(true);
    try {
      const res = await source.importText(importText.trim());
      if (res.ok) {
        setEntries(res.entries);
        setSelectedId(res.entries[0]?.id ?? null);
        setIsDirty(true);
        setDialog(null);
        setImportText("");
        toast.success(`Imported ${res.entries.length} cards.`);
      } else {
        toast.error(res.message);
      }
    } finally {
      setIsImporting(false);
    }
  }

  async function handleArchive(): Promise<void> {
    if (isArchiving) return;
    setIsArchiving(true);
    try {
      const res = await source.archive();
      if (res.ok) {
        toast.success("Cube archived.");
        void navigate(shelfPath, { replace: true });
      } else {
        toast.error(res.message);
      }
    } finally {
      setIsArchiving(false);
    }
  }

  const exportText = useMemo(
    () =>
      entries
        .map((entry) => {
          const prefix = entry.quantity > 1 ? `${entry.quantity} ` : "";
          const suffix =
            entry.tags.length > 0 ? ` [${entry.tags.join(", ")}]` : "";
          return `${prefix}${entry.name}${suffix}`;
        })
        .join("\n"),
    [entries],
  );

  const parsedImportPreview = useMemo(
    () => (importText.trim() ? parseCubeCobraList(importText) : null),
    [importText],
  );

  const leave = (): void => {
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
        <Tooltip
          text={
            isPlayable
              ? `${totalCards} cards · ready to host`
              : `${totalCards} / ${MIN_PLAYABLE_CARDS} cards needed to host`
          }
          placement="bottom"
          className={s.pointsPill}
          data-over={isPlayable ? "false" : "true"}
        >
          <span>{totalCards} cards</span>
        </Tooltip>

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
            { id: "rules", label: "Draft rules", leading: <Settings /> },
            {
              id: "import",
              label: "Import list",
              leading: <Upload />,
              dividerBefore: true,
            },
            { id: "export", label: "Export list", leading: <Download /> },
            {
              id: "archive",
              label: "Archive cube",
              leading: <Trash2 />,
              danger: true,
              dividerBefore: true,
            },
          ]}
          onCommand={(id) => {
            if (id === "rules") setDialog("rules");
            else if (id === "import") setDialog("import");
            else if (id === "export") setDialog("export");
            else if (id === "archive") setDialog("archive");
          }}
          trigger={
            <ActionButton
              treatment="compact-form"
              className={s.iconOnly}
              aria-label="More cube actions"
              icon={<MoreVertical />}
            />
          }
        />
      </TaskHeader>

      <div className={s.workbench}>
        <div className={s.paneSwitch} role="tablist" aria-label="Builder panes">
          <button
            type="button"
            role="tab"
            aria-selected={pane === "deck"}
            className={s.paneChoice}
            onClick={() => setPane("deck")}
          >
            Cube ({totalCards})
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={pane === "search"}
            className={s.paneChoice}
            onClick={() => setPane("search")}
          >
            Add cards
          </button>
        </div>

        <div className={s.panes} data-pane={pane}>
          {/* Left pane: Card Inspector + Tags */}
          <aside
            className={`${s.pane} ${s.inspectorPane}`}
            aria-label="Card details"
          >
            <SplitStageBackdrop
              artUrl={toArtCropUrl(inspectedCard?.faceUrl ?? null)}
            />
            <div className={s.inspector}>
              {inspectedCard ? (
                <div className={s.inspectorCardMotion}>
                  <div className={s.faceWrap}>
                    <CardPreviewStage
                      url={inspectedCard.faceUrl ?? null}
                      name={inspectedCard.name}
                      finish="nonfoil"
                      size="default"
                    />
                  </div>
                  {selectedEntry && !previewSearchCard && (
                    <>
                      <div className={s.moves}>
                        <div className={s.movePair}>
                          <ActionButton
                            treatment="compact-form"
                            icon={<Minus />}
                            onClick={() => adjustQuantity(selectedEntry.id, -1)}
                          >
                            Remove
                          </ActionButton>
                          <ActionButton
                            treatment="compact-form"
                            icon={<Plus />}
                            onClick={() => adjustQuantity(selectedEntry.id, 1)}
                          >
                            Add copy
                          </ActionButton>
                        </div>
                        <ActionButton
                          treatment="compact-form"
                          className={s.faceCard}
                          disabled={
                            faceDefinitionId === selectedEntry.definitionId
                          }
                          onClick={() => {
                            setFaceDefinitionId(selectedEntry.definitionId);
                            markDirty();
                            toast.success("Showcase card updated.");
                          }}
                        >
                          {faceDefinitionId === selectedEntry.definitionId
                            ? "Showcase card"
                            : "Set as showcase card"}
                        </ActionButton>
                      </div>

                      {/* Per-card Cube tags */}
                      <div
                        style={{
                          display: "flex",
                          flexDirection: "column",
                          gap: "8px",
                          marginTop: "14px",
                          width: "100%",
                        }}
                      >
                        <div
                          style={{
                            display: "flex",
                            flexWrap: "wrap",
                            gap: "6px",
                          }}
                        >
                          {selectedEntry.tags.map((tag) => (
                            <span
                              key={tag}
                              style={{
                                display: "inline-flex",
                                alignItems: "center",
                                gap: "5px",
                                padding: "3px 9px",
                                borderRadius: "999px",
                                border: "1px solid rgba(215, 183, 124, 0.36)",
                                background: "rgba(65, 48, 29, 0.38)",
                                fontSize: "12px",
                                color: "#f0dfc0",
                              }}
                            >
                              {tag}
                              <button
                                type="button"
                                aria-label={`Remove ${tag} tag`}
                                onClick={() => removeTagFromSelected(tag)}
                                style={{
                                  appearance: "none",
                                  border: 0,
                                  background: "transparent",
                                  color: "inherit",
                                  cursor: "pointer",
                                  padding: 0,
                                  display: "inline-flex",
                                }}
                              >
                                <X size={12} aria-hidden="true" />
                              </button>
                            </span>
                          ))}
                        </div>
                        <form
                          onSubmit={(event) => {
                            event.preventDefault();
                            addTagToSelected(tagInput);
                          }}
                        >
                          <TextField
                            label="Add tag"
                            placeholder="Add tag (e.g. fixing, aggro)…"
                            hideLabel
                            treatment="compact-form"
                            value={tagInput}
                            onValueChange={setTagInput}
                          />
                        </form>
                      </div>
                    </>
                  )}
                </div>
              ) : (
                <div className={s.inspectorEmpty}>
                  <div className={s.inspectorEmptyContent}>
                    <div className={s.inspectorCardGhost} aria-hidden="true">
                      <div className={s.inspectorGhostTitleBar} />
                      <div className={s.inspectorGhostArt} />
                      <div className={s.inspectorGhostTypeBar} />
                      <div className={s.inspectorGhostRules}>
                        <div className={s.inspectorGhostLine} />
                        <div className={s.inspectorGhostLine} />
                      </div>
                    </div>
                    <p className={s.inspectorEmptyLabel}>
                      Select a card to inspect
                    </p>
                  </div>
                </div>
              )}
            </div>
          </aside>

          {/* Center pane: Cube List / Cards View */}
          <section
            className={`${s.pane} ${s.deckPane}`}
            aria-label="Cube contents"
            data-active={pane === "deck" || undefined}
          >
            <div className={s.deckHead}>
              <div className={s.sectionTabs}>
                <span className={s.sectionTab} aria-selected="true">
                  Cube
                  <span className={s.sectionCount}>{totalCards}</span>
                </span>
              </div>
              <div className={s.deckControls}>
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
                    label="Group by"
                    leadingIcon={<ArrowUpDown />}
                    value={groupBy}
                    options={GROUP_OPTIONS}
                    onValueChange={(value) => setGroupBy(value as GroupBy)}
                  />
                </div>
                <div
                  className={s.viewToggle}
                  role="radiogroup"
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
                      role="radio"
                      aria-checked={view === modeValue}
                      className={s.viewChoice}
                      onClick={() => setView(modeValue)}
                    >
                      {view === modeValue && (
                        <motion.span
                          layoutId="cube-view-pill"
                          className={s.viewChoicePill}
                          aria-hidden="true"
                        />
                      )}
                      <span className={s.viewChoiceInner}>
                        <Icon size={15} aria-hidden="true" />
                        <span className={s.viewLabel}>{label}</span>
                      </span>
                    </button>
                  ))}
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
              {groups.length === 0 ? (
                <div className={s.quiet}>
                  <EmptyState
                    title={
                      entries.length === 0
                        ? "This cube is empty"
                        : "No cards match that tag"
                    }
                    {...(entries.length === 0
                      ? {
                          description:
                            "Search on the right or import a CubeCobra list.",
                        }
                      : {})}
                    action={
                      entries.length === 0 ? (
                        <ActionButton
                          treatment="compact-form"
                          icon={<Upload />}
                          onClick={() => setDialog("import")}
                        >
                          Import list
                        </ActionButton>
                      ) : (
                        <ActionButton
                          treatment="compact-form"
                          onClick={() => setTagFilter("all")}
                        >
                          Show all cards
                        </ActionButton>
                      )
                    }
                  />
                </div>
              ) : view === "list" ? (
                <div className={s.deckStage}>
                  {groups.map((group) => (
                    <section key={group.label} className={s.group}>
                      <h3 className={s.groupHead}>
                        <span>{group.label}</span>
                        <span className={s.groupCount}>
                          {group.entries.reduce((n, e) => n + e.quantity, 0)}
                        </span>
                      </h3>
                      {group.entries.map((entry) => {
                        const isSelected =
                          !previewSearchCard && selectedId === entry.id;
                        return (
                          <div
                            key={entry.id}
                            data-entry-id={entry.id}
                            className={s.listRow}
                            data-selected={isSelected || undefined}
                          >
                            <div className={s.inlineStepper}>
                              <button
                                type="button"
                                className={s.inlineStepperBtn}
                                aria-label={`Remove one ${entry.name}`}
                                onClick={() => adjustQuantity(entry.id, -1)}
                              >
                                <Minus size={12} aria-hidden="true" />
                              </button>
                              <span className={s.inlineStepperCount}>
                                {entry.quantity}
                              </span>
                              <button
                                type="button"
                                className={s.inlineStepperBtn}
                                aria-label={`Add one ${entry.name}`}
                                onClick={() => adjustQuantity(entry.id, 1)}
                              >
                                <Plus size={12} aria-hidden="true" />
                              </button>
                            </div>
                            <button
                              type="button"
                              className={s.rowSelect}
                              aria-pressed={isSelected}
                              onClick={() => {
                                setPreviewSearchCard(null);
                                setSelectedId(entry.id);
                              }}
                            >
                              {entry.card?.faceUrl && (
                                <img
                                  className={s.thumb}
                                  src={toArtCropUrl(entry.card.faceUrl) ?? entry.card.faceUrl}
                                  alt=""
                                />
                              )}
                              <span className={s.cardName}>{entry.name}</span>
                              {entry.tags.length > 0 && (
                                <span className={s.cardType}>
                                  {entry.tags.join(" · ")}
                                </span>
                              )}
                              <span className={s.rowEnd}>
                                <ManaPips cost={entry.card?.cost ?? []} />
                              </span>
                            </button>
                          </div>
                        );
                      })}
                    </section>
                  ))}
                </div>
              ) : (
                <div className={s.tiles}>
                  {groups.map((group) => (
                    <section key={group.label} className={s.tileGroup}>
                      <h3 className={s.groupHead}>
                        <span>{group.label}</span>
                        <span className={s.groupCount}>
                          {group.entries.reduce((n, e) => n + e.quantity, 0)}
                        </span>
                      </h3>
                      <div className={s.cardStack}>
                        {group.entries.map((entry) => {
                          const isSelected =
                            !previewSearchCard && selectedId === entry.id;
                          return (
                            <div
                              key={entry.id}
                              data-entry-id={entry.id}
                              className={s.stackCard}
                              data-selected={isSelected || undefined}
                            >
                              <button
                                type="button"
                                aria-pressed={isSelected}
                                onClick={() => {
                                  setPreviewSearchCard(null);
                                  setSelectedId(entry.id);
                                }}
                                style={{
                                  appearance: "none",
                                  border: 0,
                                  padding: 0,
                                  background: "none",
                                  width: "100%",
                                  cursor: "pointer",
                                }}
                              >
                                {entry.card?.faceUrl ? (
                                  <img
                                    className={s.stackCardImg}
                                    src={entry.card.faceUrl}
                                    alt={entry.name}
                                    loading="lazy"
                                  />
                                ) : (
                                  <span className={s.stackCardFallback}>
                                    {entry.name}
                                  </span>
                                )}
                              </button>
                              {entry.quantity > 1 && (
                                <span className={s.stackQtyPill}>
                                  ×{entry.quantity}
                                </span>
                              )}
                            </div>
                          );
                        })}
                      </div>
                    </section>
                  ))}
                </div>
              )}
            </div>
          </section>

          {/* Right pane: Real Card Search */}
          <aside
            className={`${s.pane} ${s.searchPane}`}
            aria-label="Add cards"
            data-active={pane === "search" || undefined}
            onKeyDown={(event) => {
              if (search.results.length === 0) return;
              if (event.key === "ArrowDown" || event.key === "ArrowUp") {
                event.preventDefault();
                const delta = event.key === "ArrowDown" ? 1 : -1;
                const nextIdx =
                  (highlightedSearchIdx + delta + search.results.length) %
                  search.results.length;
                setHighlightedSearchIdx(nextIdx);
                const nextCard = search.results[nextIdx];
                if (nextCard) setPreviewSearchCard(nextCard);
              } else if (event.key === "Enter") {
                const chosen = search.results[highlightedSearchIdx];
                if (chosen) {
                  event.preventDefault();
                  addCardToCube(chosen);
                }
              }
            }}
          >
            <div ref={searchWrapRef} className={s.searchHead}>
              <div className={s.searchInputWrap}>
                <TextField
                  type="search"
                  label="Search cards"
                  placeholder="Search cards…"
                  value={search.query}
                  onValueChange={search.setQuery}
                  hideLabel
                  treatment="compact-form"
                />
                {search.query.length === 0 && (
                  <kbd className={s.searchKbd} aria-hidden="true">
                    /
                  </kbd>
                )}
              </div>
              <div className={s.filters}>
                <span className={s.filterBox}>
                  <ColorSelector
                    value={search.color}
                    onValueChange={search.setColor}
                  />
                </span>
                <span className={s.filterBox}>
                  <SelectMenu
                    label="Type"
                    leadingIcon={<MagicCard />}
                    value={search.type}
                    options={TYPES.map((value) => ({ value, label: value }))}
                    onValueChange={search.setType}
                  />
                </span>
              </div>
            </div>

            <div
              ref={searchListRef}
              className={s.searchScroll}
              role="region"
              aria-label="Search results"
              tabIndex={0}
            >
              {search.state === "idle" ? (
                <div className={s.quiet}>
                  <EmptyState
                    illustration="search"
                    title="Search by card name"
                  />
                </div>
              ) : search.state === "loading" ? (
                <div className={s.quiet}>
                  <EmblemLoader label="Searching cards" size="sm" />
                </div>
              ) : search.results.length === 0 ? (
                <div className={s.quiet}>
                  <EmptyState title="No cards found" />
                </div>
              ) : (
                search.results.map((card, index) => (
                  <div
                    key={`${card.definitionId ?? card.name}-${index}`}
                    className={s.result}
                    data-highlighted={
                      index === highlightedSearchIdx || undefined
                    }
                    onMouseEnter={() => {
                      setHighlightedSearchIdx(index);
                      setPreviewSearchCard(card);
                    }}
                  >
                    {card.faceUrl && (
                      <img
                        className={s.resultArt}
                        src={toArtCropUrl(card.faceUrl) ?? card.faceUrl}
                        alt=""
                        loading="lazy"
                      />
                    )}
                    <div className={s.resultMeta}>
                      <span className={s.resultName}>{card.name}</span>
                      <span className={s.resultType}>{card.type}</span>
                    </div>
                    <button
                      type="button"
                      className={s.add}
                      aria-label={`Add ${card.name} to cube`}
                      onClick={() => addCardToCube(card)}
                    >
                      <Plus size={15} aria-hidden="true" />
                    </button>
                  </div>
                ))
              )}
            </div>
          </aside>
        </div>
      </div>

      {/* Draft Rules Modal (mirrors Deck Builder's Appearance modal placement) */}
      <Dialog
        open={dialog === "rules"}
        title="Draft rules"
        subtitle="Default pack structure and deckbuilding rules for this cube."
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
        <div style={{ display: "flex", flexDirection: "column", gap: "14px" }}>
          <SelectMenu
            label="Draft method"
            value={rules.draftMethod}
            options={[
              { value: "booster_draft", label: "Booster Draft" },
              { value: "sealed", label: "Sealed" },
            ]}
            onValueChange={(value) => {
              setRules((prev) => ({
                ...prev,
                draftMethod:
                  value === "sealed" ? "sealed" : "booster_draft",
              }));
              markDirty();
            }}
          />
          <div
            style={{
              display: "grid",
              gridTemplateColumns: "1fr 1fr",
              gap: "12px",
            }}
          >
            <TextField
              label="Packs per player"
              type="number"
              treatment="compact-form"
              value={String(rules.packCount)}
              onValueChange={(v) => {
                const n = Number.parseInt(v, 10);
                if (!Number.isNaN(n)) {
                  setRules((prev) => ({
                    ...prev,
                    packCount: Math.max(1, Math.min(12, n)),
                  }));
                  markDirty();
                }
              }}
            />
            <TextField
              label="Cards per pack"
              type="number"
              treatment="compact-form"
              value={String(rules.packSize)}
              onValueChange={(v) => {
                const n = Number.parseInt(v, 10);
                if (!Number.isNaN(n)) {
                  setRules((prev) => ({
                    ...prev,
                    packSize: Math.max(5, Math.min(30, n)),
                  }));
                  markDirty();
                }
              }}
            />
            <TextField
              label="Picks per pass"
              type="number"
              treatment="compact-form"
              value={String(rules.picksPerPass)}
              onValueChange={(v) => {
                const n = Number.parseInt(v, 10);
                if (!Number.isNaN(n)) {
                  setRules((prev) => ({
                    ...prev,
                    picksPerPass: Math.max(1, Math.min(4, n)),
                  }));
                  markDirty();
                }
              }}
            />
            <TextField
              label="Burns per pass"
              type="number"
              treatment="compact-form"
              value={String(rules.burnsPerPass)}
              onValueChange={(v) => {
                const n = Number.parseInt(v, 10);
                if (!Number.isNaN(n)) {
                  setRules((prev) => ({
                    ...prev,
                    burnsPerPass: Math.max(0, Math.min(4, n)),
                  }));
                  markDirty();
                }
              }}
            />
            <TextField
              label="Minimum deck size"
              type="number"
              treatment="compact-form"
              value={String(rules.minDeckSize)}
              onValueChange={(v) => {
                const n = Number.parseInt(v, 10);
                if (!Number.isNaN(n)) {
                  setRules((prev) => ({
                    ...prev,
                    minDeckSize: Math.max(30, Math.min(100, n)),
                  }));
                  markDirty();
                }
              }}
            />
            <TextField
              label="Starting life"
              type="number"
              treatment="compact-form"
              value={String(rules.startingLife)}
              onValueChange={(v) => {
                const n = Number.parseInt(v, 10);
                if (!Number.isNaN(n)) {
                  setRules((prev) => ({
                    ...prev,
                    startingLife: Math.max(10, Math.min(60, n)),
                  }));
                  markDirty();
                }
              }}
            />
          </div>
          <SettingSwitch
            label="Commander Cube (20-card packs, 2 picks per pass)"
            checked={rules.isCommanderCube}
            onCheckedChange={(checked) => {
              setRules((prev) => ({
                ...prev,
                isCommanderCube: checked,
                packSize: checked ? 20 : 15,
                picksPerPass: checked ? 2 : 1,
                minDeckSize: checked ? 60 : 40,
                startingLife: checked ? 40 : 20,
              }));
              markDirty();
            }}
          />
          <SettingSwitch
            label="Unlimited basic lands (disable for Desert Cubes)"
            checked={rules.unlimitedBasicLands}
            onCheckedChange={(checked) => {
              setRules((prev) => ({ ...prev, unlimitedBasicLands: checked }));
              markDirty();
            }}
          />
        </div>
      </Dialog>

      {/* Import List Modal */}
      <Dialog
        open={dialog === "import"}
        title="Import cube list"
        subtitle="Replaces current entries with a CubeCobra or plain-text list."
        onClose={() => {
          if (!isImporting) setDialog(null);
        }}
        actions={
          <>
            <ActionButton
              treatment="compact-form"
              disabled={isImporting}
              onClick={() => setDialog(null)}
            >
              Cancel
            </ActionButton>
            <ActionButton
              emphasis="primary"
              treatment="compact-form"
              pending={isImporting}
              disabled={!importText.trim() || isImporting}
              onClick={() => void handleImport()}
            >
              Import
            </ActionButton>
          </>
        }
      >
        <div style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
          <textarea
            aria-label="Cube list"
            placeholder={"1 Black Lotus\n1 Ancestral Recall\n1 Lightning Bolt"}
            value={importText}
            onChange={(event) => setImportText(event.target.value)}
            rows={10}
            style={{
              width: "100%",
              padding: "10px 12px",
              borderRadius: "8px",
              border: "1px solid rgba(205, 196, 176, 0.28)",
              background: "rgba(12, 16, 23, 0.72)",
              color: "#eee7db",
              fontFamily: "inherit",
              fontSize: "14px",
              lineHeight: 1.45,
              resize: "vertical",
            }}
          />
          {parsedImportPreview && (
            <p style={{ margin: 0, fontSize: "13px", opacity: 0.78 }}>
              {parsedImportPreview.totalCount}{" "}
              {parsedImportPreview.totalCount === 1 ? "card" : "cards"} detected
            </p>
          )}
        </div>
      </Dialog>

      {/* Export List Modal */}
      <Dialog
        open={dialog === "export"}
        title="Export cube"
        onClose={() => setDialog(null)}
        actions={
          <ActionButton
            emphasis="primary"
            treatment="compact-form"
            icon={<Copy />}
            onClick={() => {
              void navigator.clipboard.writeText(exportText);
              toast.success("Cube list copied.");
            }}
          >
            Copy list
          </ActionButton>
        }
      >
        <div className={s.exportBox}>
          <pre className={s.exportText}>{exportText || "No cards yet."}</pre>
        </div>
      </Dialog>

      {/* Unsaved Changes Confirmation */}
      <Dialog
        open={dialog === "leave"}
        title="Unsaved changes"
        subtitle="Leave without saving your changes to this cube?"
        onClose={() => setDialog(null)}
        actions={
          <>
            <ActionButton
              treatment="compact-form"
              onClick={() => setDialog(null)}
            >
              Stay
            </ActionButton>
            <ActionButton
              emphasis="primary"
              treatment="compact-form"
              onClick={() => void navigate(shelfPath)}
            >
              Leave
            </ActionButton>
          </>
        }
      >
        <AnimatePresence />
      </Dialog>

      {/* Archive Confirmation */}
      <Dialog
        open={dialog === "archive"}
        title="Archive cube"
        subtitle={`Remove "${name}" from your cubes?`}
        onClose={() => {
          if (!isArchiving) setDialog(null);
        }}
        actions={
          <>
            <ActionButton
              treatment="compact-form"
              disabled={isArchiving}
              onClick={() => setDialog(null)}
            >
              Cancel
            </ActionButton>
            <ActionButton
              emphasis="primary"
              treatment="compact-form"
              pending={isArchiving}
              onClick={() => void handleArchive()}
            >
              Archive
            </ActionButton>
          </>
        }
      >
        <AnimatePresence />
      </Dialog>
    </section>
  );
}

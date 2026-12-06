import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactElement } from "react";
import { useBlocker, useLocation, useNavigate } from "react-router-dom";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowUpDown,
  ChevronDown,
  Circle,
  Copy,
  ImageJelly,
  LayerGroup,
  LayoutList,
  MagicCard,
  Minus,
  MoreVertical,
  Palette,
  Plus,
  RectangleVertical,
  Trash2,
  Upload,
  Check,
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
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { WorkbenchEmptyCard } from "../../components/stage";
import { IssueTooltipList } from "../../components/stage/ObjectShelfLayout";
import { ColorSelector } from "../../components/ColorSelector";
import { FormatSelector } from "../../components/FormatSelector";
import {
  PrintingPicker,
  type PrintingChoice,
} from "../../components/PrintingPicker";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { TaskHeader } from "../../components/shell/TaskHeader";
import { useShellLayout } from "../../lib/display-scale";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import type { DefaultSelection } from "../../cosmetics/cosmetic-sources";
import { AppearanceDialog } from "../cosmetics/CosmeticsDialog";
import { saveTextFile, textFileName } from "../../lib/save-text-file";
import { toArtCropUrl } from "../../data/scryfall-images";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { UnsavedChangesDialog } from "../../components/UnsavedChangesDialog";
import { manaSymbolUrl, type BuilderCard } from "../../data/builder-catalogue";
import {
  evaluateCanlanderDeck,
  isCanadianHighlanderFormat,
} from "../../data/canlander-points";
import {
  evaluateClientBracketPreview,
  getCommanderBracketMeta,
  isCommanderFormatLabel,
} from "../../data/commander-brackets";
import { useSyncedCanlanderManifest } from "../../data/automation-manifests";
import { faceCardOf } from "../../data/deck-face";
import {
  succeeded,
  type DeckBuilderSource,
  type DeckDraft,
  type SourceGap,
} from "../../decks/deck-sources";
import {
  isUnlimitedBasicLandPrinting,
  unlimitedBasicLandForName,
} from "@spellwake/application-contracts";
import { useWholeInventory } from "../../collection/connected-inventory";
import {
  addCopy,
  addCopyWithSpillover,
  assignLinePrinting,
  assignRole,
  BUILDER_SECTIONS,
  clearRole,
  copiesOf,
  exportDeckText,
  groupSection,
  incrementLineWithSpillover,
  moveAll,
  reconcileCollectionDeckLines,
  sectionCount,
  setCopies,
  setLineCopiesWithSpillover,
  type BuilderSection,
  type CardRef,
  type DeckLine,
  type DeckGroup,
  type PrintingCapacity,
  type DeckRole,
} from "../../data/deck-draft";
import { useSetAtom } from "jotai";
import { deckIssuesCacheAtom } from "../../atoms/deck-shelf";
import {
  copyLimitBlockReason,
  evaluateDeckLegality,
  evaluateRoleAssignment,
} from "../../data/deck-rules";
import * as s from "./builder.css";

const SECTION_LABEL: Record<BuilderSection, string> = {
  main: "Main",
  sideboard: "Sideboard",
  considering: "Considering",
};
const EMPTY_APPEARANCE: DefaultSelection = {
  sleeve: null,
  back: null,
  dice: null,
  playmat: null,
  card_effect: null,
  sleeve_effect: null,
  playmat_effect: null,
  pet: null,
};

const ROLE_LABEL: Record<DeckRole, string> = {
  commander: "Commander",
  companion: "Companion",
};
const isRole = (section: string): section is DeckRole =>
  section === "commander" || section === "companion";
const newId = (): string => crypto.randomUUID();
const options = (values: readonly string[]) =>
  values.map((value) => ({ value, label: value }));
const TYPES = [
  "All",
  "Creature",
  "Artifact",
  "Enchantment",
  "Instant",
  "Sorcery",
  "Planeswalker",
  "Battle",
  "Kindred",
  "Land",
];

type Pane = "deck" | "search" | "inspector";
const PANES: readonly { id: Pane; label: string }[] = [
  { id: "deck", label: "Deck" },
  { id: "search", label: "Search" },
  { id: "inspector", label: "Card" },
];
type ReadySource = Extract<DeckBuilderSource, { status: "ready" }>;
/** What the builder says when its source has no deck to give. Loading shows nothing. */
const GAP_COPY: Record<
  Exclude<SourceGap, "loading"> | "missing",
  { title: string }
> = {
  missing: { title: "Deck not found" },
  "signed-out": { title: "Sign in to open this deck" },
  unregistered: { title: "Finish creating your account" },
  unavailable: { title: "Couldn’t load this deck" },
};
/** A deck row and a search result are inspected separately, so the origin travels with the selection. */
type Selection =
  | { origin: "deck"; entryId: string }
  | { origin: "search"; name: string; card?: CardRef }
  | null;

function CardCost({
  card,
}: {
  card: BuilderCard | undefined;
}): ReactElement | null {
  if (!card || card.cost.length === 0) return <span className={s.cost} />;
  return (
    <span
      className={s.cost}
      role="img"
      aria-label={`Mana cost ${card.cost.map((symbol) => `{${symbol}}`).join("")}`}
    >
      {card.cost.map((symbol, index) => (
        <img key={index} src={manaSymbolUrl(symbol)} alt="" />
      ))}
    </span>
  );
}

/**
 * The deck builder: a focused task with a selected-card inspector, the deck
 * and a card search. The deck and its cards come from `source`, which is the
 * account or the local preview. The screen offers only what its source can do.
 */
export function DeckBuilderPage({
  source,
}: {
  source: DeckBuilderSource;
}): ReactElement {
  const navigate = useNavigate();
  if (source.status === "loading")
    return (
      <section className={s.page} aria-label="Deck builder">
        <div className={s.quiet}>
          <EmblemLoader label="Loading deck" />
        </div>
      </section>
    );
  if (source.status !== "ready")
    return (
      <section className={s.page} aria-label="Deck builder">
        <TaskHeader
          back={{
            label: "Decks",
            onActivate: () => void navigate("/collection/decks"),
          }}
          title="Decks"
        />
        <div className={s.quiet}>
          <EmptyState {...GAP_COPY[source.status]} />
        </div>
      </section>
    );
  // A different deck is a different editing session.
  return <Workbench key={source.deck.id} source={source} />;
}

function Workbench({ source }: { source: ReadySource }): ReactElement {
  const navigate = useNavigate();
  const location = useLocation();
  const { deck, search } = source;
  /** The deck as this session last saved or opened it. Unsaved changes are measured against it. */
  const [saved, setSaved] = useState<DeckDraft>(() => ({
    name: deck.name,
    formatId: deck.formatId,
    lines: [...deck.lines],
    appearance: deck.appearance,
    faceCard: deck.faceCard,
  }));
  const [draft, setDraft] = useState<DeckDraft>(saved);
  const [isSaving, setIsSaving] = useState(false);
  const [section, setSection] = useState<BuilderSection>("main");
  const [view, setView] = useState<"list" | "cards">("list");
  const [groupBy, setGroupBy] = useState<"type" | "mana">("type");
  const [sortBy, setSortBy] = useState<"name" | "mana">("name");
  const [collapsed, setCollapsed] = useState<readonly string[]>([]);
  const hasExplicitSelectionRef = useRef(false);
  const [selection, setSelectionState] = useState<Selection>(() => {
    const commander = deck.lines.find((line) => line.section === "commander");
    if (commander) return { origin: "deck", entryId: commander.id };
    const companion = deck.lines.find((line) => line.section === "companion");
    if (companion) return { origin: "deck", entryId: companion.id };
    const initialGroups = groupSection(
      deck.lines,
      "main",
      { groupBy: "type", sortBy: "name" },
      (name) => {
        const card = source.facts(name);
        return card && { type: card.type, manaValue: card.manaValue };
      },
    );
    const initial =
      initialGroups.find((g) => g.entries.length > 0)?.entries[0] ??
      deck.lines.find((line) => line.section === "main") ??
      deck.lines[0];
    return initial ? { origin: "deck", entryId: initial.id } : null;
  });
  const setSelection = (next: Selection): void => {
    hasExplicitSelectionRef.current = true;
    setSelectionState(next);
  };
  const [pane, setPane] = useState<Pane>("deck");
  const [notice, setNotice] = useState<string | null>(null);
  useToastFeedback([
    ...(source.hasCardsFailed
      ? [{ id: "catalogue", text: "Couldn’t load cards." }]
      : []),
    ...(notice === null
      ? []
      : [{ id: notice, text: notice, onDismiss: () => setNotice(null) }]),
  ]);
  const [dialog, setDialog] = useState<
    "export" | "delete" | "appearance" | null
  >(null);
  const isCompact = useShellLayout() === "compact";
  /**
   * What the last export action did. It is shown inside the Export dialog,
   * because a toast behind an open dialog cannot be relied on in every webview.
   */
  const [exportNotice, setExportNotice] = useState<string | null>(null);
  const [quantityDraft, setQuantityDraft] = useState<string | null>(null);
  const [quantityError, setQuantityError] = useState<string | null>(null);
  const [activePrinting, setActivePrinting] = useState<{
    key: string;
    choice: PrintingChoice;
    choices: readonly PrintingChoice[];
  } | null>(null);
  const [printingFaces, setPrintingFaces] = useState<Record<string, string>>(
    {},
  );
  const [choicesByDefId, setChoicesByDefId] = useState<
    Record<string, readonly PrintingChoice[]>
  >({});
  const collectionInventory = useWholeInventory(deck.mode !== "open");
  const { ownedByPrinting, heldByPrinting } = useMemo(() => {
    const owned = new Map<string, number>();
    const held = new Map<string, number>();
    if (deck.mode === "open") return { ownedByPrinting: owned, heldByPrinting: held };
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
    return { ownedByPrinting: owned, heldByPrinting: held };
  }, [deck.mode, collectionInventory.pages]);

  // Automatically remove or trim cards the player no longer owns (or has listed
  // on the marketplace) in Collection Play.
  useEffect(() => {
    if (
      deck.mode !== "collection" ||
      collectionInventory.isPending ||
      collectionInventory.isAppending ||
      collectionInventory.isExhausted
    ) {
      return;
    }
    const {
      lines: nextLines,
      removedCopies,
      removedHeldCopies,
      removedUnownedCopies,
    } = reconcileCollectionDeckLines(
      draft.lines,
      ownedByPrinting,
      (line) => {
        if (unlimitedBasicLandForName(line.name) === null) return false;
        const printing = source.printingOf(line);
        if (!printing) return true;
        return isUnlimitedBasicLandPrinting({
          setCode: printing.set,
          collectorNumber: printing.number,
          finish: "nonfoil",
        });
      },
      heldByPrinting,
    );
    if (removedCopies > 0) {
      setDraft((current) => ({ ...current, lines: nextLines }));
      const noun = (n: number) => (n === 1 ? "card" : "cards");
      if (removedHeldCopies > 0 && removedUnownedCopies === 0) {
        toast(
          `Removed ${removedHeldCopies} marketplace listing ${noun(removedHeldCopies)} from this deck.`,
        );
      } else if (removedHeldCopies > 0 && removedUnownedCopies > 0) {
        toast(
          `Removed ${removedCopies} ${noun(removedCopies)} from this deck (${removedHeldCopies} listed on the marketplace, ${removedUnownedCopies} unowned).`,
        );
      } else {
        toast(
          `Removed ${removedUnownedCopies} unowned ${noun(removedUnownedCopies)} from this deck.`,
        );
      }
    }
  }, [
    deck.mode,
    collectionInventory.isPending,
    collectionInventory.isAppending,
    collectionInventory.isExhausted,
    ownedByPrinting,
    heldByPrinting,
    draft.lines,
    source,
  ]);

  const getAvailablePrintings = (
    definitionId: string | null | undefined,
    selectionKey?: string,
    fallbackPrintingId?: string | null,
  ): readonly PrintingCapacity[] => {
    if (
      selectionKey &&
      activePrinting?.key === selectionKey &&
      activePrinting.choices.length > 0
    ) {
      return activePrinting.choices;
    }
    if (definitionId) {
      const cached = choicesByDefId[definitionId];
      if (cached && cached.length > 0) return cached;
    }
    if (fallbackPrintingId && ownedByPrinting.has(fallbackPrintingId)) {
      return [
        {
          printingId: fallbackPrintingId,
          ownedCopies: ownedByPrinting.get(fallbackPrintingId) ?? 0,
        },
      ];
    }
    return [];
  };

  const cachePrintingChoices = (
    definitionId: string,
    choices: readonly PrintingChoice[],
  ): void => {
    setChoicesByDefId((prev) =>
      prev[definitionId] === choices
        ? prev
        : { ...prev, [definitionId]: choices },
    );
    setPrintingFaces((prev) => {
      let next: Record<string, string> | null = null;
      for (const c of choices) {
        if (c.faceUrl && prev[c.printingId] !== c.faceUrl) {
          if (!next) next = { ...prev };
          next[c.printingId] = c.faceUrl;
        }
      }
      return next ?? prev;
    });
  };
  /** Set once the deck is being left on purpose, so the unsaved-changes dialog stays out of the way. */
  const isLeaving = useRef(false);

  const isDirty =
    draft.name !== saved.name ||
    draft.formatId !== saved.formatId ||
    JSON.stringify(draft.lines) !== JSON.stringify(saved.lines) ||
    JSON.stringify(draft.appearance) !== JSON.stringify(saved.appearance) ||
    draft.faceCard !== saved.faceCard;
  const format = source.formats.find(
    (choice) => choice.id === draft.formatId,
  ) ?? { id: draft.formatId, name: "Unknown format" };
  const setSearchFormat = source.search.setFormat;
  useEffect(() => {
    setSearchFormat?.(format.name);
  }, [setSearchFormat, format.name]);
  const canlanderManifest = useSyncedCanlanderManifest();
  const canlander = useMemo(
    () =>
      isCanadianHighlanderFormat(format)
        ? evaluateCanlanderDeck(draft.lines, canlanderManifest ?? undefined)
        : null,
    [format, draft.lines, canlanderManifest],
  );
  const commanderBracket = useMemo(() => {
    if (!isCommanderFormatLabel(format.name)) return null;
    const officialActive = draft.lines.filter(
      (line) => line.section !== "considering" && !line.customCardRevisionId,
    );
    if (officialActive.length === 0) return null;
    const assessment = evaluateClientBracketPreview(
      officialActive.map((line) => ({
        name: line.name,
        quantity: Number(line.quantity) || 0,
      })),
    );
    return {
      assessment,
      meta: getCommanderBracketMeta(assessment.assessedBracket),
    };
  }, [format.name, draft.lines]);

  const legalityReport = useMemo(
    () =>
      evaluateDeckLegality({
        entries: draft.lines,
        formatName: format.name,
        lookup: (name) => source.facts(name),
        legalityOf: source.legality
          ? (name) => source.legality!(name, format)
          : undefined,
        canlanderPoints: canlander
          ? { total: canlander.totalPoints, budget: canlander.maxPoints }
          : null,
      }),
    [draft.lines, format, source, canlander],
  );

  const setIssuesCache = useSetAtom(deckIssuesCacheAtom);
  useEffect(() => {
    if (deck.id === "new" || isDirty) return;
    setIssuesCache((prev) => {
      const nextIssues = [...legalityReport.issues];
      const existing = prev[deck.id];
      if (
        existing &&
        existing.formatId === format.id &&
        existing.issues.length === nextIssues.length &&
        existing.issues.every((item, idx) => item === nextIssues[idx])
      ) {
        return prev;
      }
      return {
        ...prev,
        [deck.id]: { formatId: format.id, issues: nextIssues },
      };
    });
  }, [deck.id, isDirty, format.id, legalityReport.issues, setIssuesCache]);
  const blocker = useBlocker(
    ({ currentLocation, nextLocation }) =>
      isDirty &&
      !isLeaving.current &&
      currentLocation.pathname !== nextLocation.pathname,
  );
  useEffect(() => {
    if (!isDirty) return;
    const warn = (event: BeforeUnloadEvent): void => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [isDirty]);
  useEffect(() => {
    if (notice === null) return;
    const timer = window.setTimeout(() => setNotice(null), 4000);
    return () => window.clearTimeout(timer);
  }, [notice]);
  const [highlightedIndex, setHighlightedIndex] = useState(0);
  const deckScrollRef = useRef<HTMLDivElement>(null);
  const searchWrapRef = useRef<HTMLDivElement>(null);
  const searchListRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (isCompact) return;
    searchWrapRef.current
      ?.querySelector<HTMLInputElement>("input")
      ?.focus({ preventScroll: true });
  }, [isCompact]);
  useEffect(() => {
    setHighlightedIndex(0);
  }, [source.search.query, source.search.results.length]);
  useScrollTopOnChange(
    searchListRef,
    `${source.search.query}|${source.search.filters?.color ?? ""}|${source.search.filters?.type ?? ""}`,
  );
  useEffect(() => {
    const onGlobalKey = (event: globalThis.KeyboardEvent) => {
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
    window.addEventListener("keydown", onGlobalKey);
    return () => window.removeEventListener("keydown", onGlobalKey);
  }, []);

  const find = source.facts;
  const editEntries = (
    change: (entries: readonly DeckLine[]) => DeckLine[],
  ): void =>
    setDraft((current) => ({ ...current, lines: change(current.lines) }));
  const selectedEntry =
    selection?.origin === "deck"
      ? draft.lines.find((entry) => entry.id === selection.entryId)
      : undefined;
  const selectedCard = find(
    selectedEntry?.name ??
      (selection?.origin === "search" ? selection.name : ""),
  );
  /** Why a card cannot be added in this format, or null when it can. */
  const addBlock = (
    name: string,
    targetSection: BuilderSection = section,
    additionalCopies = 1n,
  ): string | null => {
    // A source that cannot check legality leaves the decision to the server at play time.
    const legality = source.legality?.(name, format) ?? "legal";
    if (legality !== "legal") {
      return legality === "unknown"
        ? "Can’t verify format eligibility."
        : `Not legal in ${format.name}.`;
    }
    if (targetSection === "considering") return null;
    return copyLimitBlockReason(
      draft.lines,
      name,
      find(name),
      format.name,
      additionalCopies,
    );
  };
  const add = (
    name: string,
    to: BuilderSection,
    card?: CardRef,
    customCardRevisionId?: string,
  ): void => {
    const res = addCopyWithSpillover({
      entries: draft.lines,
      name,
      section: to,
      card,
      customCardRevisionId,
      mode: deck.mode === "open" ? "open" : "collection",
      availablePrintings: getAvailablePrintings(
        card?.definitionId,
        `search:${name}`,
        card?.printingId ?? null,
      ),
      newId,
    });
    if (res.added === 0n && deck.mode !== "open" && to !== "considering") {
      toast("All owned copies of this card are already in this deck.");
      return;
    }
    setDraft((current) => ({ ...current, lines: res.entries }));
  };
  const increaseEntry = (entry: DeckLine): void => {
    setQuantityDraft(null);
    const res = incrementLineWithSpillover({
      entries: draft.lines,
      entryId: entry.id,
      definitionId: entry.card?.definitionId ?? null,
      mode: deck.mode === "open" ? "open" : "collection",
      availablePrintings: getAvailablePrintings(
        entry.card?.definitionId,
        `deck:${entry.id}`,
        entry.card?.printingId ?? null,
      ),
      newId,
    });
    if (res.added === 0n && deck.mode !== "open" && entry.section !== "considering") {
      toast("All owned copies of this card are already in this deck.");
      return;
    }
    setDraft((current) => ({ ...current, lines: res.entries }));
    if (
      selection?.origin === "deck" &&
      selection.entryId === entry.id &&
      res.selectedEntryId !== entry.id
    ) {
      setSelection({ origin: "deck", entryId: res.selectedEntryId });
    }
  };
  const select = (next: Selection): void => {
    setSelection(next);
    setQuantityDraft(null);
    setQuantityError(null);
    // On a one-pane layout, choosing a card is asking to see it.
    if (next) setPane("inspector");
  };
  async function save(): Promise<boolean> {
    // One save at a time: a second press waits for the first answer.
    if (isSaving) return false;
    setIsSaving(true);
    const attempt = draft;
    const result = await source.save(attempt);
    setIsSaving(false);
    if (result.status === "success") setSaved(attempt);
    else setNotice(result.message);
    return result.status === "success";
  }
  const shelfPath = deck.mode === "open" ? "/open-play/decks" : "/collection/decks";
  const leave = (): void => {
    // Never keep an empty saved deck around when navigating back to the shelf.
    if (deck.id !== "new" && draft.lines.length === 0 && source.remove) {
      void source.remove();
      void navigate(shelfPath, { replace: true });
      return;
    }
    if (location.key === "default") void navigate(shelfPath);
    else void navigate(-1);
  };
  /** Commits a typed quantity for a deck row. Zero removes the row. */
  function commitQuantity(entry: DeckLine): void {
    if (quantityDraft === null) return;
    const text = quantityDraft.trim();
    if (!/^[0-9]{1,78}$/.test(text)) {
      setQuantityError("Enter a whole number.");
      return;
    }
    const next = BigInt(text);
    const delta = next - copiesOf(entry);
    const targetSection: BuilderSection =
      entry.section === "considering" ? "considering" : "main";
    const block = delta > 0n ? addBlock(entry.name, targetSection, delta) : null;
    if (block) {
      setQuantityError(block);
      return;
    }
    const res = setLineCopiesWithSpillover({
      entries: draft.lines,
      entryId: entry.id,
      targetCopies: next,
      definitionId: entry.card?.definitionId ?? null,
      mode: deck.mode === "open" ? "open" : "collection",
      availablePrintings: getAvailablePrintings(
        entry.card?.definitionId,
        `deck:${entry.id}`,
        entry.card?.printingId ?? null,
      ),
      newId,
    });
    if (
      delta > 0n &&
      res.added < delta &&
      deck.mode !== "open" &&
      entry.section !== "considering"
    ) {
      toast("All owned copies of this card are already in this deck.");
    }
    setDraft((current) => ({ ...current, lines: res.entries }));
    setQuantityDraft(null);
    setQuantityError(null);
    if (next === 0n) {
      selectAfterRemoving(entry.id);
    } else if (res.selectedEntryId !== entry.id) {
      setSelection({ origin: "deck", entryId: res.selectedEntryId });
    }
  }
  /** The role button for a card, or nothing when the card has no role to offer here. */
  const roleAction = (
    card: BuilderCard | undefined,
    source: { entryId: string } | { name: string; card?: CardRef },
  ): ReactElement | null => {
    const decision = evaluateRoleAssignment(
      card,
      format.name,
      draft.lines,
      find,
    );
    if (!decision) return null;
    const block =
      decision.block ??
      ("name" in source ? addBlock(source.name, "main") : null);
    return block ? (
      <Tooltip text={block} aria-disabled="true" className={s.pendingAction}>
        {decision.label}
      </Tooltip>
    ) : (
      <ActionButton
        treatment="compact-form"
        emphasis="primary"
        onClick={() => {
          const roleEntryId = newId();
          editEntries((entries) =>
            assignRole(entries, source, decision.role, () => roleEntryId),
          );
          setSelection({ origin: "deck", entryId: roleEntryId });
        }}
      >
        {decision.label}
      </ActionButton>
    );
  };
  /**
   * The deck box shows one card from the deck, printed from its official
   * art: the one chosen here, or else the first card added. Offered for
   * cards with art, where the source can keep the choice.
   */
  const faceCard = faceCardOf(
    draft.faceCard,
    draft.lines
      .map((line) => line.name)
      .filter((name) => source.showsOnBox(name)),
  );
  const faceCardBadge = (name: string): ReactElement | null => {
    if (!source.canChooseFaceCard || !source.showsOnBox(name)) return null;
    const isCurrent = faceCard === name;
    return isCurrent ? (
      <span
        className={s.faceBadge}
        data-active="true"
        title="Deck face card"
        aria-label="Deck face card"
      >
        <Check aria-hidden="true" />
      </span>
    ) : (
      <button
        type="button"
        className={s.faceBadge}
        title="Use as deck face card"
        aria-label={`Set ${name} as deck face card`}
        onClick={() =>
          setDraft((current) => ({ ...current, faceCard: name }))
        }
      >
        <ImageJelly aria-hidden="true" />
      </button>
    );
  };
  const exportText = useMemo(
    () =>
      dialog === "export" ? exportDeckText(draft.lines, source.printingOf) : "",
    [dialog, draft.lines, source.printingOf],
  );

  const groups = useMemo(
    () =>
      groupSection(draft.lines, section, { groupBy, sortBy }, (name) => {
        const card = find(name);
        return card && { type: card.type, manaValue: card.manaValue };
      }),
    [draft.lines, section, groupBy, sortBy, find],
  );
  const shownGroups: DeckGroup[] = useMemo(
    () =>
      section === "main"
        ? [
            ...(["commander", "companion"] as const).flatMap((role) => {
              const entries = draft.lines.filter(
                (entry) => entry.section === role,
              );
              return entries.length > 0
                ? [
                    {
                      label: ROLE_LABEL[role],
                      count: entries.reduce(
                        (sum, entry) => sum + copiesOf(entry),
                        0n,
                      ),
                      entries,
                    },
                  ]
                : [];
            }),
            ...groups,
          ]
        : groups,
    [section, draft.lines, groups],
  );
  useEffect(() => {
    if (hasExplicitSelectionRef.current) return;
    const first = shownGroups.find((g) => g.entries.length > 0)?.entries[0];
    if (!first) return;
    setSelectionState((current) =>
      current?.origin === "deck" && current.entryId === first.id
        ? current
        : { origin: "deck", entryId: first.id },
    );
  }, [shownGroups]);
  const selectAfterRemoving = (removedId: string, focusRow = false): void => {
    const nonEmpty = shownGroups.filter((g) => g.entries.length > 0);
    const groupIdx = nonEmpty.findIndex((g) =>
      g.entries.some((e) => e.id === removedId),
    );
    if (groupIdx < 0) return;
    const group = nonEmpty[groupIdx];
    if (!group) return;
    const cardIdx = group.entries.findIndex((e) => e.id === removedId);

    // 1. Next card down in same group -> 2. Card above in same group
    // -> 3. First card in next group -> 4. Last card in previous group.
    const nextTarget: { entryId: string; groupLabel: string } | null =
      group.entries[cardIdx + 1]
        ? { entryId: group.entries[cardIdx + 1]!.id, groupLabel: group.label }
        : cardIdx > 0 && group.entries[cardIdx - 1]
          ? { entryId: group.entries[cardIdx - 1]!.id, groupLabel: group.label }
          : nonEmpty[groupIdx + 1]?.entries[0]
            ? {
                entryId: nonEmpty[groupIdx + 1]!.entries[0]!.id,
                groupLabel: nonEmpty[groupIdx + 1]!.label,
              }
            : groupIdx > 0 && nonEmpty[groupIdx - 1]?.entries.length
              ? {
                  entryId:
                    nonEmpty[groupIdx - 1]!.entries[
                      nonEmpty[groupIdx - 1]!.entries.length - 1
                    ]!.id,
                  groupLabel: nonEmpty[groupIdx - 1]!.label,
                }
              : null;

    if (!nextTarget) {
      setSelection(null);
      return;
    }
    setCollapsed((current) =>
      current.includes(nextTarget.groupLabel)
        ? current.filter((l) => l !== nextTarget.groupLabel)
        : current,
    );
    setSelection({ origin: "deck", entryId: nextTarget.entryId });
    if (focusRow) {
      window.requestAnimationFrame(() => {
        const el = deckScrollRef.current?.querySelector<HTMLElement>(
          `[data-entry-id="${CSS.escape(nextTarget.entryId)}"]`,
        );
        el?.scrollIntoView({ block: "nearest", inline: "nearest" });
        const btn = el?.querySelector<HTMLButtonElement>("button[aria-pressed]");
        btn?.focus({ preventScroll: true });
      });
    }
  };

  const handleDeckKeyDown = (event: globalThis.KeyboardEvent): void => {
    if (event.defaultPrevented) return;
    if (
      event.key !== "ArrowDown" &&
      event.key !== "ArrowUp" &&
      event.key !== "ArrowLeft" &&
      event.key !== "ArrowRight"
    ) {
      return;
    }
    if (dialog !== null) return;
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

    const nonEmptyGroups = shownGroups.filter((g) => g.entries.length > 0);
    if (nonEmptyGroups.length === 0) return;

    const flatEntries: { groupLabel: string; entry: DeckLine }[] =
      nonEmptyGroups.flatMap((g) =>
        g.entries.map((entry) => ({ groupLabel: g.label, entry })),
      );
    const selectedId =
      selection?.origin === "deck" ? selection.entryId : null;

    const focusEntry = (entryId: string, groupLabel: string) => {
      setCollapsed((current) =>
        current.includes(groupLabel)
          ? current.filter((l) => l !== groupLabel)
          : current,
      );
      setSelection({ origin: "deck", entryId });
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
        const curIdx = flatEntries.findIndex(
          (item) => item.entry.id === selectedId,
        );
        const delta = event.key === "ArrowDown" ? 1 : -1;
        const nextIdx =
          curIdx < 0
            ? event.key === "ArrowDown"
              ? 0
              : flatEntries.length - 1
            : (curIdx + delta + flatEntries.length) % flatEntries.length;
        const next = flatEntries[nextIdx];
        if (next) focusEntry(next.entry.id, next.groupLabel);
        return;
      }
      if (
        (event.key === "ArrowLeft" || event.key === "ArrowRight") &&
        selectedId
      ) {
        const current = flatEntries.find(
          (item) => item.entry.id === selectedId,
        )?.entry;
        if (!current || isRole(current.section)) return;
        event.preventDefault();
        if (event.key === "ArrowRight") {
          if (event.shiftKey || event.ctrlKey || event.metaKey) {
            const sourceSection: BuilderSection =
              event.ctrlKey || event.metaKey
                ? current.section === "considering"
                  ? "main"
                  : "considering"
                : current.section === "sideboard"
                  ? "main"
                  : "sideboard";
            const donor = draft.lines.find(
              (line) =>
                line.section === sourceSection &&
                line.name.toLowerCase() === current.name.toLowerCase() &&
                (line.card?.printingId ?? null) ===
                  (current.card?.printingId ?? null),
            );
            if (!donor || copiesOf(donor) <= 0n) return;
            setQuantityDraft(null);
            editEntries((entries) => {
              const pulled = setCopies(entries, donor.id, copiesOf(donor) - 1n);
              return setCopies(pulled, current.id, copiesOf(current) + 1n);
            });
            return;
          }
          if (addBlock(current.name) !== null) return;
          increaseEntry(current);
        } else if (event.shiftKey || event.ctrlKey || event.metaKey) {
          const targetSection: BuilderSection =
            event.ctrlKey || event.metaKey
              ? current.section === "considering"
                ? "main"
                : "considering"
              : current.section === "sideboard"
                ? "main"
                : "sideboard";
          const removingLast = copiesOf(current) === 1n;
          setQuantityDraft(null);
          editEntries((entries) => {
            const decreased = setCopies(
              entries,
              current.id,
              copiesOf(current) - 1n,
            );
            return addCopy(
              decreased,
              current.name,
              targetSection,
              newId,
              current.card,
              current.customCardRevisionId,
            );
          });
          if (removingLast) {
            selectAfterRemoving(current.id, true);
          }
        } else {
          const removingLast = copiesOf(current) === 1n;
          setQuantityDraft(null);
          editEntries((entries) =>
            setCopies(entries, current.id, copiesOf(current) - 1n),
          );
          if (removingLast) {
            selectAfterRemoving(current.id, true);
          }
        }
        return;
      }
      return;
    }

    // Cards view: Up/Down cycles within the current group stack; Left/Right jumps between groups.
    event.preventDefault();
    const groupIdx = nonEmptyGroups.findIndex((g) =>
      g.entries.some((e) => e.id === selectedId),
    );
    const cardIdx =
      groupIdx >= 0
        ? (nonEmptyGroups[groupIdx]?.entries.findIndex(
            (e) => e.id === selectedId,
          ) ?? 0)
        : -1;

    if (groupIdx < 0) {
      const firstGroup = nonEmptyGroups[0];
      const firstEntry = firstGroup?.entries[0];
      if (firstGroup && firstEntry) {
        focusEntry(firstEntry.id, firstGroup.label);
      }
      return;
    }

    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const group = nonEmptyGroups[groupIdx];
      if (!group) return;
      const delta = event.key === "ArrowDown" ? 1 : -1;
      const nextCardIdx =
        (cardIdx + delta + group.entries.length) % group.entries.length;
      const nextEntry = group.entries[nextCardIdx];
      if (nextEntry) focusEntry(nextEntry.id, group.label);
    } else {
      const delta = event.key === "ArrowRight" ? 1 : -1;
      const nextGroupIdx =
        (groupIdx + delta + nonEmptyGroups.length) % nonEmptyGroups.length;
      const nextGroup = nonEmptyGroups[nextGroupIdx];
      if (!nextGroup) return;
      const clampedCardIdx = Math.min(
        Math.max(cardIdx, 0),
        nextGroup.entries.length - 1,
      );
      const nextEntry = nextGroup.entries[clampedCardIdx];
      if (nextEntry) focusEntry(nextEntry.id, nextGroup.label);
    }
  };
  const deckKeyHandlerRef = useRef(handleDeckKeyDown);
  deckKeyHandlerRef.current = handleDeckKeyDown;
  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) =>
      deckKeyHandlerRef.current(event);
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const invalidMark = (entry: DeckLine): ReactElement | null =>
    source.legality?.(entry.name, format) === "not-legal" ? (
      <Tooltip
        className={s.invalid}
        text={`Not legal in ${format.name}.`}
        aria-label={`${entry.name} is not legal in ${format.name}`}
      >
        !
      </Tooltip>
    ) : null;

  return (
    <section className={s.page} aria-label="Deck builder">
      <TaskHeader
        back={{ label: "Decks", onActivate: leave }}
        title={draft.name}
        onRename={(name) => setDraft((current) => ({ ...current, name }))}
      >
        {canlander && (
          <Tooltip
            text={[
              canlander.pointedCards.length > 0
                ? `Pointed: ${canlander.pointedCards
                    .map((item) => `${item.name} (${item.points})`)
                    .join(", ")}.`
                : "No pointed cards in this deck.",
              ...canlander.warnings,
            ].join(" ")}
            placement="bottom"
            aria-label={`Canadian Highlander points: ${canlander.totalPoints} of ${canlander.maxPoints}${
              canlander.totalPoints > canlander.maxPoints ? ", over budget" : ""
            }`}
            className={s.pointsPill}
            data-over={
              canlander.totalPoints > canlander.maxPoints ||
              canlander.hasDisallowedSections
                ? "true"
                : "false"
            }
          >
            {canlander.totalPoints} / {canlander.maxPoints} pts
          </Tooltip>
        )}
        {!legalityReport.isLegal && (
          <Tooltip
            text={legalityReport.issues.map((i) => `• ${i}`).join("\n")}
            body={<IssueTooltipList items={legalityReport.issues} />}
            placement="bottom"
            aria-label={`${legalityReport.issues.length} deck ${legalityReport.issues.length === 1 ? "issue" : "issues"}`}
            className={s.pointsPill}
            data-over="true"
          >
            <span>Issues</span>
            <span className={s.issueCount}>{legalityReport.issues.length}</span>
          </Tooltip>
        )}
        {commanderBracket && (() => {
          const verified = !isDirty ? source.serverBracketBadge ?? null : null;
          const level = verified
            ? verified.assessedBracket
            : commanderBracket.assessment.assessedBracket;
          const badgeMeta = verified
            ? getCommanderBracketMeta(
                Math.min(5, Math.max(1, verified.assessedBracket)) as
                  | 1
                  | 2
                  | 3
                  | 4
                  | 5,
              )
            : commanderBracket.meta;
          return (
            <Tooltip
              text={badgeMeta.summary}
              placement="bottom"
              aria-label={`Bracket ${level}: ${badgeMeta.name} — ${badgeMeta.summary}`}
              className={s.pointsPill}
              data-over="false"
            >
              <span>Bracket {level}</span>
              <Circle
                size={6}
                style={{ color: badgeMeta.color, flexShrink: 0 }}
                aria-hidden="true"
              />
              <span>{badgeMeta.name}</span>
            </Tooltip>
          );
        })()}
        <span className={s.wideOnly}>
          <span className={s.formatBox}>
            <FormatSelector
              formats={source.formats}
              scope="constructed"
              value={format.id}
              onValueChange={(formatId) =>
                // Cards stay. Entries that are no longer legal are marked, not removed.
                setDraft((current) => ({ ...current, formatId }))
              }
            />
          </span>
          {source.appearanceOptions ? (
            <ActionButton
              treatment="compact-form"
              icon={<Palette />}
              onClick={() => setDialog("appearance")}
            >
              Appearance
            </ActionButton>
          ) : (
            <Tooltip
              text="This deck’s appearance can’t be changed here"
              placement="bottom"
              aria-disabled="true"
              className={s.pendingAction}
            >
              <Palette aria-hidden="true" /> Appearance
            </Tooltip>
          )}
        </span>
        <ActionButton
          treatment="compact-form"
          emphasis="primary"
          pending={isSaving}
          pendingPlacement="center"
          disabled={!isDirty || isSaving}
          onClick={() => void save()}
        >
          Save
        </ActionButton>
        <ActionMenu
          label="Deck actions"
          commands={[
            // A command the source cannot carry out is left off the menu.
            ...(source.duplicate
              ? [{ id: "duplicate", label: "Duplicate", leading: <Copy /> }]
              : []),
            // The header hides Appearance on a narrow screen, so the menu carries it there.
            ...(isCompact && source.appearanceOptions
              ? [
                  {
                    id: "appearance",
                    label: "Appearance",
                    leading: <Palette />,
                  },
                ]
              : []),
            {
              id: "export",
              label: "Export",
              leading: <Upload />,
              disabled: draft.lines.length === 0,
            },
            ...(source.remove
              ? [
                  {
                    id: "delete",
                    label: "Delete",
                    leading: <Trash2 />,
                    danger: true,
                    dividerBefore: true,
                  },
                ]
              : []),
          ]}
          onCommand={(command) => {
            if (command === "appearance") {
              setDialog("appearance");
              return;
            }
            if (command === "export" || command === "delete") {
              setExportNotice(null);
              setDialog(command);
              return;
            }
            void source
              .duplicate?.({
                ...draft,
                name: `${draft.name} (copy)`.slice(0, 120),
              })
              .then((result) =>
                setNotice(
                  result.status === "success"
                    ? "Deck duplicated."
                    : result.message,
                ),
              );
          }}
          trigger={
            <ActionButton
              treatment="compact-form"
              className={s.iconOnly}
              aria-label="Deck actions"
              icon={<MoreVertical />}
            />
          }
        />
      </TaskHeader>

      <div className={s.workbench}>
        <div className={s.panes} data-pane={pane}>
          <section
            className={`${s.pane} ${s.inspectorPane}`}
            aria-label="Selected card"
          >
            <SplitStageBackdrop
              artUrl={toArtCropUrl(
                (activePrinting &&
                ((selectedEntry &&
                  activePrinting.key === `deck:${selectedEntry.id}`) ||
                  (selection?.origin === "search" &&
                    activePrinting.key === `search:${selection.name}`))
                  ? activePrinting.choice.faceUrl
                  : null) ??
                  (selectedEntry?.card?.printingId
                    ? printingFaces[selectedEntry.card.printingId]
                    : null) ??
                  selectedCard?.artUrl ??
                  selectedCard?.faceUrl,
              )}
            />
            {selectedEntry && faceCardBadge(selectedEntry.name)}
            {(() => {
              const previewName =
                selectedEntry?.name ??
                (selection?.origin === "search" ? selection.name : null);
              if (
                !previewName ||
                source.legality?.(previewName, format) !== "not-legal"
              ) {
                return null;
              }
              return (
                <Tooltip
                  className={s.inspectorIssueBadge}
                  placement="top"
                  text={`Not legal in ${format.name}.`}
                  aria-label={`${previewName} is not legal in ${format.name}`}
                >
                  !
                </Tooltip>
              );
            })()}
            <div className={s.inspector}>
              {!selection || (selection.origin === "deck" && !selectedEntry) ? (
                <WorkbenchEmptyCard />
              ) : (
                <div className={s.inspectorCardMotion}>
                    {selectedCard ? (
                      (() => {
                        const selectionKey =
                          selection.origin === "deck"
                            ? `deck:${selection.entryId}`
                            : `search:${selection.name}`;
                        const matchedPrinting =
                          activePrinting?.key === selectionKey
                            ? activePrinting.choice
                            : null;
                        const cardUrl =
                          matchedPrinting?.faceUrl ??
                          (selectedEntry?.card?.printingId
                            ? printingFaces[selectedEntry.card.printingId]
                            : null) ??
                          selectedCard.faceUrl;
                        return (
                          <CardPreviewStage
                            url={cardUrl}
                            name={selectedCard.name}
                            finish={
                              matchedPrinting?.finish ??
                              selectedCard.finish ??
                              "Nonfoil"
                            }
                            promoTypes={
                              matchedPrinting?.promoTypes ??
                              selectedCard.promoTypes ??
                              null
                            }
                            hideFinishTag={
                              !matchedPrinting && !selectedCard.finish
                            }
                            size="builder"
                          />
                        );
                      })()
                    ) : (
                      <EmptyState
                        treatment="quiet"
                        title={
                          selectedEntry?.name ??
                          (selection.origin === "search" ? selection.name : "")
                        }
                      />
                    )}
                    {selectedEntry ? (
                      isRole(selectedEntry.section) ? (
                        <div className={s.moves}>
                          <ActionButton
                            treatment="compact-form"
                            onClick={() => {
                              const nextEntries = clearRole(
                                draft.lines,
                                selectedEntry.id,
                                newId,
                              );
                              const nextMain = nextEntries.find(
                                (entry) =>
                                  entry.section === "main" &&
                                  entry.name === selectedEntry.name &&
                                  (entry.card?.printingId ?? null) ===
                                    (selectedEntry.card?.printingId ?? null),
                              );
                              setDraft((current) => ({
                                ...current,
                                lines: nextEntries,
                              }));
                              if (nextMain) {
                                setSelection({
                                  origin: "deck",
                                  entryId: nextMain.id,
                                });
                              }
                            }}
                          >
                            Remove {selectedEntry.section}
                          </ActionButton>
                        </div>
                      ) : (
                        <>
                          <QuantityControl
                            label={`${selectedEntry.name} in ${SECTION_LABEL[section]}`}
                            treatment="joined"
                            value={selectedEntry.quantity}
                            canDecrease
                            canIncrease={addBlock(selectedEntry.name) === null}
                            removeOnDecrease={copiesOf(selectedEntry) === 1n}
                            edit={{
                              draft: quantityDraft ?? selectedEntry.quantity,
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
                            onDecrease={() => {
                              setQuantityDraft(null);
                              const removingLast =
                                copiesOf(selectedEntry) === 1n;
                              editEntries((entries) =>
                                setCopies(
                                  entries,
                                  selectedEntry.id,
                                  copiesOf(selectedEntry) - 1n,
                                ),
                              );
                              if (removingLast) {
                                selectAfterRemoving(selectedEntry.id);
                              }
                            }}
                            onIncrease={() => increaseEntry(selectedEntry)}
                          />
                          {quantityError && (
                            <p className={s.fieldError} role="alert">
                              {quantityError}
                            </p>
                          )}
                          <div className={s.moves}>
                            <div className={s.movePair}>
                              {BUILDER_SECTIONS.filter(
                                (other) => other !== selectedEntry.section,
                              ).map((other) => (
                                <ActionButton
                                  key={other}
                                  treatment="compact-form"
                                  aria-label={`Move every copy to ${SECTION_LABEL[other]}`}
                                  onClick={() => {
                                    const nextEntries = moveAll(
                                      draft.lines,
                                      selectedEntry.id,
                                      other,
                                    );
                                    const moved = nextEntries.find(
                                      (entry) =>
                                        entry.section === other &&
                                        entry.name === selectedEntry.name &&
                                        (entry.card?.printingId ?? null) ===
                                          (selectedEntry.card?.printingId ??
                                            null),
                                    );
                                    setDraft((current) => ({
                                      ...current,
                                      lines: nextEntries,
                                    }));
                                    if (moved) {
                                      setSelection({
                                        origin: "deck",
                                        entryId: moved.id,
                                      });
                                    }
                                  }}
                                >
                                  {SECTION_LABEL[other]}
                                </ActionButton>
                              ))}
                            </div>
                          </div>
                        </>
                      )
                    ) : (
                      selection.origin === "search" && (
                        <div className={s.moves}>
                          {BUILDER_SECTIONS.map((target) => {
                            const block = addBlock(selection.name);
                            return block ? (
                              <Tooltip
                                key={target}
                                text={block}
                                aria-disabled="true"
                                className={s.pendingAction}
                              >
                                Add to {SECTION_LABEL[target]}
                              </Tooltip>
                            ) : (
                              <ActionButton
                                key={target}
                                treatment="compact-form"
                                onClick={() => {
                                  const searchKey = `search:${selection.name}`;
                                  const chosenPrinting =
                                    activePrinting?.key === searchKey
                                      ? activePrinting.choice
                                      : null;
                                  const cardRef =
                                    selection.card && chosenPrinting
                                      ? {
                                          definitionId:
                                            selection.card.definitionId,
                                          printingId: chosenPrinting.printingId,
                                        }
                                      : selection.card;
                                  if (chosenPrinting?.faceUrl) {
                                    setPrintingFaces((prev) =>
                                      prev[chosenPrinting.printingId] ===
                                      chosenPrinting.faceUrl
                                        ? prev
                                        : {
                                            ...prev,
                                            [chosenPrinting.printingId]:
                                              chosenPrinting.faceUrl!,
                                          },
                                    );
                                  }
                                  add(selection.name, target, cardRef);
                                }}
                              >
                                Add to {SECTION_LABEL[target]}
                              </ActionButton>
                            );
                          })}
                        </div>
                      )
                    )}
                    {(() => {
                      const selectionKey =
                        selection.origin === "deck"
                          ? `deck:${selection.entryId}`
                          : `search:${selection.name}`;
                      const defId =
                        selectedEntry?.card?.definitionId ??
                        (selection.origin === "search"
                          ? selection.card?.definitionId
                          : null) ??
                        null;
                      if (!defId) return null;
                      const currentPrintingId = selectedEntry
                        ? selectedEntry.card?.printingId ?? null
                        : activePrinting?.key === selectionKey
                          ? activePrinting.choice.printingId
                          : selection.origin === "search"
                            ? (selection.card?.printingId ?? null)
                            : null;
                      return (
                        <PrintingPicker
                          definitionId={defId}
                          selectedPrintingId={currentPrintingId}
                          currentFaceUrl={selectedCard?.faceUrl ?? null}
                          mode={deck.mode === "open" ? "open" : "collection"}
                          onResolveActive={(choice, choices) => {
                            cachePrintingChoices(defId, choices);
                            setActivePrinting(
                              choice
                                ? { key: selectionKey, choice, choices }
                                : null,
                            );
                          }}
                          onSelect={(choice, choices) => {
                            cachePrintingChoices(defId, choices);
                            if (!selectedEntry) {
                              setActivePrinting({
                                key: selectionKey,
                                choice,
                                choices,
                              });
                              return;
                            }
                            const result = assignLinePrinting({
                              entries: draft.lines,
                              entryId: selectedEntry.id,
                              definitionId: defId,
                              targetPrintingId: choice.printingId,
                              mode:
                                deck.mode === "open" ? "open" : "collection",
                              availablePrintings: choices,
                              newId,
                            });
                            const unchanged =
                              result.selectedEntryId === selectedEntry.id &&
                              result.entries.length === draft.lines.length &&
                              result.entries.every(
                                (e, idx) =>
                                  e.card?.printingId ===
                                    draft.lines[idx]?.card?.printingId &&
                                  e.quantity === draft.lines[idx]?.quantity,
                              );
                            if (unchanged && deck.mode !== "open") {
                              toast(
                                "All owned copies of that printing are already in this deck.",
                              );
                              return;
                            }
                            setActivePrinting({
                              key: `deck:${result.selectedEntryId}`,
                              choice,
                              choices,
                            });
                            setDraft((current) => ({
                              ...current,
                              lines: result.entries,
                            }));
                            if (result.selectedEntryId !== selectedEntry.id) {
                              setSelection({
                                origin: "deck",
                                entryId: result.selectedEntryId,
                              });
                            }
                          }}
                        />
                      );
                    })()}
                    {selectedEntry && !isRole(selectedEntry.section) ? (
                      (() => {
                        const roleBtn = roleAction(selectedCard, {
                          entryId: selectedEntry.id,
                        });
                        return roleBtn ? (
                          <div className={s.moves}>{roleBtn}</div>
                        ) : null;
                      })()
                    ) : !selectedEntry && selection.origin === "search" ? (
                      (() => {
                        const searchKey = `search:${selection.name}`;
                        const chosenPrinting =
                          activePrinting?.key === searchKey
                            ? activePrinting.choice
                            : null;
                        const roleCardRef =
                          selection.card && chosenPrinting
                            ? {
                                definitionId: selection.card.definitionId,
                                printingId: chosenPrinting.printingId,
                              }
                            : selection.card;
                        const roleBtn = roleAction(selectedCard, {
                          name: selection.name,
                          ...(roleCardRef ? { card: roleCardRef } : {}),
                        });
                        return roleBtn ? (
                          <div className={s.moves}>{roleBtn}</div>
                        ) : null;
                      })()
                    ) : null}
                </div>
              )}
            </div>
          </section>

          <section className={`${s.pane} ${s.deckPane}`} aria-label="Deck">
            <div
              className={s.deckHead}
              onKeyDown={(event: KeyboardEvent<HTMLDivElement>) => {
                if (event.key !== "ArrowDown") return;
                const target = event.target as HTMLElement | null;
                if (
                  target?.closest(
                    '[aria-haspopup="listbox"], [aria-haspopup="menu"], select',
                  )
                ) {
                  return;
                }
                const firstGroup = shownGroups.find(
                  (group) => group.entries.length > 0,
                );
                const firstEntry = firstGroup?.entries[0];
                if (!firstGroup || !firstEntry) return;
                event.preventDefault();
                setCollapsed((current) =>
                  current.filter((label) => label !== firstGroup.label),
                );
                setSelection({ origin: "deck", entryId: firstEntry.id });
                window.requestAnimationFrame(() => {
                  const el = deckScrollRef.current?.querySelector<HTMLElement>(
                    `[data-entry-id="${CSS.escape(firstEntry.id)}"]`,
                  );
                  el?.scrollIntoView({ block: "nearest", inline: "nearest" });
                  const btn = el?.querySelector<HTMLButtonElement>(
                    "button[aria-pressed]",
                  );
                  btn?.focus({ preventScroll: true });
                });
              }}
            >
              <div
                className={s.sectionTabs}
                role="tablist"
                aria-label="Deck sections"
                onKeyDown={(event: KeyboardEvent<HTMLDivElement>) => {
                  const index = BUILDER_SECTIONS.indexOf(section);
                  if (index < 0) return;
                  let nextIndex: number | null = null;
                  if (event.key === "ArrowRight") {
                    nextIndex = (index + 1) % BUILDER_SECTIONS.length;
                  } else if (event.key === "ArrowLeft") {
                    nextIndex =
                      (index - 1 + BUILDER_SECTIONS.length) %
                      BUILDER_SECTIONS.length;
                  } else if (event.key === "Home") {
                    nextIndex = 0;
                  } else if (event.key === "End") {
                    nextIndex = BUILDER_SECTIONS.length - 1;
                  }
                  if (nextIndex === null) return;
                  event.preventDefault();
                  const nextSection = BUILDER_SECTIONS[nextIndex];
                  if (!nextSection) return;
                  setSection(nextSection);
                  const tabs =
                    event.currentTarget.querySelectorAll<HTMLButtonElement>(
                      '[role="tab"]',
                    );
                  tabs[nextIndex]?.focus();
                }}
              >
                {BUILDER_SECTIONS.map((value) => {
                  const isActive = section === value;
                  return (
                    <button
                      key={value}
                      type="button"
                      role="tab"
                      aria-selected={isActive}
                      tabIndex={isActive ? 0 : -1}
                      className={s.sectionTab}
                      onClick={() => {
                        setSection(value);
                      }}
                    >
                      <span>{SECTION_LABEL[value]}</span>
                      <span className={s.sectionCount}>
                        {sectionCount(draft.lines, value)}
                      </span>
                      {isActive && (
                        <motion.span
                          layoutId="builder-section-indicator"
                          className={s.sectionIndicator}
                          transition={{
                            type: "spring",
                            stiffness: 460,
                            damping: 36,
                          }}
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
                  aria-label="Deck view"
                >
                  <button
                    type="button"
                    className={s.viewChoice}
                    aria-pressed={view === "list"}
                    onClick={() => setView("list")}
                  >
                    {view === "list" && (
                      <motion.span
                        layoutId="builder-view-pill"
                        className={s.viewChoicePill}
                        transition={{
                          type: "spring",
                          stiffness: 480,
                          damping: 36,
                        }}
                      />
                    )}
                    <span className={s.viewChoiceInner}>
                      <LayoutList aria-hidden="true" />
                      <span className={s.viewLabel}>List</span>
                    </span>
                  </button>
                  <button
                    type="button"
                    className={s.viewChoice}
                    aria-pressed={view === "cards"}
                    onClick={() => setView("cards")}
                  >
                    {view === "cards" && (
                      <motion.span
                        layoutId="builder-view-pill"
                        className={s.viewChoicePill}
                        transition={{
                          type: "spring",
                          stiffness: 480,
                          damping: 36,
                        }}
                      />
                    )}
                    <span className={s.viewChoiceInner}>
                      <RectangleVertical aria-hidden="true" />
                      <span className={s.viewLabel}>Cards</span>
                    </span>
                  </button>
                </div>
                <span className={s.sortBox}>
                  <SelectMenu
                    label="Group"
                    leadingIcon={<LayerGroup />}
                    value={groupBy === "type" ? "Type" : "Mana value"}
                    options={options(["Type", "Mana value"])}
                    onValueChange={(value) =>
                      setGroupBy(value === "Type" ? "type" : "mana")
                    }
                  />
                </span>
                <span className={s.sortBox}>
                  <SelectMenu
                    label="Sort"
                    leadingIcon={<ArrowUpDown />}
                    value={sortBy === "name" ? "Name" : "Mana value"}
                    options={options(["Name", "Mana value"])}
                    onValueChange={(value) =>
                      setSortBy(value === "Name" ? "name" : "mana")
                    }
                  />
                </span>
              </div>
            </div>
            <div
              ref={deckScrollRef}
              className={s.deckScroll}
              role="region"
              aria-label={`${SECTION_LABEL[section]} cards`}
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
                  {shownGroups.length === 0 ? (
                    <div className={s.quiet}>
                      <EmptyState
                        title={`No cards in ${SECTION_LABEL[section]}`}
                      />
                    </div>
                  ) : (
                    <div className={view === "cards" ? s.tiles : undefined}>
                      {shownGroups.map((group) => {
                        const isOpen = !collapsed.includes(group.label);
                        return (
                          <div
                            key={group.label}
                            className={view === "cards" ? s.tileGroup : s.group}
                          >
                            <button
                              type="button"
                              className={s.groupHead}
                              aria-expanded={isOpen}
                              onClick={() =>
                                setCollapsed((current) =>
                                  isOpen
                                    ? [...current, group.label]
                                    : current.filter(
                                        (label) => label !== group.label,
                                      ),
                                )
                              }
                            >
                              <ChevronDown aria-hidden="true" />
                              {group.label}
                              <span className={s.groupCount}>
                                {String(group.count)}
                              </span>
                            </button>
                            {isOpen &&
                              (view === "cards" ? (
                                <div className={s.cardStack}>
                                  {group.entries.map((entry) => {
                                    const card = find(entry.name);
                                    const isSelected =
                                      selection?.origin === "deck" &&
                                      selection.entryId === entry.id;
                                    const mark = invalidMark(entry);
                                    return (
                                      <div
                                        key={entry.id}
                                        className={s.stackCard}
                                        data-entry-id={entry.id}
                                        data-selected={isSelected}
                                      >
                                        <button
                                          type="button"
                                          className={s.rowSelect}
                                          aria-label={`Inspect ${entry.name}, ${entry.quantity} in ${isRole(entry.section) ? ROLE_LABEL[entry.section] : SECTION_LABEL[section]}`}
                                          aria-pressed={isSelected}
                                          onClick={() =>
                                            select({
                                              origin: "deck",
                                              entryId: entry.id,
                                            })
                                          }
                                        />
                                        {card ? (
                                          <img
                                            className={s.stackCardImg}
                                            src={
                                              (entry.card?.printingId
                                                ? printingFaces[
                                                    entry.card.printingId
                                                  ]
                                                : null) ?? card.faceUrl
                                            }
                                            alt={entry.name}
                                            loading="eager"
                                            decoding="async"
                                          />
                                        ) : (
                                          <span className={s.stackCardFallback}>
                                            {entry.name}
                                          </span>
                                        )}
                                        {!isRole(entry.section) && (
                                          <>
                                            <span
                                              className={s.stackQtyBadge}
                                              aria-hidden="true"
                                            >
                                              ×{entry.quantity}
                                            </span>
                                            <span className={s.stackQuickControls}>
                                              <button
                                                type="button"
                                                className={s.stackQuickBtn}
                                                aria-label={
                                                  copiesOf(entry) === 1n
                                                    ? `Remove ${entry.name}`
                                                    : `Decrease ${entry.name}`
                                                }
                                                onClick={(event) => {
                                                  event.stopPropagation();
                                                  setQuantityDraft(null);
                                                  const removingLast =
                                                    copiesOf(entry) === 1n;
                                                  editEntries((entries) =>
                                                    setCopies(
                                                      entries,
                                                      entry.id,
                                                      copiesOf(entry) - 1n,
                                                    ),
                                                  );
                                                  if (removingLast && isSelected) {
                                                    selectAfterRemoving(entry.id);
                                                  }
                                                }}
                                              >
                                                {copiesOf(entry) === 1n ? (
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
                                                aria-label={`Increase ${entry.name}`}
                                                disabled={
                                                  addBlock(entry.name) !== null
                                                }
                                                onClick={(event) => {
                                                  event.stopPropagation();
                                                  increaseEntry(entry);
                                                }}
                                              >
                                                <Plus aria-hidden="true" />
                                              </button>
                                            </span>
                                          </>
                                        )}
                                        {mark && (
                                          <span className={s.stackInvalid}>
                                            {mark}
                                          </span>
                                        )}
                                      </div>
                                    );
                                  })}
                                </div>
                              ) : (
                                group.entries.map((entry) => {
                                  const card = find(entry.name);
                                  const isSelected =
                                    selection?.origin === "deck" &&
                                    selection.entryId === entry.id;
                                  const pick = (
                                    <button
                                      type="button"
                                      className={s.rowSelect}
                                      aria-label={`Inspect ${entry.name}, ${entry.quantity} in ${isRole(entry.section) ? ROLE_LABEL[entry.section] : SECTION_LABEL[section]}`}
                                      aria-pressed={isSelected}
                                      onClick={() =>
                                        select({
                                          origin: "deck",
                                          entryId: entry.id,
                                        })
                                      }
                                    />
                                  );
                                  return (
                                    <div
                                      key={entry.id}
                                      className={s.listRow}
                                      data-entry-id={entry.id}
                                      data-selected={isSelected}
                                    >
                                      {pick}
                                      {isRole(entry.section) ? (
                                        <span className={s.quantity}>
                                          {entry.quantity}
                                        </span>
                                      ) : (
                                        <span
                                          className={s.inlineStepper}
                                          data-inline-stepper=""
                                        >
                                          <button
                                            type="button"
                                            className={s.inlineStepperBtn}
                                            aria-label={
                                              copiesOf(entry) === 1n
                                                ? `Remove ${entry.name}`
                                                : `Decrease ${entry.name}`
                                            }
                                            onClick={(event) => {
                                              event.stopPropagation();
                                              setQuantityDraft(null);
                                              const removingLast =
                                                copiesOf(entry) === 1n;
                                              editEntries((entries) =>
                                                setCopies(
                                                  entries,
                                                  entry.id,
                                                  copiesOf(entry) - 1n,
                                                ),
                                              );
                                              if (removingLast && isSelected) {
                                                selectAfterRemoving(entry.id);
                                              }
                                            }}
                                          >
                                            {copiesOf(entry) === 1n ? (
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
                                            aria-label={`Increase ${entry.name}`}
                                            disabled={
                                              addBlock(entry.name) !== null
                                            }
                                            onClick={(event) => {
                                              event.stopPropagation();
                                              increaseEntry(entry);
                                            }}
                                          >
                                            <Plus aria-hidden="true" />
                                          </button>
                                        </span>
                                      )}
                                      {card ? (
                                        <img
                                          className={s.thumb}
                                          src={
                                            (entry.card?.printingId &&
                                            printingFaces[entry.card.printingId]
                                              ? toArtCropUrl(
                                                  printingFaces[
                                                    entry.card.printingId
                                                  ],
                                                )
                                              : null) ?? card.artUrl
                                          }
                                          alt=""
                                        />
                                      ) : (
                                        <span className={s.thumb} />
                                      )}
                                      <span className={s.cardName}>
                                        {entry.name}
                                      </span>
                                      <span className={s.cardType}>
                                        {card?.type}
                                      </span>
                                      <span className={s.rowEnd}>
                                        <CardCost card={card} />
                                        {invalidMark(entry)}
                                      </span>
                                    </div>
                                  );
                                })
                              ))}
                          </div>
                        );
                      })}
                    </div>
                  )}
                </motion.div>
              </AnimatePresence>
            </div>
          </section>

          <section
            className={`${s.pane} ${s.searchPane}`}
            aria-label="Card search"
            onKeyDown={(event: KeyboardEvent<HTMLElement>) => {
              if (event.key === "Escape" && search.query.length > 0) {
                event.preventDefault();
                search.setQuery("");
                return;
              }
              if (search.results.length === 0) return;
              const target = event.target as HTMLElement | null;
              if (target?.closest('[role="combobox"]')) return;

              if (event.key === "ArrowDown" || event.key === "ArrowUp") {
                event.preventDefault();
                const delta = event.key === "ArrowDown" ? 1 : -1;
                const nextIndex =
                  (highlightedIndex + delta + search.results.length) %
                  search.results.length;
                setHighlightedIndex(nextIndex);
                const targetCard = search.results[nextIndex];
                if (targetCard) {
                  setSelection({
                    origin: "search",
                    name: targetCard.name,
                    ...(targetCard.card ? { card: targetCard.card } : {}),
                  });
                }
                const rowEl =
                  searchListRef.current?.querySelector<HTMLElement>(
                    `[data-result-index="${nextIndex}"]`,
                  );
                rowEl?.scrollIntoView({ block: "nearest" });
                return;
              }
              if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                // Let the explicit + button handle its own Enter activation without double-adding.
                if (target?.closest(`.${s.add}`)) return;
                const targetCard =
                  (selection?.origin === "search"
                    ? search.results.find((r) => r.name === selection.name)
                    : null) ??
                  search.results[highlightedIndex] ??
                  search.results[0];
                if (!targetCard) return;
                if (addBlock(targetCard.name) !== null) return;
                event.preventDefault();
                add(
                  targetCard.name,
                  section,
                  targetCard.card,
                  targetCard.customCardRevisionId,
                );
                if (target?.tagName === "INPUT") {
                  (target as HTMLInputElement).select();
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
              {search.filters && (
                <div className={s.filters}>
                  <span className={s.filterBox}>
                    <ColorSelector
                      value={search.filters.color}
                      onValueChange={search.filters.setColor}
                    />
                  </span>
                  <span className={s.filterBox}>
                    <SelectMenu
                      label="Type"
                      leadingIcon={<MagicCard />}
                      value={search.filters.type}
                      options={options(TYPES)}
                      onValueChange={search.filters.setType}
                    />
                  </span>
                </div>
              )}
            </div>
            <div
              ref={searchListRef}
              className={s.searchScroll}
              role="region"
              aria-label="Search results"
              tabIndex={0}
            >
              {search.state === "idle" && (
                <div className={s.quiet}>
                  <EmptyState
                    illustration="search"
                    title="Search by card name"
                  />
                </div>
              )}
              {search.state === "loading" && (
                <div aria-label="Searching cards" role="status">
                  {Array.from({ length: 6 }, (_, index) => (
                    <div
                      key={index}
                      className={s.resultSkeleton}
                      style={{ marginBottom: "5px" }}
                      aria-hidden="true"
                    >
                      <span className={s.resultSkeletonArt} />
                      <span className={s.resultSkeletonMeta}>
                        <span className={s.resultSkeletonTitle} />
                        <span className={s.resultSkeletonType} />
                      </span>
                      <span className={s.resultSkeletonBtn} />
                    </div>
                  ))}
                </div>
              )}
              {search.state === "ready" && search.results.length === 0 && (
                <div className={s.quiet}>
                  <EmptyState title="No matching cards" />
                </div>
              )}
              {search.state === "ready" &&
                search.results.map((found, index) => {
                  const block = addBlock(found.name);
                  const isSelected =
                    selection?.origin === "search" &&
                    selection.name === found.name;
                  const isHighlighted =
                    search.query.trim().length >= 2 &&
                    index === highlightedIndex;
                  return (
                    <div
                      key={
                        found.card?.definitionId ??
                        found.customCardRevisionId ??
                        found.name
                      }
                      className={s.result}
                      data-result-index={index}
                      data-selected={isSelected}
                      data-highlighted={isHighlighted ? "true" : undefined}
                    >
                      <button
                        type="button"
                        className={s.rowSelect}
                        aria-label={`Inspect ${found.name}`}
                        aria-pressed={isSelected}
                        onClick={() => {
                          setHighlightedIndex(index);
                          select({
                            origin: "search",
                            name: found.name,
                            ...(found.card ? { card: found.card } : {}),
                          });
                        }}
                      />
                      {found.facts?.artUrl ? (
                        <img
                          className={s.resultArt}
                          src={found.facts.artUrl}
                          alt=""
                          loading="eager"
                          decoding="async"
                          fetchPriority={index < 8 ? "high" : "auto"}
                        />
                      ) : (
                        <span className={s.resultArt} aria-hidden="true" />
                      )}
                    <span className={s.resultMeta}>
                      <span className={s.resultName}>{found.name}</span>
                      {found.facts && (
                        <span className={s.resultType}>
                          {found.facts.type}
                        </span>
                      )}
                    </span>
                    <CardCost card={found.facts} />
                    {block ? (
                      <Tooltip
                        className={s.add}
                        text={block}
                        placement="left"
                        aria-disabled="true"
                        aria-label={`Add ${found.name} to ${SECTION_LABEL[section]}`}
                      >
                        <Plus aria-hidden="true" />
                      </Tooltip>
                    ) : (
                      <button
                        type="button"
                        className={s.add}
                        aria-label={`Add ${found.name} to ${SECTION_LABEL[section]}`}
                        onClick={() =>
                          add(
                            found.name,
                            section,
                            found.card,
                            found.customCardRevisionId,
                          )
                        }
                      >
                        <Plus aria-hidden="true" />
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          </section>
        </div>
      </div>

      <div
        className={s.paneSwitch}
        role="group"
        aria-label="Builder panes"
        data-frame="pane-switch"
      >
        {PANES.map((choice) => (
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
      </div>

      <UnsavedChangesDialog
        open={blocker.state === "blocked"}
        itemName={draft.name}
        isSaving={isSaving}
        onClose={() => blocker.reset?.()}
        onDiscard={() => blocker.proceed?.()}
        onSave={() =>
          // Leave only once the save is accepted. A failed save keeps the draft and this screen.
          void save().then((isSaved) =>
            isSaved ? blocker.proceed?.() : blocker.reset?.(),
          )
        }
      />
      <Dialog
        open={dialog === "export"}
        title="Export deck"
        onClose={() => setDialog(null)}
        actions={
          <ActionButton
            treatment="compact-form"
            emphasis="primary"
            // An empty deck has nothing to save.
            disabled={exportText === ""}
            onClick={() =>
              void saveTextFile(
                textFileName(draft.name, "deck"),
                exportText,
              ).then((outcome) => {
                if (outcome === "saved") toast.success("Deck list saved.");
                if (outcome === "failed")
                  toast.error("Couldn’t save the file.");
              })
            }
          >
            Download .txt
          </ActionButton>
        }
      >
        <div className={s.exportBox}>
          <button
            type="button"
            className={s.exportCopy}
            aria-label="Copy deck list"
            title={exportNotice === "copied" ? "Copied" : "Copy deck list"}
            data-copied={exportNotice === "copied" ? "true" : undefined}
            disabled={exportText === ""}
            onClick={() => {
              navigator.clipboard.writeText(exportText).then(
                () => {
                  setExportNotice("copied");
                  toast.success("Deck list copied.");
                  window.setTimeout(
                    () =>
                      setExportNotice((cur) => (cur === "copied" ? null : cur)),
                    1800,
                  );
                },
                () => toast.error("Couldn’t copy list."),
              );
            }}
          >
            {exportNotice === "copied" ? (
              <Check aria-hidden="true" />
            ) : (
              <Copy aria-hidden="true" />
            )}
          </button>
          <textarea
            className={s.exportText}
            aria-label="Deck list"
            readOnly
            value={exportText}
          />
        </div>
      </Dialog>
      {dialog === "appearance" && source.appearanceOptions && (
        <AppearanceDialog
          initial={draft.appearance ?? EMPTY_APPEARANCE}
          optional={source.appearanceOptions.optional}
          // Select updates the deck being edited. Save writes it with everything else.
          onConfirm={(appearance) => {
            setDraft((current) => ({ ...current, appearance }));
            return Promise.resolve(succeeded(undefined));
          }}
          onClose={() => setDialog(null)}
        />
      )}
      <ConfirmationDialog
        open={dialog === "delete"}
        appearance="lobby"
        tone="danger"
        title="Delete deck?"
        description={`Delete ${draft.name}? This cannot be undone.`}
        cancelLabel="Cancel"
        confirmLabel="Delete"
        onCancel={() => setDialog(null)}
        onConfirm={() =>
          void source.remove?.().then((result) => {
            if (result.status !== "success") {
              setDialog(null);
              setNotice(result.message);
              return;
            }
            isLeaving.current = true;
            void navigate(shelfPath, { replace: true });
          })
        }
      />
    </section>
  );
}

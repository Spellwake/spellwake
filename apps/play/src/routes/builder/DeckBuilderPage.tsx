import { OpenFormatSelector, useOutsidePool } from "../pools/CardPools";
import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { useNavigate } from "react-router-dom";
import type { DeckView, Density } from "../../components/builder/DeckBoard";
import { useDeckHistory } from "../../components/builder/use-deck-history";
import * as boardStyle from "../../components/builder/deck-board.css";
import { Circle, Gauge, RotateCcw, RotateCw } from "@spellwake/ui/icons";
import {
  ActionButton,
  EmptyState,
  QuantityControl,
  Tooltip,
  toast,
} from "@spellwake/ui";
import { useSetAtom } from "jotai";
import {
  isUnlimitedBasicLandPrinting,
  unlimitedBasicLandForName,
} from "@spellwake/application-contracts";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { usePageTitle } from "../../atoms/page-title";
import { IssueTooltipList } from "../../components/stage/ObjectShelfLayout";
import { CardSearchPane } from "../../components/CardSearchPane";
import { FormatSelector } from "../../components/FormatSelector";
import {
  PrintingPicker,
  type PrintingChoice,
} from "../../components/PrintingPicker";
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
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { TaskHeader } from "../../components/shell/TaskHeader";
import { useShellLayout } from "../../lib/display-scale";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { toArtCropUrl } from "../../data/scryfall-images";
import { resolveCardDisplayName } from "../../data/card-display-name";
import {
  deckPrintingChoices,
  printingChoice,
} from "../../data/printing-choice";
import { cardKey, type BuilderCard } from "../../data/builder-catalogue";
import {
  evaluateCanlanderDeck,
  isCanadianHighlanderFormat,
} from "../../data/canlander-points";
import {
  evaluateClientBracketPreview,
  getCommanderBracketMeta,
  isCommanderFormatLabel,
  isPermanentFastManaCard,
} from "../../data/commander-brackets";
import {
  useSyncedCanlanderManifest,
  useSyncedCommanderBracketManifest,
} from "../../data/automation-manifests";
import { faceCardOf } from "../../data/deck-face";
import type {
  DeckBuilderSource,
  DeckDraft,
  SourceGap,
} from "../../decks/deck-sources";
import { useConnectedCards } from "../../collection/connected-cards";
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
  type DeckGroup,
  type DeckGrouping,
  type DeckSort,
  type DeckLine,
  type DeckRole,
  type PrintingCapacity,
} from "../../data/deck-draft";
import { deckIssuesCacheAtom } from "../../atoms/deck-shelf";
import { appearanceMetadataFromSelection } from "../../data/spellwake-list-format";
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

const ROLE_LABEL: Record<DeckRole, string> = {
  commander: "Commander",
  companion: "Companion",
};

const GROUP_OPTIONS = [
  { value: "type", label: "Type" },
  { value: "mana", label: "Mana value" },
  { value: "color", label: "Color" },
  { value: "none", label: "None" },
] as const;

const SORT_OPTIONS = [
  { value: "name", label: "Name" },
  { value: "mana", label: "Mana value" },
  { value: "type", label: "Type" },
  { value: "color", label: "Color" },
] as const;

const isRole = (section: string): section is DeckRole =>
  section === "commander" || section === "companion";
const newId = (): string => crypto.randomUUID();

type ReadySource = Extract<DeckBuilderSource, { status: "ready" }>;

const GAP_COPY: Record<
  Exclude<SourceGap, "loading"> | "missing",
  { title: string }
> = {
  missing: { title: "Deck not found" },
  "signed-out": { title: "Sign in to open this deck" },
  unregistered: { title: "Finish creating your account" },
  unavailable: { title: "Couldn’t load this deck" },
};

type Selection =
  | { origin: "deck"; entryId: string }
  | {
      origin: "search";
      id: string;
      name: string;
      card?: CardRef;
      customCardRevisionId?: string;
    }
  | null;

/**
 * The deck builder built on the shared BuilderShell, BuilderInspectorPane,
 * BuilderListPane, and CardSearchPane, adding constructed Format legality,
 * Canadian Highlander points, Commander brackets, and Commander/Companion roles.
 */
export function DeckBuilderPage({
  source,
}: {
  source: DeckBuilderSource;
}): ReactElement {
  const navigate = useNavigate();
  if (source.status === "loading") {
    return (
      <section className={s.page} aria-label="Deck builder">
        <div className={s.quiet}>
          <EmblemLoader label="Loading deck" />
        </div>
      </section>
    );
  }
  if (source.status !== "ready") {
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
          <EmptyState
            {...GAP_COPY[source.status]}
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
  return <Workbench key={source.deck.id} source={source} />;
}

function deckMatchKey(entry: {
  name: string;
  card?: { definitionId: string } | undefined;
  customCardRevisionId?: string | undefined;
}): string {
  if (entry.card) return `official:${entry.card.definitionId}`;
  if (entry.customCardRevisionId) return `custom:${entry.customCardRevisionId}`;
  return `name:${cardKey(entry.name)}`;
}

function Workbench({ source }: { source: ReadySource }): ReactElement {
  const { deck, search } = source;
  const [saved, setSaved] = useState<DeckDraft>(() => ({
    name: deck.name,
    formatId: deck.formatId,
    lines: [...deck.lines],
    appearance: deck.appearance,
    faceCard: deck.faceCard,
    facePrintingId: deck.facePrintingId ?? null,
  }));
  const { draft, setDraft, canUndo, canRedo, travel, reconcile } =
    useDeckHistory(saved);
  const [density, setDensity] = useState<Density>("Standard");
  const [mana, setMana] = useState("MV");
  const [markedIds, mark] = useState<string[] | null>(null);
  const [hover, setHover] = useState<Selection>(null);
  const [isSaving, setIsSaving] = useState(false);
  const [section, setSection] = useState<BuilderSection>("main");
  const [view, setView] = useState<DeckView>("list");
  const [groupBy, setGroupBy] = useState<DeckGrouping>("type");
  const [sortBy, setSortBy] = useState<DeckSort>("name");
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
  const [pinned, setPreviewSelection] = useState<Selection>(selection);
  const previewSelection = hover ?? pinned;
  const previewTimerRef = useRef<number | null>(null);
  const lastArrowAtRef = useRef(0);
  useEffect(() => {
    return () => {
      if (previewTimerRef.current !== null) {
        window.clearTimeout(previewTimerRef.current);
      }
    };
  }, []);
  const setSelection = (next: Selection): void => {
    setHover(null);
    hasExplicitSelectionRef.current = true;
    if (previewTimerRef.current !== null) {
      window.clearTimeout(previewTimerRef.current);
      previewTimerRef.current = null;
    }
    setSelectionState(next);
    setPreviewSelection(next);
  };
  const setSelectionFromArrow = (next: Selection): void => {
    setHover(null);
    hasExplicitSelectionRef.current = true;
    setSelectionState(next);
    const now = performance.now();
    const rapid = now - lastArrowAtRef.current < 220;
    lastArrowAtRef.current = now;
    if (previewTimerRef.current !== null) {
      window.clearTimeout(previewTimerRef.current);
      previewTimerRef.current = null;
    }
    if (!rapid) {
      setPreviewSelection(next);
      return;
    }
    previewTimerRef.current = window.setTimeout(() => {
      previewTimerRef.current = null;
      setPreviewSelection(next);
    }, 140);
  };
  const [pane, setPane] = useState<BuilderPane>("deck");
  const [notice, setNotice] = useState<{
    text: string;
    tone: "default" | "success" | "error";
  } | null>(null);
  const [isShellModalOpen, setIsShellModalOpen] = useState(false);
  const [promotedZoom, setPromotedZoom] = useState<{
    card: CardZoomCard;
    sourceElement: HTMLElement | null;
  } | null>(null);
  const inspectorContainerRef = useRef<HTMLDivElement>(null);
  useToastFeedback([
    ...(source.hasCardsFailed
      ? [
          {
            id: "catalogue",
            text: "Couldn’t load cards.",
            tone: "error" as const,
          },
        ]
      : []),
    ...(notice === null
      ? []
      : [
          {
            id: notice.text,
            text: notice.text,
            tone: notice.tone,
            onDismiss: () => setNotice(null),
          },
        ]),
  ]);

  const isCompact = useShellLayout() === "compact";
  const [quantityDraft, setQuantityDraft] = useState<string | null>(null);
  const [quantityError, setQuantityError] = useState<string | null>(null);
  const [activePrinting, setActivePrinting] = useState<{
    key: string;
    choice: PrintingChoice;
    choices: readonly PrintingChoice[];
  } | null>(null);
  const [choicesByDefId, setChoicesByDefId] = useState<
    Record<string, readonly PrintingChoice[]>
  >({});

  const collectionInventory = useWholeInventory(deck.mode !== "open");
  const collectionCards = useConnectedCards(deck.mode !== "open");
  const { ownedByPrinting, heldByPrinting } = useMemo(() => {
    const owned = new Map<string, number>();
    const held = new Map<string, number>();
    if (deck.mode === "open") {
      return { ownedByPrinting: owned, heldByPrinting: held };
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
    return { ownedByPrinting: owned, heldByPrinting: held };
  }, [deck.mode, collectionInventory.pages]);

  const { ownedByDefId, ownedByNameKey, ownedPrintingsByDefId } =
    useMemo(() => {
      const byDef = new Map<string, number>();
      const byName = new Map<string, number>();
      const printingsByDef = new Map<string, PrintingCapacity[]>();
      if (deck.mode !== "collection" || collectionCards.status !== "ready") {
        return {
          ownedByDefId: byDef,
          ownedByNameKey: byName,
          ownedPrintingsByDefId: printingsByDef,
        };
      }
      for (const card of collectionCards.cards) {
        let totalAvailable = 0;
        const capacities: PrintingCapacity[] = [];
        for (const printing of card.printings) {
          const available = ownedByPrinting.get(printing.id) ?? 0;
          if (available > 0) {
            totalAvailable += available;
            capacities.push({
              printingId: printing.id,
              ownedCopies: available,
            });
          }
        }
        byDef.set(card.id, totalAvailable);
        byName.set(cardKey(card.name), totalAvailable);
        if (capacities.length > 0) {
          printingsByDef.set(card.id, capacities);
        }
      }
      return {
        ownedByDefId: byDef,
        ownedByNameKey: byName,
        ownedPrintingsByDefId: printingsByDef,
      };
    }, [deck.mode, collectionCards, ownedByPrinting]);

  const [hasAutoTrimmed, setHasAutoTrimmed] = useState(false);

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
      setHasAutoTrimmed(true);
      reconcile((current) => ({ ...current, lines: nextLines }));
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
      const ownedForDef = ownedPrintingsByDefId.get(definitionId);
      if (ownedForDef && ownedForDef.length > 0) return ownedForDef;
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

  // A definition's default printing can be different from the one in the deck.
  // Resolve by printing ID from the first render, including the finish and set.
  const savedPrintings = useMemo(
    () => new Map(deck.printings.map((p) => [p.id, printingChoice(p, null)])),
    [deck.printings],
  );
  const deckPrintings = useMemo(
    () => deckPrintingChoices(draft.lines, savedPrintings, choicesByDefId),
    [savedPrintings, draft.lines, choicesByDefId],
  );

  const cachePrintingChoices = (
    definitionId: string,
    choices: readonly PrintingChoice[],
  ): void => {
    setChoicesByDefId((prev) =>
      prev[definitionId] === choices
        ? prev
        : { ...prev, [definitionId]: choices },
    );
  };

  const isDirty = useMemo(
    () =>
      draft.name !== saved.name ||
      draft.formatId !== saved.formatId ||
      JSON.stringify(draft.lines) !== JSON.stringify(saved.lines) ||
      JSON.stringify(draft.appearance) !== JSON.stringify(saved.appearance) ||
      draft.faceCard !== saved.faceCard ||
      (draft.facePrintingId ?? null) !== (saved.facePrintingId ?? null),
    [draft, saved],
  );

  const format = source.formats.find(
    (choice) => choice.id === draft.formatId,
  ) ?? { id: draft.formatId, name: "" };

  const poolKey =
    deck.mode === "open" && deck.id !== "new"
      ? "spellwake:pool:" + deck.id
      : null;
  const [poolId, selectPool] = useState<string | null>(() => {
    try {
      return poolKey ? localStorage.getItem(poolKey) : null;
    } catch {
      return null;
    }
  });
  const setPoolId = (id: string | null) => {
    selectPool(id);
    if (poolKey)
      try {
        if (id) localStorage.setItem(poolKey, id);
        else localStorage.removeItem(poolKey);
      } catch {
        /* Session-only selection if storage is disabled. */
      }
  };
  const setSearchPool = search.setPoolId;
  useEffect(() => {
    setSearchPool?.(poolId);
    return () => setSearchPool?.(null);
  }, [poolId, setSearchPool]);
  const { issues: poolIssues, excluded } = useOutsidePool(poolId, draft.lines);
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
  const sourceFacts = source.facts;
  const sourceLegality = source.legality;
  const isCommanderDeck = isCommanderFormatLabel(format.name);
  const commanderManifest = useSyncedCommanderBracketManifest();
  const commanderBracket = useMemo(() => {
    if (!isCommanderDeck) return null;
    const officialActive = draft.lines.filter(
      (line) => line.section !== "considering" && !line.customCardRevisionId,
    );
    if (officialActive.length === 0) return null;
    const assessment = evaluateClientBracketPreview(
      officialActive.map((line) => {
        const facts = sourceFacts(line.name);
        return {
          name: line.name,
          quantity: Number(line.quantity) || 0,
          ...(facts?.isGameChanger != null
            ? { isGameChanger: facts.isGameChanger }
            : {}),
          ...(facts?.isUniversesBeyond != null
            ? { isUniversesBeyond: facts.isUniversesBeyond }
            : {}),
        };
      }),
      commanderManifest,
    );
    return {
      assessment,
      meta: getCommanderBracketMeta(assessment.assessedBracket),
    };
  }, [isCommanderDeck, draft.lines, sourceFacts, commanderManifest]);

  const baseReport = useMemo(
    () =>
      evaluateDeckLegality({
        entries: draft.lines,
        formatName: format.name,
        lookup: (name) => sourceFacts(name),
        legalityOf: sourceLegality
          ? (name) => sourceLegality(name, format)
          : undefined,
        canlanderPoints: canlander
          ? { total: canlander.totalPoints, budget: canlander.maxPoints }
          : null,
      }),
    [draft.lines, format, sourceFacts, sourceLegality, canlander],
  );

  const legalityReport = poolIssues.length
    ? { isLegal: false, issues: [...baseReport.issues, ...poolIssues] }
    : baseReport;
  const setIssuesCache = useSetAtom(deckIssuesCacheAtom);
  useEffect(() => {
    if (deck.id === "new" || (isDirty && !hasAutoTrimmed)) return;
    setIssuesCache((prev) => {
      const nextIssues = [...baseReport.issues];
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
  }, [
    deck.id,
    isDirty,
    hasAutoTrimmed,
    format.id,
    baseReport.issues,
    setIssuesCache,
  ]);

  useEffect(() => {
    if (notice === null) return;
    const timer = window.setTimeout(() => setNotice(null), 4000);
    return () => window.clearTimeout(timer);
  }, [notice]);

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
    `${section}|${groupBy}|${sortBy}|${view}|${density}`,
  );

  useBuilderSlashShortcut({
    searchWrapRef,
    onFocusSearch: () => setPane("search"),
  });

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
  const previewEntry =
    previewSelection?.origin === "deck"
      ? draft.lines.find((entry) => entry.id === previewSelection.entryId)
      : undefined;
  const previewCard = find(
    previewEntry?.name ??
      (previewSelection?.origin === "search" ? previewSelection.name : ""),
  );

  const { activeUsedByDefId, activeUsedByNameKey, activeUsedByNameWithoutDef } =
    useMemo(() => {
      const byDef = new Map<string, bigint>();
      const byName = new Map<string, bigint>();
      const byNameNoDef = new Map<string, bigint>();
      for (const line of draft.lines) {
        if (line.section === "considering") continue;
        const qty = copiesOf(line);
        const nk = cardKey(line.name);
        byName.set(nk, (byName.get(nk) ?? 0n) + qty);
        if (line.card?.definitionId) {
          byDef.set(
            line.card.definitionId,
            (byDef.get(line.card.definitionId) ?? 0n) + qty,
          );
        } else {
          byNameNoDef.set(nk, (byNameNoDef.get(nk) ?? 0n) + qty);
        }
      }
      return {
        activeUsedByDefId: byDef,
        activeUsedByNameKey: byName,
        activeUsedByNameWithoutDef: byNameNoDef,
      };
    }, [draft.lines]);

  const addBlock = (
    name: string,
    targetSection: BuilderSection = section,
    additionalCopies = 1n,
    definitionId?: string | null,
  ): string | null => {
    const legality = sourceLegality?.(name, format) ?? "legal";
    if (legality !== "legal") {
      return legality === "unknown"
        ? "Can’t verify format eligibility."
        : format.name
          ? `Not legal in ${format.name}.`
          : "Not legal in this format.";
    }
    if (targetSection === "considering") return null;
    const copyBlock = copyLimitBlockReason(
      draft.lines,
      name,
      find(name),
      format.name,
      additionalCopies,
    );
    if (copyBlock) return copyBlock;
    if (
      deck.mode === "collection" &&
      unlimitedBasicLandForName(name) === null &&
      collectionCards.status === "ready" &&
      !collectionInventory.isPending
    ) {
      const nameKey = cardKey(name);
      const totalOwned =
        (definitionId ? ownedByDefId.get(definitionId) : undefined) ??
        ownedByNameKey.get(nameKey) ??
        0;
      const byName = activeUsedByNameKey.get(nameKey) ?? 0n;
      const used = definitionId
        ? (() => {
            const combined =
              (activeUsedByDefId.get(definitionId) ?? 0n) +
              (activeUsedByNameWithoutDef.get(nameKey) ?? 0n);
            return combined > byName ? combined : byName;
          })()
        : byName;
      if (used + additionalCopies > BigInt(totalOwned)) {
        return "All owned copies of this card are already in this deck.";
      }
    }
    return null;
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
    if (
      res.added === 0n &&
      deck.mode !== "open" &&
      entry.section !== "considering"
    ) {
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
    if (next) setPane("inspector");
  };

  async function save(): Promise<boolean> {
    if (isSaving) return false;
    setNotice(null);
    setIsSaving(true);
    const attempt = draft;
    const result = await source.save(attempt);
    setIsSaving(false);
    if (result.status === "success") setSaved(attempt);
    else setNotice({ text: result.message, tone: "error" });
    return result.status === "success";
  }

  const shelfPath =
    deck.mode === "open" ? "/open-play/decks" : "/collection/decks";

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
    const block =
      delta > 0n
        ? addBlock(entry.name, targetSection, delta, entry.card?.definitionId)
        : null;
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

  const roleAction = (
    card: BuilderCard | undefined,
    roleSource: { entryId: string } | { name: string; card?: CardRef },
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
      ("name" in roleSource ? addBlock(roleSource.name, "main") : null);
    return block ? (
      <Tooltip
        text={block}
        placement="bottom"
        aria-disabled="true"
        className={s.pendingAction}
      >
        {decision.label}
      </Tooltip>
    ) : (
      <ActionButton
        treatment="compact-form"
        emphasis="primary"
        onClick={() => {
          const roleEntryId = newId();
          editEntries((entries) =>
            assignRole(entries, roleSource, decision.role, () => roleEntryId),
          );
          setSelection({ origin: "deck", entryId: roleEntryId });
        }}
      >
        {decision.label}
      </ActionButton>
    );
  };

  const faceCard = faceCardOf(
    draft.faceCard,
    draft.lines
      .map((line) => line.name)
      .filter((name) => source.showsOnBox(name)),
  );

  const groups = useMemo(
    () => groupSection(draft.lines, section, { groupBy, sortBy }, find),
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
    if (previewTimerRef.current !== null) {
      window.clearTimeout(previewTimerRef.current);
      previewTimerRef.current = null;
    }
    const next: Selection = { origin: "deck", entryId: first.id };
    setSelectionState((current) =>
      current?.origin === "deck" && current.entryId === first.id
        ? current
        : next,
    );
    setPreviewSelection((current) =>
      current?.origin === "deck" && current.entryId === first.id
        ? current
        : next,
    );
  }, [shownGroups]);

  const selectAfterRemoving = (removedId: string, focusRow = false): void => {
    setHover(null);
    const nextTarget = findNextVisualSelection(navigationGroups, removedId);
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
      focusBuilderEntry(deckScrollRef, nextTarget.entryId);
    }
  };

  const handleEntryStep = (
    current: DeckLine,
    direction: "left" | "right",
    modifiers: BuilderStepperModifiers,
    focusRow: boolean,
  ): void => {
    if (isRole(current.section)) return;
    setHover(null);
    if (direction === "left" && copiesOf(current) === 1n) {
      mark((ids) => ids?.filter((id) => id !== current.id) ?? null);
    }
    if (direction === "right") {
      if (modifiers.shift || modifiers.ctrlOrMeta) {
        const sourceSection: BuilderSection = modifiers.ctrlOrMeta
          ? current.section === "considering"
            ? "main"
            : "considering"
          : current.section === "sideboard"
            ? "main"
            : "sideboard";
        if (
          sourceSection === "considering" &&
          addBlock(
            current.name,
            current.section,
            1n,
            current.card?.definitionId,
          )
        )
          return;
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
      if (
        addBlock(
          current.name,
          current.section,
          1n,
          current.card?.definitionId,
        ) !== null
      )
        return;
      increaseEntry(current);
    } else if (modifiers.shift || modifiers.ctrlOrMeta) {
      const targetSection: BuilderSection = modifiers.ctrlOrMeta
        ? current.section === "considering"
          ? "main"
          : "considering"
        : current.section === "sideboard"
          ? "main"
          : "sideboard";
      if (
        current.section === "considering" &&
        addBlock(current.name, targetSection, 1n, current.card?.definitionId)
      )
        return;
      const removingLast = copiesOf(current) === 1n;
      const isSelected =
        selection?.origin === "deck" && selection.entryId === current.id;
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
      if (removingLast && (focusRow || isSelected)) {
        selectAfterRemoving(current.id, focusRow);
      }
    } else {
      const removingLast = copiesOf(current) === 1n;
      const isSelected =
        selection?.origin === "deck" && selection.entryId === current.id;
      setQuantityDraft(null);
      editEntries((entries) =>
        setCopies(entries, current.id, copiesOf(current) - 1n),
      );
      if (removingLast && (focusRow || isSelected)) {
        selectAfterRemoving(current.id, focusRow);
      }
    }
  };

  const marked = (markedIds ?? []).filter((id) =>
    draft.lines.some((line) => line.id === id && line.section === section),
  );
  const move = (ids: readonly string[], destination: string) => {
    const to = BUILDER_SECTIONS.find((value) => value === destination);
    if (!to || to === section) return;
    const moving = draft.lines.filter(
      (line) => ids.includes(line.id) && line.section === section,
    );
    if (!moving.length) return;
    if (section === "considering") {
      const totals = new Map<string, bigint>();
      for (const line of moving) {
        const key = cardKey(line.name);
        const total = (totals.get(key) ?? 0n) + copiesOf(line);
        totals.set(key, total);
        const block = addBlock(line.name, to, total, line.card?.definitionId);
        if (block) {
          setNotice({ text: line.name + " — " + block, tone: "error" });
          return;
        }
      }
    }
    const lines = moving.reduce(
      (all, line) => moveAll(all, line.id, to),
      draft.lines,
    );
    setDraft({ ...draft, lines });
    mark(null);
    setHover(null);
    setQuantityDraft(null);
    setQuantityError(null);
    if (selectedEntry && ids.includes(selectedEntry.id)) {
      const next = shownGroups
        .flatMap((group) => group.entries)
        .find((line) => !ids.includes(line.id));
      setSelection(next ? { origin: "deck", entryId: next.id } : null);
    }
    toast(
      `Moved ${moving.length === 1 ? moving[0]?.name : moving.length + " cards"} to ${SECTION_LABEL[to]}`,
    );
  };
  const changeHistory = (direction: "undo" | "redo") => {
    travel(direction);
    mark(null);
    setHover(null);
    setQuantityDraft(null);
    setQuantityError(null);
    setActivePrinting(null);
    hasExplicitSelectionRef.current = false;
  };
  useEffect(() => {
    const handleKey = (event: KeyboardEvent) => {
      if (
        event.defaultPrevented ||
        event.altKey ||
        isShellModalOpen ||
        (event.target as HTMLElement | null)?.closest?.(
          "input,textarea,select,[contenteditable=true]",
        ) ||
        document.querySelector(
          '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]',
        )
      )
        return;
      const key = event.key.toLowerCase();
      if (event.ctrlKey || event.metaKey) {
        if (key === "z" || key === "y") {
          event.preventDefault();
          changeHistory(key === "y" || event.shiftKey ? "redo" : "undo");
        }
        return;
      }
      if (key === "escape") {
        mark(null);
        return;
      }
      if (markedIds || !selectedEntry || selectedEntry.section !== section)
        return;
      if (key === "+" || key === "=" || key === "-") {
        event.preventDefault();
        handleEntryStep(
          selectedEntry,
          key === "-" ? "left" : "right",
          { shift: false, ctrlOrMeta: false },
          false,
        );
      }
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  });

  const navigationGroups = useMemo(() => {
    const seen = new Set<string>();
    return shownGroups.map((group) => ({
      ...group,
      entries: group.entries.filter((entry) => {
        if (seen.has(entry.id)) return false;
        seen.add(entry.id);
        return true;
      }),
    }));
  }, [shownGroups]);
  useBuilderArrowNavigation({
    disabled: isShellModalOpen,
    view,
    groups: navigationGroups,
    selectedEntryId: selection?.origin === "deck" ? selection.entryId : null,
    deckScrollRef,
    searchWrapRef,
    searchListRef,
    onExpandGroup: (label) =>
      setCollapsed((current) =>
        current.includes(label) ? current.filter((l) => l !== label) : current,
      ),
    onSelectEntry: (entryId) =>
      setSelectionFromArrow({ origin: "deck", entryId }),
    onHorizontalAction: (current, direction, modifiers) =>
      handleEntryStep(current, direction, modifiers, true),
  });

  const gameChangerKind = (
    name: string,
    facts: BuilderCard | undefined,
    isCustom?: boolean,
  ): "fast-mana" | "game-changer" | null => {
    if (!isCommanderDeck || isCustom) return null;
    if (isPermanentFastManaCard(name, commanderManifest)) return "fast-mana";
    if (facts?.isGameChanger) return "game-changer";
    return null;
  };

  const gameChangerTooltipText = (
    kind: "fast-mana" | "game-changer",
  ): string =>
    kind === "fast-mana"
      ? "Game Changer · Permanent Fast Mana (Bracket 4+)"
      : "Game Changer (Bracket 3+)";

  const invalidMark = (entry: DeckLine): ReactElement | null =>
    excluded.has(entry.id) ? (
      <Tooltip
        className={s.invalid}
        text="Outside the selected card pool."
        aria-label={entry.name + " is outside the selected card pool"}
      >
        !
      </Tooltip>
    ) : source.legality?.(entry.name, format) === "not-legal" ? (
      <Tooltip
        className={s.invalid}
        text={
          format.name
            ? `Not legal in ${format.name}.`
            : "Not legal in this format."
        }
        aria-label={
          format.name
            ? `${entry.name} is not legal in ${format.name}`
            : `${entry.name} is not legal in this format`
        }
      >
        !
      </Tooltip>
    ) : null;

  const statusMark = (
    entry: DeckLine,
    facts: BuilderCard | undefined,
  ): ReactElement | null => {
    const kind = gameChangerKind(
      entry.name,
      facts,
      Boolean(entry.customCardRevisionId),
    );
    if (!kind) return null;
    const text = gameChangerTooltipText(kind);
    return (
      <Tooltip
        className={s.gameChanger}
        text={text}
        aria-label={`${entry.name}: ${text}`}
      >
        <Gauge aria-hidden="true" />
      </Tooltip>
    );
  };

  const listGroups: BuilderListGroup<BuilderListItem & { raw: DeckLine }>[] =
    useMemo(
      () =>
        shownGroups.map((group) => ({
          label: group.label,
          count: String(group.count),
          entries: group.entries.map((entry) => {
            const card = find(entry.name);
            const printingChoiceEntry = entry.card?.printingId
              ? deckPrintings.get(entry.card.printingId)
              : undefined;
            const matchingSearchPrinting = entry.card?.printingId
              ? search.results.find(
                  (found) => found.card?.printingId === entry.card?.printingId,
                )
              : undefined;
            const printingFace =
              printingChoiceEntry?.faceUrl ??
              matchingSearchPrinting?.facts?.faceUrl ??
              null;
            const flavorName = printingChoiceEntry
              ? (printingChoiceEntry.flavorName ?? null)
              : (matchingSearchPrinting?.facts?.flavorName ?? null);
            const artUrl =
              (printingFace ? toArtCropUrl(printingFace) : null) ??
              card?.artUrl ??
              null;
            const faceUrl = printingFace ?? card?.faceUrl ?? null;
            const duplicateName =
              draft.lines.filter(
                (other) =>
                  other.section === entry.section &&
                  cardKey(other.name) === cardKey(entry.name),
              ).length > 1;
            const printingBadge = duplicateName
              ? [
                  printingChoiceEntry?.setCode?.toUpperCase() ??
                    card?.printing?.set?.toUpperCase(),
                  printingChoiceEntry?.finish &&
                  printingChoiceEntry.finish !== "nonfoil"
                    ? printingChoiceEntry.finish
                    : null,
                ]
                  .filter(Boolean)
                  .join(" · ")
              : "";
            const baseSubLabel = card?.type ?? "";
            const subLabel = printingBadge
              ? baseSubLabel
                ? `${baseSubLabel} · ${printingBadge}`
                : printingBadge
              : baseSubLabel;
            return {
              id: entry.id,
              name: entry.name,
              ...(flavorName ? { flavorName } : {}),
              quantity: entry.quantity,
              removeOnDecrease: copiesOf(entry) === 1n,
              canIncrease:
                addBlock(
                  entry.name,
                  entry.section === "considering" ? "considering" : "main",
                  1n,
                  entry.card?.definitionId,
                ) === null,
              hideStepper: isRole(entry.section),
              artUrl,
              faceUrl,
              backUrl:
                printingChoiceEntry?.backUrl ??
                matchingSearchPrinting?.facts?.backUrl ??
                card?.backUrl ??
                null,
              finish:
                printingChoiceEntry?.finish ??
                matchingSearchPrinting?.facts?.finish ??
                card?.finish ??
                null,
              setCode:
                printingChoiceEntry?.setCode ??
                matchingSearchPrinting?.facts?.printing?.set ??
                card?.printing?.set ??
                null,
              collectorNumber:
                printingChoiceEntry?.collectorNumber ??
                matchingSearchPrinting?.facts?.printing?.number ??
                card?.printing?.number ??
                null,
              layout:
                printingChoiceEntry?.layout ??
                matchingSearchPrinting?.facts?.layout ??
                card?.layout ??
                null,
              promoTypes:
                printingChoiceEntry?.promoTypes ??
                matchingSearchPrinting?.facts?.promoTypes ??
                card?.promoTypes ??
                null,
              subLabel,
              ...(card?.cost ? { cost: card.cost } : {}),
              manaValue: card?.manaValue ?? null,
              invalidMark: invalidMark(entry),
              statusMark:
                source.legality?.(entry.name, format) === "not-legal"
                  ? null
                  : statusMark(entry, card),
              ariaLabel: `Inspect ${entry.name}, ${entry.quantity} in ${isRole(entry.section) ? ROLE_LABEL[entry.section] : SECTION_LABEL[section]}`,
              raw: entry,
            };
          }),
        })),
      [
        shownGroups,
        excluded,
        find,
        deckPrintings,
        search.results,
        section,
        format,
        draft.lines,
        deck.mode,
        sourceLegality,
        ownedByDefId,
        ownedByNameKey,
        collectionCards.status,
        collectionInventory.isPending,
        activeUsedByDefId,
        activeUsedByNameKey,
        activeUsedByNameWithoutDef,
        isCommanderDeck,
        commanderManifest,
      ],
    );

  const pinnedEntry =
    pinned?.origin === "deck"
      ? draft.lines.find((line) => line.id === pinned.entryId)
      : undefined;
  const selectionKey =
    pinned?.origin === "deck"
      ? `deck:${pinned.entryId}`
      : pinned?.origin === "search"
        ? `search:${pinned.name}`
        : null;
  const previewSearchFacts =
    previewSelection?.origin === "search"
      ? (search.results.find(
          (found) =>
            (found.card?.definitionId ??
              found.customCardRevisionId ??
              found.name) === previewSelection.id,
        )?.facts ?? null)
      : null;
  const matchedPrinting =
    !hover && selectionKey && activePrinting?.key === selectionKey
      ? activePrinting.choice
      : previewEntry?.card?.printingId
        ? deckPrintings.get(previewEntry.card.printingId)
        : null;
  const inspectorCardUrl =
    matchedPrinting?.faceUrl ??
    previewSearchFacts?.faceUrl ??
    previewCard?.faceUrl ??
    null;
  const previewName =
    previewEntry?.name ??
    (previewSelection?.origin === "search" ? previewSelection.name : null);
  const inspectorPreview: InspectorCardPreview | null =
    previewCard || previewSearchFacts || (inspectorCardUrl && previewName)
      ? {
          url: inspectorCardUrl,
          backUrl:
            matchedPrinting?.backUrl ??
            previewSearchFacts?.backUrl ??
            previewCard?.backUrl ??
            null,
          name: previewCard?.name ?? previewName ?? "",
          setCode: matchedPrinting
            ? matchedPrinting.setCode
            : (previewSearchFacts?.printing?.set ??
              previewCard?.printing?.set ??
              null),
          collectorNumber: matchedPrinting
            ? matchedPrinting.collectorNumber
            : (previewSearchFacts?.printing?.number ??
              previewCard?.printing?.number ??
              null),
          layout:
            matchedPrinting?.layout ??
            previewSearchFacts?.layout ??
            previewCard?.layout ??
            null,
          typeLine: previewSearchFacts?.type ?? previewCard?.type ?? null,
          rulesText: previewSearchFacts?.rules ?? previewCard?.rules ?? null,
          finish:
            matchedPrinting?.finish ??
            previewSearchFacts?.finish ??
            previewCard?.finish ??
            "Nonfoil",
          promoTypes:
            matchedPrinting?.promoTypes ??
            previewSearchFacts?.promoTypes ??
            previewCard?.promoTypes ??
            null,
          hideFinishTag:
            !matchedPrinting &&
            !previewSearchFacts?.finish &&
            !previewCard?.finish,
        }
      : null;

  useEffect(() => {
    if (isShellModalOpen || promotedZoom || !inspectorPreview?.url) return;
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
        previewSelection?.origin === "deck" && view !== "list"
          ? (deckScrollRef.current?.querySelector<HTMLElement>(
              `[data-entry-id="${CSS.escape(previewSelection.entryId)}"] [data-card-face]`,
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
  }, [isShellModalOpen, promotedZoom, inspectorPreview, previewSelection, view]);
  const previewGameChangerKind = previewName
    ? gameChangerKind(
        previewName,
        previewCard,
        Boolean(
          previewEntry?.customCardRevisionId ||
          (previewSelection?.origin === "search" && !previewSelection.card),
        ),
      )
    : null;
  const inspectorIssueBadge =
    previewName && source.legality?.(previewName, format) === "not-legal" ? (
      <Tooltip
        className={s.inspectorIssueBadge}
        placement="top"
        text={
          format.name
            ? `Not legal in ${format.name}.`
            : "Not legal in this format."
        }
        aria-label={
          format.name
            ? `${previewName} is not legal in ${format.name}`
            : `${previewName} is not legal in this format`
        }
      >
        !
      </Tooltip>
    ) : previewName && previewGameChangerKind ? (
      <Tooltip
        className={s.inspectorGameChangerBadge}
        placement="top"
        text={gameChangerTooltipText(previewGameChangerKind)}
        aria-label={`${previewName}: ${gameChangerTooltipText(previewGameChangerKind)}`}
      >
        <Gauge aria-hidden="true" />
      </Tooltip>
    ) : null;

  const inspectorDefId =
    pinnedEntry?.card?.definitionId ??
    (pinned?.origin === "search" ? pinned.card?.definitionId : null) ??
    null;
  const inspectorPrintingId = pinnedEntry
    ? (pinnedEntry.card?.printingId ?? null)
    : selectionKey && activePrinting?.key === selectionKey
      ? activePrinting.choice.printingId
      : pinned?.origin === "search"
        ? (pinned.card?.printingId ?? null)
        : null;

  const matchingLines = useMemo(
    () => new Map(draft.lines.map((line) => [deckMatchKey(line), line])),
    [draft.lines],
  );
  const searchItems = useMemo(
    () =>
      search.results
        .filter((found) => {
          if (mana === "MV") return true;
          const value = found.facts?.manaValue;
          return (
            value != null &&
            (mana === "6+" ? value >= 6 : value === Number(mana))
          );
        })
        .map((found) => ({
          id:
            found.card?.definitionId ??
            found.customCardRevisionId ??
            found.name,
          name: found.name,
          ...(found.facts?.flavorName
            ? { flavorName: found.facts.flavorName }
            : {}),
          type: found.facts?.type ?? "",
          artUrl: found.facts?.artUrl ?? null,
          faceUrl: found.facts?.faceUrl ?? null,
          ...(found.facts?.cost ? { cost: found.facts.cost } : {}),
          inDeck: matchingLines.get(deckMatchKey(found)),
          raw: found,
        })),
    [search.results, mana, matchingLines],
  );

  usePageTitle(draft.name.trim() || (deck.id === "new" ? "New Deck" : null));

  return (
    <BuilderShell
      kind="deck"
      isNew={deck.id === "new"}
      backLabel="Decks"
      shelfPath={shelfPath}
      name={draft.name}
      onRename={(name) => setDraft((current) => ({ ...current, name }))}
      isDirty={isDirty}
      isEmpty={draft.lines.length === 0}
      isSaving={isSaving}
      onSave={save}
      onRemove={
        source.remove
          ? async () => {
              const res = await source.remove!();
              if (res.status === "success") return { ok: true as const };
              setNotice({ text: res.message, tone: "error" });
              return { ok: false as const, message: res.message };
            }
          : null
      }
      onDuplicate={
        source.duplicate
          ? async () => {
              const res = await source.duplicate!({
                ...draft,
                name: `${draft.name} (copy)`.slice(0, 120),
              });
              setNotice(
                res.status === "success"
                  ? { text: "Deck duplicated.", tone: "success" }
                  : { text: res.message, tone: "error" },
              );
            }
          : null
      }
      headerPills={
        <>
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
                canlander.totalPoints > canlander.maxPoints
                  ? ", over budget"
                  : ""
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
              <span className={s.issueCount}>
                {legalityReport.issues.length}
              </span>
            </Tooltip>
          )}
          {commanderBracket &&
            (() => {
              const verified = !isDirty
                ? (source.serverBracketBadge ?? null)
                : null;
              const level = verified
                ? verified.assessedBracket
                : commanderBracket.assessment.assessedBracket;
              const badgeMeta = verified
                ? getCommanderBracketMeta(
                    Math.min(5, Math.max(1, verified.assessedBracket)) as
                      1 | 2 | 3 | 4 | 5,
                  )
                : commanderBracket.meta;
              const { assessment } = commanderBracket;
              const breakdownItems: string[] = [badgeMeta.summary];
              if (assessment.gameChangerCards.length > 0) {
                breakdownItems.push(
                  `Game Changers (${assessment.gameChangerCount}): ${assessment.gameChangerCards.join(", ")}`,
                );
              }
              if (assessment.permanentFastManaCards.length > 0) {
                breakdownItems.push(
                  `Permanent Fast Mana (${assessment.permanentFastManaCount}): ${assessment.permanentFastManaCards.join(", ")}`,
                );
              }
              if (assessment.mldCards.length > 0) {
                breakdownItems.push(
                  `Mass Land Denial: ${assessment.mldCards.join(", ")}`,
                );
              }
              if (assessment.twoCardComboPairs.length > 0) {
                const shownCombos = assessment.twoCardComboPairs
                  .slice(0, 4)
                  .map(([a, b]) => `${a} + ${b}`)
                  .join("; ");
                const extraCombos =
                  assessment.twoCardComboPairs.length > 4
                    ? ` (+${assessment.twoCardComboPairs.length - 4} more)`
                    : "";
                breakdownItems.push(
                  `2-Card Combos: ${shownCombos}${extraCombos}`,
                );
              }
              if (assessment.extraTurnCards.length >= 2) {
                breakdownItems.push(
                  `Extra Turns (${assessment.extraTurnCards.length}): ${assessment.extraTurnCards.join(", ")}`,
                );
              }
              return (
                <Tooltip
                  text={breakdownItems.join("\n")}
                  body={
                    breakdownItems.length > 1 ? (
                      <IssueTooltipList items={breakdownItems} />
                    ) : undefined
                  }
                  placement="bottom"
                  aria-label={`Bracket ${level}: ${badgeMeta.name}. ${breakdownItems.map((item) => item.replace(/\.+$/, "")).join(". ")}`}
                  className={s.pointsPill}
                  data-over="false"
                >
                  <span>{isCompact ? level : `Bracket ${level}`}</span>
                  {!isCompact && (
                    <>
                      <Circle
                        size={6}
                        style={{ color: badgeMeta.color, flexShrink: 0 }}
                        aria-hidden="true"
                      />
                      <span>{badgeMeta.name}</span>
                    </>
                  )}
                </Tooltip>
              );
            })()}
        </>
      }
      compactMenuCommands={[
        {
          id: "undo",
          label: "Undo",
          disabled: !canUndo,
          leading: <RotateCcw />,
        },
        {
          id: "redo",
          label: "Redo",
          disabled: !canRedo,
          leading: <RotateCw />,
        },
      ]}
      onCompactMenuCommand={(id) => {
        if (id === "undo" || id === "redo") changeHistory(id);
      }}
      wideHeaderControls={
        <>
          <ActionButton
            treatment="compact-form"
            className={s.iconOnly}
            icon={<RotateCcw />}
            aria-label="Undo"
            disabled={!canUndo}
            onClick={() => changeHistory("undo")}
          />
          <ActionButton
            treatment="compact-form"
            className={s.iconOnly}
            icon={<RotateCw />}
            aria-label="Redo"
            disabled={!canRedo}
            onClick={() => changeHistory("redo")}
          />
          <span className={s.formatBox}>
            {deck.mode === "open" ? (
              <OpenFormatSelector
                compact
                formats={source.formats}
                baseId={format.id}
                value={poolId}
                onChange={(formatId, pool) => {
                  setPoolId(pool?.id ?? null);
                  if (formatId !== format.id) setDraft((current) => ({ ...current, formatId }));
                }}
              />
            ) : (
              <FormatSelector
                formats={source.formats}
                scope="constructed"
                size="compact"
                value={format.id}
                onValueChange={(formatId) => setDraft((current) => ({ ...current, formatId }))}
              />
            )}
          </span>
        </>
      }
      appearance={draft.appearance}
      appearanceOptions={source.appearanceOptions}
      onAppearanceChange={(appearance) =>
        setDraft((current) => ({ ...current, appearance }))
      }
      showcaseCardFaceUrl={(() => {
        if (!faceCard) return null;
        const faceLine =
          draft.lines.find(
            (line) =>
              line.name === faceCard &&
              (line.card?.printingId ?? null) ===
                (draft.facePrintingId ?? null),
          ) ?? draft.lines.find((line) => line.name === faceCard);
        const printingFace = faceLine?.card?.printingId
          ? deckPrintings.get(faceLine.card.printingId)?.faceUrl
          : null;
        return printingFace ?? find(faceCard)?.faceUrl ?? null;
      })()}
      getExportText={() => {
        const faceLine = faceCard
          ? (draft.lines.find(
              (line) =>
                line.name === faceCard &&
                (line.card?.printingId ?? null) ===
                  (draft.facePrintingId ?? null),
            ) ?? draft.lines.find((line) => line.name === faceCard))
          : undefined;
        const facePrint = faceLine ? source.printingOf(faceLine) : null;
        return exportDeckText(draft.lines, source.printingOf, {
          name: draft.name,
          format: format.name,
          formatId: format.id,
          ...(faceCard
            ? {
                faceCard: {
                  name: faceCard,
                  ...(facePrint
                    ? {
                        setCode: facePrint.set,
                        collectorNumber: facePrint.number,
                      }
                    : {}),
                },
              }
            : {}),
          appearance: appearanceMetadataFromSelection(draft.appearance),
        });
      }}
      pane={pane}
      onPaneChange={setPane}
      onModalOpenChange={setIsShellModalOpen}
      extraDialogs={
        <CardZoomOverlay
          card={promotedZoom?.card ?? null}
          origin={null}
          sourceElement={promotedZoom?.sourceElement ?? null}
          onClose={() => setPromotedZoom(null)}
        />
      }
    >
      <div ref={inspectorContainerRef} style={{ display: "contents" }}>
        <BuilderInspectorPane
        ariaLabel="Selected card"
        backdropUrl={
          matchedPrinting?.faceUrl ?? previewCard?.artUrl ?? inspectorCardUrl
        }
        showcase={
          !hover &&
          selectedEntry &&
          source.canChooseFaceCard &&
          source.showsOnBox(selectedEntry.name)
            ? {
                isActive: (() => {
                  if (faceCard !== selectedEntry.name) return false;
                  const resolvedFaceLine =
                    draft.lines.find(
                      (line) =>
                        line.name === faceCard &&
                        (line.card?.printingId ?? null) ===
                          (draft.facePrintingId ?? null),
                    ) ?? draft.lines.find((line) => line.name === faceCard);
                  return resolvedFaceLine?.id === selectedEntry.id;
                })(),
                activeTooltip: "Deck face card",
                inactiveTooltip: "Use as deck face card",
                activeAriaLabel: `${selectedEntry.name} is the deck face card`,
                inactiveAriaLabel: `Set ${selectedEntry.name} as deck face card`,
                onActivate: () =>
                  setDraft((current) => ({
                    ...current,
                    faceCard: selectedEntry.name,
                    facePrintingId: selectedEntry.card?.printingId ?? null,
                  })),
              }
            : null
        }
        issueBadge={inspectorIssueBadge}
        hasSelection={Boolean(
          hover ||
          (selection && !(selection.origin === "deck" && !selectedEntry)),
        )}
        preview={inspectorPreview}
        fallbackName={previewName}
      >
        {hover && (
          <div className={boardStyle.hoverInfo}>
            {resolveCardDisplayName(
              previewName ?? "",
              matchedPrinting?.flavorName ?? previewCard?.flavorName,
            ).inlineText}
            <div className={boardStyle.note}>{previewCard?.type}</div>
          </div>
        )}
        <div style={{ display: hover ? "none" : "contents" }}>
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
                    setDraft((current) => ({ ...current, lines: nextEntries }));
                    if (nextMain) {
                      setSelection({ origin: "deck", entryId: nextMain.id });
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
                    const removingLast = copiesOf(selectedEntry) === 1n;
                    editEntries((entries) =>
                      setCopies(
                        entries,
                        selectedEntry.id,
                        copiesOf(selectedEntry) - 1n,
                      ),
                    );
                    if (removingLast) selectAfterRemoving(selectedEntry.id);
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
                        onClick={() => move([selectedEntry.id], other)}
                      >
                        {SECTION_LABEL[other]}
                      </ActionButton>
                    ))}
                  </div>
                </div>
              </>
            )
          ) : (
            selection?.origin === "search" &&
            (() => {
              const renderAddTarget = (
                target: (typeof BUILDER_SECTIONS)[number],
                compactLabel: boolean,
              ) => {
                const block = addBlock(
                  selection.name,
                  target,
                  1n,
                  selection.card?.definitionId,
                );
                const label = compactLabel
                  ? SECTION_LABEL[target]
                  : `Add to ${SECTION_LABEL[target]}`;
                const fullLabel = `Add to ${SECTION_LABEL[target]}`;
                return block ? (
                  <Tooltip
                    key={target}
                    text={block}
                    aria-label={fullLabel}
                    aria-disabled="true"
                    className={s.pendingAction}
                  >
                    {label}
                  </Tooltip>
                ) : (
                  <ActionButton
                    key={target}
                    treatment="compact-form"
                    aria-label={compactLabel ? fullLabel : undefined}
                    onClick={() => {
                      const chosenPrinting =
                        activePrinting?.key === `search:${selection.name}`
                          ? activePrinting.choice
                          : null;
                      const cardRef =
                        selection.card && chosenPrinting
                          ? {
                              definitionId: selection.card.definitionId,
                              printingId: chosenPrinting.printingId,
                            }
                          : selection.card;
                      add(
                        selection.name,
                        target,
                        cardRef,
                        selection.customCardRevisionId,
                      );
                    }}
                  >
                    {label}
                  </ActionButton>
                );
              };
              const [primaryTarget, ...secondaryTargets] = BUILDER_SECTIONS;
              return (
                <div className={s.moves}>
                  {primaryTarget && renderAddTarget(primaryTarget, false)}
                  {secondaryTargets.length > 0 && (
                    <div className={s.movePair}>
                      {secondaryTargets.map((target) =>
                        renderAddTarget(target, true),
                      )}
                    </div>
                  )}
                </div>
              );
            })()
          )}

          {inspectorDefId && selectionKey && (
            <PrintingPicker
              definitionId={inspectorDefId}
              selectedPrintingId={inspectorPrintingId}
              currentFaceUrl={
                find(
                  pinnedEntry?.name ??
                    (pinned?.origin === "search" ? pinned.name : ""),
                )?.faceUrl ?? null
              }
              mode={deck.mode === "open" ? "open" : "collection"}
              ownedByPrinting={
                deck.mode === "collection" ? ownedByPrinting : undefined
              }
              onResolveActive={(choice, choices) => {
                cachePrintingChoices(inspectorDefId, choices);
                setActivePrinting(
                  choice ? { key: selectionKey, choice, choices } : null,
                );
              }}
              onSelect={(choice, choices) => {
                cachePrintingChoices(inspectorDefId, choices);
                const targetEntry = pinnedEntry;
                if (!targetEntry) {
                  setActivePrinting({ key: selectionKey, choice, choices });
                  return;
                }
                const result = assignLinePrinting({
                  entries: draft.lines,
                  entryId: targetEntry.id,
                  definitionId: inspectorDefId,
                  targetPrintingId: choice.printingId,
                  mode: deck.mode === "open" ? "open" : "collection",
                  availablePrintings: choices,
                  newId,
                });
                const unchanged =
                  result.selectedEntryId === targetEntry.id &&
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
                setDraft((current) => ({ ...current, lines: result.entries }));
                if (result.selectedEntryId !== targetEntry.id) {
                  setSelection({
                    origin: "deck",
                    entryId: result.selectedEntryId,
                  });
                }
              }}
            />
          )}

          {selectedEntry && !isRole(selectedEntry.section)
            ? (() => {
                const roleBtn = roleAction(selectedCard, {
                  entryId: selectedEntry.id,
                });
                return roleBtn ? (
                  <div className={s.moves}>{roleBtn}</div>
                ) : null;
              })()
            : !selectedEntry && selection?.origin === "search"
              ? (() => {
                  const chosenPrinting =
                    activePrinting?.key === `search:${selection.name}`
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
              : null}
        </div>
      </BuilderInspectorPane>
      </div>

      <BuilderListPane
        paneAriaLabel="Deck"
        tabsAriaLabel="Deck sections"
        scrollAriaLabel={`${SECTION_LABEL[section]} cards`}
        layoutIdPrefix="builder"
        scrollRef={deckScrollRef}
        sections={BUILDER_SECTIONS.map((value) => ({
          id: value,
          label: SECTION_LABEL[value],
          count: String(sectionCount(draft.lines, value)),
        }))}
        activeSection={section}
        onSectionChange={(sec) => {
          if (sec === section) return;
          setQuantityDraft(null);
          setQuantityError(null);
          setSection(sec as BuilderSection);
          setCollapsed([]);
          mark(null);
          setSelection(null);
          hasExplicitSelectionRef.current = false;
        }}
        board={{
          view,
          changeView: setView,
          density,
          changeDensity: setDensity,
          collapse: setCollapsed,
          selecting: markedIds !== null,
          marked,
          mark,
          move,
          hover: (id) =>
            setHover(
              !isCompact && id && id !== selectedEntry?.id
                ? { origin: "deck", entryId: id }
                : null,
            ),
        }}
        view={view === "grid" ? "cards" : view}
        onViewChange={setView}
        groupBy={groupBy}
        groupOptions={GROUP_OPTIONS}
        onGroupByChange={(next) => {
          setCollapsed([]);
          setGroupBy(next as DeckGrouping);
        }}
        sortBy={sortBy}
        sortOptions={SORT_OPTIONS}
        onSortByChange={(next) => setSortBy(next as DeckSort)}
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
        selectedEntryId={
          selection?.origin === "deck" ? selection.entryId : null
        }
        onSelectEntry={(item) => select({ origin: "deck", entryId: item.id })}
        onInspectEntry={(item, sourceElement) => {
          select({ origin: "deck", entryId: item.id });
          if (!item.faceUrl) return;
          const card = find(item.name);
          setPromotedZoom({
            card: buildBuilderZoomCard({
              url: item.faceUrl,
              backUrl: item.backUrl ?? card?.backUrl ?? null,
              name: item.name,
              finish: item.finish ?? card?.finish ?? "Nonfoil",
              setCode: item.setCode ?? card?.printing?.set ?? null,
              collectorNumber:
                item.collectorNumber ?? card?.printing?.number ?? null,
              layout: item.layout ?? card?.layout ?? null,
              typeLine: card?.type ?? null,
              rulesText: card?.rules ?? null,
              promoTypes: item.promoTypes ?? card?.promoTypes ?? null,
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
        emptyTitle={`No cards in ${SECTION_LABEL[section]}`}
      />

      <CardSearchPane
        ariaLabel="Card search"
        query={search.query}
        onQueryChange={search.setQuery}
        filters={
          search.filters
            ? {
                color: search.filters.color,
                onColorChange: search.filters.setColor,
                type: search.filters.type,
                onTypeChange: search.filters.setType,
                mana: { value: mana, change: setMana },
              }
            : null
        }
        onHover={(item) => {
          setHover(
            item &&
              !isCompact &&
              !(selection?.origin === "search" && selection.id === item.id)
              ? {
                  origin: "search",
                  id: item.id,
                  name: item.name,
                  ...(item.raw.card ? { card: item.raw.card } : {}),
                }
              : null,
          );
        }}
        locate={(item) => {
          const line = item.inDeck;
          if (!line) return null;
          return () => {
            setSection(isRole(line.section) ? "main" : line.section);
            setCollapsed([]);
            mark(null);
            setSelection({ origin: "deck", entryId: line.id });
            setPane("deck");
            focusBuilderEntry(deckScrollRef, line.id);
          };
        }}
        onResetFilters={() => {
          search.setQuery("");
          search.filters?.setColor("All");
          search.filters?.setType("All");
          setMana("MV");
        }}
        state={search.state}
        results={searchItems}
        selectedId={selection?.origin === "search" ? selection.id : null}
        searchWrapRef={searchWrapRef}
        searchListRef={searchListRef}
        addLabel={(item) => `Add ${item.name} to ${SECTION_LABEL[section]}`}
        addBlock={(item, destination = section) =>
          addBlock(item.name, destination, 1n, item.raw.card?.definitionId)
        }
        onSelect={(item, source) => {
          const next: Selection = {
            origin: "search",
            id: item.id,
            name: item.name,
            ...(item.raw.card ? { card: item.raw.card } : {}),
            ...(item.raw.customCardRevisionId
              ? { customCardRevisionId: item.raw.customCardRevisionId }
              : {}),
          };
          if (source === "arrow") setSelectionFromArrow(next);
          else setSelection(next);
          setQuantityDraft(null);
          setQuantityError(null);
          if (source === "click") setPane("inspector");
        }}
        onAdd={(item, destination = section) => {
          if (item.raw.card?.printingId && item.raw.facts) {
            const defId = item.raw.card.definitionId;
            const pid = item.raw.card.printingId;
            const facts = item.raw.facts;
            const syntheticChoice: PrintingChoice = {
              printingId: pid,
              flavorName: facts.flavorName ?? null,
              faceUrl: facts.faceUrl ?? null,
              backUrl: facts.backUrl ?? null,
              finish: facts.finish ?? "Nonfoil",
              promoTypes: facts.promoTypes ?? null,
              setCode: facts.printing?.set ?? null,
              layout: facts.layout ?? null,
              setName: null,
              collectorNumber: facts.printing?.number ?? null,
              ownedCopies: null,
            };
            setChoicesByDefId((prev) => {
              const existing = prev[defId];
              if (existing?.some((c) => c.printingId === pid)) return prev;
              return {
                ...prev,
                [defId]: existing ? [...existing, syntheticChoice] : [syntheticChoice],
              };
            });
          }
          add(
            item.name,
            destination,
            item.raw.card,
            item.raw.customCardRevisionId,
          );
        }}
      />
    </BuilderShell>
  );
}

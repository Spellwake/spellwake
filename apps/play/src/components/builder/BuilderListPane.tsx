import {
  memo,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type MutableRefObject,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import { useAtom } from "jotai";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowUpDown,
  ChevronDown,
  LayerGroup,
  LayoutList,
  Minus,
  Plus,
  RectangleVertical,
  Trash2,
} from "@spellwake/ui/icons";
import { EmptyState, RadioGroup, SelectMenu, TabBar } from "@spellwake/ui";
import { dividerBottom } from "@spellwake/ui/tokens";
import { builderCurveExpandedAtom } from "../../atoms/builder-curve";
import { CardCostPips } from "../CardSearchPane";
import { BuilderManaCurveDock } from "./BuilderManaCurveDock";
import {
  computeManaCurve,
  entryCurveBucketIndex,
  type ManaCurveBucketIndex,
} from "./mana-curve";
import { focusBuilderEntry } from "./use-builder-keyboard";
import * as s from "../../routes/builder/builder.css";
import {
  DeckBoard,
  DisplayMenu,
  ViewPicker,
  type DeckBoardActions,
} from "./DeckBoard";
import * as boardStyle from "./deck-board.css";
import * as curveStyles from "./mana-curve.css";

export type BuilderStepperModifiers = {
  shift: boolean;
  ctrlOrMeta: boolean;
};

export type BuilderListItem = {
  id: string;
  name: string;
  quantity: string;
  removeOnDecrease: boolean;
  canIncrease?: boolean;
  hideStepper?: boolean;
  artUrl?: string | null;
  faceUrl?: string | null;
  subLabel?: string;
  cost?: readonly string[];
  /** Explicit numeric mana value when known (falls back to deriving from `cost`). */
  manaValue?: number | null;
  invalidMark?: ReactNode;
  /** Optional non-error status badge (e.g. Commander Game Changer) shown in the same slot when valid. */
  statusMark?: ReactNode;
  ariaLabel: string;
};

export type BuilderListGroup<T extends BuilderListItem = BuilderListItem> = {
  label: string;
  count: string | number;
  entries: readonly T[];
};

export type BuilderListSection = {
  id: string;
  label: string;
  count: string | number;
};

export type BuilderListPaneProps<T extends BuilderListItem> = {
  board?: DeckBoardActions;
  paneAriaLabel: string;
  /** Optional pane slot class (defaults to `s.deckPane`; pass `s.searchPane` when mounted in the right slot). */
  paneClassName?: string;
  tabsAriaLabel: string;
  scrollAriaLabel: string;
  layoutIdPrefix: string;
  scrollRef: RefObject<HTMLDivElement | null>;
  sections: readonly BuilderListSection[];
  activeSection: string;
  onSectionChange: (sectionId: string) => void;
  view: "list" | "cards";
  onViewChange: (view: "list" | "cards") => void;
  extraFilterControl?: ReactNode;
  groupBy: string;
  groupOptions: readonly { value: string; label: string }[];
  onGroupByChange: (value: string) => void;
  sortBy: string;
  sortOptions: readonly { value: string; label: string }[];
  onSortByChange: (value: string) => void;
  groups: readonly BuilderListGroup<T>[];
  collapsed: readonly string[];
  onToggleGroup: (label: string) => void;
  onExpandGroup: (label: string) => void;
  selectedEntryId: string | null;
  onSelectEntry: (entry: T) => void;
  onDecreaseEntry: (entry: T, modifiers?: BuilderStepperModifiers) => void;
  onIncreaseEntry: (entry: T, modifiers?: BuilderStepperModifiers) => void;
  emptyTitle: string;
  emptyAction?: ReactElement | undefined;
  /** Show the collapsible Mana Curve bottom dock when the active section has cards (default true). */
  showManaCurve?: boolean;
  /** Initial expanded state for this builder surface before the user toggles it (default false). */
  defaultCurveExpanded?: boolean;
};

/**
 * Shared center pane for Deck Builder and Cube Builder:
 * animated section tabs, List/Cards toggle, optional filter control, Group and
 * Sort dropdowns, collapsible groups, inline quantity steppers, card stacks,
 * and header-to-first-row ArrowDown jump.
 */
interface RowHandlers {
  onSelectEntry: (entry: BuilderListItem) => void;
  onIncreaseEntry: (
    entry: BuilderListItem,
    modifiers?: BuilderStepperModifiers,
  ) => void;
  onDecreaseEntry: (
    entry: BuilderListItem,
    modifiers?: BuilderStepperModifiers,
  ) => void;
}

const MemoStackCard = memo(function MemoStackCard({
  entry,
  isSelected,
  isCurveMatch,
  isCurveDim,
  handlersRef,
}: {
  entry: BuilderListItem;
  isSelected: boolean;
  isCurveMatch: boolean;
  isCurveDim: boolean;
  handlersRef: MutableRefObject<RowHandlers>;
}): ReactElement {
  return (
    <div
      className={`${s.stackCard} ${curveStyles.curveStackCard}`}
      data-entry-id={entry.id}
      data-selected={isSelected || undefined}
      data-curve-match={isCurveMatch ? "true" : undefined}
      data-curve-dim={isCurveDim ? "true" : undefined}
    >
      <button
        type="button"
        className={s.rowSelect}
        aria-label={entry.ariaLabel}
        aria-pressed={isSelected}
        onClick={() => handlersRef.current.onSelectEntry(entry)}
      />
      {entry.faceUrl ? (
        <img
          className={s.stackCardImg}
          src={entry.faceUrl}
          alt={entry.name}
          loading="lazy"
          decoding="async"
        />
      ) : (
        <span className={s.stackCardFallback}>{entry.name}</span>
      )}
      {(Number(entry.quantity) > 1 || !entry.hideStepper) && (
        <span className={s.stackQtyBadge} aria-hidden="true">
          ×{entry.quantity}
        </span>
      )}
      {!entry.hideStepper && (
        <span className={s.stackQuickControls}>
          <button
            type="button"
            className={s.stackQuickBtn}
            aria-label={
              entry.removeOnDecrease
                ? `Remove ${entry.name}`
                : `Decrease ${entry.name}`
            }
            onClick={(event) => {
              event.stopPropagation();
              handlersRef.current.onDecreaseEntry(entry, {
                shift: event.shiftKey,
                ctrlOrMeta: event.ctrlKey || event.metaKey,
              });
            }}
          >
            {entry.removeOnDecrease ? (
              <Trash2 aria-hidden="true" />
            ) : (
              <Minus aria-hidden="true" />
            )}
          </button>
          <span className={s.stackQuickCount} aria-hidden="true">
            {entry.quantity}
          </span>
          <button
            type="button"
            className={s.stackQuickBtn}
            aria-label={`Increase ${entry.name}`}
            disabled={entry.canIncrease === false}
            onClick={(event) => {
              event.stopPropagation();
              handlersRef.current.onIncreaseEntry(entry, {
                shift: event.shiftKey,
                ctrlOrMeta: event.ctrlKey || event.metaKey,
              });
            }}
          >
            <Plus aria-hidden="true" />
          </button>
        </span>
      )}
      {(entry.invalidMark ?? entry.statusMark) && (
        <span className={s.stackInvalid}>
          {entry.invalidMark ?? entry.statusMark}
        </span>
      )}
    </div>
  );
});

const MemoListRow = memo(function MemoListRow({
  entry,
  isSelected,
  isCurveMatch,
  isCurveDim,
  handlersRef,
}: {
  entry: BuilderListItem;
  isSelected: boolean;
  isCurveMatch: boolean;
  isCurveDim: boolean;
  handlersRef: MutableRefObject<RowHandlers>;
}): ReactElement {
  return (
    <div
      className={`${s.listRow} ${curveStyles.curveRow}`}
      data-entry-id={entry.id}
      data-selected={isSelected || undefined}
      data-curve-match={isCurveMatch ? "true" : undefined}
      data-curve-dim={isCurveDim ? "true" : undefined}
    >
      <button
        type="button"
        className={s.rowSelect}
        aria-label={entry.ariaLabel}
        aria-pressed={isSelected}
        onClick={() => handlersRef.current.onSelectEntry(entry)}
      />
      {entry.hideStepper ? (
        <span className={s.quantity}>{entry.quantity}</span>
      ) : (
        <span className={s.inlineStepper} data-inline-stepper="">
          <button
            type="button"
            className={s.inlineStepperBtn}
            aria-label={
              entry.removeOnDecrease
                ? `Remove ${entry.name}`
                : `Decrease ${entry.name}`
            }
            onClick={(event) => {
              event.stopPropagation();
              handlersRef.current.onDecreaseEntry(entry, {
                shift: event.shiftKey,
                ctrlOrMeta: event.ctrlKey || event.metaKey,
              });
            }}
          >
            {entry.removeOnDecrease ? (
              <Trash2 aria-hidden="true" />
            ) : (
              <Minus aria-hidden="true" />
            )}
          </button>
          <span className={s.inlineStepperCount}>{entry.quantity}</span>
          <button
            type="button"
            className={s.inlineStepperBtn}
            aria-label={`Increase ${entry.name}`}
            disabled={entry.canIncrease === false}
            onClick={(event) => {
              event.stopPropagation();
              handlersRef.current.onIncreaseEntry(entry, {
                shift: event.shiftKey,
                ctrlOrMeta: event.ctrlKey || event.metaKey,
              });
            }}
          >
            <Plus aria-hidden="true" />
          </button>
        </span>
      )}
      {entry.artUrl ? (
        <img
          className={s.thumb}
          src={entry.artUrl}
          alt=""
          loading="lazy"
          decoding="async"
        />
      ) : (
        <span className={s.thumb} aria-hidden="true" />
      )}
      <span className={s.cardNameGroup}>
        <span className={s.cardName}>{entry.name}</span>
        {!entry.invalidMark && entry.statusMark}
      </span>
      <span className={s.cardType}>{entry.subLabel ?? ""}</span>
      <span className={s.rowEnd}>
        {entry.invalidMark ?? <CardCostPips cost={entry.cost} />}
      </span>
    </div>
  );
});

interface DeckHeadHandlers {
  onSectionChange: (sectionId: string) => void;
  onViewChange: (view: "list" | "cards") => void;
  onGroupByChange: (value: string) => void;
  onSortByChange: (value: string) => void;
  onHeadArrowDown: (event: KeyboardEvent<HTMLDivElement>) => void;
}

const MemoDeckHead = memo(
  function MemoDeckHead({
    tabsAriaLabel,
    layoutIdPrefix,
    activeSection,
    sections,
    sectionsKey: _sectionsKey,
    board,
    displayMenu,
    view,
    extraFilterControl,
    groupBy,
    groupOptions,
    sortBy,
    sortOptions,
    headHandlersRef,
  }: {
    tabsAriaLabel: string;
    layoutIdPrefix: string;
    activeSection: string;
    sections: readonly BuilderListSection[];
    sectionsKey: string;
    board: DeckBoardActions | undefined;
    displayMenu: ReactNode;
    view: "list" | "cards";
    extraFilterControl?: ReactNode;
    groupBy: string;
    groupOptions: readonly { value: string; label: string }[];
    sortBy: string;
    sortOptions: readonly { value: string; label: string }[];
    headHandlersRef: MutableRefObject<DeckHeadHandlers>;
  }): ReactElement {
    const tabs = useMemo(
      () =>
        sections.map((sec) => ({
          value: sec.id,
          label: sec.label,
          count: sec.count,
        })),
      // eslint-disable-next-line react-hooks/exhaustive-deps
      [_sectionsKey],
    );
    return (
      <div
        className={s.deckHead}
        onKeyDown={(event) => headHandlersRef.current.onHeadArrowDown(event)}
      >
        <TabBar
          label={tabsAriaLabel}
          layout="stretch"
          bordered={false}
          className={dividerBottom}
          layoutId={`${layoutIdPrefix}-section-indicator`}
          value={activeSection}
          onValueChange={(sec) => headHandlersRef.current.onSectionChange(sec)}
          tabs={tabs}
        />

        <div
          className={
            board ? `${s.deckControls} ${boardStyle.toolbar}` : s.deckControls
          }
        >
          <div className={s.viewToggle}>
            {board ? (
              <ViewPicker board={board} />
            ) : (
              <RadioGroup
                treatment="segmented"
                segmentSize="compact"
                label="View mode"
                value={view}
                onValueChange={(next) =>
                  headHandlersRef.current.onViewChange(next)
                }
                options={[
                  { value: "list", label: "List", icon: <LayoutList /> },
                  {
                    value: "cards",
                    label: "Cards",
                    icon: <RectangleVertical />,
                  },
                ]}
              />
            )}
          </div>

          {extraFilterControl}

          <span className={s.sortBox}>
            <SelectMenu
              label="Group"
              leadingIcon={<LayerGroup />}
              value={groupBy}
              options={groupOptions}
              onValueChange={(v) => headHandlersRef.current.onGroupByChange(v)}
            />
          </span>
          <span className={s.sortBox}>
            <SelectMenu
              label="Sort"
              leadingIcon={<ArrowUpDown />}
              value={sortBy}
              options={sortOptions}
              onValueChange={(v) => headHandlersRef.current.onSortByChange(v)}
            />
          </span>
          {displayMenu}
        </div>
      </div>
    );
  },
  (prev, next) =>
    !prev.board &&
    !next.board &&
    prev.tabsAriaLabel === next.tabsAriaLabel &&
    prev.layoutIdPrefix === next.layoutIdPrefix &&
    prev.activeSection === next.activeSection &&
    prev.sectionsKey === next.sectionsKey &&
    prev.view === next.view &&
    prev.extraFilterControl === next.extraFilterControl &&
    prev.groupBy === next.groupBy &&
    prev.groupOptions === next.groupOptions &&
    prev.sortBy === next.sortBy &&
    prev.sortOptions === next.sortOptions,
);

export function BuilderListPane<T extends BuilderListItem>({
  paneAriaLabel,
  board,
  paneClassName = s.deckPane,
  tabsAriaLabel,
  scrollAriaLabel,
  layoutIdPrefix,
  scrollRef,
  sections,
  activeSection,
  onSectionChange,
  view,
  onViewChange,
  extraFilterControl,
  groupBy,
  groupOptions,
  onGroupByChange,
  sortBy,
  sortOptions,
  onSortByChange,
  groups,
  collapsed,
  onToggleGroup,
  onExpandGroup,
  selectedEntryId,
  onSelectEntry,
  onDecreaseEntry,
  onIncreaseEntry,
  emptyTitle,
  emptyAction,
  showManaCurve = true,
  defaultCurveExpanded = false,
}: BuilderListPaneProps<T>): ReactElement {
  const [expandedBySurface, setExpandedBySurface] = useAtom(
    builderCurveExpandedAtom,
  );
  const handlersRef = useRef<RowHandlers>({
    onSelectEntry: (entry) => onSelectEntry(entry as T),
    onIncreaseEntry: (entry, modifiers) =>
      onIncreaseEntry(entry as T, modifiers),
    onDecreaseEntry: (entry, modifiers) =>
      onDecreaseEntry(entry as T, modifiers),
  });
  handlersRef.current = {
    onSelectEntry: (entry) => onSelectEntry(entry as T),
    onIncreaseEntry: (entry, modifiers) =>
      onIncreaseEntry(entry as T, modifiers),
    onDecreaseEntry: (entry, modifiers) =>
      onDecreaseEntry(entry as T, modifiers),
  };
  const isCurveExpanded =
    expandedBySurface[layoutIdPrefix] ?? defaultCurveExpanded;
  const [activeCurveBucket, setActiveCurveBucket] =
    useState<ManaCurveBucketIndex | null>(null);

  const curveSummary = useMemo(() => {
    if (!showManaCurve) return null;
    const entries = new Map<string, T>();
    for (const group of groups) {
      for (const entry of group.entries) entries.set(entry.id, entry);
    }
    return computeManaCurve([...entries.values()]);
  }, [groups, showManaCurve]);

  const hasCurveDock = Boolean(
    showManaCurve &&
    curveSummary &&
    curveSummary.totalCards > 0 &&
    (curveSummary.knownSpellCount > 0 || curveSummary.landCount > 0),
  );

  // Reset bucket highlight when switching section tabs (e.g. Main -> Sideboard).
  useEffect(() => {
    setActiveCurveBucket(null);
  }, [activeSection]);

  // Clear bucket highlight if the highlighted bucket drops to 0 copies or the dock hides.
  useEffect(() => {
    if (activeCurveBucket === null) return;
    if (!hasCurveDock || !curveSummary) {
      setActiveCurveBucket(null);
      return;
    }
    if ((curveSummary.buckets[activeCurveBucket]?.total ?? 0) === 0) {
      setActiveCurveBucket(null);
    }
  }, [activeCurveBucket, curveSummary, hasCurveDock]);

  // Escape clears an active curve-bucket highlight when no modal or menu is open.
  useEffect(() => {
    if (activeCurveBucket === null) return;
    const onKeyDown = (event: globalThis.KeyboardEvent): void => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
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
      setActiveCurveBucket(null);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeCurveBucket]);

  const handleToggleCurveExpanded = (): void => {
    setExpandedBySurface((prev) => ({
      ...prev,
      [layoutIdPrefix]: !isCurveExpanded,
    }));
  };

  const handleSelectCurveBucket = (next: ManaCurveBucketIndex | null): void => {
    setActiveCurveBucket(next);
    if (next === null) return;
    let firstMatchId: string | null = null;
    for (const group of groups) {
      let groupHasMatch = false;
      for (const entry of group.entries) {
        if (entryCurveBucketIndex(entry) === next) {
          groupHasMatch = true;
          if (firstMatchId === null) firstMatchId = entry.id;
        }
      }
      if (groupHasMatch && collapsed.includes(group.label)) {
        onExpandGroup(group.label);
      }
    }
    if (firstMatchId) {
      const targetId = firstMatchId;
      window.requestAnimationFrame(() => {
        const el = scrollRef.current?.querySelector<HTMLElement>(
          `[data-entry-id="${CSS.escape(targetId)}"]`,
        );
        el?.scrollIntoView({ block: "nearest", inline: "nearest" });
      });
    }
  };

  const handleReturnFromCurveToDeck = (): void => {
    if (activeCurveBucket !== null) {
      for (const group of groups) {
        const match = group.entries.find(
          (entry) => entryCurveBucketIndex(entry) === activeCurveBucket,
        );
        if (match) {
          onExpandGroup(group.label);
          onSelectEntry(match);
          focusBuilderEntry(scrollRef, match.id);
          return;
        }
      }
    }
    if (selectedEntryId) {
      for (const group of groups) {
        const current = group.entries.find((e) => e.id === selectedEntryId);
        if (current) {
          onExpandGroup(group.label);
          focusBuilderEntry(scrollRef, current.id);
          return;
        }
      }
    }
    for (let i = groups.length - 1; i >= 0; i -= 1) {
      const group = groups[i];
      const last = group?.entries[group.entries.length - 1];
      if (group && last) {
        onExpandGroup(group.label);
        onSelectEntry(last);
        focusBuilderEntry(scrollRef, last.id);
        return;
      }
    }
  };

  const sectionsKey = sections
    .map((sec) => `${sec.id}:${sec.label}:${sec.count}`)
    .join("|");

  const headHandlersRef = useRef<DeckHeadHandlers>({
    onSectionChange,
    onViewChange,
    onGroupByChange,
    onSortByChange,
    onHeadArrowDown: () => {},
  });
  headHandlersRef.current = {
    onSectionChange,
    onViewChange,
    onGroupByChange,
    onSortByChange,
    onHeadArrowDown: (event: KeyboardEvent<HTMLDivElement>) => {
      if (event.key !== "ArrowDown") return;
      const target = event.target as HTMLElement | null;
      if (
        target?.closest(
          '[aria-haspopup="listbox"], [aria-haspopup="menu"], select, input[type="radio"]',
        )
      ) {
        return;
      }
      const firstGroup = groups.find((group) => group.entries.length > 0);
      const firstEntry = firstGroup?.entries[0];
      if (!firstGroup || !firstEntry) return;
      event.preventDefault();
      onExpandGroup(firstGroup.label);
      onSelectEntry(firstEntry);
      focusBuilderEntry(scrollRef, firstEntry.id);
    },
  };

  return (
    <section
      className={`${s.pane} ${paneClassName}`}
      aria-label={paneAriaLabel}
    >
      <MemoDeckHead
        board={board}
        displayMenu={
          board && (
            <DisplayMenu board={board} groups={groups} collapsed={collapsed} />
          )
        }
        tabsAriaLabel={tabsAriaLabel}
        layoutIdPrefix={layoutIdPrefix}
        activeSection={activeSection}
        sections={sections}
        sectionsKey={sectionsKey}
        view={view}
        extraFilterControl={extraFilterControl}
        groupBy={groupBy}
        groupOptions={groupOptions}
        sortBy={sortBy}
        sortOptions={sortOptions}
        headHandlersRef={headHandlersRef}
      />

      <div
        ref={scrollRef}
        className={
          hasCurveDock
            ? `${s.deckScroll} ${curveStyles.scrollWithCurve}`
            : s.deckScroll
        }
        role="region"
        aria-label={scrollAriaLabel}
        tabIndex={0}
      >
        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={activeSection}
            className={s.deckStage}
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
          >
            {groups.length === 0 ? (
              <div className={s.quiet}>
                <EmptyState
                  title={emptyTitle}
                  {...(emptyAction ? { action: emptyAction } : {})}
                />
              </div>
            ) : board ? (
              <DeckBoard
                {...{
                  board,
                  groups,
                  collapsed,
                  onToggleGroup,
                  selectedEntryId,
                  onSelectEntry,
                  onIncreaseEntry,
                  onDecreaseEntry,
                  sections,
                  activeSection,
                }}
                bucket={activeCurveBucket}
              />
            ) : (
              <div className={view === "cards" ? s.tiles : undefined}>
                {groups.map((group) => {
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
                        onClick={() => onToggleGroup(group.label)}
                      >
                        <ChevronDown aria-hidden="true" />
                        <span>{group.label}</span>
                        <span className={s.groupCount}>
                          {String(group.count)}
                        </span>
                      </button>
                      {isOpen &&
                        (view === "cards" ? (
                          <div className={s.cardStack}>
                            {group.entries.map((entry) => {
                              const isSelected = selectedEntryId === entry.id;
                              const isCurveMatch =
                                activeCurveBucket !== null &&
                                entryCurveBucketIndex(entry) ===
                                  activeCurveBucket;
                              const isCurveDim =
                                activeCurveBucket !== null && !isCurveMatch;
                              return (
                                <MemoStackCard
                                  key={entry.id}
                                  entry={entry}
                                  isSelected={isSelected}
                                  isCurveMatch={isCurveMatch}
                                  isCurveDim={isCurveDim}
                                  handlersRef={handlersRef}
                                />
                              );
                            })}
                          </div>
                        ) : (
                          group.entries.map((entry) => {
                            const isSelected = selectedEntryId === entry.id;
                            const isCurveMatch =
                              activeCurveBucket !== null &&
                              entryCurveBucketIndex(entry) ===
                                activeCurveBucket;
                            const isCurveDim =
                              activeCurveBucket !== null && !isCurveMatch;
                            return (
                              <MemoListRow
                                key={entry.id}
                                entry={entry}
                                isSelected={isSelected}
                                isCurveMatch={isCurveMatch}
                                isCurveDim={isCurveDim}
                                handlersRef={handlersRef}
                              />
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

      {hasCurveDock && curveSummary && (
        <BuilderManaCurveDock
          summary={curveSummary}
          isExpanded={isCurveExpanded}
          onToggleExpanded={handleToggleCurveExpanded}
          activeBucket={activeCurveBucket}
          onSelectBucket={handleSelectCurveBucket}
          onReturnToDeck={handleReturnFromCurveToDeck}
        />
      )}
    </section>
  );
}

import { type KeyboardEvent, type ReactElement, type ReactNode, type RefObject } from "react";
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
import { EmptyState, SelectMenu, TabBar } from "@spellwake/ui";
import { CardCostPips } from "../CardSearchPane";
import { focusBuilderEntry } from "./use-builder-keyboard";
import * as s from "../../routes/builder/builder.css";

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
  invalidMark?: ReactNode;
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
};

/**
 * Shared center pane for Deck Builder and Cube Builder:
 * animated section tabs, List/Cards toggle, optional filter control, Group and
 * Sort dropdowns, collapsible groups, inline quantity steppers, card stacks,
 * and header-to-first-row ArrowDown jump.
 */
export function BuilderListPane<T extends BuilderListItem>({
  paneAriaLabel,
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
}: BuilderListPaneProps<T>): ReactElement {
  return (
    <section className={`${s.pane} ${paneClassName}`} aria-label={paneAriaLabel}>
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
          const firstGroup = groups.find((group) => group.entries.length > 0);
          const firstEntry = firstGroup?.entries[0];
          if (!firstGroup || !firstEntry) return;
          event.preventDefault();
          onExpandGroup(firstGroup.label);
          onSelectEntry(firstEntry);
          focusBuilderEntry(scrollRef, firstEntry.id);
        }}
      >
        <TabBar
          label={tabsAriaLabel}
          layout="stretch"
          layoutId={`${layoutIdPrefix}-section-indicator`}
          value={activeSection}
          onValueChange={onSectionChange}
          tabs={sections.map((sec) => ({
            value: sec.id,
            label: sec.label,
            count: sec.count,
          }))}
        />

        <div className={s.deckControls}>
          <div className={s.viewToggle} role="group" aria-label="View mode">
            {(
              [
                ["list", "List", LayoutList],
                ["cards", "Cards", RectangleVertical],
              ] as const
            ).map(([modeValue, label, Icon]) => (
              <button
                key={modeValue}
                type="button"
                className={s.viewChoice}
                aria-pressed={view === modeValue}
                onClick={() => onViewChange(modeValue)}
              >
                {view === modeValue && (
                  <motion.span
                    layoutId={`${layoutIdPrefix}-view-pill`}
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

          {extraFilterControl}

          <span className={s.sortBox}>
            <SelectMenu
              label="Group"
              leadingIcon={<LayerGroup />}
              value={groupBy}
              options={groupOptions}
              onValueChange={onGroupByChange}
            />
          </span>
          <span className={s.sortBox}>
            <SelectMenu
              label="Sort"
              leadingIcon={<ArrowUpDown />}
              value={sortBy}
              options={sortOptions}
              onValueChange={onSortByChange}
            />
          </span>
        </div>
      </div>

      <div
        ref={scrollRef}
        className={s.deckScroll}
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
                              return (
                                <div
                                  key={entry.id}
                                  className={s.stackCard}
                                  data-entry-id={entry.id}
                                  data-selected={isSelected || undefined}
                                >
                                  <button
                                    type="button"
                                    className={s.rowSelect}
                                    aria-label={entry.ariaLabel}
                                    aria-pressed={isSelected}
                                    onClick={() => onSelectEntry(entry)}
                                  />
                                  {entry.faceUrl ? (
                                    <img
                                      className={s.stackCardImg}
                                      src={entry.faceUrl}
                                      alt={entry.name}
                                      loading="eager"
                                      decoding="async"
                                    />
                                  ) : (
                                    <span className={s.stackCardFallback}>
                                      {entry.name}
                                    </span>
                                  )}
                                  {(Number(entry.quantity) > 1 || !entry.hideStepper) && (
                                    <span
                                      className={s.stackQtyBadge}
                                      aria-hidden="true"
                                    >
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
                                          onDecreaseEntry(entry, {
                                            shift: event.shiftKey,
                                            ctrlOrMeta:
                                              event.ctrlKey || event.metaKey,
                                          });
                                        }}
                                      >
                                        {entry.removeOnDecrease ? (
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
                                        disabled={entry.canIncrease === false}
                                        onClick={(event) => {
                                          event.stopPropagation();
                                          onIncreaseEntry(entry, {
                                            shift: event.shiftKey,
                                            ctrlOrMeta:
                                              event.ctrlKey || event.metaKey,
                                          });
                                        }}
                                      >
                                        <Plus aria-hidden="true" />
                                      </button>
                                    </span>
                                  )}
                                  {entry.invalidMark && (
                                    <span className={s.stackInvalid}>
                                      {entry.invalidMark}
                                    </span>
                                  )}
                                </div>
                              );
                            })}
                          </div>
                        ) : (
                          group.entries.map((entry) => {
                            const isSelected = selectedEntryId === entry.id;
                            return (
                              <div
                                key={entry.id}
                                className={s.listRow}
                                data-entry-id={entry.id}
                                data-selected={isSelected || undefined}
                              >
                                <button
                                  type="button"
                                  className={s.rowSelect}
                                  aria-label={entry.ariaLabel}
                                  aria-pressed={isSelected}
                                  onClick={() => onSelectEntry(entry)}
                                />
                                {entry.hideStepper ? (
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
                                        entry.removeOnDecrease
                                          ? `Remove ${entry.name}`
                                          : `Decrease ${entry.name}`
                                      }
                                      onClick={(event) => {
                                        event.stopPropagation();
                                        onDecreaseEntry(entry, {
                                          shift: event.shiftKey,
                                          ctrlOrMeta:
                                            event.ctrlKey || event.metaKey,
                                        });
                                      }}
                                    >
                                      {entry.removeOnDecrease ? (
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
                                      disabled={entry.canIncrease === false}
                                      onClick={(event) => {
                                        event.stopPropagation();
                                        onIncreaseEntry(entry, {
                                          shift: event.shiftKey,
                                          ctrlOrMeta:
                                            event.ctrlKey || event.metaKey,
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
                                    loading="eager"
                                    decoding="async"
                                  />
                                ) : (
                                  <span
                                    className={s.thumb}
                                    aria-hidden="true"
                                  />
                                )}
                                <span className={s.cardName}>{entry.name}</span>
                                <span className={s.cardType}>
                                  {entry.subLabel ?? ""}
                                </span>
                                <span className={s.rowEnd}>
                                  {entry.invalidMark ?? (
                                    <CardCostPips cost={entry.cost} />
                                  )}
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
  );
}

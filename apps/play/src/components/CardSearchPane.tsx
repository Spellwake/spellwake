import {
  useEffect,
  useState,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import * as boardStyle from "./builder/deck-board.css";
import { Check, MagicCard, Plus } from "@spellwake/ui/icons";
import {
  ActionButton,
  EmptyState,
  SelectMenu,
  TextField,
  Tooltip,
} from "@spellwake/ui";
import { ColorSelector, type MtgColorFilterValue } from "./ColorSelector";
import { manaSymbolUrl } from "../data/builder-catalogue";
import { resolveCardDisplayName } from "../data/card-display-name";
import { toArtCropUrl } from "../data/scryfall-images";
import { useScrollTopOnChange } from "../lib/use-scroll-top-on-change";
import type { BuilderSection } from "../data/deck-draft";
import { cardSearchAction } from "./builder/card-search-keyboard";
import {
  shouldBlurContentWarningCard,
  useContentWarningRevision,
} from "../routes/cards/card-preview-policy";
import * as s from "../routes/builder/builder.css";

const CARD_SEARCH_TYPES = [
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
] as const;

export type CardSearchItem = {
  id: string;
  name: string;
  /** Optional alternate printing / flavor name (Godzilla reskin or Universes Within title). */
  flavorName?: string | null;
  type: string;
  artUrl?: string | null;
  faceUrl: string | null;
  cost?: readonly string[];
};

export type CardSearchFilters = {
  color: MtgColorFilterValue;
  onColorChange: (value: MtgColorFilterValue) => void;
  type: string;
  onTypeChange: (value: string) => void;
  mana?: { value: string; change: (value: string) => void };
};

export function CardCostPips({
  cost,
}: {
  cost: readonly string[] | undefined;
}): ReactElement {
  if (!cost || cost.length === 0) return <span className={s.cost} />;
  const ariaCost = cost
    .map((symbol) => (symbol === "//" ? " // " : `{${symbol}}`))
    .join("");
  return (
    <span
      className={s.cost}
      role="img"
      aria-label={`Mana cost ${ariaCost}`}
    >
      {cost.map((symbol, index) =>
        symbol === "//" ? (
          <span
            key={index}
            aria-hidden="true"
            style={{ fontSize: "0.72rem", opacity: 0.55, margin: "0 1px" }}
          >
            //
          </span>
        ) : (
          <img key={index} src={manaSymbolUrl(symbol)} alt="" />
        ),
      )}
    </span>
  );
}

/** Hover targets a shortcut without replacing the inspector preview. */
export function CardSearchPane<T extends CardSearchItem>({
  ariaLabel = "Card search",
  searchLabel = "Search cards",
  searchPlaceholder = "Search cards…",
  emptyTitle = "No matching cards",
  headerExtra,
  query,
  onQueryChange,
  filters,
  state,
  results,
  selectedId,
  searchWrapRef,
  searchListRef,
  addLabel,
  addBlock,
  onSelect,
  onAdd,
  onClear,
  locate,
  onHover,
  onResetFilters,
}: {
  locate?: (card: T) => (() => void) | null;
  onHover?: (card: T | null) => void;
  onResetFilters?: () => void;
  ariaLabel?: string;
  searchLabel?: string;
  searchPlaceholder?: string;
  emptyTitle?: string;
  /** Optional secondary control rendered below the search input (e.g. Auto-fill basic lands). */
  headerExtra?: ReactNode;
  query: string;
  onQueryChange: (value: string) => void;
  filters: CardSearchFilters | null;
  state: "idle" | "loading" | "ready" | "failed";
  results: readonly T[];
  selectedId?: string | null;
  searchWrapRef: RefObject<HTMLDivElement | null>;
  searchListRef: RefObject<HTMLDivElement | null>;
  addLabel: (card: T) => string;
  addBlock?: (card: T, destination?: BuilderSection) => string | null;
  onSelect: (card: T, source: "click" | "arrow" | "enter") => void;
  /** The plus button uses the current section. Shortcuts specify a destination. */
  onAdd: (card: T, destination?: BuilderSection) => void;
  onClear?: () => void;
}): ReactElement {
  const [activeId, setActiveId] = useState<string | null>(null);
  const [hoverId, setHoverId] = useState<string | null>(null);
  const [isPaneFocused, setIsPaneFocused] = useState(false);
  const searchKey = JSON.stringify([
    query,
    filters?.color,
    filters?.type,
    filters?.mana?.value,
  ]);
  useScrollTopOnChange(searchListRef, searchKey);
  useEffect(() => {
    setActiveId(null);
    setHoverId(null);
  }, [searchKey]);

  const currentIndex = results.findIndex(
    (card) => card.id === (hoverId ?? activeId),
  );
  const activeIndex =
    currentIndex >= 0 ? currentIndex : query.trim().length > 0 ? 0 : -1;
  useContentWarningRevision();

  const activate = (id: string): void => {
    setHoverId(null);
    setActiveId(id);
  };

  return (
    <section
      className={`${s.pane} ${s.searchPane}`}
      aria-label={ariaLabel}
      onFocus={() => setIsPaneFocused(true)}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
          setIsPaneFocused(false);
        }
      }}
      onKeyDown={(event) => {
        const target = event.target as HTMLElement;
        const list = searchListRef.current;
        const inResults = list?.contains(target);
        if (
          event.defaultPrevented ||
          event.nativeEvent.isComposing ||
          !event.currentTarget.contains(target) ||
          (!inResults && !target.matches('input[type="search"]'))
        ) {
          return;
        }

        if (event.key === "Escape" && query.length > 0) {
          event.preventDefault();
          onQueryChange("");
          onClear?.();
          return;
        }
        if (event.key === "Enter" && !event.altKey) {
          // Keep a focused plus button's native action for its labeled section.
          if (
            target.dataset.addCard === String(activeIndex) &&
            !event.repeat &&
            !event.shiftKey &&
            !event.ctrlKey &&
            !event.metaKey
          )
            return;
          // Suppress native clicks on Inspect even for repeats and blocked adds.
          event.preventDefault();
        }
        if (state !== "ready") return;
        const action = cardSearchAction(
          event.nativeEvent,
          activeIndex,
          results.length,
        );
        if (!action) return;
        const card = results[action.index];
        if (!card) return;
        event.preventDefault();
        activate(card.id);
        if (!action.destination) {
          const row = list?.querySelector<HTMLElement>(
            `[data-search-idx="${action.index}"]`,
          );
          row?.scrollIntoView({ block: "nearest", inline: "nearest" });
          if (inResults && target !== list) {
            row
              ?.querySelector<HTMLButtonElement>("[data-inspect-card]")
              ?.focus({ preventScroll: true });
          }
          onSelect(card, "arrow");
          return;
        }
        onSelect(card, "enter");
        if (addBlock?.(card, action.destination)) return;
        onAdd(card, action.destination);
        const input = searchWrapRef.current?.querySelector<HTMLInputElement>(
          'input[type="search"]',
        );
        input?.focus({ preventScroll: true });
        input?.select();
      }}
    >
      <div ref={searchWrapRef} className={s.searchHead}>
        <div className={s.searchInputWrap}>
          <TextField
            type="search"
            label={searchLabel}
            placeholder={searchPlaceholder}
            value={query}
            onValueChange={onQueryChange}
            hideLabel
            treatment="compact-form"
          />
          {query.length === 0 && (
            <kbd className={s.searchKbd} aria-hidden="true">
              /
            </kbd>
          )}
        </div>
        {headerExtra && <div className={s.searchExtra}>{headerExtra}</div>}
        {filters && (
          <div
            className={
              filters.mana ? `${s.filters} ${boardStyle.filterRow}` : s.filters
            }
          >
            <span className={s.filterBox}>
              <ColorSelector
                value={filters.color}
                onValueChange={filters.onColorChange}
              />
            </span>
            <span className={s.filterBox}>
              <SelectMenu
                label="Type"
                leadingIcon={<MagicCard />}
                value={filters.type}
                options={CARD_SEARCH_TYPES.map((value) => ({
                  value,
                  label: value,
                }))}
                onValueChange={filters.onTypeChange}
              />
            </span>
            {filters.mana && (
              <span className={s.filterBox}>
                <SelectMenu
                  label="Mana value"
                  value={filters.mana.value}
                  options={["MV", "0", "1", "2", "3", "4", "5", "6+"].map(
                    (value) => ({ value, label: value }),
                  )}
                  onValueChange={filters.mana.change}
                />
              </span>
            )}
          </div>
        )}
        {onResetFilters && (() => {
          const hasActiveFilters = Boolean(
            query ||
            (filters &&
              (filters.color !== "All" ||
                filters.type !== "All" ||
                (filters.mana && filters.mana.value !== "MV"))),
          );
          if (!hasActiveFilters) return null;
          return (
            <div className={boardStyle.searchTools}>
              <span>
                {hasActiveFilters && state === "ready"
                  ? `${results.length} ${results.length === 1 ? "result" : "results"}`
                  : ""}
              </span>
              <ActionButton
                treatment="compact-form"
                disabled={!hasActiveFilters}
                onClick={onResetFilters}
              >
                Clear filters
              </ActionButton>
            </div>
          );
        })()}
      </div>

      <div
        ref={searchListRef}
        className={s.searchScroll}
        role="region"
        aria-label="Search results"
        tabIndex={0}
      >
        {state === "idle" ? (
          <div className={s.quiet}>
            <EmptyState illustration="search" title="Search by card name" />
          </div>
        ) : state === "loading" ? (
          <div aria-label="Searching cards" role="status">
            {Array.from({ length: 6 }, (_, i) => (
              <div
                key={i}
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
        ) : state === "failed" ? (
          <div className={s.quiet}>
            <EmptyState title="Couldn’t search cards" />
          </div>
        ) : results.length === 0 ? (
          <div className={s.quiet}>
            <EmptyState title={emptyTitle} />
          </div>
        ) : (
          results.map((card, index) => {
            const display = resolveCardDisplayName(card.name, card.flavorName);
            const block = addBlock?.(card) ?? null;
            const findInDeck = block && locate?.(card);
            const isSelected = selectedId != null && selectedId === card.id;
            const isHighlighted =
              (isPaneFocused || hoverId != null) && index === activeIndex;
            const thumbUrl =
              card.artUrl ??
              (card.faceUrl
                ? (toArtCropUrl(card.faceUrl) ?? card.faceUrl)
                : null);
            return (
              <div
                key={`${card.id}-${index}`}
                data-search-idx={index}
                className={s.result}
                onPointerEnter={(event) => {
                  if (event.pointerType === "mouse") onHover?.(card);
                }}
                onPointerMove={(event) => {
                  if (event.pointerType === "touch") return;
                  setHoverId(card.id);
                  if (document.activeElement === document.body) {
                    searchListRef.current?.focus({ preventScroll: true });
                  }
                }}
                onPointerLeave={() => {
                  setHoverId(null);
                  onHover?.(null);
                }}
                data-selected={
                  (isSelected && (!isPaneFocused || isHighlighted)) || undefined
                }
                data-highlighted={isHighlighted ? "true" : undefined}
              >
                <button
                  type="button"
                  className={s.rowSelect}
                  aria-label={`Inspect ${display.inlineText}`}
                  aria-pressed={isSelected}
                  data-inspect-card
                  onFocus={() => activate(card.id)}
                  onClick={() => {
                    activate(card.id);
                    onSelect(card, "click");
                  }}
                />
                {thumbUrl ? (
                  <img
                    className={s.resultArt}
                    style={
                      shouldBlurContentWarningCard(card.name)
                        ? { filter: "blur(10px)", transform: "scale(1.08)" }
                        : undefined
                    }
                    src={thumbUrl}
                    alt=""
                    loading={index < 8 ? "eager" : "lazy"}
                    fetchPriority={index < 8 ? "high" : "auto"}
                    decoding="async"
                  />
                ) : (
                  <span className={s.resultArt} aria-hidden="true" />
                )}
                <div className={s.resultMeta}>
                  <span className={s.resultName} title={display.inlineText}>
                    {display.primary}
                    {display.oracleSubtitle ? (
                      <span className={s.cardOracleAlias}>
                        {" "}
                        ({display.oracleSubtitle})
                      </span>
                    ) : null}
                  </span>
                  {card.type && (
                    <span className={s.resultType}>{card.type}</span>
                  )}
                </div>
                <CardCostPips cost={card.cost} />
                {findInDeck ? (
                  <Tooltip
                    text="Find in deck"
                    placement="left"
                    className={s.add}
                    aria-label={`Locate ${card.name} in deck`}
                    onClick={findInDeck}
                  >
                    <Check aria-hidden="true" />
                  </Tooltip>
                ) : block ? (
                  <Tooltip
                    text={block}
                    placement="left"
                    aria-disabled="true"
                    className={s.add}
                    aria-label={addLabel(card)}
                  >
                    <Plus aria-hidden="true" />
                  </Tooltip>
                ) : (
                  <button
                    type="button"
                    className={s.add}
                    aria-label={addLabel(card)}
                    data-add-card={index}
                    onFocus={() => activate(card.id)}
                    onClick={() => onAdd(card)}
                  >
                    <Plus aria-hidden="true" />
                  </button>
                )}
              </div>
            );
          })
        )}
      </div>
    </section>
  );
}

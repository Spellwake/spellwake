import {
  useEffect,
  useState,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import { MagicCard, Plus } from "@spellwake/ui/icons";
import { EmptyState, SelectMenu, TextField, Tooltip } from "@spellwake/ui";
import { ColorSelector, type MtgColorFilterValue } from "./ColorSelector";
import { manaSymbolUrl } from "../data/builder-catalogue";
import { toArtCropUrl } from "../data/scryfall-images";
import { useScrollTopOnChange } from "../lib/use-scroll-top-on-change";
import * as s from "../routes/builder/builder.css";

export const CARD_SEARCH_TYPES = [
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
};

export function CardCostPips({
  cost,
}: {
  cost: readonly string[] | undefined;
}): ReactElement {
  if (!cost || cost.length === 0) return <span className={s.cost} />;
  return (
    <span
      className={s.cost}
      role="img"
      aria-label={`Mana cost ${cost.map((symbol) => `{${symbol}}`).join("")}`}
    >
      {cost.map((symbol, index) => (
        <img key={index} src={manaSymbolUrl(symbol)} alt="" />
      ))}
    </span>
  );
}

/**
 * Shared right-hand card search pane for Deck Builder and Cube Builder:
 * search input with "/" shortcut hint, typed ColorSelector, Type selector,
 * structured shimmer loading skeletons, mana pips, click and keyboard row
 * selection (no hover hijack), scroll-to-top on filter changes, and
 * Arrow/Enter/Escape keyboard navigation.
 */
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
}: {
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
  addBlock?: (card: T) => string | null;
  onSelect: (card: T, fromArrow?: boolean) => void;
  onAdd: (card: T) => void;
  onClear?: () => void;
}): ReactElement {
  const [highlightedIdx, setHighlightedIdx] = useState(0);
  const [isPaneFocused, setIsPaneFocused] = useState(false);

  useScrollTopOnChange(
    searchListRef,
    `${query}|${filters?.color ?? ""}|${filters?.type ?? ""}`,
  );

  useEffect(() => {
    setHighlightedIdx(0);
  }, [query, results.length]);

  useEffect(() => {
    if (selectedId == null) return;
    const idx = results.findIndex((item) => item.id === selectedId);
    if (idx >= 0) setHighlightedIdx(idx);
  }, [selectedId, results]);

  const scrollResultIntoView = (idx: number): void => {
    const el = searchListRef.current?.querySelector<HTMLElement>(
      `[data-search-idx="${idx}"]`,
    );
    el?.scrollIntoView({ block: "nearest", inline: "nearest" });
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
        const target = event.target as HTMLElement | null;
        if (target?.closest('[role="combobox"], [role="listbox"]')) return;

        if (event.key === "Escape") {
          if (query.length > 0) {
            event.preventDefault();
            onQueryChange("");
            onClear?.();
          }
          return;
        }
        if (results.length === 0) return;
        if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          event.preventDefault();
          const selectedIdx =
            selectedId != null
              ? results.findIndex((item) => item.id === selectedId)
              : -1;
          const baseIdx = selectedIdx >= 0 ? selectedIdx : highlightedIdx;
          const delta = event.key === "ArrowDown" ? 1 : -1;
          const nextIdx =
            (baseIdx + delta + results.length) % results.length;
          setHighlightedIdx(nextIdx);
          scrollResultIntoView(nextIdx);
          const nextCard = results[nextIdx];
          if (nextCard) onSelect(nextCard, true);
        } else if (event.key === "Enter") {
          if (event.nativeEvent.isComposing) return;
          if (target?.closest("button")) return;
          const chosen =
            (selectedId != null
              ? results.find((item) => item.id === selectedId)
              : null) ??
            results[highlightedIdx] ??
            results[0];
          if (chosen && !addBlock?.(chosen)) {
            event.preventDefault();
            onAdd(chosen);
            if (target?.tagName === "INPUT") {
              (target as HTMLInputElement).select();
            } else {
              const input =
                searchWrapRef.current?.querySelector<HTMLInputElement>(
                  'input[type="search"]',
                );
              input?.select();
            }
          }
        }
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
          <div className={s.filters}>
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
            const block = addBlock?.(card) ?? null;
            const isSelected = selectedId != null && selectedId === card.id;
            const isHighlighted =
              isPaneFocused &&
              selectedId == null &&
              query.trim().length >= 2 &&
              index === highlightedIdx;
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
                data-selected={isSelected || undefined}
                data-highlighted={isHighlighted ? "true" : undefined}
              >
                <button
                  type="button"
                  className={s.rowSelect}
                  aria-label={`Inspect ${card.name}`}
                  aria-pressed={isSelected}
                  onClick={() => {
                    setHighlightedIdx(index);
                    onSelect(card, false);
                  }}
                />
                {thumbUrl ? (
                  <img
                    className={s.resultArt}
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
                  <span className={s.resultName}>{card.name}</span>
                  {card.type && (
                    <span className={s.resultType}>{card.type}</span>
                  )}
                </div>
                <CardCostPips cost={card.cost} />
                {block ? (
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

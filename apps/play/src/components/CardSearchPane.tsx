import { useEffect, useState, type ReactElement, type RefObject } from "react";
import { MagicCard, Plus } from "@spellwake/ui/icons";
import { EmptyState, SelectMenu, TextField, Tooltip } from "@spellwake/ui";
import { ColorSelector } from "./ColorSelector";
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
  faceUrl: string | null;
  cost?: readonly string[];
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
 * search input with "/" shortcut hint, ColorSelector, Type selector,
 * shimmer loading skeletons, mana pips, click/keyboard row selection,
 * scroll-to-top on filter changes, and Arrow/Enter/Escape keyboard nav.
 */
export function CardSearchPane<T extends CardSearchItem>({
  query,
  onQueryChange,
  color,
  onColorChange,
  type,
  onTypeChange,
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
  query: string;
  onQueryChange: (value: string) => void;
  color: string;
  onColorChange: (value: string) => void;
  type: string;
  onTypeChange: (value: string) => void;
  state: "idle" | "loading" | "ready" | "failed";
  results: readonly T[];
  selectedId?: string | null;
  searchWrapRef: RefObject<HTMLDivElement | null>;
  searchListRef: RefObject<HTMLDivElement | null>;
  addLabel: (card: T) => string;
  addBlock?: (card: T) => string | null;
  onSelect: (card: T) => void;
  onAdd: (card: T) => void;
  onClear?: () => void;
}): ReactElement {
  const [highlightedIdx, setHighlightedIdx] = useState(0);

  useScrollTopOnChange(searchListRef, `${query}|${color}|${type}`);

  useEffect(() => {
    setHighlightedIdx(0);
  }, [query, results.length]);

  const scrollResultIntoView = (idx: number): void => {
    const el = searchListRef.current?.querySelector<HTMLElement>(
      `[data-search-idx="${idx}"]`,
    );
    el?.scrollIntoView({ block: "nearest", inline: "nearest" });
  };

  return (
    <section
      className={`${s.pane} ${s.searchPane}`}
      aria-label="Add cards"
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
          const delta = event.key === "ArrowDown" ? 1 : -1;
          const nextIdx =
            (highlightedIdx + delta + results.length) % results.length;
          setHighlightedIdx(nextIdx);
          scrollResultIntoView(nextIdx);
          const nextCard = results[nextIdx];
          if (nextCard) onSelect(nextCard);
        } else if (event.key === "Enter") {
          if (event.nativeEvent.isComposing) return;
          if (target?.closest("button")) return;
          const chosen = results[highlightedIdx];
          if (chosen && !addBlock?.(chosen)) {
            event.preventDefault();
            onAdd(chosen);
            const input = searchWrapRef.current?.querySelector<HTMLInputElement>(
              'input[type="search"]',
            );
            input?.select();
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
        <div className={s.filters}>
          <span className={s.filterBox}>
            <ColorSelector value={color} onValueChange={onColorChange} />
          </span>
          <span className={s.filterBox}>
            <SelectMenu
              label="Type"
              leadingIcon={<MagicCard />}
              value={type}
              options={CARD_SEARCH_TYPES.map((value) => ({
                value,
                label: value,
              }))}
              onValueChange={onTypeChange}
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
        {state === "idle" ? (
          <div className={s.quiet}>
            <EmptyState illustration="search" title="Search by card name" />
          </div>
        ) : state === "loading" ? (
          Array.from({ length: 6 }, (_, i) => (
            <div key={i} className={s.resultSkeleton} aria-hidden="true" />
          ))
        ) : results.length === 0 ? (
          <div className={s.quiet}>
            <EmptyState title="No matching cards" />
          </div>
        ) : (
          results.map((card, index) => {
            const block = addBlock?.(card) ?? null;
            const isSelected = selectedId != null && selectedId === card.id;
            return (
              <div
                key={`${card.id}-${index}`}
                data-search-idx={index}
                className={s.result}
                data-selected={isSelected || undefined}
                data-highlighted={index === highlightedIdx || undefined}
                onMouseEnter={() => {
                  setHighlightedIdx(index);
                  onSelect(card);
                }}
              >
                <button
                  type="button"
                  className={s.rowSelect}
                  aria-label={`Inspect ${card.name}`}
                  aria-pressed={isSelected}
                  onClick={() => {
                    setHighlightedIdx(index);
                    onSelect(card);
                  }}
                />
                {card.faceUrl ? (
                  <img
                    className={s.resultArt}
                    src={toArtCropUrl(card.faceUrl) ?? card.faceUrl}
                    alt=""
                    loading={index < 8 ? "eager" : "lazy"}
                    fetchPriority={index < 8 ? "high" : undefined}
                    decoding="async"
                  />
                ) : (
                  <span className={s.resultArt} aria-hidden="true" />
                )}
                <div className={s.resultMeta}>
                  <span className={s.resultName}>{card.name}</span>
                  <span className={s.resultType}>{card.type}</span>
                </div>
                <CardCostPips cost={card.cost} />
                {block ? (
                  <Tooltip
                    text={block}
                    aria-disabled="true"
                    className={s.add}
                    aria-label={block}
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

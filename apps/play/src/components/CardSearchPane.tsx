import { useEffect, useState, type ReactElement, type RefObject } from "react";
import { MagicCard, Plus } from "@spellwake/ui/icons";
import { EmptyState, SelectMenu, TextField } from "@spellwake/ui";
import { ColorSelector } from "./ColorSelector";
import { EmblemLoader } from "./shell/EmblemLoader";
import { toArtCropUrl } from "../data/scryfall-images";
import { useScrollTopOnChange } from "../lib/use-scroll-top-on-change";
import * as s from "../routes/builder/builder.css";

export const CARD_SEARCH_TYPES = [
  "All types",
  "Creature",
  "Instant",
  "Sorcery",
  "Artifact",
  "Enchantment",
  "Planeswalker",
  "Land",
] as const;

export type CardSearchItem = {
  id: string;
  name: string;
  type: string;
  faceUrl: string | null;
};

/**
 * Shared right-hand card search pane for Deck Builder and Cube Builder:
 * search input with "/" shortcut hint, ColorSelector, Type selector,
 * scroll-to-top on query/filter changes, and keyboard Arrow/Enter adding.
 */
export function CardSearchPane<T extends CardSearchItem>({
  active,
  query,
  onQueryChange,
  color,
  onColorChange,
  type,
  onTypeChange,
  state,
  results,
  searchWrapRef,
  searchListRef,
  addLabel,
  onPreview,
  onAdd,
}: {
  active: boolean;
  query: string;
  onQueryChange: (value: string) => void;
  color: string;
  onColorChange: (value: string) => void;
  type: string;
  onTypeChange: (value: string) => void;
  state: "idle" | "loading" | "ready" | "failed";
  results: readonly T[];
  searchWrapRef: RefObject<HTMLDivElement | null>;
  searchListRef: RefObject<HTMLDivElement | null>;
  addLabel: (card: T) => string;
  onPreview: (card: T) => void;
  onAdd: (card: T) => void;
}): ReactElement {
  const [highlightedIdx, setHighlightedIdx] = useState(0);

  useScrollTopOnChange(searchListRef, `${query}|${color}|${type}`);

  useEffect(() => {
    setHighlightedIdx(0);
  }, [query, results.length]);

  return (
    <aside
      className={`${s.pane} ${s.searchPane}`}
      aria-label="Add cards"
      data-active={active || undefined}
      onKeyDown={(event) => {
        if (results.length === 0) return;
        if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          event.preventDefault();
          const delta = event.key === "ArrowDown" ? 1 : -1;
          const nextIdx =
            (highlightedIdx + delta + results.length) % results.length;
          setHighlightedIdx(nextIdx);
          const nextCard = results[nextIdx];
          if (nextCard) onPreview(nextCard);
        } else if (event.key === "Enter") {
          const chosen = results[highlightedIdx];
          if (chosen) {
            event.preventDefault();
            onAdd(chosen);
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
          <div className={s.quiet}>
            <EmblemLoader label="Searching cards" size="sm" />
          </div>
        ) : results.length === 0 ? (
          <div className={s.quiet}>
            <EmptyState title="No cards found" />
          </div>
        ) : (
          results.map((card, index) => (
            <div
              key={`${card.id}-${index}`}
              className={s.result}
              data-highlighted={index === highlightedIdx || undefined}
              onMouseEnter={() => {
                setHighlightedIdx(index);
                onPreview(card);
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
                aria-label={addLabel(card)}
                onClick={() => onAdd(card)}
              >
                <Plus size={15} aria-hidden="true" />
              </button>
            </div>
          ))
        )}
      </div>
    </aside>
  );
}

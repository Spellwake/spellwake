import { useMemo, useState, type ReactElement, type ReactNode } from "react";
import { Check, Search } from "@spellwake/ui/icons";
import {
  CubeBoxStill,
  DeckBoxStill,
  DEFAULT_APPEARANCE,
  type BoxAppearance,
} from "@spellwake/deck-box";
import * as s from "./box-multi-selector.css";

const DECK_BOX_MODEL_URL = `${import.meta.env.BASE_URL}models/deck-box-leather.glb?v=9c6e2b10`;
const DECK_BOX_ARTWORK_URL = import.meta.env.BASE_URL;

export interface BoxMultiOption {
  id: string;
  title: string;
  subtitle?: string | null;
  leading: ReactNode;
  trailing?: ReactNode;
  keywords?: string;
  disabled?: boolean;
}

export interface BoxMultiSelectorProps {
  label: string;
  options: readonly BoxMultiOption[];
  selectedIds: readonly string[] | ReadonlySet<string>;
  onChange: (nextIds: string[]) => void;
  searchPlaceholder?: string;
  emptyMessage?: string;
  noMatchesMessage?: string;
  showSearch?: boolean;
}

/**
 * Searchable multi-selection list for 3D Deck Boxes and Cube Boxes.
 * Mirrors `SelectMenu`'s obsidian-glass rows with multi-select toggles,
 * selected-count pill, and zero redundant checkbox label duplication.
 */
export function BoxMultiSelector({
  label,
  options,
  selectedIds,
  onChange,
  searchPlaceholder = "Search…",
  emptyMessage = "None available",
  noMatchesMessage = "No matching items",
  showSearch = true,
}: BoxMultiSelectorProps): ReactElement {
  const [query, setQuery] = useState("");
  const selectedSet = useMemo(
    () => (selectedIds instanceof Set ? selectedIds : new Set(selectedIds)),
    [selectedIds],
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return options;
    return options.filter((opt) => {
      const hay = `${opt.title} ${opt.subtitle ?? ""} ${opt.keywords ?? ""}`.toLowerCase();
      return hay.includes(q);
    });
  }, [options, query]);

  const toggle = (id: string) => {
    const next = new Set(selectedSet);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    onChange(Array.from(next));
  };

  return (
    <div className={s.root}>
      {showSearch && (
        <div className={s.searchBar}>
          <span className={s.searchIcon} aria-hidden="true">
            <Search size={14} />
          </span>
          <input
            type="search"
            className={s.searchInput}
            aria-label={searchPlaceholder}
            placeholder={searchPlaceholder}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          {selectedSet.size > 0 && (
            <div className={s.selectionMeta}>
              <span className={s.countPill}>{selectedSet.size} selected</span>
              <button
                type="button"
                className={s.clearBtn}
                onClick={() => onChange([])}
              >
                Clear
              </button>
            </div>
          )}
        </div>
      )}

      <div
        className={s.list}
        role="listbox"
        aria-label={label}
        aria-multiselectable="true"
      >
        {options.length === 0 ? (
          <div className={s.emptyWrap}>{emptyMessage}</div>
        ) : filtered.length === 0 ? (
          <div className={s.emptyWrap}>{noMatchesMessage}</div>
        ) : (
          filtered.map((opt) => {
            const isSelected = selectedSet.has(opt.id);
            return (
              <button
                key={opt.id}
                type="button"
                role="option"
                aria-selected={isSelected}
                disabled={opt.disabled}
                className={s.optionRow}
                onClick={() => toggle(opt.id)}
              >
                {opt.leading}
                <span className={s.optionText}>
                  <span className={s.optionTitle} title={opt.title}>
                    {opt.title}
                  </span>
                  {opt.subtitle && (
                    <span className={s.optionSubtitle}>{opt.subtitle}</span>
                  )}
                </span>
                {opt.trailing && (
                  <span className={s.trailingBadge}>{opt.trailing}</span>
                )}
                <span
                  className={s.checkBox}
                  data-selected={isSelected ? "true" : undefined}
                  aria-hidden="true"
                >
                  {isSelected && <Check size={13} strokeWidth={2.5} />}
                </span>
              </button>
            );
          })
        )}
      </div>
    </div>
  );
}

export interface DeckMultiOption {
  id: string;
  name: string;
  formatName?: string | null;
  showcaseArtUrl?: string | null;
  appearance?: BoxAppearance;
  hasIssues?: boolean;
}

/** Multi-deck selector rendering live 3D `DeckBoxStill` thumbnails per deck. */
export function DeckMultiSelector({
  label = "Select decks",
  decks,
  selectedIds,
  onChange,
  searchPlaceholder = "Search decks…",
  emptyMessage = "No eligible decks",
}: {
  label?: string;
  decks: readonly DeckMultiOption[];
  selectedIds: readonly string[] | ReadonlySet<string>;
  onChange: (nextIds: string[]) => void;
  searchPlaceholder?: string;
  emptyMessage?: string;
}): ReactElement {
  const selectedLookup = useMemo(
    () => (selectedIds instanceof Set ? selectedIds : new Set(selectedIds)),
    [selectedIds],
  );
  const options = useMemo<BoxMultiOption[]>(
    () =>
      decks.map((deck) => {
        const appearance: BoxAppearance = deck.appearance ?? {
          ...DEFAULT_APPEARANCE,
          faceArt: deck.showcaseArtUrl ?? null,
        };
        return {
          id: deck.id,
          title: deck.name,
          subtitle: deck.formatName ?? null,
          ...(deck.formatName ? { keywords: deck.formatName } : {}),
          disabled: Boolean(deck.hasIssues) && !selectedLookup.has(deck.id),
          leading: (
            <DeckBoxStill
              appearance={appearance}
              modelUrl={DECK_BOX_MODEL_URL}
              artworkUrl={DECK_BOX_ARTWORK_URL}
              className={s.boxStill}
            />
          ),
          ...(deck.hasIssues
            ? { trailing: <span className={s.issueBadge}>Issues</span> }
            : {}),
        };
      }),
    [decks, selectedLookup],
  );

  return (
    <BoxMultiSelector
      label={label}
      options={options}
      selectedIds={selectedIds}
      onChange={onChange}
      searchPlaceholder={searchPlaceholder}
      emptyMessage={emptyMessage}
      noMatchesMessage="No matching decks"
    />
  );
}

export interface CubeMultiOption {
  id: string;
  name: string;
  cardCount: number;
  isCommanderCube?: boolean;
  faceArtUrl?: string | null;
  disabled?: boolean;
  issueLabel?: string;
}

/** Multi-cube selector rendering live 3D `CubeBoxStill` thumbnails per cube. */
export function CubeMultiSelector({
  label = "Select cubes",
  cubes,
  selectedIds,
  onChange,
  searchPlaceholder = "Search cubes…",
  emptyMessage = "No eligible cubes",
}: {
  label?: string;
  cubes: readonly CubeMultiOption[];
  selectedIds: readonly string[] | ReadonlySet<string>;
  onChange: (nextIds: string[]) => void;
  searchPlaceholder?: string;
  emptyMessage?: string;
}): ReactElement {
  const options = useMemo<BoxMultiOption[]>(
    () =>
      cubes.map((cube) => ({
        id: cube.id,
        title: cube.name,
        subtitle: [
          `${cube.cardCount} cards`,
          cube.isCommanderCube ? "Commander Cube" : "Standard Cube",
        ].join(" · "),
        keywords: `${cube.cardCount} ${cube.isCommanderCube ? "commander" : "standard"}`,
        disabled: Boolean(cube.disabled),
        leading: (
          <CubeBoxStill
            faceArt={cube.faceArtUrl ?? null}
            assetBaseUrl={import.meta.env.BASE_URL}
            className={s.boxStill}
          />
        ),
        ...(cube.issueLabel
          ? { trailing: <span className={s.issueBadge}>{cube.issueLabel}</span> }
          : {}),
      })),
    [cubes],
  );

  return (
    <BoxMultiSelector
      label={label}
      options={options}
      selectedIds={selectedIds}
      onChange={onChange}
      searchPlaceholder={searchPlaceholder}
      emptyMessage={emptyMessage}
      noMatchesMessage="No matching cubes"
    />
  );
}

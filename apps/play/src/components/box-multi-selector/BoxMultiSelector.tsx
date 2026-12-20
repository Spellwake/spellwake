import { useMemo, useState, type ReactElement, type ReactNode } from "react";
import { EmptyState, TextField } from "@spellwake/ui";
import { Check } from "@spellwake/ui/icons";
import type { BoxAppearance } from "@spellwake/deck-box";
import { DeckThumbnail } from "../DeckThumbnail";
import * as s from "./box-multi-selector.css";

export interface BoxMultiOption {
  id: string;
  title: string;
  leading: ReactNode;
  trailing?: ReactNode;
  disabled?: boolean;
}

export interface BoxMultiSelectorProps {
  label: string;
  options: readonly BoxMultiOption[];
  selectedIds: ReadonlySet<string>;
  onChange: (nextIds: Set<string>) => void;
  searchPlaceholder?: string;
  emptyMessage?: string;
  noMatchesMessage?: string;
  showSearch?: boolean;
}

/**
 * Searchable multi-selection list for 3D Deck Boxes and Cube Boxes.
 * Matches the obsidian dialog card-list treatment used across lobby modals.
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
  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return options;
    return options.filter((opt) => opt.title.toLowerCase().includes(q));
  }, [options, query]);

  const toggle = (id: string) => {
    const next = new Set(selectedIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    onChange(next);
  };

  const renderSearch = showSearch && (options.length > 5 || query.length > 0);

  return (
    <div className={s.root}>
      {renderSearch && (
        <TextField
          label={searchPlaceholder}
          hideLabel
          type="search"
          treatment="compact-form"
          placeholder={searchPlaceholder}
          value={query}
          onValueChange={setQuery}
        />
      )}

      <div className={s.list} role="group" aria-label={label}>
        {options.length === 0 ? (
          <div className={s.emptyWrap}>
            <EmptyState
              illustration="search"
              size="compact"
              title={emptyMessage}
            />
          </div>
        ) : filtered.length === 0 ? (
          <div className={s.emptyWrap}>
            <EmptyState
              illustration="search"
              size="compact"
              title={noMatchesMessage}
            />
          </div>
        ) : (
          filtered.map((opt) => {
            const isSelected = selectedIds.has(opt.id);
            return (
              <button
                key={opt.id}
                type="button"
                aria-pressed={isSelected}
                disabled={opt.disabled}
                className={s.optionRow}
                onClick={() => toggle(opt.id)}
              >
                {opt.leading}
                <span className={s.optionText}>
                  <span className={s.optionTitle} title={opt.title}>
                    {opt.title}
                  </span>
                </span>
                {opt.trailing && (
                  <span className={s.trailingBadge}>{opt.trailing}</span>
                )}
                <span
                  className={s.checkBadge}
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
  selectedIds: ReadonlySet<string>;
  onChange: (nextIds: Set<string>) => void;
  searchPlaceholder?: string;
  emptyMessage?: string;
}): ReactElement {
  const options = useMemo<BoxMultiOption[]>(
    () =>
      decks.map((deck) => {
        return {
          id: deck.id,
          title: deck.name,
          disabled: Boolean(deck.hasIssues) && !selectedIds.has(deck.id),
          leading: <DeckThumbnail deck={deck} className={s.boxStill} />,
          ...(deck.hasIssues
            ? { trailing: <span className={s.issueBadge}>Issues</span> }
            : {}),
        };
      }),
    [decks, selectedIds],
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

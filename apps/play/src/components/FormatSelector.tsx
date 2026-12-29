import { useMemo, type ReactElement } from "react";
import { SelectMenu, type SelectOption } from "@spellwake/ui";
import {
  filterFormatsByScope,
  formatOption,
  type FormatScope,
} from "../data/formats";
import type { FormatChoice } from "../decks/deck-sources";

export const ALL_FORMATS_LABEL = "All formats";

/**
 * Canonical alphabetically-sorted format selector shared across Deck Shelf,
 * Deck Builder, Card Filters, and any other surface that chooses a format.
 * Pass `scope="constructed"` to exclude Limited formats (Draft, Sealed).
 */
export function FormatSelector({
  formats,
  value,
  onValueChange,
  scope = "all",
  valueMode = "id",
  includeAll = false,
  allLabel = ALL_FORMATS_LABEL,
  label = "Format",
  variant = "form",
  size,
  disabled,
  customOptions,
}: {
  formats: readonly FormatChoice[];
  value: string;
  onValueChange: (value: string) => void;
  /** Restrict choices to constructed-only, limited-only, or all formats. */
  scope?: FormatScope;
  /** Whether option values are format IDs (builder) or format names (URL-synced shelf/filters). */
  valueMode?: "id" | "name";
  /** Prepend an "All formats" option at the top for filterable views. */
  includeAll?: boolean;
  allLabel?: string;
  label?: string;
  variant?: "form" | "toolbar";
  size?: "default" | "compact";
  disabled?: boolean;
  customOptions?: readonly SelectOption[];
}): ReactElement {
  const options = useMemo(() => {
    const scoped = filterFormatsByScope(formats, scope);
    const sorted = [...scoped].sort((a, b) => a.name.localeCompare(b.name));
    const items = sorted.map(({ id, name }) =>
      formatOption(name, valueMode === "id" ? id : name),
    );
    return includeAll
      ? [{ value: allLabel, label: allLabel }, ...items]
      : items;
  }, [formats, scope, valueMode, includeAll, allLabel]);

  return (
    <SelectMenu
      label={label}
      searchable
      variant={variant}
      value={value}
      options={
        customOptions?.length
          ? [
              ...options,
              ...customOptions.map((opt, i) => ({
                ...opt,
                dividerBefore: i === 0 && options.length > 0,
              })),
            ]
          : options
      }
      onValueChange={onValueChange}
      {...(size !== undefined ? { size } : {})}
      {...(disabled !== undefined ? { disabled } : {})}
    />
  );
}

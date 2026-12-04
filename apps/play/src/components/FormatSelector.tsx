import { useMemo, type ReactElement } from "react";
import { SelectMenu } from "@spellwake/ui";
import type { FormatChoice } from "../decks/deck-sources";

export const ALL_FORMATS_LABEL = "All formats";

/**
 * Canonical alphabetically-sorted format selector shared across Deck Shelf,
 * Deck Builder, and any other surface that chooses a supported paper format.
 */
export function FormatSelector({
  formats,
  value,
  onValueChange,
  valueMode = "id",
  includeAll = false,
  allLabel = ALL_FORMATS_LABEL,
  label = "Format",
  disabled,
}: {
  formats: readonly FormatChoice[];
  value: string;
  onValueChange: (value: string) => void;
  /** Whether option values are format IDs (builder) or format names (URL-synced shelf). */
  valueMode?: "id" | "name";
  /** Prepend an "All formats" option at the top for filterable views. */
  includeAll?: boolean;
  allLabel?: string;
  label?: string;
  disabled?: boolean;
}): ReactElement {
  const options = useMemo(() => {
    const sorted = [...formats].sort((a, b) => a.name.localeCompare(b.name));
    const items = sorted.map(({ id, name }) => ({
      value: valueMode === "id" ? id : name,
      label: name,
    }));
    return includeAll
      ? [{ value: allLabel, label: allLabel }, ...items]
      : items;
  }, [formats, valueMode, includeAll, allLabel]);

  return (
    <SelectMenu
      label={label}
      value={value}
      options={options}
      onValueChange={onValueChange}
      {...(disabled !== undefined ? { disabled } : {})}
    />
  );
}

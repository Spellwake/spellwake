import { useMemo, type ReactElement } from "react";
import { SelectMenu, type SelectOption } from "@spellwake/ui";
import { ManaWheel } from "@spellwake/ui/icons";
import { manaSymbolUrl } from "../data/builder-catalogue";

/** Canonical WUBRG Magic: The Gathering color order, with Colorless last. */
export const MTG_COLOR_FILTERS = [
  { value: "All", label: "All", symbol: null },
  { value: "White", label: "White", symbol: "W" },
  { value: "Blue", label: "Blue", symbol: "U" },
  { value: "Black", label: "Black", symbol: "B" },
  { value: "Red", label: "Red", symbol: "R" },
  { value: "Green", label: "Green", symbol: "G" },
  { value: "Colorless", label: "Colorless", symbol: "C" },
] as const;

export type MtgColorFilterValue = (typeof MTG_COLOR_FILTERS)[number]["value"];

function ManaPip({ symbol }: { symbol: string }): ReactElement {
  return (
    <img
      src={manaSymbolUrl(symbol)}
      alt=""
      aria-hidden="true"
      style={{
        width: "0.95em",
        height: "0.95em",
        display: "block",
        borderRadius: "50%",
        boxShadow: "0 1px 2px rgba(0, 0, 0, 0.45)",
      }}
    />
  );
}

export type ColorSelectorProps = {
  /** Accessible label for the select trigger. Defaults to "Color". */
  label?: string;
  /** Currently selected color value ("All", "White", "Blue", "Black", "Red", "Green", "Colorless"). */
  value: MtgColorFilterValue;
  /** Called when the user picks a color. */
  onValueChange: (value: MtgColorFilterValue) => void;
  /** Whether to include the "All" option. Defaults to true. */
  includeAll?: boolean;
  disabled?: boolean;
};

/**
 * Shared Magic: The Gathering color selector in canonical WUBRG + Colorless
 * order. Shows the five-dot ManaWheel icon for "All" and swaps to the selected
 * color's Scryfall mana symbol in both the dropdown and the trigger button.
 */
export function ColorSelector({
  label = "Color",
  value,
  onValueChange,
  includeAll = true,
  disabled,
}: ColorSelectorProps): ReactElement {
  const options = useMemo<readonly SelectOption[]>(() => {
    const entries = includeAll
      ? MTG_COLOR_FILTERS
      : MTG_COLOR_FILTERS.filter((entry) => entry.symbol !== null);
    return entries.map((entry) => ({
      value: entry.value,
      label: entry.label,
      leading:
        entry.symbol === null ? (
          <span style={{ opacity: 0.72, display: "inline-flex" }}>
            <ManaWheel />
          </span>
        ) : (
          <ManaPip symbol={entry.symbol} />
        ),
    }));
  }, [includeAll]);

  return (
    <SelectMenu
      label={label}
      leadingIcon={<ManaWheel />}
      value={value}
      options={options}
      onValueChange={(next) => onValueChange(next as MtgColorFilterValue)}
      {...(disabled !== undefined ? { disabled } : {})}
    />
  );
}

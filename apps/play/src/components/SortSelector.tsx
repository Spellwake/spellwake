import type { ReactElement } from "react";
import { ArrowUpDown } from "@spellwake/ui/icons";
import { SelectMenu, type SelectOption } from "@spellwake/ui";

/**
 * Shared sort selector with the standard ArrowUpDown leading icon, used
 * consistently across Cards, Packs, Supply, Market Listings, and Builders.
 */
export function SortSelector<T extends string>({
  label = "Sort",
  value,
  options,
  onValueChange,
  variant = "toolbar",
  disabled = false,
}: {
  label?: string;
  value: T;
  options: readonly SelectOption[];
  onValueChange: (value: T) => void;
  variant?: "form" | "toolbar";
  disabled?: boolean;
}): ReactElement {
  return (
    <SelectMenu
      label={label}
      leadingIcon={<ArrowUpDown />}
      variant={variant}
      value={value}
      options={options}
      onValueChange={(next) => onValueChange(next as T)}
      disabled={disabled}
    />
  );
}

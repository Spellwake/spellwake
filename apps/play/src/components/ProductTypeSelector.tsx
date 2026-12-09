import type { ReactElement } from "react";
import { SelectMenu } from "@spellwake/ui";
import {
  PRODUCT_CATEGORY_LABELS,
  type ProductCategory,
} from "../market/supply-sources";

export const PRODUCT_CATEGORIES: readonly ProductCategory[] = [
  "all",
  "boosters",
  "boxes",
  "bundles",
  "precons",
  "special",
];

/**
 * Shared sealed-product type selector used across Market Supply and
 * Collection Packs so category labels, ordering, and styling stay in sync.
 */
export function ProductTypeSelector({
  value,
  onValueChange,
  variant = "toolbar",
  disabled = false,
}: {
  value: ProductCategory;
  onValueChange: (value: ProductCategory) => void;
  variant?: "form" | "toolbar";
  disabled?: boolean;
}): ReactElement {
  return (
    <SelectMenu
      label="Product type"
      variant={variant}
      value={value}
      options={PRODUCT_CATEGORIES.map((category) => ({
        value: category,
        label: PRODUCT_CATEGORY_LABELS[category],
      }))}
      onValueChange={(next) => onValueChange(next as ProductCategory)}
      disabled={disabled}
    />
  );
}

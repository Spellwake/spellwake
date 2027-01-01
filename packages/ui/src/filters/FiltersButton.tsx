import type { ButtonHTMLAttributes, Ref } from "react";
import { SlidersHorizontal } from "../icons";
import * as s from "../controls.css";

export interface FiltersButtonProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children"> {
  ref?: Ref<HTMLButtonElement>;
  /** Whether the associated filter panel or dialog is currently open. */
  open: boolean;
  /** Number of active filters; renders a count badge when greater than 0. */
  count?: number;
  /** Visible button label (defaults to "Filters"). */
  label?: string;
}

/**
 * Canonical tertiary toolbar Filters trigger shared across Collection, Market,
 * Packs, Supply, Predictions, and Custom Cards. Matches the smoked-obsidian
 * toolbar surface with quiet neutral hover (no blue spotlight).
 */
export function FiltersButton({
  open,
  count = 0,
  label = "Filters",
  type = "button",
  className,
  ...props
}: FiltersButtonProps) {
  return (
    <button
      data-ui-sound="select"
      {...props}
      type={type}
      aria-expanded={open}
      aria-haspopup="dialog"
      className={[s.filtersButton, className].filter(Boolean).join(" ")}
    >
      <SlidersHorizontal className={s.filtersButtonIcon} aria-hidden="true" />
      <span>{label}</span>
      {count > 0 && <span className={s.filtersButtonCount}>{count}</span>}
    </button>
  );
}

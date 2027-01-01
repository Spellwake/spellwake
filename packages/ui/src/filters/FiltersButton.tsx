import type { ButtonHTMLAttributes, Ref } from "react";
import { SlidersHorizontal } from "../icons";
import { trackPointerLight } from "../pointer-light";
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
 * Canonical toolbar Filters trigger shared across Collection, Market, Packs,
 * Supply, Predictions, and Custom Cards. Inherits the exact obsidian-glass
 * surface, border, ink, and pointer-tracking spotlight of `@spellwake/ui`
 * toolbar buttons and selectors.
 */
export function FiltersButton({
  open,
  count = 0,
  label = "Filters",
  type = "button",
  className,
  onPointerMove,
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
      onPointerMove={(event) => {
        trackPointerLight(event);
        onPointerMove?.(event);
      }}
    >
      <SlidersHorizontal className={s.filtersButtonIcon} aria-hidden="true" />
      <span>{label}</span>
      {count > 0 && <span className={s.filtersButtonCount}>{count}</span>}
    </button>
  );
}

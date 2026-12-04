import { useEffect, useState, type ReactElement } from "react";
import * as s from "./set-badge.css";

export type SetBadgeProps = {
  setCode: string | null | undefined;
  setName?: string | null | undefined;
  /**
   * "icon" (default): crisp Scryfall set symbol with full set name tooltip.
   * "full": set symbol paired with the full set name (inspectors & pickers).
   */
  variant?: "icon" | "full";
  size?: "sm" | "md";
};

/**
 * Canonical set indicator across cards, sealed products, Market, Supply,
 * Predictions, and Collection. Defaults to the Scryfall set symbol SVG so
 * cards and sealed products share one consistent visual grammar.
 */
export function SetBadge({
  setCode,
  setName,
  variant = "icon",
  size = "md",
}: SetBadgeProps): ReactElement | null {
  const normalizedCode = setCode?.trim().toLowerCase() ?? "";
  const fullName = setName?.trim() || null;
  const fallbackLabel =
    fullName ?? (normalizedCode ? normalizedCode.toUpperCase() : null);
  const [iconFailed, setIconFailed] = useState(false);

  useEffect(() => {
    setIconFailed(false);
  }, [normalizedCode]);

  if (!normalizedCode && !fullName) return null;

  const showIcon = normalizedCode.length > 0 && !iconFailed;
  const showText = variant === "full" ? Boolean(fallbackLabel) : !showIcon;

  return (
    <span
      className={s.root}
      title={fullName ?? (normalizedCode ? normalizedCode.toUpperCase() : undefined)}
    >
      {showIcon && (
        <img
          className={s.icon}
          data-size={size}
          src={`https://svgs.scryfall.io/sets/${encodeURIComponent(normalizedCode)}.svg`}
          alt={variant === "icon" && fallbackLabel ? fallbackLabel : ""}
          aria-hidden={variant === "full" ? "true" : undefined}
          loading="lazy"
          decoding="async"
          onError={() => setIconFailed(true)}
        />
      )}
      {showText && fallbackLabel && (
        <span className={showIcon || fullName ? s.label : s.fallbackCode}>
          {fallbackLabel}
        </span>
      )}
    </span>
  );
}

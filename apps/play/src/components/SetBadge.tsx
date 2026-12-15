import { useEffect, useState, type ReactElement } from "react";
import { setSymbolImage } from "../data/scryfall-images";
import * as s from "./set-badge.css";

export type SetBadgeProps = {
  setCode: string | null | undefined;
  setName?: string | null | undefined;
  /** Optional explicit icon URL (e.g. custom set SVG/data URL). */
  iconUrl?: string | null | undefined;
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
  iconUrl,
  variant = "icon",
  size = "md",
}: SetBadgeProps): ReactElement | null {
  const normalizedCode = setCode?.trim().toLowerCase() ?? "";
  const fullName = setName?.trim() || null;
  const customIcon = iconUrl?.trim() || null;
  const acronym = normalizedCode ? normalizedCode.toUpperCase() : null;
  const displayLabel =
    variant === "full" ? (fullName ?? acronym) : (acronym ?? fullName);
  const [iconFailed, setIconFailed] = useState(false);

  useEffect(() => {
    setIconFailed(false);
  }, [normalizedCode, customIcon]);

  if (!normalizedCode && !fullName && !customIcon) return null;

  const iconSrc =
    customIcon ??
    (normalizedCode.length > 0 ? setSymbolImage(normalizedCode) : null);
  const showIcon = Boolean(iconSrc) && !iconFailed;
  const showText = variant === "full" ? Boolean(displayLabel) : !showIcon;
  const tooltip = fullName ?? acronym ?? undefined;

  return (
    <span
      className={s.root}
      title={!showText || (variant === "icon" && fullName) ? tooltip : undefined}
    >
      {showIcon && iconSrc && (
        <img
          className={s.icon}
          data-size={size}
          src={iconSrc}
          alt={variant === "icon" && tooltip ? tooltip : ""}
          aria-hidden={variant === "full" ? "true" : undefined}
          loading="lazy"
          decoding="async"
          onError={() => setIconFailed(true)}
        />
      )}
      {showText && displayLabel && (
        <span
          className={
            showIcon || (variant === "full" && fullName)
              ? s.label
              : s.fallbackCode
          }
        >
          {displayLabel}
        </span>
      )}
    </span>
  );
}

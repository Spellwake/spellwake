import { useEffect, useState, type ReactElement } from "react";
import { SpellwakeLogo } from "./SpellwakeLogo";

/**
 * Wordless animated Spellwake emblem loader. Delays appearance briefly so
 * fast (<350ms) loads like creating a deck or cube feel instantaneous without
 * flashing a loader.
 */
export function EmblemLoader({
  label,
  size = "md",
  tone = "muted",
  delayMs = 350,
  className,
}: {
  label: string;
  size?: "sm" | "md";
  /** `"muted"` renders a quiet monochrome mark for inline lists; `"brand"` keeps the gold crest used on boot. */
  tone?: "muted" | "brand";
  /** Minimum ms before revealing the loader so instantaneous loads never flash. */
  delayMs?: number;
  className?: string;
}): ReactElement {
  const [visible, setVisible] = useState(delayMs <= 0);
  useEffect(() => {
    if (delayMs <= 0) {
      setVisible(true);
      return;
    }
    const timer = window.setTimeout(() => setVisible(true), delayMs);
    return () => window.clearTimeout(timer);
  }, [delayMs]);

  const dimension = size === "sm" ? 42 : 68;
  return (
    <div
      role="status"
      aria-label={label}
      className={className}
      style={{
        display: "grid",
        placeItems: "center",
        padding: size === "sm" ? "14px 0" : "32px 0",
        opacity: visible ? 1 : 0,
        transition: "opacity 160ms ease",
      }}
    >
      {visible && (
        <span
          style={{
            width: dimension,
            height: dimension,
            display: "grid",
            ...(tone === "muted"
              ? {
                  filter: "grayscale(1) brightness(1.45) contrast(1.05)",
                  opacity: 0.8,
                }
              : undefined),
          }}
        >
          <SpellwakeLogo active mode="loader" />
        </span>
      )}
    </div>
  );
}

import type { ReactElement } from "react";
import { SpellwakeLogo } from "./SpellwakeLogo";

/**
 * Wordless animated Spellwake emblem loader. Communicates loading visually
 * through the morphing gold mark while keeping an accessible status label
 * for assistive technologies.
 */
export function EmblemLoader({
  label,
  size = "md",
  className,
}: {
  label: string;
  size?: "sm" | "md";
  className?: string;
}): ReactElement {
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
      }}
    >
      <span
        style={{
          width: dimension,
          height: dimension,
          display: "grid",
          filter: "grayscale(1) brightness(1.45) contrast(1.05)",
          opacity: 0.8,
        }}
      >
        <SpellwakeLogo active mode="loader" />
      </span>
    </div>
  );
}

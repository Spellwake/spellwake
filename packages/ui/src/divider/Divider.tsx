import type { ReactElement } from "react";
import { dividerLineHorizontal, dividerLineVertical } from "../controls.css";

export interface DividerProps {
  orientation?: "horizontal" | "vertical";
  tone?: "quiet" | "accent";
  className?: string;
}

/**
 * Canonical tapered hairline cut divider for Spellwake surfaces.
 */
export function Divider({
  orientation = "horizontal",
  tone = "quiet",
  className,
}: DividerProps): ReactElement {
  const base =
    orientation === "vertical" ? dividerLineVertical : dividerLineHorizontal;
  return (
    <span
      role="separator"
      aria-orientation={orientation}
      data-tone={tone}
      className={className ? `${base} ${className}` : base}
    />
  );
}

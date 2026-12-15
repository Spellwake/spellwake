import type { ReactElement } from "react";
import * as s from "./treatment-tags.css";

/**
 * Quiet, wrapping inline treatment pills for card printings (e.g. `Full Art`,
 * `Foil`, `Borderless`, `Extended Art`, `Surge Foil`).
 */
export function TreatmentTagList({
  tags,
  className,
}: {
  tags: readonly string[];
  className?: string;
}): ReactElement | null {
  if (tags.length === 0) return null;
  return (
    <span className={className ? `${s.tagList} ${className}` : s.tagList}>
      {tags.map((tag) => (
        <span key={tag} className={s.tag}>
          {tag}
        </span>
      ))}
    </span>
  );
}

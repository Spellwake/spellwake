import type { ReactElement, ReactNode } from "react";
import * as s from "./stage-empty.css";

/**
 * Shared full-stage empty/loading wrapper so empty states across Decks, Cubes,
 * Cards, Packs, Market, and League sit at the exact same vertical height.
 */
export function StageEmpty({
  children,
}: {
  children: ReactNode;
}): ReactElement {
  return <div className={s.stageEmpty}>{children}</div>;
}

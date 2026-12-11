import type { ReactElement } from "react";
import * as s from "./split-stage-skeleton.css";

export type SplitStageSkeletonVariant =
  | "cards"
  | "dense"
  | "wide"
  | "supply"
  | "predictions";

const DEFAULT_COUNTS: Record<SplitStageSkeletonVariant, number> = {
  cards: 12,
  dense: 12,
  wide: 9,
  supply: 9,
  predictions: 9,
};

/**
 * Quiet smoked-glass split-stage placeholder that preserves the exact 2-column
 * grid + right inspector geometry during initial page fetches, preventing empty
 * backdrop flashes and layout snaps.
 */
export function SplitStageSkeleton({
  label,
  variant = "dense",
  count,
  gridId,
}: {
  label: string;
  variant?: SplitStageSkeletonVariant;
  count?: number;
  /** Optional ID applied to the scroll container so toolbar `aria-controls` stays valid while loading. */
  gridId?: string;
}): ReactElement {
  const tileCount = count ?? DEFAULT_COUNTS[variant];
  const indices = Array.from({ length: tileCount }, (_, i) => i);
  const gridClass =
    variant === "cards"
      ? s.gridCards
      : variant === "supply" || variant === "predictions"
        ? s.gridWideSingle
        : variant === "wide"
          ? s.gridWide
          : s.gridDense;

  return (
    <div className={s.splitGrid} role="status" aria-busy="true">
      <span className={s.srOnly}>{label}</span>
      <div className={s.scroll} id={gridId} aria-hidden="true">
        <ul className={gridClass}>
          {indices.map((idx) =>
            variant === "cards" ? (
              <li key={idx} className={s.cardFaceTile}>
                <div className={s.cardFaceArt} />
                <div className={s.linePrimary} />
              </li>
            ) : (
              <li key={idx} className={s.tileCard}>
                <div
                  className={variant === "supply" ? s.tileArtWide : s.tileArt}
                />
                <div className={s.linePrimary} />
                <div className={s.lineSecondary} />
              </li>
            ),
          )}
        </ul>
      </div>

      <aside className={s.inspectorPane} aria-hidden="true">
        <div className={s.inspectorArt} />
        <div className={s.linePrimary} />
        <div className={s.lineSecondary} />
        <div className={s.inspectorCardBox}>
          <div className={s.lineSecondary} />
          <div className={s.inspectorButton} />
        </div>
      </aside>
    </div>
  );
}

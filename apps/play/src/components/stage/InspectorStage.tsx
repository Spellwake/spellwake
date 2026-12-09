import type { ReactElement, ReactNode } from "react";
import { motion } from "motion/react";
import { SplitStageBackdrop } from "@spellwake/ui";
import { motionLanguage as m } from "../../lib/motion";
import * as s from "./split-stage.css";

/**
 * Canonical right-side frosted inspection pane used across Collection Cards,
 * Collection Packs, Market Listings, Predictions, Supply, and Ranking.
 * Pairs the atmospheric `SplitStageBackdrop` art wash with a scrollable body
 * and optional Motion selection settle transition.
 */
export function InspectorStage({
  label,
  backdropArtUrl,
  selectionKey,
  covered = false,
  className,
  children,
}: {
  label: string;
  /** Card art_crop or set showcase artwork softly blurred behind the inspector. */
  backdropArtUrl?: string | null;
  /** When supplied, animates content arrival cleanly whenever the selected item changes. */
  selectionKey?: string | number | undefined;
  /** Dim and make inert when a filter drawer or dialog covers the stage. */
  covered?: boolean;
  className?: string;
  children: ReactNode;
}): ReactElement {
  const classes = className
    ? `${s.inspectorCard} ${className}`
    : s.inspectorCard;

  return (
    <aside
      className={classes}
      aria-label={label}
      inert={covered || undefined}
      data-covered={covered ? "true" : undefined}
    >
      <SplitStageBackdrop artUrl={backdropArtUrl ?? null} />
      {selectionKey !== undefined ? (
        <motion.div
          key={selectionKey}
          className={s.inspectorSettle}
          initial={{ opacity: 0, y: m.travel / 3 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: m.duration.marker, ease: m.ease.arrive }}
        >
          {children}
        </motion.div>
      ) : (
        <div className={s.inspectorSettle}>{children}</div>
      )}
    </aside>
  );
}

/**
 * Centered 3D / card preview chamber inside an InspectorStage. Keeps vertical
 * rhythm and breathing room identical whether displaying a card, sealed
 * product, or 3D portrait seal.
 */
export function InspectorArtStage({
  className,
  children,
}: {
  className?: string;
  children: ReactNode;
}): ReactElement {
  const classes = className
    ? `${s.inspectorArtStage} ${className}`
    : s.inspectorArtStage;
  return (
    <div className={classes}>
      <div className={s.inspectorArtFrame}>{children}</div>
    </div>
  );
}

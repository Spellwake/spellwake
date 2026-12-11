import { useEffect, useRef, type ReactElement, type ReactNode } from "react";
import { SplitStageBackdrop } from "@spellwake/ui";
import * as s from "./split-stage.css";

/**
 * Canonical right-side frosted inspection pane used across Collection Cards,
 * Collection Packs, Market Listings, Predictions, Supply, and Ranking.
 * Pairs the atmospheric `SplitStageBackdrop` art wash with a scrollable body.
 * Keeps its subtree mounted across selection changes so child 3D/WebGL previews
 * swap textures in-place instead of tearing down and rebuilding on every click.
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
  /** Resets inspector scroll position cleanly when the inspected item changes. */
  selectionKey?: string | number | undefined;
  /** Dim and make inert when a filter drawer or dialog covers the stage. */
  covered?: boolean;
  className?: string;
  children: ReactNode;
}): ReactElement {
  const settleRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (selectionKey !== undefined && settleRef.current) {
      settleRef.current.scrollTop = 0;
    }
  }, [selectionKey]);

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
      <div ref={settleRef} className={s.inspectorSettle}>
        {children}
      </div>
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

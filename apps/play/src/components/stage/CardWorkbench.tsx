import type { ReactElement, ReactNode } from "react";
import { SplitStageBackdrop } from "@spellwake/ui";
import * as s from "../../routes/builder/builder.css";

/**
 * Quiet ghost-card placeholder shown inside the CardWorkbench inspector pane
 * when no card is currently selected.
 */
export function WorkbenchEmptyCard({
  label = "Select a card",
}: {
  label?: string;
}): ReactElement {
  return (
    <div className={s.inspectorCardMotion}>
      <div className={s.inspectorEmptyStage}>
        <div className={s.inspectorCardGhost} aria-hidden="true">
          <span className={s.inspectorGhostTitleBar} />
          <span className={s.inspectorGhostArt} />
          <span className={s.inspectorGhostTypeBar} />
          <span className={s.inspectorGhostRules}>
            <span className={s.inspectorGhostLine} style={{ width: "86%" }} />
            <span className={s.inspectorGhostLine} style={{ width: "72%" }} />
            <span className={s.inspectorGhostLine} style={{ width: "54%" }} />
          </span>
        </div>
      </div>
      <p className={s.inspectorEmptyLabel}>{label}</p>
    </div>
  );
}

/**
 * Canonical 3-pane card workbench shell (370fr / 642fr / 519fr smoked-obsidian
 * panes) shared by Deck Builder, Cube Builder, and Limited Deckbuilding.
 * Left pane hosts the atmospheric SplitStageBackdrop card inspector, center
 * pane hosts the deck/cube list or visual pile view, and right pane hosts
 * card search or sideboard pool.
 */
export function CardWorkbench({
  activePane,
  paneSwitch,
  inspectorLabel = "Selected card",
  inspectorBackdropArtUrl,
  inspectorBadge,
  inspector,
  center,
  right,
}: {
  activePane: string;
  paneSwitch?: ReactNode;
  inspectorLabel?: string;
  inspectorBackdropArtUrl?: string | null;
  inspectorBadge?: ReactNode;
  inspector: ReactNode;
  center: ReactNode;
  right: ReactNode;
}): ReactElement {
  return (
    <div className={s.workbench}>
      {paneSwitch}
      <div className={s.panes} data-pane={activePane}>
        <section
          className={`${s.pane} ${s.inspectorPane}`}
          aria-label={inspectorLabel}
        >
          <SplitStageBackdrop artUrl={inspectorBackdropArtUrl ?? null} />
          {inspectorBadge}
          <div className={s.inspector}>{inspector}</div>
        </section>
        {center}
        {right}
      </div>
    </div>
  );
}

export { s as workbenchStyles };

import { useCallback, useMemo, type ReactElement } from "react";
import type { BoxAppearance } from "./box-appearance";
import { BoxStillFrame } from "./BoxStillFrame";
import { deckBoxSnapshotKey, renderDeckBoxStill } from "./box-still";
import type { BoxView } from "./box-view";

export type DeckBoxStillProps = {
  appearance: BoxAppearance;
  modelUrl: string;
  artworkUrl: string;
  view?: BoxView;
  className?: string;
};

/**
 * Lightweight 3D deck box thumbnail for compact selectors and modals.
 * Paints synchronously on frame 1 when cached by `DeckBox` or a prior render.
 */
export function DeckBoxStill({
  appearance,
  modelUrl,
  artworkUrl,
  view,
  className,
}: DeckBoxStillProps): ReactElement {
  const key = useMemo(
    () => deckBoxSnapshotKey(modelUrl, appearance, view),
    [modelUrl, appearance, view],
  );
  const render = useCallback(
    () =>
      renderDeckBoxStill({
        modelUrl,
        artworkUrl,
        appearance,
        ...(view ? { view } : {}),
      }),
    [modelUrl, artworkUrl, appearance, view],
  );
  return (
    <BoxStillFrame
      key={key}
      snapshotKey={key}
      className={className}
      render={render}
    />
  );
}

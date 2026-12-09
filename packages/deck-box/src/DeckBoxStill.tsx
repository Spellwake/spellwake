import { useEffect, useMemo, useState, type ReactElement } from "react";
import type { BoxAppearance } from "./box-appearance";
import { getBoxSnapshot } from "./box-snapshot-cache";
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
  const [src, setSrc] = useState<string | null>(() => getBoxSnapshot(key));

  useEffect(() => {
    const cached = getBoxSnapshot(key);
    if (cached) {
      setSrc(cached);
      return;
    }
    let cancelled = false;
    void renderDeckBoxStill({
      modelUrl,
      artworkUrl,
      appearance,
      ...(view ? { view } : {}),
    }).then((url) => {
      if (!cancelled && url) setSrc(url);
    });
    return () => {
      cancelled = true;
    };
  }, [key, modelUrl, artworkUrl, appearance, view]);

  if (src) {
    return (
      <img
        src={src}
        alt=""
        aria-hidden="true"
        className={className}
        data-box-still="ready"
      />
    );
  }

  return (
    <span
      aria-hidden="true"
      className={className}
      data-box-still="loading"
      style={{
        display: "inline-block",
        borderRadius: "4px",
        background:
          "linear-gradient(160deg, rgba(255,255,255,0.08) 0%, rgba(255,255,255,0.02) 100%)",
        border: "1px solid rgba(255,255,255,0.09)",
      }}
    />
  );
}

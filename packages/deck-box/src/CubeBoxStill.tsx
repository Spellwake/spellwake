import { useEffect, useMemo, useState, type ReactElement } from "react";
import { getBoxSnapshot } from "./box-snapshot-cache";
import { cubeBoxSnapshotKey, renderCubeBoxStill } from "./box-still";
import type { CubeTrimMode } from "./cube-art-palette";

export type CubeBoxStillProps = {
  faceArt: string | null;
  modelUrl: string;
  trimMode?: CubeTrimMode;
  className?: string;
};

/**
 * Lightweight 3D Fat Pack Cube Box thumbnail for compact selectors and modals.
 * Paints synchronously on frame 1 when cached by `CubeBox` or a prior render.
 */
export function CubeBoxStill({
  faceArt,
  modelUrl,
  trimMode = "gold",
  className,
}: CubeBoxStillProps): ReactElement {
  const key = useMemo(
    () => cubeBoxSnapshotKey(modelUrl, faceArt, trimMode),
    [modelUrl, faceArt, trimMode],
  );
  const [src, setSrc] = useState<string | null>(() => getBoxSnapshot(key));

  useEffect(() => {
    const cached = getBoxSnapshot(key);
    if (cached) {
      setSrc(cached);
      return;
    }
    let cancelled = false;
    void renderCubeBoxStill({
      modelUrl,
      faceArt,
      trimMode,
    }).then((url) => {
      if (!cancelled && url) setSrc(url);
    });
    return () => {
      cancelled = true;
    };
  }, [key, modelUrl, faceArt, trimMode]);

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

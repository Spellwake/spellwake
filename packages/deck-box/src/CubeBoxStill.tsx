import { useCallback, useMemo, type ReactElement } from "react";
import { DEFAULT_CUBE_TRIM } from "./box-appearance";
import { BoxStillFrame } from "./BoxStillFrame";
import { cubeBoxSnapshotKey, renderCubeBoxStill } from "./box-still";
import type { CubeTrimMode } from "./cube-art-palette";

export type CubeBoxStillProps = {
  faceArt: string | null;
  modelUrl: string;
  trimMode?: CubeTrimMode;
  className?: string;
};

/**
 * Leather Cube case thumbnail for compact selectors and modals.
 * Paints synchronously on frame 1 when cached by `CubeBox` or a prior render.
 */
export function CubeBoxStill({
  faceArt,
  modelUrl,
  trimMode = DEFAULT_CUBE_TRIM,
  className,
}: CubeBoxStillProps): ReactElement {
  const key = useMemo(
    () => cubeBoxSnapshotKey(modelUrl, faceArt, trimMode),
    [modelUrl, faceArt, trimMode],
  );
  const render = useCallback(
    () =>
      renderCubeBoxStill({
        modelUrl,
        faceArt,
        trimMode,
      }),
    [modelUrl, faceArt, trimMode],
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

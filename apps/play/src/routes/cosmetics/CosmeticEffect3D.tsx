import { useEffect, useRef, type ReactElement } from "react";
import {
  mountCosmeticEffect3D,
  type CosmeticEffect3DHandle,
  type CosmeticEffect3DSpec,
} from "spellwake-renderer-benchmark/cosmetic-effect-3d";

export function CosmeticEffect3D({
  spec,
  height = 292,
}: {
  spec: CosmeticEffect3DSpec;
  height?: number;
}): ReactElement {
  const containerRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<CosmeticEffect3DHandle | null>(null);

  const specKey =
    spec.mode === "playmat"
      ? `${spec.mode}:${spec.playmatId}:${spec.effectId ?? "none"}:${spec.effectSeed ?? 0}:${spec.assetBaseUrl}`
      : `${spec.mode}:${spec.tier}:${spec.seed}:${spec.cardFaceUrl}:${spec.magicBackUrl}:${spec.mode === "sleeve_wear" ? `${spec.sleeveColorHex ?? ""}:${spec.sleeveBackUrl ?? ""}:${spec.sleeveFinish ?? "matte"}:${spec.sleeveFilm ?? ""}` : ""}`;

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    const handle = mountCosmeticEffect3D({
      container,
      spec,
      height,
    });
    handleRef.current = handle;
    return () => {
      handle.dispose();
      handleRef.current = null;
    };
    // specKey tracks every field of spec deterministically.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [specKey, height]);

  return (
    <div
      ref={containerRef}
      style={{
        width: "100%",
        height: "100%",
        overflow: "hidden",
        background: "transparent",
        cursor: "grab",
      }}
    />
  );
}

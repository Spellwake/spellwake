import { useEffect, useRef, type ReactElement } from "react";
import {
  mountCosmeticSleeve3D,
  type CardBack3DStyle,
  type CosmeticSleeve3DHandle,
  type CosmeticSleeve3DSpec,
  type Sleeve3DCameraPreset,
} from "@spellwake/game-scene";

export type {
  CardBack3DStyle,
  CosmeticSleeve3DSpec,
  Sleeve3DCameraPreset,
};

export function CosmeticSleeve3D({
  spec,
  cardFaceUrl,
  cardBackStyle,
  magicBackUrl,
  cameraPreset,
  autoRotate,
  height = 460,
  transparent = false,
  showPedestal = true,
  hoverTilt = false,
}: {
  spec: CosmeticSleeve3DSpec;
  cardFaceUrl: string;
  cardBackStyle: CardBack3DStyle;
  magicBackUrl: string;
  cameraPreset: Sleeve3DCameraPreset;
  autoRotate: boolean;
  height?: number;
  transparent?: boolean;
  showPedestal?: boolean;
  hoverTilt?: boolean;
}): ReactElement {
  const containerRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<CosmeticSleeve3DHandle | null>(null);

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    const handle = mountCosmeticSleeve3D({
      container,
      spec,
      cardFaceUrl,
      cardBackStyle,
      magicBackUrl,
      cameraPreset,
      autoRotate,
      height,
      showPedestal,
      hoverTilt,
    });
    handleRef.current = handle;
    return () => {
      handle.dispose();
      handleRef.current = null;
    };
  }, [
    spec,
    cardFaceUrl,
    cardBackStyle,
    magicBackUrl,
    height,
    showPedestal,
    hoverTilt,
  ]);

  useEffect(() => {
    handleRef.current?.setCameraPreset(cameraPreset);
  }, [cameraPreset]);

  useEffect(() => {
    handleRef.current?.setAutoRotate(autoRotate);
  }, [autoRotate]);

  return (
    <div
      ref={containerRef}
      style={{
        width: "100%",
        height: "100%",
        ...(transparent ? {} : { maxHeight: height, borderRadius: 12 }),
        overflow: "hidden",
        background: transparent
          ? "transparent"
          : "radial-gradient(circle at 50% 35%, #1d2232 0%, #0b0d14 75%)",
        cursor: "grab",
      }}
    />
  );
}

import { useEffect, useRef, useState, type ReactElement } from "react";
import {
  mountCosmeticDice3D,
  type CosmeticDice3DHandle,
  type CosmeticDice3DSpec,
} from "@spellwake/game-scene";

export type { CosmeticDice3DSpec };

export function CosmeticDice3D({
  spec,
  autoRotate = true,
  height = 340,
  transparent = false,
  showPedestal = true,
  showCoinButton = true,
}: {
  spec: CosmeticDice3DSpec;
  autoRotate?: boolean;
  height?: number;
  transparent?: boolean;
  showPedestal?: boolean;
  showCoinButton?: boolean;
}): ReactElement {
  const containerRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<CosmeticDice3DHandle | null>(null);
  const [coinSide, setCoinSide] = useState<"heads" | "tails">("heads");

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    const handle = mountCosmeticDice3D({
      container,
      spec,
      autoRotate,
      height,
      coinSide: "heads",
      showPedestal,
    });
    handleRef.current = handle;
    setCoinSide("heads");
    return () => {
      handle.dispose();
      handleRef.current = null;
    };
  }, [spec, height, showPedestal]);

  useEffect(() => {
    handleRef.current?.setAutoRotate(autoRotate);
  }, [autoRotate]);

  return (
    <div
      style={{
        position: "relative",
        width: "100%",
        height: "100%",
        ...(transparent ? {} : { maxHeight: height, borderRadius: 12 }),
        overflow: "hidden",
        background: transparent
          ? "transparent"
          : "radial-gradient(circle at 50% 38%, #1d2232 0%, #0b0d14 78%)",
      }}
    >
      <div
        ref={containerRef}
        style={{
          width: "100%",
          height: "100%",
          cursor: "grab",
        }}
      />
      {showCoinButton && (
        <button
          type="button"
          onClick={() => {
            const next = coinSide === "heads" ? "tails" : "heads";
            setCoinSide(next);
            handleRef.current?.setCoinSide(next);
          }}
          style={{
            position: "absolute",
            right: 10,
            bottom: 10,
            padding: "5px 10px",
            borderRadius: 999,
            border: "1px solid rgba(215, 183, 124, 0.42)",
            background: "rgba(12, 15, 22, 0.78)",
            color: "#ece4d6",
            fontSize: 11,
            fontWeight: 600,
            letterSpacing: "0.02em",
            cursor: "pointer",
            backdropFilter: "blur(6px)",
          }}
        >
          Flip Coin: {coinSide === "heads" ? "Heads" : "Tails"}
        </button>
      )}
    </div>
  );
}

import {
  useEffect,
  useRef,
  useState,
  type PointerEvent,
  type ReactElement,
} from "react";
import {
  loadFoilCardStage,
  type CardBorderColor,
  type FoilCardHandle,
  type FoilFinishId,
  type NeonInkColor,
  type PatternFoilKind,
} from "@spellwake/booster-pack";
import * as s from "./cards.css";

/**
 * Interactive WebGL2 11-treatment foil & border/corner renderer for the Card Inspector.
 * Delegates the Three.js GLSL shader to `@spellwake/booster-pack` so `apps/play`
 * keeps Three.js cleanly isolated in dedicated 3D packages.
 */
export function FoilCardCanvas({
  url,
  finish,
  neonColor,
  patternKind,
  serialNumber,
  borderColor,
  squareCorners,
}: {
  url: string;
  finish: FoilFinishId;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  serialNumber?: string | null;
  borderColor?: CardBorderColor | null;
  squareCorners?: boolean;
}): ReactElement {
  const hostRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<FoilCardHandle | null>(null);
  const finishRef = useRef(finish);
  const neonRef = useRef(neonColor);
  const patternRef = useRef(patternKind);
  finishRef.current = finish;
  neonRef.current = neonColor;
  patternRef.current = patternKind;
  const [ready, setReady] = useState(false);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let cancelled = false;
    setReady(false);

    void loadFoilCardStage()
      .then((mod) => {
        if (cancelled || !hostRef.current) return;
        handleRef.current = mod.mountFoilCardStage(hostRef.current, {
          url,
          finish: finishRef.current,
          ...(neonRef.current ? { neonColor: neonRef.current } : {}),
          ...(patternRef.current ? { patternKind: patternRef.current } : {}),
          ...(serialNumber ? { serialNumber } : {}),
          ...(borderColor ? { borderColor } : {}),
          ...(squareCorners ? { squareCorners } : {}),
          canvasClassName: s.foilCanvas,
          onReady: () => {
            if (!cancelled) setReady(true);
          },
        });
      })
      .catch(() => {
        // Keep CSS fallback visible if WebGL chunk fails to load.
      });

    return () => {
      cancelled = true;
      handleRef.current?.dispose();
      handleRef.current = null;
      setReady(false);
    };
  }, [url, serialNumber, borderColor, squareCorners]);

  useEffect(() => {
    handleRef.current?.setFinish(finish, {
      neonColor: neonColor ?? "pink",
      patternKind: patternKind ?? "step_and_compleat",
    });
  }, [finish, neonColor, patternKind]);

  const onPointerMove = (event: PointerEvent<HTMLDivElement>): void => {
    const rect = event.currentTarget.getBoundingClientRect();
    const nx = ((event.clientX - rect.left) / Math.max(1, rect.width)) * 2 - 1;
    const ny = ((event.clientY - rect.top) / Math.max(1, rect.height)) * 2 - 1;
    handleRef.current?.setPointer(-ny * 0.85, nx * 0.85, true);
  };

  const onPointerLeave = (): void => {
    handleRef.current?.setPointer(0, 0, false);
  };

  return (
    <div
      ref={hostRef}
      className={s.foilCanvasHost}
      data-ready={ready || undefined}
      onPointerMove={onPointerMove}
      onPointerLeave={onPointerLeave}
      aria-hidden="true"
    />
  );
}

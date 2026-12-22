import { cardPointer } from "./card-tilt";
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
  type OriginalFoilFrame,
  type PatternFoilKind,
} from "@spellwake/booster-pack";
import * as s from "./cards.css";

/**
 * Interactive WebGL2 18-treatment foil & border/corner renderer for the Card Inspector.
 * Delegates the Three.js GLSL shader to `@spellwake/booster-pack` so `apps/play`
 * keeps Three.js cleanly isolated in dedicated 3D packages.
 */
export function FoilCardCanvas({
  url,
  finish,
  originalFrame,
  neonColor,
  patternKind,
  serialNumber,
  borderColor,
  squareCorners,
  pointerTarget,
  idleMotion,
  onReady,
}: {
  url: string;
  finish: FoilFinishId;
  originalFrame: OriginalFoilFrame;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  serialNumber?: string | null;
  borderColor?: CardBorderColor | null;
  squareCorners?: boolean;
  /** Optional enclosing tile container whose pointer movement drives live foil tilt. */
  pointerTarget?: HTMLElement | null;
  /** `"hover-only"` sleeps at 0 FPS once settled in multi-card grids; `"shimmer"` keeps idle sweep. */
  idleMotion?: "shimmer" | "hover-only";
  onReady?: () => void;
}): ReactElement {
  const hostRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<FoilCardHandle | null>(null);
  const urlRef = useRef(url);
  const finishRef = useRef(finish);
  const neonRef = useRef(neonColor);
  const patternRef = useRef(patternKind);
  const onReadyRef = useRef(onReady);
  urlRef.current = url;
  finishRef.current = finish;
  neonRef.current = neonColor;
  patternRef.current = patternKind;
  onReadyRef.current = onReady;
  const [ready, setReady] = useState(false);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let cancelled = false;
    let rafId: number | null = null;
    setReady(false);

    // Defer WebGL2 context creation by one frame so the click/dialog paint
    // commits immediately while the cached foil still holds the exact look.
    const timer = window.setTimeout(() => {
      rafId = window.requestAnimationFrame(() => {
        if (cancelled || !hostRef.current) return;
        void loadFoilCardStage()
          .then((mod) => {
            if (cancelled || !hostRef.current) return;
            handleRef.current = mod.mountFoilCardStage(hostRef.current, {
              url: urlRef.current,
              finish: finishRef.current,
              originalFrame,
              ...(neonRef.current ? { neonColor: neonRef.current } : {}),
              ...(patternRef.current ? { patternKind: patternRef.current } : {}),
              ...(serialNumber ? { serialNumber } : {}),
              ...(borderColor ? { borderColor } : {}),
              ...(squareCorners ? { squareCorners } : {}),
              ...(idleMotion ? { idleMotion } : {}),
              canvasClassName: s.foilCanvas,
              onReady: () => {
                if (!cancelled) {
                  setReady(true);
                  onReadyRef.current?.();
                }
              },
            });
          })
          .catch(() => {
            // Keep foil still visible if WebGL chunk fails to load.
          });
      });
    }, 16);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      handleRef.current?.dispose();
      handleRef.current = null;
      setReady(false);
    };
  }, [originalFrame, serialNumber, borderColor, squareCorners, idleMotion]);

  useEffect(() => {
    handleRef.current?.setUrl(url);
  }, [url]);

  useEffect(() => {
    handleRef.current?.setFinish(finish, {
      neonColor: neonColor ?? "pink",
      patternKind: patternKind ?? "step_and_compleat",
    });
  }, [finish, neonColor, patternKind]);

  useEffect(() => {
    if (!pointerTarget) return;
    const handleMove = (event: globalThis.PointerEvent): void => {
      const rect = pointerTarget.getBoundingClientRect();
      const { x: nx, y: ny } = cardPointer(rect, event.clientX, event.clientY);
      handleRef.current?.setPointer(-ny * 0.85, nx * 0.85, true);
    };
    const handleLeave = (): void => {
      handleRef.current?.setPointer(0, 0, false);
    };
    pointerTarget.addEventListener("pointermove", handleMove);
    pointerTarget.addEventListener("pointerleave", handleLeave);
    pointerTarget.addEventListener("pointercancel", handleLeave);
    return () => {
      pointerTarget.removeEventListener("pointermove", handleMove);
      pointerTarget.removeEventListener("pointerleave", handleLeave);
      pointerTarget.removeEventListener("pointercancel", handleLeave);
    };
  }, [pointerTarget]);

  const onPointerMove = (event: PointerEvent<HTMLDivElement>): void => {
    if (pointerTarget) return;
    const rect = event.currentTarget.getBoundingClientRect();
    const { x: nx, y: ny } = cardPointer(rect, event.clientX, event.clientY);
    handleRef.current?.setPointer(-ny * 0.85, nx * 0.85, true);
  };

  const onPointerLeave = (): void => {
    if (pointerTarget) return;
    handleRef.current?.setPointer(0, 0, false);
  };

  return (
    <div
      ref={hostRef}
      className={s.foilCanvasHost}
      style={pointerTarget ? { pointerEvents: "none" } : undefined}
      data-ready={ready || undefined}
      onPointerMove={onPointerMove}
      onPointerLeave={onPointerLeave}
      onPointerCancel={onPointerLeave}
      aria-hidden="true"
    />
  );
}

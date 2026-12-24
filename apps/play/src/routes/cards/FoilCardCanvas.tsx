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
import {
  cardPointer,
  computeMenuCardTilt,
  prefersReducedCardMotion,
  type CardTiltMode,
} from "./card-tilt";
import * as s from "./cards.css";

function clearHostCanvas(host: HTMLElement | null): void {
  if (!host) return;
  const canvases = host.querySelectorAll("canvas");
  for (const canvas of canvases) {
    const ctx = canvas.getContext("2d");
    if (ctx) {
      ctx.clearRect(0, 0, canvas.width, canvas.height);
    }
  }
}

function verifyCardImageUrl(url: string): {
  promise: Promise<boolean>;
  abort: () => void;
} {
  if (!url) {
    return { promise: Promise.resolve(false), abort: () => {} };
  }
  let img: HTMLImageElement | null = new Image();
  let settled = false;
  let resolvePromise!: (ok: boolean) => void;
  const promise = new Promise<boolean>((resolve) => {
    resolvePromise = resolve;
  });
  const finish = (ok: boolean): void => {
    if (settled) return;
    settled = true;
    if (img) {
      img.onload = null;
      img.onerror = null;
      img = null;
    }
    resolvePromise(ok);
  };
  const isLocalBlobOrData =
    url.startsWith("blob:") || url.startsWith("data:");
  if (!isLocalBlobOrData) {
    img.crossOrigin = "anonymous";
  }
  img.decoding = "async";
  img.onload = () => finish(Boolean(img && img.naturalWidth > 0));
  img.onerror = () => finish(false);
  img.src = url;
  return {
    promise,
    abort: () => {
      if (img) {
        img.onload = null;
        img.onerror = null;
        img.src = "";
        img = null;
      }
      finish(false);
    },
  };
}

/**
 * Interactive WebGL2 18-treatment foil & border/corner renderer for the Card Inspector
 * and hovered foil tiles. Delegates the Three.js GLSL shader to `@spellwake/booster-pack`
 * and shares pointer tilt & `reducedMotion` math with `@spellwake/game-scene/physical-card`.
 *
 * Re-binds cleanly on `url` changes (disposing and clearing the prior canvas
 * before verifying and mounting the next face) so a failed or slow face swap can
 * never leave a previous card's baked WebGL texture visible.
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
  tiltMode,
  onReady,
  onError,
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
  /** Physical tilt profile (`"browse"` for grid tiles, `"inspect"` for inspector/zoom). */
  tiltMode?: CardTiltMode;
  onReady?: () => void;
  onError?: () => void;
}): ReactElement {
  const hostRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<FoilCardHandle | null>(null);
  const finishRef = useRef(finish);
  const neonRef = useRef(neonColor);
  const patternRef = useRef(patternKind);
  const onReadyRef = useRef(onReady);
  const onErrorRef = useRef(onError);
  finishRef.current = finish;
  neonRef.current = neonColor;
  patternRef.current = patternKind;
  onReadyRef.current = onReady;
  onErrorRef.current = onError;
  const [ready, setReady] = useState(false);
  const resolvedTiltMode: CardTiltMode =
    tiltMode ?? (pointerTarget ? "browse" : "inspect");

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let cancelled = false;
    let rafId: number | null = null;
    let verifyHandle: { promise: Promise<boolean>; abort: () => void } | null =
      null;
    setReady(false);

    // Defer WebGL2 stage setup by one frame so the click/dialog paint commits
    // immediately while the cached foil still or 2D artwork holds the exact look.
    const timer = window.setTimeout(() => {
      rafId = window.requestAnimationFrame(() => {
        if (cancelled || !hostRef.current) return;
        verifyHandle = verifyCardImageUrl(url);
        void Promise.all([loadFoilCardStage(), verifyHandle.promise])
          .then(([mod, loadedOk]) => {
            if (cancelled || !hostRef.current) return;
            if (!loadedOk) {
              clearHostCanvas(hostRef.current);
              setReady(false);
              onErrorRef.current?.();
              return;
            }
            const mounted = mod.mountFoilCardStage(hostRef.current, {
              url,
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
            if (!mounted) {
              clearHostCanvas(hostRef.current);
              setReady(false);
              onErrorRef.current?.();
              return;
            }
            handleRef.current = mounted;
          })
          .catch(() => {
            if (!cancelled) {
              clearHostCanvas(hostRef.current);
              setReady(false);
              onErrorRef.current?.();
            }
          });
      });
    }, 16);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      verifyHandle?.abort();
      verifyHandle = null;
      handleRef.current?.dispose();
      handleRef.current = null;
      clearHostCanvas(host);
      setReady(false);
    };
  }, [url, originalFrame, serialNumber, borderColor, squareCorners, idleMotion]);

  useEffect(() => {
    handleRef.current?.setFinish(finish, {
      neonColor: neonColor ?? "pink",
      patternKind: patternKind ?? "step_and_compleat",
    });
  }, [finish, neonColor, patternKind]);

  useEffect(() => {
    if (!pointerTarget) return;
    const handleMove = (event: globalThis.PointerEvent): void => {
      if (prefersReducedCardMotion()) {
        handleRef.current?.setPointer(0, 0, false);
        return;
      }
      const rect = pointerTarget.getBoundingClientRect();
      const { x: nx, y: ny } = cardPointer(rect, event.clientX, event.clientY);
      const tilt = computeMenuCardTilt(nx, ny, {
        mode: resolvedTiltMode,
        reducedMotion: false,
      });
      handleRef.current?.setPointer(tilt.foilTiltX, tilt.foilTiltY, true);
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
  }, [pointerTarget, resolvedTiltMode]);

  const onPointerMove = (event: PointerEvent<HTMLDivElement>): void => {
    if (pointerTarget) return;
    if (prefersReducedCardMotion()) {
      handleRef.current?.setPointer(0, 0, false);
      return;
    }
    const rect = event.currentTarget.getBoundingClientRect();
    const { x: nx, y: ny } = cardPointer(rect, event.clientX, event.clientY);
    const tilt = computeMenuCardTilt(nx, ny, {
      mode: resolvedTiltMode,
      reducedMotion: false,
    });
    handleRef.current?.setPointer(tilt.foilTiltX, tilt.foilTiltY, true);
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
      data-foil-stage-active={ready ? "true" : undefined}
      onPointerMove={onPointerMove}
      onPointerLeave={onPointerLeave}
      onPointerCancel={onPointerLeave}
      aria-hidden="true"
    />
  );
}

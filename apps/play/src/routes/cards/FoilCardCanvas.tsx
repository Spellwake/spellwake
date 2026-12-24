import {
  useEffect,
  useRef,
  useState,
  type PointerEvent,
  type ReactElement,
  type RefObject,
} from "react";
import { useAllowsControlMotion } from "@spellwake/ui";
import {
  loadFoilCardStage,
  type CardBorderColor,
  type CardWearTierId,
  type FoilFinishId,
  type NeonInkColor,
  type OriginalFoilFrame,
  type PatternFoilKind,
  type PhysicalMenuCardHandle,
} from "@spellwake/booster-pack";
import {
  cardPointer,
  computeMenuCardTilt,
  computeMenuFlipPose,
  prefersReducedCardMotion,
  type CardTiltMode,
} from "./card-tilt";
import * as s from "./cards.css";

type FoilCardStageModule = Awaited<ReturnType<typeof loadFoilCardStage>>;

const FLIP_DURATION_MS = 340;
const FLIP_LIFT_HEIGHT = 0.22;

let cachedStageModule: FoilCardStageModule | null = null;
let pendingStageModule: Promise<FoilCardStageModule> | null = null;

function loadStageModuleCached(): Promise<FoilCardStageModule> {
  if (cachedStageModule) return Promise.resolve(cachedStageModule);
  if (!pendingStageModule) {
    pendingStageModule = loadFoilCardStage()
      .then((mod) => {
        cachedStageModule = mod;
        return mod;
      })
      .catch((error) => {
        pendingStageModule = null;
        throw error;
      });
  }
  return pendingStageModule;
}

/** Warm the dynamic `foil-card-stage` chunk without creating a static bundle edge. */
export function preloadFoilCardStage(): void {
  void loadStageModuleCached().catch(() => undefined);
}

/** @internal Exposed for deterministic unit tests verifying sync post-warmup attachment. */
export function isFoilCardStageModuleCached(): boolean {
  return cachedStageModule !== null;
}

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

/**
 * Interactive pooled WebGL2 3D physical card stage for menu inspection and
 * hovered foil tiles. Supports both foil and non-foil printings, beveled/corner
 * geometry, physical wear, borders, serial plaques, live pointer tilt via
 * `computePhysicalCardTilt`, and true 180° physical 3D DFC flips via
 * `computePhysicalFlipPose`.
 *
 * Keeps `@spellwake/booster-pack`'s `foil-card-stage` dynamically code-split
 * out of initial startup & match bundles, while caching the resolved module
 * reference after first load so subsequent opens attach synchronously with
 * zero artificial mount delay.
 */
export function FoilCardCanvas({
  url,
  backUrl,
  frontImageRef: externalFrontImageRef,
  finish,
  originalFrame,
  neonColor,
  patternKind,
  serialNumber,
  borderColor,
  squareCorners,
  wearTier,
  wearSeed,
  flipped = false,
  pointerTarget,
  idleMotion,
  tiltMode,
  onReady,
  onError,
}: {
  url: string;
  /** Optional back-face URL for true 180° physical 3D DFC flips. */
  backUrl?: string | null;
  /** Optional ref to an already-decoded front `<img>` element to avoid duplicate decoding. */
  frontImageRef?: RefObject<HTMLImageElement | null>;
  finish: FoilFinishId;
  originalFrame: OriginalFoilFrame;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  serialNumber?: string | null;
  borderColor?: CardBorderColor | null;
  squareCorners?: boolean;
  wearTier?: CardWearTierId | null;
  wearSeed?: number;
  /** True when the card should physically face its back printing (180° Y rotation). */
  flipped?: boolean;
  /** Optional enclosing tile container whose pointer movement drives live tilt. */
  pointerTarget?: HTMLElement | null;
  /** `"hover-only"` sleeps at 0 FPS once settled in multi-card grids; `"shimmer"` keeps idle sweep. */
  idleMotion?: "shimmer" | "hover-only";
  /** Physical tilt profile (`"browse"` for grid tiles, `"inspect"` for inspector/zoom). */
  tiltMode?: CardTiltMode;
  onReady?: () => void;
  onError?: () => void;
}): ReactElement {
  const allowsControlMotion = useAllowsControlMotion();
  const reducedMotion = !allowsControlMotion || prefersReducedCardMotion();

  const hostRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<PhysicalMenuCardHandle | null>(null);
  const finishRef = useRef(finish);
  const neonRef = useRef(neonColor);
  const patternRef = useRef(patternKind);
  const wearTierRef = useRef(wearTier);
  const wearSeedRef = useRef(wearSeed);
  const flippedRef = useRef(flipped);
  const reducedMotionRef = useRef(reducedMotion);
  const frontImageRefProp = useRef(externalFrontImageRef);
  const onReadyRef = useRef(onReady);
  const onErrorRef = useRef(onError);
  finishRef.current = finish;
  neonRef.current = neonColor;
  patternRef.current = patternKind;
  wearTierRef.current = wearTier;
  wearSeedRef.current = wearSeed;
  flippedRef.current = flipped;
  reducedMotionRef.current = reducedMotion;
  frontImageRefProp.current = externalFrontImageRef;
  onReadyRef.current = onReady;
  onErrorRef.current = onError;

  const stageIdentityKey = `${url}|${backUrl ?? ""}|${originalFrame ?? ""}|${serialNumber ?? ""}|${borderColor ?? ""}|${squareCorners ? "1" : "0"}|${idleMotion ?? ""}`;
  const [readyState, setReadyState] = useState<{
    identity: string;
    ready: boolean;
  }>(() => ({ identity: stageIdentityKey, ready: false }));
  const ready =
    readyState.identity === stageIdentityKey ? readyState.ready : false;
  if (readyState.identity !== stageIdentityKey) {
    setReadyState({ identity: stageIdentityKey, ready: false });
  }
  const resolvedTiltMode: CardTiltMode =
    tiltMode ?? (pointerTarget ? "browse" : "inspect");

  const prevFlippedRef = useRef(flipped);
  const flipProgressRef = useRef(1);

  useEffect(() => {
    const host = hostRef.current;
    if (!host || !url) return;
    let cancelled = false;
    setReadyState((current) =>
      current.identity === stageIdentityKey && !current.ready
        ? current
        : { identity: stageIdentityKey, ready: false },
    );
    prevFlippedRef.current = flippedRef.current;
    flipProgressRef.current = 1;

    const mountWithModule = (mod: FoilCardStageModule): void => {
      if (cancelled || !hostRef.current) return;
      const preloadedFront = frontImageRefProp.current?.current ?? null;
      const mounted = mod.mountPhysicalMenuCardStage(hostRef.current, {
        url,
        ...(backUrl ? { backUrl } : {}),
        ...(preloadedFront ? { frontImage: preloadedFront } : {}),
        finish: finishRef.current,
        originalFrame,
        neonColor: neonRef.current ?? "pink",
        patternKind: patternRef.current ?? "mana_foil",
        ...(serialNumber ? { serialNumber } : {}),
        ...(borderColor ? { borderColor } : {}),
        ...(squareCorners ? { squareCorners } : {}),
        ...(wearTierRef.current ? { wearTier: wearTierRef.current } : {}),
        ...(wearSeedRef.current !== undefined
          ? { wearSeed: wearSeedRef.current }
          : {}),
        flipped: flippedRef.current,
        reducedMotion: reducedMotionRef.current,
        ...(idleMotion ? { idleMotion } : {}),
        canvasClassName: s.foilCanvas,
        onReady: () => {
          if (!cancelled) {
            setReadyState({ identity: stageIdentityKey, ready: true });
            onReadyRef.current?.();
          }
        },
        onError: () => {
          if (!cancelled) {
            clearHostCanvas(hostRef.current);
            setReadyState({ identity: stageIdentityKey, ready: false });
            onErrorRef.current?.();
          }
        },
      });
      if (!mounted) {
        clearHostCanvas(hostRef.current);
        setReadyState({ identity: stageIdentityKey, ready: false });
        onErrorRef.current?.();
        return;
      }
      handleRef.current = mounted;
    };

    if (cachedStageModule) {
      // Subsequent opens attach synchronously to the pooled 3D stage with zero delay.
      mountWithModule(cachedStageModule);
    } else {
      void loadStageModuleCached()
        .then(mountWithModule)
        .catch(() => {
          if (!cancelled) {
            clearHostCanvas(hostRef.current);
            setReadyState({ identity: stageIdentityKey, ready: false });
            onErrorRef.current?.();
          }
        });
    }

    return () => {
      cancelled = true;
      handleRef.current?.dispose();
      handleRef.current = null;
      clearHostCanvas(host);
    };
  }, [
    stageIdentityKey,
    url,
    backUrl,
    originalFrame,
    serialNumber,
    borderColor,
    squareCorners,
    idleMotion,
  ]);

  useEffect(() => {
    handleRef.current?.setFinish(finish, {
      neonColor: neonColor ?? "pink",
      patternKind: patternKind ?? "mana_foil",
    });
  }, [finish, neonColor, patternKind]);

  useEffect(() => {
    handleRef.current?.setWear(wearTier ?? null, wearSeed);
  }, [wearTier, wearSeed]);

  useEffect(() => {
    handleRef.current?.setReducedMotion(reducedMotion);
  }, [reducedMotion]);

  // Drive true 180° physical 3D DFC flip directly from `computePhysicalFlipPose`
  // via `computeMenuFlipPose`, supporting smooth mid-flip reversals and instant
  // reduced-motion transitions.
  useEffect(() => {
    const handle = handleRef.current;
    const prevFlipped = prevFlippedRef.current;
    if (prevFlipped === flipped) {
      flipProgressRef.current = 1;
      if (handle) {
        handle.setFlipPose(flipped ? Math.PI : 0, 0);
      }
      return;
    }

    prevFlippedRef.current = flipped;
    if (!handle) {
      flipProgressRef.current = 1;
      return;
    }
    if (reducedMotion || !backUrl) {
      flipProgressRef.current = 1;
      const snapped = computeMenuFlipPose(flipped ? "back" : "front", 1, {
        reducedMotion: true,
        liftHeight: 0,
      });
      handle.setFlipPose(snapped.pose.angleRad, snapped.pose.liftZ);
      return;
    }

    const targetFace = flipped ? "back" : "front";
    const initialProgress =
      flipProgressRef.current < 1
        ? Math.max(0, 1 - flipProgressRef.current)
        : 0;
    const startTime = performance.now() - initialProgress * FLIP_DURATION_MS;
    let rafId = 0;
    let active = true;

    const tick = (now: number): void => {
      if (!active) return;
      const progress = Math.min(1, (now - startTime) / FLIP_DURATION_MS);
      flipProgressRef.current = progress;
      const flipPose = computeMenuFlipPose(targetFace, progress, {
        reducedMotion: false,
        liftHeight: FLIP_LIFT_HEIGHT,
      });
      handle.setFlipPose(flipPose.pose.angleRad, flipPose.pose.liftZ);
      if (progress < 1) {
        rafId = window.requestAnimationFrame(tick);
      }
    };

    tick(performance.now());
    return () => {
      active = false;
      window.cancelAnimationFrame(rafId);
    };
  }, [flipped, backUrl, reducedMotion]);

  useEffect(() => {
    if (!pointerTarget) return;
    const handleMove = (event: globalThis.PointerEvent): void => {
      if (reducedMotionRef.current || prefersReducedCardMotion()) {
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
    if (reducedMotionRef.current || prefersReducedCardMotion()) {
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
      data-physical-menu-stage="true"
      onPointerMove={onPointerMove}
      onPointerLeave={onPointerLeave}
      onPointerCancel={onPointerLeave}
      aria-hidden="true"
    />
  );
}

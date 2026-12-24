import type { PointerEvent, RefObject } from "react";
import {
  computePhysicalCardTilt,
  computePhysicalFlipPose,
  normalizeCardPointer,
  resolveCardCursor,
  type CardActiveFace,
  type CardCursorKind,
  type CardCursorState,
  type CardRectLike,
  type CardTiltMode,
  type CardTiltOptions,
  type NormalizedCardPointer,
  type PhysicalCardTiltPose,
  type PhysicalFlipPose,
} from "@spellwake/game-scene/physical-card";
import { isFoilFinish } from "../../cosmetics/card-foils";

export {
  resolveCardCursor,
  type CardCursorKind,
  type CardCursorState,
  type CardRectLike,
  type CardTiltMode,
  type CardTiltOptions,
  type NormalizedCardPointer,
};

const RAD_TO_DEG = 180 / Math.PI;
// Matches `@spellwake/booster-pack` foil stage mesh rotation multipliers
// (`mesh.rotation.x = curX * 0.22`, `mesh.rotation.y = curY * 0.28`).
const FOIL_STAGE_PITCH_SCALE = 0.22;
const FOIL_STAGE_YAW_SCALE = 0.28;
const FOIL_STAGE_MAX_INPUT = 1.1;

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

/** Shared reduced-motion check used consistently by both CSS and WebGL foil tilt. */
export function prefersReducedCardMotion(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Measure the stationary parent, never the perspective-transformed face. */
export function cardPointer(
  rect: CardRectLike,
  x: number,
  y: number,
): NormalizedCardPointer {
  return normalizeCardPointer(rect, x, y);
}

/** Single shared cursor helper for menu card surfaces. */
export function resolveMenuCardCursor(
  state: Partial<CardCursorState> = {},
): CardCursorKind {
  return resolveCardCursor({
    targetKind: state.targetKind ?? "card",
    held: state.held,
    targetingActive: state.targetingActive,
    targetable: state.targetable,
    interactive: state.interactive,
    disabled: state.disabled,
  });
}

export interface MenuCardTiltResult {
  readonly pose: PhysicalCardTiltPose;
  readonly pitchDeg: number;
  readonly yawDeg: number;
  readonly rollDeg: number;
  readonly scale: number;
  readonly cssTransform: string;
  readonly foilTiltX: number;
  readonly foilTiltY: number;
  readonly reducedMotion: boolean;
}

/**
 * Single menu card tilt calculation delegating directly onto
 * `@spellwake/game-scene/physical-card`'s `computePhysicalCardTilt`, guaranteeing
 * identical tilt math and `reducedMotion` behavior across CSS and WebGL foils.
 */
export function computeMenuCardTilt(
  nx: number,
  ny: number,
  options: CardTiltOptions = {},
): MenuCardTiltResult {
  const mode = options.mode ?? "browse";
  const reducedMotion = options.reducedMotion ?? prefersReducedCardMotion();
  const pose = computePhysicalCardTilt(nx, ny, {
    ...options,
    mode,
    reducedMotion,
  });

  if (reducedMotion) {
    return {
      pose,
      pitchDeg: 0,
      yawDeg: 0,
      rollDeg: 0,
      scale: mode === "browse" ? 1 : pose.scale,
      cssTransform: "",
      foilTiltX: 0,
      foilTiltY: 0,
      reducedMotion: true,
    };
  }

  const pitchDeg = pose.pitchRad * RAD_TO_DEG;
  const yawDeg = pose.yawRad * RAD_TO_DEG;
  const rollDeg = pose.rollRad * RAD_TO_DEG;
  const foilTiltX = clamp(
    pose.pitchRad / FOIL_STAGE_PITCH_SCALE,
    -FOIL_STAGE_MAX_INPUT,
    FOIL_STAGE_MAX_INPUT,
  );
  const foilTiltY = clamp(
    pose.yawRad / FOIL_STAGE_YAW_SCALE,
    -FOIL_STAGE_MAX_INPUT,
    FOIL_STAGE_MAX_INPUT,
  );
  const cssTransform =
    Math.abs(rollDeg) > 0.01
      ? `perspective(1100px) rotateX(${pitchDeg.toFixed(2)}deg) rotateY(${yawDeg.toFixed(2)}deg) rotateZ(${rollDeg.toFixed(2)}deg) scale(${pose.scale})`
      : `perspective(1100px) rotateX(${pitchDeg.toFixed(2)}deg) rotateY(${yawDeg.toFixed(2)}deg) scale(${pose.scale})`;

  return {
    pose,
    pitchDeg,
    yawDeg,
    rollDeg,
    scale: pose.scale,
    cssTransform,
    foilTiltX,
    foilTiltY,
    reducedMotion: false,
  };
}

export interface MenuFlipPoseResult {
  readonly pose: PhysicalFlipPose;
  /** True once the card crosses the 90° edge-on plane toward the back face. */
  readonly showBack: boolean;
  /** CSS rotateY angle in `[-90, 90]` so neither face renders mirrored. */
  readonly faceRotateYDeg: number;
  /** Subtle clearance lift scale derived from `computePhysicalFlipPose`'s `liftZ`. */
  readonly scale: number;
  readonly cssTransform: string;
}

/**
 * Single menu 180° DFC flip calculation delegating directly onto
 * `@spellwake/game-scene/physical-card`'s `computePhysicalFlipPose`.
 */
export function computeMenuFlipPose(
  targetFace: CardActiveFace,
  progress: number,
  options?: {
    reducedMotion?: boolean | undefined;
    liftHeight?: number | undefined;
  },
): MenuFlipPoseResult {
  const reducedMotion = options?.reducedMotion ?? prefersReducedCardMotion();
  const pose = computePhysicalFlipPose(targetFace, progress, {
    reducedMotion,
    liftHeight: options?.liftHeight,
  });
  const angleDeg = pose.angleRad * RAD_TO_DEG;
  const showBack = pose.angleRad > Math.PI / 2;
  const faceRotateYDeg = showBack ? angleDeg - 180 : angleDeg;
  const scale = 1 + pose.liftZ * 0.085;
  const isAtRest =
    Math.abs(faceRotateYDeg) < 0.05 && Math.abs(scale - 1) < 0.0005;
  const cssTransform = isAtRest
    ? ""
    : `perspective(1200px) rotateY(${faceRotateYDeg.toFixed(2)}deg) scale(${scale.toFixed(4)})`;

  return {
    pose,
    showBack,
    faceRotateYDeg,
    scale,
    cssTransform,
  };
}

function hasActiveLiveFoilStage(container: HTMLElement | null): boolean {
  if (!container) return false;
  if (
    container.dataset.interactiveStage === "true" ||
    container.dataset.foilStageActive === "true" ||
    container.dataset.physicalMenuStage === "true" ||
    container.dataset.physical3dStage === "true"
  ) {
    return true;
  }
  return Boolean(
    container.querySelector(
      '[data-interactive-stage="true"], [data-foil-stage-active="true"], [data-physical-menu-stage="true"], [data-physical-3d-stage="true"]',
    ),
  );
}

/**
 * Pointer-driven CSS 3D tilt for nonfoil interactive cards (Inspector / Zoom).
 * Automatically yields if reduced motion is enabled or a live WebGL foil stage
 * owns the card's tilt, making double-tilt structurally impossible.
 */
export function cardTilt(
  ref: RefObject<HTMLElement | null>,
  scale = 1.02,
  options?: {
    mode?: CardTiltMode | undefined;
    disabled?: boolean | undefined;
  },
) {
  function reset() {
    if (!ref.current) return;
    ref.current.style.transition =
      "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)";
    ref.current.style.transform = "";
  }
  return {
    onPointerMove(event: PointerEvent<HTMLElement>) {
      const el = ref.current;
      if (
        !el ||
        options?.disabled ||
        (event.pointerType === "touch" && !el.closest("[data-zoom-card]"))
      ) {
        return;
      }
      if (prefersReducedCardMotion() || hasActiveLiveFoilStage(el)) {
        el.style.transition = "";
        el.style.transform = "";
        return;
      }
      const rect = event.currentTarget.getBoundingClientRect();
      const { x, y } = cardPointer(rect, event.clientX, event.clientY);
      const tilt = computeMenuCardTilt(x, y, {
        mode: options?.mode ?? "inspect",
        scale,
        reducedMotion: false,
      });
      el.style.transition = "transform 90ms ease-out";
      el.style.transform = tilt.cssTransform;
    },
    onPointerLeave: reset,
    onPointerCancel: reset,
  };
}

export interface CardTileTiltOptions {
  scale?: number | undefined;
  mode?: CardTiltMode | undefined;
  /** Disable CSS tile tilt (e.g. when a foil WebGL stage owns the tile's 3D tilt). */
  disabled?: boolean | undefined;
}

/**
 * Unified CSS-variable browse tile tilt handlers (`--sw-tilt-x`, `--sw-tilt-y`,
 * `--sw-tilt-scale`) backed by `@spellwake/game-scene/physical-card`.
 * Automatically suppresses CSS rotation on reduced motion or when a foil stage
 * owns the tile's tilt so foil cards never receive double rotation.
 */
export function cardTileTiltHandlers<T extends HTMLElement = HTMLElement>(
  options: CardTileTiltOptions = {},
): {
  onPointerMove: (event: PointerEvent<T>) => void;
  onPointerLeave: (event: PointerEvent<T>) => void;
  onPointerCancel: (event: PointerEvent<T>) => void;
} {
  const mode = options.mode ?? "browse";
  const scale = options.scale ?? 1.035;

  const clearTileTilt = (target: HTMLElement): void => {
    target.style.setProperty("--sw-tilt-x", "0deg");
    target.style.setProperty("--sw-tilt-y", "0deg");
    target.style.setProperty("--sw-tilt-scale", "1");
  };

  return {
    onPointerMove(event: PointerEvent<T>): void {
      if (event.pointerType === "touch") return;
      const target = event.currentTarget;
      if (
        options.disabled ||
        prefersReducedCardMotion() ||
        hasActiveLiveFoilStage(target)
      ) {
        clearTileTilt(target);
        return;
      }
      const rect = target.getBoundingClientRect();
      const { x, y } = cardPointer(rect, event.clientX, event.clientY);
      const tilt = computeMenuCardTilt(x, y, {
        mode,
        scale,
        reducedMotion: false,
      });
      target.style.setProperty("--sw-tilt-x", `${tilt.pitchDeg.toFixed(2)}deg`);
      target.style.setProperty("--sw-tilt-y", `${tilt.yawDeg.toFixed(2)}deg`);
      target.style.setProperty("--sw-tilt-scale", String(tilt.scale));
    },
    onPointerLeave(event: PointerEvent<T>): void {
      clearTileTilt(event.currentTarget);
    },
    onPointerCancel(event: PointerEvent<T>): void {
      clearTileTilt(event.currentTarget);
    },
  };
}

export type HoverFoilCardInput = {
  finish?: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  serialNumber?: string | null | undefined;
};

/**
 * Matches `CardFace`'s hover foil trigger (`!interactiveFoil && isFoil`): when
 * true, `CardFace` mounts its own live WebGL2 `FoilCardCanvas` bound to the
 * enclosing tile container, so the host tile must NOT apply a second CSS tilt.
 */
export function cardHasHoverFoilStage(card: HoverFoilCardInput): boolean {
  return isFoilFinish(card.finish, card.promoTypes, card.serialNumber);
}

/**
 * Single tilt authority for browse grid tiles across commerce, trading, custom
 * cards, and cosmetics: returns false whenever a foil card owns WebGL2 tilt or
 * the tile is disabled/lifted.
 */
export function shouldApplyTileCssTilt(options: {
  isFoilCard?: boolean | undefined;
  disabled?: boolean | undefined;
}): boolean {
  return !options.isFoilCard && !options.disabled;
}

export type UnifiedTileTiltHandlers =
  | {
      onPointerMove: (event: PointerEvent<HTMLElement>) => void;
      onPointerLeave: () => void;
      onPointerCancel: () => void;
    }
  | Record<string, never>;

/**
 * Unified single-source browse-tile tilt backed by `cardTilt`. Guarantees
 * zero double-rotation on interactive foil cards while preserving smooth
 * physical tilt for nonfoil cards and static sealed stills.
 */
export function unifiedTileTilt(
  ref: RefObject<HTMLElement | null>,
  options: {
    scale?: number | undefined;
    mode?: CardTiltMode | undefined;
    isFoilCard?: boolean | undefined;
    disabled?: boolean | undefined;
  } = {},
): UnifiedTileTiltHandlers {
  if (!shouldApplyTileCssTilt(options)) {
    return {};
  }
  return cardTilt(ref, options.scale ?? 1.03, {
    mode: options.mode ?? "browse",
  });
}

export function clearElementTilt(el: HTMLElement | null): void {
  if (!el) return;
  el.style.transform = "";
  el.style.transition = "";
}

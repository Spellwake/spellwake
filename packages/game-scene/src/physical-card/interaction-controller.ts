import * as THREE from "three";
import type { CardActiveFace, VisualCardId } from "./actor-pool";

/**
 * Exact 6-level input priority hierarchy (highest to lowest):
 * 1. Mandatory gameplay decisions
 * 2. Active drag or captured gesture
 * 3. Targeting and combat selection
 * 4. Active inspection or expanded pile
 * 5. Ordinary card interaction
 * 6. Table camera navigation
 */
export const INPUT_PRIORITY_LEVELS = [
  "mandatory-decision",
  "active-drag",
  "targeting-combat",
  "inspection-expanded-pile",
  "ordinary-card",
  "table-camera",
] as const;

export type InputPriorityLevel = (typeof INPUT_PRIORITY_LEVELS)[number];

export type CardInputEventKind =
  | "pointerenter"
  | "pointerleave"
  | "pointerdown"
  | "pointermove"
  | "pointerup"
  | "click"
  | "contextmenu"
  | "wheel"
  | "escape"
  | "outside-click"
  | "keyboard-nav";

export type PointerTargetKind = "card" | "pile" | "ui-control" | "table";

export interface InputArbitrationState {
  hasMandatoryDecision: boolean;
  activeDragVisualId: VisualCardId | null;
  capturedGestureOwner: InputPriorityLevel | null;
  targetingActive: boolean;
  combatSelectionActive: boolean;
  inspectedVisualId: VisualCardId | null;
  expandedPileId: string | null;
  pointerDownStartedOnCard: boolean;
  pointerTargetKind: PointerTargetKind;
  pointerTargetVisualId: VisualCardId | null;
}

export interface InputArbitrationDecision {
  readonly owner: InputPriorityLevel;
  readonly priorityIndex: number;
  readonly allowTableCamera: boolean;
  readonly allowCardClick: boolean;
  readonly dismissesOverlay: boolean;
}

export type CardCursorKind =
  | "grab"
  | "grabbing"
  | "pointer"
  | "default"
  | "crosshair";

export interface CardCursorState {
  targetKind: PointerTargetKind;
  held?: boolean | undefined;
  targetingActive?: boolean | undefined;
  targetable?: boolean | undefined;
  interactive?: boolean | undefined;
  disabled?: boolean | undefined;
}

export interface CardRectLike {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

export interface NormalizedCardPointer {
  /** Normalized horizontal offset in `[-1, 1]` (-1 left edge, +1 right edge). */
  readonly x: number;
  /** Normalized vertical offset in `[-1, 1]` (-1 top edge, +1 bottom edge). */
  readonly y: number;
}

export type CardTiltMode = "browse" | "inspect" | "held";

export interface CardTiltOptions {
  mode?: CardTiltMode | undefined;
  timeSec?: number | undefined;
  reducedMotion?: boolean | undefined;
  maxPitchDeg?: number | undefined;
  maxYawDeg?: number | undefined;
  scale?: number | undefined;
}

export interface PhysicalCardTiltPose {
  readonly pitchRad: number;
  readonly yawRad: number;
  readonly rollRad: number;
  readonly scale: number;
  readonly quaternion: THREE.Quaternion;
}

export interface PhysicalFlipPose {
  readonly quaternion: THREE.Quaternion;
  readonly liftZ: number;
  readonly angleRad: number;
}

export interface CardDragGripState {
  readonly visualId: VisualCardId;
  readonly pointerId: number;
  readonly pointerType: string;
  readonly startX: number;
  readonly startY: number;
  x: number;
  y: number;
  held: boolean;
  readonly thresholdPx: number;
  readonly holdDelayMs: number;
  startedAtMs: number | null;
  readonly gripLocal: THREE.Vector3;
  readonly trail: THREE.Vector2;
  readonly lean: THREE.Vector2;
  readonly leanVelocity: THREE.Vector2;
  readonly screenVelocity: THREE.Vector2;
  pitchRad: number;
  yawRad: number;
  rollRad: number;
}

export interface CardDragUpdateResult {
  readonly held: boolean;
  readonly promotedToDrag: boolean;
  readonly pitchRad: number;
  readonly yawRad: number;
  readonly rollRad: number;
  readonly screenVelocityX: number;
  readonly screenVelocityY: number;
}

export interface CardDragReleaseResult {
  readonly wasHeld: boolean;
  readonly suppressClick: boolean;
  readonly releaseVelocityX: number;
  readonly releaseVelocityY: number;
}

const DEG_TO_RAD = Math.PI / 180;

/**
 * Determine which of the 6 input priority layers owns an incoming event.
 *
 * Explicitly prevents table camera navigation (priority 6) from stealing a
 * gesture or suppressing a click when a pointer interaction began on a card.
 */
export function resolveInputPriority(
  eventKind: CardInputEventKind,
  state: InputArbitrationState,
): InputArbitrationDecision {
  const mk = (
    owner: InputPriorityLevel,
    allowTableCamera: boolean,
    allowCardClick: boolean,
    dismissesOverlay = false,
  ): InputArbitrationDecision => ({
    owner,
    priorityIndex: INPUT_PRIORITY_LEVELS.indexOf(owner),
    allowTableCamera,
    allowCardClick,
    dismissesOverlay,
  });

  // 1. Mandatory gameplay decisions always claim top priority.
  if (state.hasMandatoryDecision) {
    return mk(
      "mandatory-decision",
      false,
      state.pointerTargetKind === "card",
      false,
    );
  }

  // 2. Active drag or captured gesture outranks targeting, inspection, cards, and camera.
  if (state.activeDragVisualId !== null || state.capturedGestureOwner !== null) {
    const isCameraCapture = state.capturedGestureOwner === "table-camera";
    if (isCameraCapture && !state.pointerDownStartedOnCard) {
      if (
        eventKind === "escape" &&
        (state.targetingActive || state.combatSelectionActive)
      ) {
        return mk("targeting-combat", false, false, true);
      }
      return mk("table-camera", true, false, false);
    }
    const owner =
      state.activeDragVisualId !== null
        ? "active-drag"
        : (state.capturedGestureOwner ?? "active-drag");
    return mk(owner, false, false, false);
  }

  // 3. Targeting and combat selection outrank inspection/expanded piles, ordinary cards, and camera.
  if (state.targetingActive || state.combatSelectionActive) {
    if (eventKind === "escape") {
      return mk("targeting-combat", false, false, true);
    }
    return mk(
      "targeting-combat",
      state.pointerTargetKind === "table" && !state.pointerDownStartedOnCard,
      state.pointerTargetKind === "card",
      false,
    );
  }

  // 4. Active inspection or expanded pile owns escape, wheel browsing, outside click, and card clicks.
  if (state.inspectedVisualId !== null || state.expandedPileId !== null) {
    const dismisses =
      eventKind === "escape" ||
      (eventKind === "outside-click" && state.pointerTargetKind === "table");
    return mk(
      "inspection-expanded-pile",
      false,
      state.pointerTargetKind === "card",
      dismisses,
    );
  }

  // 5. Ordinary card interaction (including any gesture that began on a card or pile!).
  if (
    state.pointerDownStartedOnCard ||
    state.pointerTargetKind === "card" ||
    state.pointerTargetKind === "pile"
  ) {
    return mk("ordinary-card", false, true, false);
  }

  // 6. Table camera navigation only runs when pointer started and targets bare table space.
  return mk(
    "table-camera",
    state.pointerTargetKind === "table",
    false,
    false,
  );
}

/**
 * Single shared cursor policy across gameplay and menu surfaces.
 */
export function resolveCardCursor(state: CardCursorState): CardCursorKind {
  if (state.disabled) return "default";
  if (state.held) return "grabbing";
  if (state.targetingActive && state.targetable) return "crosshair";
  if (state.targetKind === "ui-control") return "pointer";
  if (
    (state.targetKind === "card" || state.targetKind === "pile") &&
    state.interactive !== false
  ) {
    return "grab";
  }
  return "default";
}

/**
 * Normalize a client pointer coordinate relative to a stationary bounding rect into `[-1, 1]`.
 */
export function normalizeCardPointer(
  rect: CardRectLike,
  clientX: number,
  clientY: number,
): NormalizedCardPointer {
  const axis = (offset: number, size: number) =>
    Math.max(-1, Math.min(1, (2 * offset) / Math.max(1, size) - 1));
  return {
    x: axis(clientX - rect.left, rect.width),
    y: axis(clientY - rect.top, rect.height),
  };
}

/**
 * Single source of truth for physical card pointer tilt across match inspection,
 * hover previews, and menu surfaces.
 */
export function computePhysicalCardTilt(
  nx: number,
  ny: number,
  options: CardTiltOptions = {},
): PhysicalCardTiltPose {
  const mode = options.mode ?? "inspect";
  const scale =
    options.scale ??
    (mode === "inspect" ? 1 : mode === "browse" ? 1.03 : 1.02);

  if (options.reducedMotion) {
    return {
      pitchRad: 0,
      yawRad: 0,
      rollRad: 0,
      scale: mode === "browse" ? 1 : scale,
      quaternion: new THREE.Quaternion(),
    };
  }

  const clampedX = Math.max(-1, Math.min(1, nx));
  const clampedY = Math.max(-1, Math.min(1, ny));
  const timeSec = options.timeSec ?? 0;

  let pitchDeg: number;
  let yawDeg: number;
  let rollDeg = 0;

  if (mode === "inspect") {
    // Matches the proven landing-page physical inspector response (up to ~16°).
    const maxPitch = options.maxPitchDeg ?? 13;
    const maxYaw = options.maxYawDeg ?? 12;
    const ambientPitch = timeSec > 0 ? 3 * Math.sin(timeSec * 1.21) : 0;
    const ambientYaw = timeSec > 0 ? 4 * Math.sin(timeSec * 0.92) : 0;
    pitchDeg = -(maxPitch * Math.tanh(clampedY) + ambientPitch);
    yawDeg = maxYaw * Math.tanh(clampedX) + ambientYaw;
  } else if (mode === "held") {
    const maxPitch = options.maxPitchDeg ?? 12;
    const maxYaw = options.maxYawDeg ?? 14;
    pitchDeg = -maxPitch * Math.tanh(clampedY);
    yawDeg = maxYaw * Math.tanh(clampedX);
    rollDeg = -7 * Math.tanh(clampedX);
  } else {
    // Browse / grid hover tilt.
    const maxPitch = options.maxPitchDeg ?? 7;
    const maxYaw = options.maxYawDeg ?? 8;
    pitchDeg = -clampedY * maxPitch;
    yawDeg = clampedX * maxYaw;
  }

  const pitchRad = pitchDeg * DEG_TO_RAD;
  const yawRad = yawDeg * DEG_TO_RAD;
  const rollRad = rollDeg * DEG_TO_RAD;
  const quaternion = new THREE.Quaternion().setFromEuler(
    new THREE.Euler(pitchRad, yawRad, rollRad, "ZYX"),
  );

  return { pitchRad, yawRad, rollRad, scale, quaternion };
}

/**
 * Compute a smooth physical 180-degree Y-axis double-faced card flip rotation
 * and clearance lift (`liftZ`) so the card rotates cleanly without clipping the table.
 */
export function computePhysicalFlipPose(
  targetFace: CardActiveFace,
  progress: number,
  options?: {
    baseQuaternion?: THREE.Quaternion | undefined;
    liftHeight?: number | undefined;
    reducedMotion?: boolean | undefined;
  },
): PhysicalFlipPose {
  const clamped = Math.max(0, Math.min(1, progress));
  const eased = options?.reducedMotion
    ? clamped >= 0.5
      ? 1
      : 0
    : clamped * clamped * (3 - 2 * clamped);
  const startAngle = targetFace === "back" ? 0 : Math.PI;
  const endAngle = targetFace === "back" ? Math.PI : 0;
  const angleRad = THREE.MathUtils.lerp(startAngle, endAngle, eased);

  const flipQuat = new THREE.Quaternion().setFromAxisAngle(
    new THREE.Vector3(0, 1, 0),
    angleRad,
  );
  const quaternion = options?.baseQuaternion
    ? options.baseQuaternion.clone().multiply(flipQuat).normalize()
    : flipQuat;

  const liftHeight = options?.reducedMotion ? 0 : (options?.liftHeight ?? 0.35);
  const liftZ = Math.sin(Math.PI * eased) * liftHeight;

  return { quaternion, liftZ, angleRad };
}

/**
 * Begin a pointer press on a physical card, capturing the exact local grip point
 * without immediately suppressing a short click (modeled on the landing-page hand).
 */
export function createCardDragGripState(options: {
  visualId: VisualCardId;
  pointerId: number;
  pointerType?: string | undefined;
  clientX: number;
  clientY: number;
  gripLocal?: THREE.Vector3 | undefined;
  nowMs?: number | undefined;
  thresholdPx?: number | undefined;
  holdDelayMs?: number | undefined;
}): CardDragGripState {
  const pointerType = options.pointerType ?? "mouse";
  return {
    visualId: options.visualId,
    pointerId: options.pointerId,
    pointerType,
    startX: options.clientX,
    startY: options.clientY,
    x: options.clientX,
    y: options.clientY,
    held: false,
    thresholdPx: options.thresholdPx ?? (pointerType === "touch" ? 8 : 5),
    holdDelayMs: options.holdDelayMs ?? 180,
    startedAtMs: options.nowMs ?? null,
    gripLocal: options.gripLocal ? options.gripLocal.clone() : new THREE.Vector3(),
    trail: new THREE.Vector2(options.clientX, options.clientY),
    lean: new THREE.Vector2(),
    leanVelocity: new THREE.Vector2(),
    screenVelocity: new THREE.Vector2(),
    pitchRad: 0,
    yawRad: 0,
    rollRad: 0,
  };
}

/**
 * Advance pointer drag state: promotes a press to a live drag once movement exceeds
 * the pointer threshold or hold timer, and drives the substepped tilt sway spring
 * while preserving the exact pointer grip without lag.
 */
export function updateCardDragGrip(
  state: CardDragGripState,
  clientX: number,
  clientY: number,
  dtSec: number,
  cardHalfWidthPx: number,
  options?: { nowMs?: number | undefined; reducedMotion?: boolean | undefined },
): CardDragUpdateResult {
  const prevX = state.x;
  const prevY = state.y;
  state.x = clientX;
  state.y = clientY;

  let promotedToDrag = false;
  if (!state.held) {
    if (state.startedAtMs === null && options?.nowMs !== undefined) {
      state.startedAtMs = options.nowMs;
    }
    const moved = Math.hypot(state.x - state.startX, state.y - state.startY);
    const heldLongEnough =
      state.startedAtMs !== null &&
      options?.nowMs !== undefined &&
      options.nowMs - state.startedAtMs >= state.holdDelayMs;
    if (moved >= state.thresholdPx || heldLongEnough) {
      state.held = true;
      promotedToDrag = true;
    }
  }

  const safeDt = Math.min(0.08, Math.max(0, dtSec));
  if (safeDt > 0) {
    state.screenVelocity.set(
      (state.x - prevX) / safeDt,
      (state.y - prevY) / safeDt,
    );
  }

  if (state.held && !options?.reducedMotion && safeDt > 0) {
    const dx = state.x - state.trail.x;
    const dy = state.y - state.trail.y;
    const follow = 1 - Math.exp(-18 * safeDt);
    state.trail.x += dx * follow;
    state.trail.y += dy * follow;

    const denom = Math.max(1, 0.36 * Math.max(1, cardHalfWidthPx));
    const targetX = Math.tanh(dx / denom);
    const targetY = Math.tanh(dy / denom);

    // Substep at >=120Hz so a slow frame cannot overshoot the tilt spring.
    const steps = Math.max(1, Math.ceil(safeDt * 120));
    const step = safeDt / steps;
    for (let i = 0; i < steps; i++) {
      state.leanVelocity.x += ((targetX - state.lean.x) * 480 - state.leanVelocity.x * 21) * step;
      state.leanVelocity.y += ((targetY - state.lean.y) * 480 - state.leanVelocity.y * 21) * step;
      state.lean.addScaledVector(state.leanVelocity, step);
    }

    state.pitchRad = DEG_TO_RAD * (12 * state.lean.y);
    state.yawRad = DEG_TO_RAD * (14 * state.lean.x);
    state.rollRad = -DEG_TO_RAD * (7 * state.lean.x);
  } else if (options?.reducedMotion) {
    state.pitchRad = 0;
    state.yawRad = 0;
    state.rollRad = 0;
  }

  return {
    held: state.held,
    promotedToDrag,
    pitchRad: state.pitchRad,
    yawRad: state.yawRad,
    rollRad: state.rollRad,
    screenVelocityX: state.screenVelocity.x,
    screenVelocityY: state.screenVelocity.y,
  };
}

/**
 * Stateful shared card interaction controller coordinating priority arbitration,
 * active pointer drags, click-suppression after drags, and cursor resolution.
 */
export class CardInteractionController {
  private hasMandatoryDecision = false;
  private targetingActive = false;
  private combatSelectionActive = false;
  private inspectedVisualId: VisualCardId | null = null;
  private expandedPileId: string | null = null;
  private capturedGestureOwner: InputPriorityLevel | null = null;
  private activeDrag: CardDragGripState | null = null;
  private activePointerId: number | null = null;
  private cameraPointerId: number | null = null;
  private pointerDownStartedOnCard = false;
  private suppressClickVisualId: VisualCardId | null = null;

  setMandatoryDecision(active: boolean): void {
    this.hasMandatoryDecision = active;
  }

  setTargetingActive(active: boolean): void {
    this.targetingActive = active;
  }

  setCombatSelectionActive(active: boolean): void {
    this.combatSelectionActive = active;
  }

  setInspectedCard(visualId: VisualCardId | null): void {
    this.inspectedVisualId = visualId;
  }

  setExpandedPile(pileId: string | null): void {
    this.expandedPileId = pileId;
  }

  setCapturedGestureOwner(owner: InputPriorityLevel | null): void {
    this.capturedGestureOwner = owner;
  }

  getActiveDrag(): CardDragGripState | null {
    return this.activeDrag;
  }

  getState(
    pointerTargetKind: PointerTargetKind,
    pointerTargetVisualId: VisualCardId | null = null,
  ): InputArbitrationState {
    return {
      hasMandatoryDecision: this.hasMandatoryDecision,
      activeDragVisualId: this.activeDrag?.held ? this.activeDrag.visualId : null,
      capturedGestureOwner: this.capturedGestureOwner,
      targetingActive: this.targetingActive,
      combatSelectionActive: this.combatSelectionActive,
      inspectedVisualId: this.inspectedVisualId,
      expandedPileId: this.expandedPileId,
      pointerDownStartedOnCard: this.pointerDownStartedOnCard,
      pointerTargetKind,
      pointerTargetVisualId,
    };
  }

  arbitrate(
    eventKind: CardInputEventKind,
    pointerTargetKind: PointerTargetKind,
    pointerTargetVisualId: VisualCardId | null = null,
  ): InputArbitrationDecision {
    return resolveInputPriority(
      eventKind,
      this.getState(pointerTargetKind, pointerTargetVisualId),
    );
  }

  beginPointerDown(options: {
    targetKind: PointerTargetKind;
    visualId?: VisualCardId | null | undefined;
    pointerId: number;
    pointerType?: string | undefined;
    clientX: number;
    clientY: number;
    gripLocal?: THREE.Vector3 | undefined;
    nowMs?: number | undefined;
    thresholdPx?: number | undefined;
    holdDelayMs?: number | undefined;
    draggable?: boolean | undefined;
  }): InputArbitrationDecision {
    // Ignore secondary concurrent pointers while an active pointer owns a press or gesture.
    if (
      (this.activePointerId !== null && this.activePointerId !== options.pointerId) ||
      (this.cameraPointerId !== null && this.cameraPointerId !== options.pointerId)
    ) {
      return this.arbitrate("pointerdown", options.targetKind, options.visualId ?? null);
    }

    this.suppressClickVisualId = null;
    const prevStartedOnCard = this.pointerDownStartedOnCard;
    this.pointerDownStartedOnCard =
      options.targetKind === "card" || options.targetKind === "pile";

    const decision = this.arbitrate(
      "pointerdown",
      options.targetKind,
      options.visualId ?? null,
    );

    const canStartDrag =
      (options.targetKind === "card" || options.targetKind === "pile") &&
      Boolean(options.visualId) &&
      options.draggable !== false &&
      (decision.owner === "ordinary-card" ||
        decision.owner === "inspection-expanded-pile" ||
        decision.owner === "mandatory-decision" ||
        (decision.owner === "targeting-combat" && decision.allowCardClick));

    if (canStartDrag && options.visualId) {
      this.activePointerId = options.pointerId;
      this.activeDrag = createCardDragGripState({
        visualId: options.visualId,
        pointerId: options.pointerId,
        pointerType: options.pointerType,
        clientX: options.clientX,
        clientY: options.clientY,
        gripLocal: options.gripLocal,
        nowMs: options.nowMs,
        thresholdPx: options.thresholdPx,
        holdDelayMs: options.holdDelayMs,
      });
    } else if (decision.allowTableCamera && options.targetKind === "table") {
      this.activePointerId = options.pointerId;
      this.capturedGestureOwner = "table-camera";
      this.cameraPointerId = options.pointerId;
    } else {
      // Do not wedge activePointerId when no drag or camera gesture was claimed.
      this.pointerDownStartedOnCard = prevStartedOnCard;
    }

    return decision;
  }

  handlePointerMove(options: {
    pointerId: number;
    clientX: number;
    clientY: number;
    dtSec: number;
    cardHalfWidthPx: number;
    nowMs?: number | undefined;
    reducedMotion?: boolean | undefined;
  }): CardDragUpdateResult | null {
    if (!this.activeDrag || this.activeDrag.pointerId !== options.pointerId) {
      return null;
    }
    const result = updateCardDragGrip(
      this.activeDrag,
      options.clientX,
      options.clientY,
      options.dtSec,
      options.cardHalfWidthPx,
      { nowMs: options.nowMs, reducedMotion: options.reducedMotion },
    );
    if (result.promotedToDrag) {
      this.capturedGestureOwner = "active-drag";
    }
    return result;
  }

  endPointer(
    pointerId: number,
    cancelled = false,
  ): CardDragReleaseResult | null {
    if (this.cameraPointerId === pointerId) {
      this.cameraPointerId = null;
      if (this.capturedGestureOwner === "table-camera") {
        this.capturedGestureOwner = null;
      }
    }

    const drag = this.activeDrag;
    if (drag && drag.pointerId === pointerId) {
      this.activeDrag = null;
      if (this.capturedGestureOwner === "active-drag") {
        this.capturedGestureOwner = null;
      }
      const suppressClick = drag.held || cancelled;
      if (suppressClick) {
        this.suppressClickVisualId = drag.visualId;
      }
      if (this.activePointerId === pointerId) {
        this.activePointerId = null;
        this.pointerDownStartedOnCard = false;
      }
      return {
        wasHeld: drag.held,
        suppressClick,
        releaseVelocityX: drag.screenVelocity.x,
        releaseVelocityY: drag.screenVelocity.y,
      };
    }

    if (this.activePointerId === pointerId) {
      this.activePointerId = null;
      this.pointerDownStartedOnCard = false;
    }
    return null;
  }

  /**
   * Consume a click event on a card, returning false if it should be suppressed
   * because the pointer just finished a drag gesture.
   */
  shouldAcceptCardClick(visualId: VisualCardId, isKeyboardClick = false): boolean {
    if (!isKeyboardClick && this.suppressClickVisualId === visualId) {
      this.suppressClickVisualId = null;
      return false;
    }
    const decision = this.arbitrate("click", "card", visualId);
    return decision.allowCardClick;
  }

  resolveCursor(options: {
    targetKind: PointerTargetKind;
    targetable?: boolean | undefined;
    interactive?: boolean | undefined;
    disabled?: boolean | undefined;
  }): CardCursorKind {
    return resolveCardCursor({
      targetKind: options.targetKind,
      held: Boolean(this.activeDrag?.held),
      targetingActive: this.targetingActive,
      targetable: options.targetable,
      interactive: options.interactive,
      disabled: options.disabled,
    });
  }

  reset(): void {
    this.hasMandatoryDecision = false;
    this.targetingActive = false;
    this.combatSelectionActive = false;
    this.inspectedVisualId = null;
    this.expandedPileId = null;
    this.capturedGestureOwner = null;
    this.activeDrag = null;
    this.activePointerId = null;
    this.cameraPointerId = null;
    this.pointerDownStartedOnCard = false;
    this.suppressClickVisualId = null;
  }
}

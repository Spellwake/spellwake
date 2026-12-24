import type { TablePrint } from "@spellwake/booster-pack/table-foil";
import type {
  LiveCardFallback,
  LiveCardRim,
  LiveSceneCard,
} from "./live-match-scene";
import type { VfxImpactTier } from "./vfx";

/**
 * Pure Foreground-space data contracts and slot-pose math for physical 3D
 * Casting and Stack presentation.
 *
 * Casting and Stack are always distinct Foreground destinations (even when the
 * stack is empty), so the player watches the exact same persistent 3D card
 * actor travel continuously:
 *   Hand / Inspection / Pile -> Casting -> Stack -> (Cancel Return / Resolution)
 *
 * Zero DOM card faces (`CastSource`, `CompactSpellStack`, HTML hover previews)
 * are rendered in live matches.
 */

export type LivePhysicalCastingCard = {
  /** Current authoritative action handle of the card being cast/activated. */
  key: string;
  /** Viewer-safe presentation VisualCardId from MovementReconciler when available. */
  visualId?: string | undefined;
  /** Previous action handle before intermediate mana-tap handle rotations, if any. */
  submittedFromKey?: string | undefined;
  /** True when presenting an activation (e.g. Cycle-X) rather than a spell cast. */
  activating?: boolean | undefined;
  /** Foreground Casting destination center X in stage CSS pixels. */
  stageCenterX: number;
  /** Foreground Casting destination center Y in stage CSS pixels. */
  stageCenterY: number;
  /** Target width of the 3D Casting card in stage CSS pixels. */
  stageWidth: number;
  /** Target height of the 3D Casting card in stage CSS pixels. */
  stageHeight: number;
  /** Card front artwork URL. */
  faceUrl?: string | undefined;
  /** Optional reverse face URL for double-faced cards. */
  backFaceUrl?: string | undefined;
  /** Text fallback when artwork is unavailable. */
  fallback?: LiveCardFallback | undefined;
  /** Exact printing finish/treatment metadata. */
  print?: TablePrint | undefined;
  /** Equipped deck sleeve & wear surface for the card's owner. */
  deck?: LiveSceneCard["deck"] | undefined;
  /** Optional originating pile key (`${seatId}:graveyard` or `${seatId}:exile`) for cancel return. */
  originPileKey?: string | undefined;
  /** Optional fallback stage coordinates when spawning without an existing tabletop actor. */
  originStagePos?: { x: number; y: number; width?: number } | undefined;
  /** Optional authoritative color hex for restrained cast VFX & audio. */
  colorHex?: number | undefined;
  /** Optional impact tier for restrained cast VFX. */
  impactTier?: VfxImpactTier | undefined;
  /** True when controlled by the local viewer. */
  isViewer?: boolean | undefined;
};

export type LivePhysicalStackItemKind = "spell" | "copy" | "ability";

export type LivePhysicalStackItem = {
  /** Authoritative stack entry handle (oldest first in `LivePhysicalStackState.items`). */
  stackHandle: string;
  /** Underlying card object handle for spells (null for detached copies/triggers). */
  sourceObjectHandle: string | null;
  /** Viewer-safe presentation VisualCardId shared across handle rotations (`H1 -> H2`). */
  visualId?: string | undefined;
  /** Physical stack entry classification. */
  kind: LivePhysicalStackItemKind;
  /** True for spell copies (distinct physical object borrowing printed art). */
  isCopy: boolean;
  /** Controller seat ID. */
  controllerSeatId: string;
  /** Card front artwork URL (or rasterized composited trigger frame URL for abilities). */
  faceUrl?: string | undefined;
  /** Optional reverse face URL for double-faced spells on the stack. */
  backFaceUrl?: string | undefined;
  /** Text fallback rendered immediately before async artwork/composited frames finish. */
  fallback?: LiveCardFallback | undefined;
  /** Exact printing finish/treatment metadata. */
  print?: TablePrint | undefined;
  /** Equipped deck sleeve & wear surface for the card's owner/controller. */
  deck?: LiveSceneCard["deck"] | undefined;
  /** Optional 3D target/selection highlight rim (e.g. `"offered"`, `"gold"`). */
  rim?: LiveCardRim | null | undefined;
  /** Optional tabletop/stack origin key so newly spawned abilities & copies emerge smoothly. */
  originKey?: string | undefined;
  /** Optional authoritative color hex for restrained stack VFX & audio. */
  colorHex?: number | undefined;
  /** Optional impact tier for restrained stack VFX. */
  impactTier?: VfxImpactTier | undefined;
  /** True when controlled by the local viewer. */
  isViewer?: boolean | undefined;
};

export type LivePhysicalStackState = {
  /** Committed stack items in resolution order (oldest first, newest last = front). */
  items: readonly LivePhysicalStackItem[];
  /** Left edge of the stack column in stage CSS pixels. */
  anchorX: number;
  /** Top edge of the stack column in stage CSS pixels. */
  anchorY: number;
  /** Design-to-stage scale factor from `stackColumn`. */
  scale: number;
  /** Card width in stage CSS pixels (`178 * scale`). */
  cardWidthPx: number;
  /** Card height in stage CSS pixels (`249 * scale`). */
  cardHeightPx: number;
  /** Vertical title-peek spacing between successive stack items in stage CSS pixels. */
  titleStepPx: number;
  /** Maximum exposed title strips before scrolling (`STACK_PEEK.most = 5`). */
  visibleTitles: number;
  /** Integer scroll offset (oldest visible index) when `items.length > visibleTitles + 1`. */
  scrollOffset: number;
  /** True in compact portrait folded-pill mode (3D stack cards tuck hidden until expanded). */
  folded: boolean;
  /** Currently hovered stack item handle (elevates & tilts the actual 3D stack actor). */
  hoveredStackHandle: string | null;
  /** Currently selected/reading stack item handle. */
  selectedStackHandle: string | null;
  /** Stack item currently lifted into Foreground inspection (reserves its stack slot). */
  inspectedStackHandle: string | null;
};

/** Bounded Foreground Z-offsets so casting, stack, hover, and inspection never Z-fight or clip near plane. */
export const PHYSICAL_STACK_Z_MIN = -0.08;
export const PHYSICAL_STACK_Z_MAX = 0.04;
export const PHYSICAL_CASTING_Z_OFFSET = 0.09;
export const PHYSICAL_STACK_HOVER_Z_OFFSET = 0.17;
export const PHYSICAL_STACK_INSPECT_Z_OFFSET = 0.3;

export type PhysicalStackSlotPose = {
  index: number;
  stackHandle: string;
  /** Center X in stage CSS pixels. */
  stageCenterX: number;
  /** Center Y in stage CSS pixels. */
  stageCenterY: number;
  /** Target width in stage CSS pixels. */
  stageWidth: number;
  /** Target height in stage CSS pixels. */
  stageHeight: number;
  /** Bounded Foreground Z offset in world units. */
  depthZOffset: number;
  /** Subtle 3D hover tilt (radians) around Y and X when hovered. */
  hoverYawRad: number;
  hoverPitchRad: number;
  /** Monotonic layering rank (higher renders in front). */
  depthOrder: number;
  /** True when this stack actor is currently hovered (elevated/enlarged in place). */
  raised: boolean;
  /** True when this stack actor is lifted into Foreground inspection (slot reserved). */
  reserved: boolean;
  /** True when visible inside the current scroll window (or inspected). */
  visible: boolean;
};

export type PhysicalStackLayout = {
  visibleStart: number;
  visibleEnd: number;
  maxScroll: number;
  scrollOffset: number;
  slots: readonly PhysicalStackSlotPose[];
  slotsByHandle: ReadonlyMap<string, PhysicalStackSlotPose>;
};

export function maxPhysicalStackScroll(
  count: number,
  visibleTitles = 5,
): number {
  return Math.max(0, count - (visibleTitles + 1));
}

export function clampPhysicalStackScroll(
  scrollOffset: number,
  count: number,
  visibleTitles = 5,
): number {
  const max = maxPhysicalStackScroll(count, visibleTitles);
  if (!Number.isFinite(scrollOffset)) return max;
  return Math.max(0, Math.min(max, Math.round(scrollOffset)));
}

/**
 * Pure Foreground slot layout for committed physical 3D stack items.
 *
 * - Items stack vertically with exposed title strips (`titleStepPx`) so older
 *   items remain directly clickable and targetable.
 * - Hovering any 3D stack actor elevates it forward (`+0.17`), scales it up
 *   for readability, shifts it cleanly leftward into open stage space so even
 *   buried spells are fully readable without any HTML hover `<img>`, and tilts
 *   it gently toward the camera.
 * - Inspecting a stack actor marks its slot `reserved: true` while lifting
 *   that exact 3D actor to `+0.30` and tucking sibling stack items slightly back.
 */
export function computePhysicalStackLayout(
  state: LivePhysicalStackState,
  viewport: { width: number; height: number },
  anyForegroundInspect = false,
): PhysicalStackLayout {
  const count = state.items.length;
  const visibleTitles = Math.max(1, state.visibleTitles);
  const maxScroll = maxPhysicalStackScroll(count, visibleTitles);
  const scrollOffset = clampPhysicalStackScroll(
    state.scrollOffset,
    count,
    visibleTitles,
  );
  const visibleCount = Math.min(count, visibleTitles + 1);
  const visibleStart = scrollOffset;
  const visibleEnd = Math.min(count, visibleStart + visibleCount);

  const slots: PhysicalStackSlotPose[] = [];
  const slotsByHandle = new Map<string, PhysicalStackSlotPose>();
  const hasStackInspection =
    state.inspectedStackHandle !== null &&
    state.items.some((item) => item.stackHandle === state.inspectedStackHandle);
  const hasInspection = hasStackInspection || anyForegroundInspect;

  const span = Math.max(1, visibleCount - 1);
  const vw = Math.max(320, viewport.width);
  const vh = Math.max(240, viewport.height);

  for (let i = 0; i < count; i += 1) {
    const item = state.items[i]!;
    const reserved = hasInspection && item.stackHandle === state.inspectedStackHandle;
    const inWindow = !state.folded && i >= visibleStart && i < visibleEnd;
    const visible = inWindow || reserved;
    const windowPos = Math.max(0, Math.min(span, i - visibleStart));
    const raised =
      !hasInspection &&
      inWindow &&
      state.hoveredStackHandle === item.stackHandle;

    const restCenterX = state.anchorX + state.cardWidthPx / 2;
    const restCenterY =
      state.anchorY + windowPos * state.titleStepPx + state.cardHeightPx / 2;

    let stageWidth = state.cardWidthPx;
    let stageHeight = state.cardHeightPx;
    let stageCenterX = restCenterX;
    let stageCenterY = restCenterY;
    let depthZOffset =
      PHYSICAL_STACK_Z_MIN +
      (visibleCount > 1
        ? (windowPos / span) * (PHYSICAL_STACK_Z_MAX - PHYSICAL_STACK_Z_MIN)
        : (PHYSICAL_STACK_Z_MAX - PHYSICAL_STACK_Z_MIN) * 0.5);
    let hoverYawRad = 0;
    let hoverPitchRad = 0;

    if (hasInspection && !reserved) {
      depthZOffset -= 0.14;
    }

    if (raised) {
      // Physically lift and enlarge the actual 3D stack actor in place,
      // nudging slightly inward toward the table center when covered or near the
      // right viewport edge so the entire card face is crisply readable.
      const isCovered = i < visibleEnd - 1;
      const hoverScale = Math.min(
        1.48,
        Math.max(1.22, Math.min((vw * 0.28) / Math.max(1, state.cardWidthPx), (vh * 0.44) / Math.max(1, state.cardHeightPx))),
      );
      stageWidth = state.cardWidthPx * hoverScale;
      stageHeight = state.cardHeightPx * hoverScale;
      const inwardShift = isCovered ? stageWidth * 0.34 : stageWidth * 0.12;
      stageCenterX = Math.max(
        stageWidth / 2 + 12,
        Math.min(vw - stageWidth / 2 - 12, restCenterX - inwardShift),
      );
      stageCenterY = Math.max(
        stageHeight / 2 + 12,
        Math.min(vh - stageHeight / 2 - 12, restCenterY),
      );
      depthZOffset = PHYSICAL_STACK_HOVER_Z_OFFSET;
      hoverYawRad = -0.075;
      hoverPitchRad = 0.03;
    }

    const pose: PhysicalStackSlotPose = {
      index: i,
      stackHandle: item.stackHandle,
      stageCenterX,
      stageCenterY,
      stageWidth,
      stageHeight,
      depthZOffset,
      hoverYawRad,
      hoverPitchRad,
      depthOrder: reserved ? count + 10 : raised ? count + 5 : i + 1,
      raised,
      reserved,
      visible,
    };
    slots.push(pose);
    slotsByHandle.set(item.stackHandle, pose);
  }

  return {
    visibleStart,
    visibleEnd,
    maxScroll,
    scrollOffset,
    slots,
    slotsByHandle,
  };
}

/**
 * Pure helper verifying that a Casting pose and a Stack pose are physically
 * distinct Foreground destinations (never overlapping on empty stack).
 */
export function areCastingAndStackDistinct(
  cast: { x: number; y: number },
  stack: { x: number; y: number },
  minSeparationPx = 28,
): boolean {
  return Math.hypot(cast.x - stack.x, cast.y - stack.y) >= minSeparationPx;
}

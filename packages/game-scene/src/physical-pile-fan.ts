import { SLEEVE_HEIGHT, SLEEVE_WIDTH } from "spellwake-renderer-benchmark/card-geometry";
import { foldedFan } from "./folded-fan";
import type { TablePrint } from "@spellwake/booster-pack/table-foil";
import type { LiveCardFallback, LiveSceneCard } from "./live-match-scene";

export type LivePhysicalPileKind =
  | "graveyard"
  | "exile"
  | "library"
  | "group"
  | "reveal"
  | "planar"
  | "scheme";

export type LivePhysicalPileCard = {
  /** Unique card key (object handle for visible cards, anonymous slot key for concealed cards). */
  key: string;
  /** 0-based display order (0 = top of pile). */
  index: number;
  /** True when the viewer is not authorized to see this card's identity. */
  faceDown: boolean;
  /** True for landscape planar cards rotated 90 degrees in Foreground space. */
  landscape?: boolean | undefined;
  /** Card front artwork URL (strictly omitted when faceDown is true). */
  faceUrl?: string | undefined;
  /** Reverse face URL for double-faced cards when face-up. */
  backFaceUrl?: string | undefined;
  /** Text fallback when faceUrl is absent (strictly omitted when faceDown is true). */
  fallback?: LiveCardFallback | undefined;
  /** Printing finish/treatment metadata (strictly omitted when faceDown is true). */
  print?: TablePrint | undefined;
  /** True when the card can currently be played or activated from this pile. */
  playable?: boolean | undefined;
  /** Equipped deck sleeve & wear surface for the card's owner. */
  deck?: LiveSceneCard["deck"] | undefined;
};

export type LivePhysicalPileState = {
  /** Stable identifier for the active pile (`${seatId}:${kind}`). */
  pileKey: string;
  kind: LivePhysicalPileKind;
  seatId: string;
  /** Scene card/marker key of the tabletop pile this fan emerges from (`${seatId}:${kind}`). */
  originKey: string;
  cards: readonly LivePhysicalPileCard[];
  /** Continuous scroll offset in `[0, Math.max(0, cards.length - 7)]`. */
  scrollPosition: number;
  /** Currently hovered index in `cards`, if any. */
  hoveredIndex: number | null;
  /** Key of the pile card currently lifted into Foreground inspection (slot stays reserved). */
  inspectedKey: string | null;
};

/** Readable cards spread cleanly across the center window. */
export const PHYSICAL_PILE_VISIBLE_SLOTS = 7;

/** Maximum cards materialized on each side of the active focus window. */
export const PHYSICAL_PILE_WINDOW_HALF = 9;

const CARD_ASPECT = SLEEVE_HEIGHT / SLEEVE_WIDTH;

function clamp(value: number, low: number, high: number): number {
  return Math.max(low, Math.min(high, value));
}

/**
 * Enforce strict viewer privacy for concealed pile entries: a face-down card
 * never carries artwork, printing metadata, fallback text, or playable state.
 */
export function sanitizePhysicalPileCard(
  card: LivePhysicalPileCard,
): LivePhysicalPileCard {
  if (!card.faceDown) return card;
  return {
    key: card.key,
    index: card.index,
    faceDown: true,
    deck: card.deck,
  };
}

export function maxPhysicalPileScroll(count: number): number {
  return Math.max(0, count - PHYSICAL_PILE_VISIBLE_SLOTS);
}

export function clampPhysicalPileScroll(
  scrollPosition: number,
  count: number,
): number {
  if (!Number.isFinite(scrollPosition) || count <= 0) return 0;
  return clamp(scrollPosition, 0, maxPhysicalPileScroll(count));
}

export function physicalPileCenter(count: number, scrollPosition: number): number {
  if (count <= 0) return 0;
  if (count <= PHYSICAL_PILE_VISIBLE_SLOTS) {
    return (count - 1) / 2;
  }
  return 3 + clampPhysicalPileScroll(scrollPosition, count);
}

/**
 * Select only the nearby visible/folded indices around the current focus so
 * 40–100+ card libraries stay bounded to <= 19 active 3D card actors (plus any
 * inspected card if scrolled away).
 */
export function computePhysicalPileWindow(
  count: number,
  scrollPosition: number,
  inspectedIndex: number | null = null,
): number[] {
  if (count <= 0) return [];
  const center = physicalPileCenter(count, scrollPosition);
  const anchor = Math.round(center);
  const minIdx = Math.max(0, anchor - PHYSICAL_PILE_WINDOW_HALF);
  const maxIdx = Math.min(count - 1, anchor + PHYSICAL_PILE_WINDOW_HALF);
  const indices: number[] = [];
  for (let i = minIdx; i <= maxIdx; i += 1) {
    indices.push(i);
  }
  if (
    inspectedIndex !== null &&
    Number.isInteger(inspectedIndex) &&
    inspectedIndex >= 0 &&
    inspectedIndex < count &&
    (inspectedIndex < minIdx || inspectedIndex > maxIdx)
  ) {
    indices.push(inspectedIndex);
    indices.sort((a, b) => a - b);
  }
  return indices;
}

export type PhysicalPileSlotPose = {
  index: number;
  /** Center X in stage CSS pixels. */
  stageCenterX: number;
  /** Center Y in stage CSS pixels. */
  stageCenterY: number;
  /** Visual width in stage CSS pixels (including scaleMultiplier). */
  stageWidth: number;
  /** Visual height in stage CSS pixels (including scaleMultiplier). */
  stageHeight: number;
  /** Clockwise screen-space tilt angle in radians. */
  angleRad: number;
  /** Subtle 3D Y-axis wing curvature in radians for physical deck feel. */
  wingYawRad: number;
  /** Monotonic layering rank (higher renders in front). */
  depthOrder: number;
  /** Foreground-space Z offset in world units so adjacent cards never Z-fight. */
  depthZOffset: number;
  scaleMultiplier: number;
  folded: boolean;
  raised: boolean;
  /** True while this card is lifted into Foreground inspection (keeps its slot open). */
  reserved: boolean;
};

export type PhysicalPileLayout = {
  count: number;
  scrollPosition: number;
  maxScroll: number;
  center: number;
  cardWidthPx: number;
  cardHeightPx: number;
  stridePx: number;
  stageCenterY: number;
  visibleIndices: readonly number[];
  slots: readonly PhysicalPileSlotPose[];
  slotsByIndex: ReadonlyMap<number, PhysicalPileSlotPose>;
};

export function computePhysicalPileLayout(options: {
  count: number;
  scrollPosition: number;
  viewportWidth: number;
  viewportHeight: number;
  kind: LivePhysicalPileKind;
  hoveredIndex?: number | null | undefined;
  inspectedIndex?: number | null | undefined;
}): PhysicalPileLayout {
  const count = Math.max(0, Math.floor(options.count));
  const width = Math.max(320, options.viewportWidth);
  const height = Math.max(240, options.viewportHeight);
  const maxScroll = maxPhysicalPileScroll(count);
  const scrollPosition = clampPhysicalPileScroll(options.scrollPosition, count);
  const center = physicalPileCenter(count, scrollPosition);
  const long = maxScroll > 0;
  const inspectedIndex =
    options.inspectedIndex !== null &&
    options.inspectedIndex !== undefined &&
    options.inspectedIndex >= 0 &&
    options.inspectedIndex < count
      ? options.inspectedIndex
      : null;
  const hoveredIndex =
    inspectedIndex === null &&
    options.hoveredIndex !== null &&
    options.hoveredIndex !== undefined &&
    options.hoveredIndex >= 0 &&
    options.hoveredIndex < count
      ? options.hoveredIndex
      : null;

  const cardWidthPx = long
    ? Math.min(285, height * 0.27, width * 0.31)
    : count <= 1
      ? Math.min(300, height * 0.34, width * 0.42)
      : Math.min(
          310,
          height * 0.33,
          (width * 0.9) / (1.35 + 0.6 * (count - 1)),
        );
  const cardHeightPx = cardWidthPx * CARD_ASPECT;
  const stridePx = long
    ? Math.min(cardWidthPx * 0.45, Math.max(28, (width * 0.91 - 1.42 * cardWidthPx) / 8.2))
    : cardWidthPx * 0.57;

  // Library leaves clean bottom breathing room for the tactile scrub slider;
  // other physical fans center directly with zero surrounding chrome.
  const stageCenterY = options.kind === "library" ? height * 0.45 : height * 0.5;
  const stageCenterX = width * 0.5;

  const poses = foldedFan(count, center);
  const visibleIndices = computePhysicalPileWindow(count, scrollPosition, inspectedIndex);
  const slots: PhysicalPileSlotPose[] = [];
  const slotsByIndex = new Map<number, PhysicalPileSlotPose>();
  const maxDepth = Math.max(1, count);
  let minVisibleDepth = Infinity;
  let maxVisibleDepth = -Infinity;
  for (const index of visibleIndices) {
    const pose = poses[index];
    if (!pose) continue;
    if (pose.depth < minVisibleDepth) minVisibleDepth = pose.depth;
    if (pose.depth > maxVisibleDepth) maxVisibleDepth = pose.depth;
  }
  const visibleDepthSpan = Math.max(1, maxVisibleDepth - minVisibleDepth);

  for (const index of visibleIndices) {
    const pose = poses[index];
    if (!pose) continue;
    const reserved = inspectedIndex === index;
    const raised = !reserved && hoveredIndex === index;
    const baseAngle =
      -pose.angle * (count > 7 ? 0.72 : Math.min(0.74, 0.27 * Math.max(0, count - 1)));
    const offset = index - center;
    const side = Math.sign(offset);
    const excess = Math.max(0, Math.abs(offset) - 3);
    const fold = 1 - Math.exp(-excess / 4);
    const wingYawRad = raised ? 0 : -side * fold * 0.28;
    const scaleMultiplier = raised ? 1.09 : pose.folded ? 0.925 : 0.985;
    const baseYOffset = -pose.y * Math.min(stridePx, cardWidthPx * 0.36);
    const liftY = raised ? -0.105 * cardWidthPx : baseYOffset;
    const x = stageCenterX + pose.x * stridePx;
    const y = stageCenterY + liftY;
    const depthOrder = raised ? maxDepth + 2 : pose.depth;
    // Normalize Z strictly within the visible window into [-0.10, +0.075] so
    // Z depth never drifts or clips on 60–250+ card decks, while hovered cards
    // pop cleanly to +0.16 and inspected cards float cleanly at +0.30.
    const normalizedDepth =
      maxVisibleDepth > minVisibleDepth
        ? (pose.depth - minVisibleDepth) / visibleDepthSpan
        : 0.5;
    const depthZOffset = raised
      ? 0.16
      : (normalizedDepth - 0.5) * 0.15 - (pose.folded ? 0.025 : 0);

    const slot: PhysicalPileSlotPose = {
      index,
      stageCenterX: x,
      stageCenterY: y,
      stageWidth: cardWidthPx * scaleMultiplier,
      stageHeight: cardHeightPx * scaleMultiplier,
      angleRad: raised ? 0 : baseAngle,
      wingYawRad,
      depthOrder,
      depthZOffset,
      scaleMultiplier,
      folded: pose.folded,
      raised,
      reserved,
    };
    slots.push(slot);
    slotsByIndex.set(index, slot);
  }

  return {
    count,
    scrollPosition,
    maxScroll,
    center,
    cardWidthPx,
    cardHeightPx,
    stridePx,
    stageCenterY,
    visibleIndices,
    slots,
    slotsByIndex,
  };
}

/**
 * Stagger delay (seconds) as cards emerge from the physical board pile.
 * The visible top card (index 0) lifts immediately (0s) while remaining cards
 * fan out smoothly right behind it.
 */
export function computePileEmergeStaggerSec(
  index: number,
  leadIndex = 0,
): number {
  const distance = Math.abs(index - leadIndex);
  if (distance <= 0) return 0;
  return Math.min(0.088, distance * 0.014);
}

/**
 * Front-to-back hit test matching the exact rotated visual card bounds of the
 * physical 3D fan. Reserved (currently inspected) slots are skipped.
 */
export function exposedPhysicalPileIndex(
  layout: PhysicalPileLayout,
  stageX: number,
  stageY: number,
): number | null {
  const ordered = [...layout.slots].sort((a, b) => b.depthOrder - a.depthOrder);
  for (const slot of ordered) {
    if (slot.reserved) continue;
    const dx = stageX - slot.stageCenterX;
    const dy = stageY - slot.stageCenterY;
    const cos = Math.cos(-slot.angleRad);
    const sin = Math.sin(-slot.angleRad);
    const localX = dx * cos - dy * sin;
    const localY = dx * sin + dy * cos;
    if (
      Math.abs(localX) <= slot.stageWidth * 0.5 &&
      Math.abs(localY) <= slot.stageHeight * 0.5
    ) {
      return slot.index;
    }
  }
  return null;
}

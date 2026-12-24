import { SLEEVE_HEIGHT, SLEEVE_WIDTH } from "spellwake-renderer-benchmark/card-geometry";
import type { TablePrint } from "@spellwake/booster-pack/table-foil";
import type { LiveCardFallback, LiveSceneCard } from "./live-match-scene";

const CARD_ASPECT = SLEEVE_HEIGHT / SLEEVE_WIDTH;

export const PHYSICAL_OPENING_Z_BASE = 0.02;
export const PHYSICAL_OPENING_Z_STEP = 0.012;
export const PHYSICAL_OPENING_HOVER_Z = 0.16;
export const PHYSICAL_OPENING_DRAG_Z = 0.22;

export const PHYSICAL_DECISION_Z_BASE = 0.02;
export const PHYSICAL_DECISION_Z_STEP = 0.008;
export const PHYSICAL_DECISION_HOVER_Z = 0.16;
export const PHYSICAL_DECISION_DRAG_Z = 0.22;

export type LivePhysicalOpeningHandCard = {
  /** Card object handle (or `${viewerSeatId}:role` for Kingdoms role). */
  readonly key: string;
  /** Authoritative Phase 1 VisualCardId so Keep transfers the exact same 3D actor to hand. */
  readonly visualId?: string | undefined;
  readonly faceUrl?: string | undefined;
  readonly backFaceUrl?: string | undefined;
  readonly fallback?: LiveCardFallback | undefined;
  readonly print?: TablePrint | undefined;
  readonly deck?: LiveSceneCard["deck"] | undefined;
  readonly selectable?: boolean | undefined;
  readonly selected?: boolean | undefined;
  readonly orderIndex?: number | undefined;
};

export type LivePhysicalOpeningHandDrag = {
  readonly key: string;
  readonly stageX: number;
  readonly stageY: number;
  readonly gripOffsetX: number;
  readonly gripOffsetY: number;
};

export type LivePhysicalOpeningHandState = {
  readonly seatId: string;
  readonly mode: "opening" | "bottom" | "companion";
  readonly dealFromLibrary: boolean;
  readonly peeking: boolean;
  readonly cards: readonly LivePhysicalOpeningHandCard[];
  readonly hoveredKey: string | null;
  readonly draggedCard?: LivePhysicalOpeningHandDrag | null | undefined;
};

export type PhysicalOpeningSlotPose = {
  readonly key: string;
  readonly index: number;
  readonly stageCenterX: number;
  readonly stageCenterY: number;
  readonly stageWidth: number;
  readonly stageHeight: number;
  readonly angleRad: number;
  readonly depthOrder: number;
  readonly depthZOffset: number;
  readonly raised: boolean;
  readonly dragged: boolean;
  readonly dealDelaySec: number;
};

export type PhysicalOpeningHandLayout = {
  readonly slots: readonly PhysicalOpeningSlotPose[];
  readonly slotsByKey: ReadonlyMap<string, PhysicalOpeningSlotPose>;
  readonly cardWidthPx: number;
  readonly cardHeightPx: number;
  readonly portrait: boolean;
};

/**
 * Pure Foreground-space layout for the physical 3D opening hand, London
 * mulligan bottom selection, and companion reveal.
 *
 * Cards emerge straight from the 3D library pile on deal, stay live in
 * Foreground space during Keep/Mulligan/Bottom, and on Keep transition the
 * exact same 3D actors directly into Camera-space hand slots!
 */
export function computeOpeningHandLayout(options: {
  cards: readonly LivePhysicalOpeningHandCard[];
  viewportWidth: number;
  viewportHeight: number;
  mode: LivePhysicalOpeningHandState["mode"];
  hoveredKey?: string | null | undefined;
  draggedCard?: LivePhysicalOpeningHandDrag | null | undefined;
  inspectedKey?: string | null | undefined;
}): PhysicalOpeningHandLayout {
  const count = options.cards.length;
  const vw = Math.max(320, options.viewportWidth);
  const vh = Math.max(240, options.viewportHeight);
  const portrait = vw <= vh;
  const slots: PhysicalOpeningSlotPose[] = [];
  const slotsByKey = new Map<string, PhysicalOpeningSlotPose>();

  if (count === 0) {
    return {
      slots,
      slotsByKey,
      cardWidthPx: 0,
      cardHeightPx: 0,
      portrait,
    };
  }

  let cardWidthPx: number;
  if (options.mode === "companion") {
    cardWidthPx =
      count === 1
        ? Math.min(280, vh * 0.34, vw * 0.45)
        : Math.min(230, vh * 0.28, (vw * 0.84) / Math.max(1, count));
  } else if (portrait) {
    const perRow = Math.min(4, Math.max(1, count));
    cardWidthPx = Math.min(160, (vw * 0.9) / perRow - 8, vh * 0.21);
  } else {
    const span = 1 + 0.88 * Math.max(0, count - 1);
    cardWidthPx = Math.min(220, vh * 0.26, (vw * 0.86) / span);
  }
  const cardHeightPx = cardWidthPx * CARD_ASPECT;

  const dealDurationSec = 0.48;
  const staggerSec = dealDurationSec / Math.max(7, count);

  for (let i = 0; i < count; i += 1) {
    const card = options.cards[i]!;
    const dragged = options.draggedCard?.key === card.key;
    const inspected = options.inspectedKey === card.key;
    const raised = !dragged && !inspected && options.hoveredKey === card.key;

    let cx: number;
    let cy: number;
    let angleRad = 0;

    if (portrait && options.mode !== "companion" && count > 4) {
      const topRow = Math.ceil(count / 2);
      const inTop = i < topRow;
      const rowCount = inTop ? topRow : count - topRow;
      const col = inTop ? i : i - topRow;
      const gap = Math.min(12, vw * 0.02);
      const rowWidth = rowCount * cardWidthPx + Math.max(0, rowCount - 1) * gap;
      cx = vw * 0.5 - rowWidth * 0.5 + cardWidthPx * 0.5 + col * (cardWidthPx + gap);
      const rowOffset = (cardHeightPx + 14) * 0.52;
      cy = vh * 0.49 + (inTop ? -rowOffset : rowOffset);
    } else {
      const center = (count - 1) / 2;
      const offset = i - center;
      const stride =
        options.mode === "companion"
          ? cardWidthPx * 1.12
          : Math.min(cardWidthPx * 0.9, (vw * 0.84 - cardWidthPx) / Math.max(1, count - 1));
      cx = vw * 0.5 + offset * stride;
      const normalized = count > 1 ? offset / (count / 2) : 0;
      const sagPx =
        options.mode === "companion"
          ? 0
          : Math.min(24, cardHeightPx * 0.09) * normalized * normalized;
      cy = vh * 0.5 + sagPx;
      angleRad =
        options.mode === "companion"
          ? 0
          : (offset * (count > 5 ? 0.04 : 0.055));
    }

    let finalX = cx;
    let finalY = cy;
    let scaleMult = 1;
    let depthZOffset =
      PHYSICAL_OPENING_Z_BASE +
      (i / Math.max(1, count)) * Math.min(0.08, count * PHYSICAL_OPENING_Z_STEP);
    let depthOrder = i + 1;

    if (dragged && options.draggedCard) {
      finalX = options.draggedCard.stageX - options.draggedCard.gripOffsetX;
      finalY = options.draggedCard.stageY - options.draggedCard.gripOffsetY;
      angleRad = 0;
      scaleMult = 0.88;
      depthZOffset = PHYSICAL_OPENING_DRAG_Z;
      depthOrder = count + 8;
    } else if (raised) {
      finalY -= cardHeightPx * 0.07;
      angleRad = 0;
      scaleMult = 1.12;
      depthZOffset = PHYSICAL_OPENING_HOVER_Z;
      depthOrder = count + 4;
    }

    const slot: PhysicalOpeningSlotPose = {
      key: card.key,
      index: i,
      stageCenterX: finalX,
      stageCenterY: finalY,
      stageWidth: cardWidthPx * scaleMult,
      stageHeight: cardHeightPx * scaleMult,
      angleRad,
      depthOrder,
      depthZOffset,
      raised,
      dragged,
      dealDelaySec: Number((i * staggerSec).toFixed(4)),
    };
    slots.push(slot);
    slotsByKey.set(card.key, slot);
  }

  return {
    slots,
    slotsByKey,
    cardWidthPx,
    cardHeightPx,
    portrait,
  };
}

// ---------------------------------------------------------------------------
// Physical 3D Decision Tray (Scry, Surveil, Ordering, Search, Partition, etc.)

export type LivePhysicalDecisionCard = {
  /** Unique item handle/key within the decision tray. */
  readonly key: string;
  /** Optional Phase 1 VisualCardId when the card is already live in the match. */
  readonly visualId?: string | undefined;
  readonly faceUrl?: string | undefined;
  readonly backFaceUrl?: string | undefined;
  readonly fallback?: LiveCardFallback | undefined;
  readonly print?: TablePrint | undefined;
  readonly deck?: LiveSceneCard["deck"] | undefined;
  readonly faceDown?: boolean | undefined;
  readonly selected?: boolean | undefined;
  readonly disabled?: boolean | undefined;
  readonly orderIndex?: number | undefined;
  /** Optional CSS/3D highlight rim ("gold" when selected, "offered" when active target). */
  readonly rim?: "gold" | "teal" | "offered" | null | undefined;
};

export type LivePhysicalDecisionZone = {
  readonly id: string;
  readonly label: string;
  readonly cards: readonly LivePhysicalDecisionCard[];
  /** Scroll offset (in card units) when a zone has more cards than fit horizontally. */
  readonly scrollOffset?: number | undefined;
};

export type LivePhysicalDecisionDrag = {
  readonly key: string;
  readonly sourceZoneId: string;
  readonly stageX: number;
  readonly stageY: number;
  readonly gripOffsetX: number;
  readonly gripOffsetY: number;
  /** Predicted insertion index inside the active zone while dragging. */
  readonly previewZoneId?: string | null | undefined;
  readonly previewIndex?: number | null | undefined;
};

export type LivePhysicalDecisionTrayState = {
  readonly decisionId: string;
  readonly peeking: boolean;
  /** Optional board pile key (e.g. `${seatId}:library`) cards emerge from. */
  readonly originPileKey?: string | undefined;
  readonly zones: readonly LivePhysicalDecisionZone[];
  readonly hoveredKey: string | null;
  readonly draggedCard?: LivePhysicalDecisionDrag | null | undefined;
};

export type PhysicalDecisionSlotPose = {
  readonly key: string;
  readonly zoneId: string;
  readonly index: number;
  readonly stageCenterX: number;
  readonly stageCenterY: number;
  readonly stageWidth: number;
  readonly stageHeight: number;
  readonly angleRad: number;
  readonly depthOrder: number;
  readonly depthZOffset: number;
  readonly visible: boolean;
  readonly raised: boolean;
  readonly dragged: boolean;
};

export type PhysicalDecisionZoneRect = {
  readonly zoneId: string;
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  readonly maxScroll: number;
  readonly visibleCapacity: number;
};

export type PhysicalDecisionTrayLayout = {
  readonly zones: readonly PhysicalDecisionZoneRect[];
  readonly zonesById: ReadonlyMap<string, PhysicalDecisionZoneRect>;
  readonly slots: readonly PhysicalDecisionSlotPose[];
  readonly slotsByKey: ReadonlyMap<string, PhysicalDecisionSlotPose>;
  readonly cardWidthPx: number;
  readonly cardHeightPx: number;
};

/**
 * Compute exact stage-space positions for 1-zone or 2+-zone physical 3D
 * decision trays (Scry Top/Bottom, Surveil Top/Graveyard, Ordering, Library
 * Search, Partition, KeepTapped, Prompt Objects, DraftCards).
 *
 * Leaves clean top space for the heading & bottom space for Undo/Confirm/Cancel
 * controls while rendering every card as a real 3D actor in Foreground space.
 */
export function computeDecisionTrayLayout(options: {
  zones: readonly LivePhysicalDecisionZone[];
  viewportWidth: number;
  viewportHeight: number;
  hoveredKey?: string | null | undefined;
  draggedCard?: LivePhysicalDecisionDrag | null | undefined;
  inspectedKey?: string | null | undefined;
}): PhysicalDecisionTrayLayout {
  const vw = Math.max(320, options.viewportWidth);
  const vh = Math.max(240, options.viewportHeight);
  const zoneCount = Math.max(1, options.zones.length);
  const sideBySide = zoneCount === 2 && vw >= 760;

  const topMargin = Math.max(82, vh * 0.14);
  const bottomMargin = Math.max(96, vh * 0.16);
  const availH = Math.max(160, vh - topMargin - bottomMargin);
  const availW = Math.max(280, vw * 0.92);
  const zoneGap = sideBySide ? 24 : 16;

  const zoneW = sideBySide
    ? (availW - zoneGap * (zoneCount - 1)) / zoneCount
    : availW;
  const zoneH = sideBySide
    ? availH
    : (availH - zoneGap * (zoneCount - 1)) / zoneCount;

  const maxCardsInAnyZone = Math.max(
    1,
    ...options.zones.map((z) => z.cards.length),
  );
  const maxCardWFromHeight = Math.max(76, (zoneH - 46) / CARD_ASPECT);
  const maxCardWFromWidth = Math.max(
    76,
    (zoneW - 24) / Math.min(maxCardsInAnyZone, sideBySide ? 4 : 6),
  );
  const cardWidthPx = Math.min(184, maxCardWFromHeight, maxCardWFromWidth);
  const cardHeightPx = cardWidthPx * CARD_ASPECT;
  const cardGap = Math.max(8, Math.min(16, cardWidthPx * 0.09));

  const zones: PhysicalDecisionZoneRect[] = [];
  const zonesById = new Map<string, PhysicalDecisionZoneRect>();
  const slots: PhysicalDecisionSlotPose[] = [];
  const slotsByKey = new Map<string, PhysicalDecisionSlotPose>();

  let orderCounter = 1;

  const isSubjectOnly =
    options.zones.length === 1 && options.zones[0]?.id === "subject" && vw >= 760;

  for (let zi = 0; zi < options.zones.length; zi += 1) {
    const zone = options.zones[zi]!;
    const left = isSubjectOnly
      ? vw * 0.08
      : sideBySide
        ? (vw - availW) * 0.5 + zi * (zoneW + zoneGap)
        : (vw - zoneW) * 0.5;
    const effectiveZoneW = isSubjectOnly ? Math.min(340, vw * 0.34) : zoneW;
    const top = sideBySide
      ? topMargin
      : topMargin + zi * (zoneH + zoneGap);

    const innerW = Math.max(cardWidthPx, effectiveZoneW - 24);
    const visibleCapacity = Math.max(
      1,
      Math.floor((innerW + cardGap) / (cardWidthPx + cardGap)),
    );
    const count = zone.cards.length;
    const maxScroll = Math.max(0, count - visibleCapacity);
    const scroll = Math.max(0, Math.min(maxScroll, zone.scrollOffset ?? 0));

    const rect: PhysicalDecisionZoneRect = {
      zoneId: zone.id,
      left,
      top,
      width: effectiveZoneW,
      height: zoneH,
      maxScroll,
      visibleCapacity,
    };
    zones.push(rect);
    zonesById.set(zone.id, rect);

    const visibleCount = Math.min(count, visibleCapacity);
    const rowSpan =
      visibleCount * cardWidthPx + Math.max(0, visibleCount - 1) * cardGap;
    const rowStartX = left + (effectiveZoneW - rowSpan) * 0.5 + cardWidthPx * 0.5;
    const rowCenterY = top + 34 + (zoneH - 34) * 0.5;

    // Preview visual reordering when dragging within the same zone.
    const drag = options.draggedCard;
    const dragInThisZone =
      drag && drag.sourceZoneId === zone.id && drag.previewZoneId === zone.id;
    const dragSourceIndex = dragInThisZone
      ? zone.cards.findIndex((c) => c.key === drag.key)
      : -1;
    const dragTargetIndex =
      dragInThisZone &&
      drag.previewIndex !== null &&
      drag.previewIndex !== undefined
        ? Math.max(0, Math.min(count - 1, drag.previewIndex))
        : dragSourceIndex;

    for (let ci = 0; ci < count; ci += 1) {
      const card = zone.cards[ci]!;
      const dragged = drag?.key === card.key;
      const inspected = options.inspectedKey === card.key;
      const raised = !dragged && !inspected && options.hoveredKey === card.key;

      let displayIndex = ci;
      if (
        dragInThisZone &&
        dragSourceIndex >= 0 &&
        dragTargetIndex !== dragSourceIndex &&
        !dragged
      ) {
        if (dragSourceIndex < dragTargetIndex) {
          if (ci > dragSourceIndex && ci <= dragTargetIndex) displayIndex = ci - 1;
        } else if (ci >= dragTargetIndex && ci < dragSourceIndex) {
          displayIndex = ci + 1;
        }
      }

      const rel = displayIndex - scroll;
      const visible = dragged || (rel >= -0.35 && rel <= visibleCapacity - 0.65);

      let cx = rowStartX + rel * (cardWidthPx + cardGap);
      let cy = rowCenterY;
      let scaleMult = 1;
      let depthZOffset =
        PHYSICAL_DECISION_Z_BASE +
        ((ci % Math.max(1, visibleCapacity)) / Math.max(1, visibleCapacity)) *
          Math.min(0.06, visibleCapacity * PHYSICAL_DECISION_Z_STEP);
      let depthOrder = orderCounter++;

      if (dragged && drag) {
        cx = drag.stageX - drag.gripOffsetX;
        cy = drag.stageY - drag.gripOffsetY;
        scaleMult = 1.06;
        depthZOffset = PHYSICAL_DECISION_DRAG_Z;
        depthOrder = 1000;
      } else if (raised) {
        cy -= Math.min(18, cardHeightPx * 0.08);
        scaleMult = 1.09;
        depthZOffset = PHYSICAL_DECISION_HOVER_Z;
        depthOrder = 500 + ci;
      }

      const slot: PhysicalDecisionSlotPose = {
        key: card.key,
        zoneId: zone.id,
        index: ci,
        stageCenterX: cx,
        stageCenterY: cy,
        stageWidth: cardWidthPx * scaleMult,
        stageHeight: cardHeightPx * scaleMult,
        angleRad: 0,
        depthOrder,
        depthZOffset,
        visible,
        raised,
        dragged,
      };
      slots.push(slot);
      slotsByKey.set(card.key, slot);
    }
  }

  return {
    zones,
    zonesById,
    slots,
    slotsByKey,
    cardWidthPx,
    cardHeightPx,
  };
}

/**
 * Determine which decision zone and insertion index a pointer coordinate
 * targets while dragging an actual 3D physical decision card.
 */
export function resolveDecisionDropTarget(
  layout: PhysicalDecisionTrayLayout,
  stageX: number,
  stageY: number,
  draggedKey: string,
): { zoneId: string; index: number } | null {
  for (const zone of layout.zones) {
    if (
      stageX >= zone.left &&
      stageX <= zone.left + zone.width &&
      stageY >= zone.top &&
      stageY <= zone.top + zone.height
    ) {
      const zoneSlots = layout.slots
        .filter((s) => s.zoneId === zone.zoneId && s.visible && s.key !== draggedKey)
        .sort((a, b) => a.index - b.index);
      let insertAt = zoneSlots.length;
      for (let i = 0; i < zoneSlots.length; i += 1) {
        if (stageX < zoneSlots[i]!.stageCenterX) {
          insertAt = i;
          break;
        }
      }
      return { zoneId: zone.zoneId, index: insertAt };
    }
  }
  return null;
}

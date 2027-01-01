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

export type LivePhysicalDecisionTrayBounds = {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
};

export type LivePhysicalDecisionTrayState = {
  readonly decisionId: string;
  readonly peeking: boolean;
  /** Optional board pile key (e.g. `${seatId}:library`) cards emerge from. */
  readonly originPileKey?: string | undefined;
  readonly zones: readonly LivePhysicalDecisionZone[];
  readonly hoveredKey: string | null;
  readonly focusedKey?: string | null | undefined;
  readonly selectedZoneId?: string | null | undefined;
  readonly draggedCard?: LivePhysicalDecisionDrag | null | undefined;
  /** Measured `.comparison` bounding box in stage CSS pixels, preventing header/footer overlaps. */
  readonly bounds?: LivePhysicalDecisionTrayBounds | null | undefined;
};

/** Compare committed slots only. Drag previews, scrolling and search filters are silent. */
export function decisionTrayMotion(
  previous: LivePhysicalDecisionTrayState | null,
  next: LivePhysicalDecisionTrayState,
): "pile-expand" | "reorder" | null {
  if (next.peeking || !next.zones.some(z => z.cards.length)) return null;
  if (!previous || previous.decisionId !== next.decisionId) return "pile-expand";
  if (previous.zones === next.zones || previous.peeking || next.draggedCard) return null;
  const slots = new Map<string, { zone: string; index: number }>();
  for (const zone of previous.zones) {
    zone.cards.forEach((card, index) => slots.set(card.key, { zone: zone.id, index }));
  }
  let moved = false;
  for (const zone of next.zones) {
    for (const [index, card] of zone.cards.entries()) {
      const slot = slots.get(card.key);
      if (!slot) return null;
      slots.delete(card.key);
      if (slot.zone !== zone.id || slot.index !== index) moved = true;
    }
  }
  return moved && slots.size === 0 ? "reorder" : null;
}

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
  bounds?: LivePhysicalDecisionTrayBounds | null | undefined;
}): PhysicalDecisionTrayLayout {
  const vw = Math.max(320, options.viewportWidth);
  const vh = Math.max(240, options.viewportHeight);
  const zoneCount = Math.max(1, options.zones.length);
  const isSubjectOnly =
    options.zones.length === 1 && options.zones[0]?.id === "subject";
  const gridCols =
    zoneCount === 1
      ? 1
      : zoneCount === 2
        ? vw >= 760
          ? 2
          : 1
        : zoneCount === 3
          ? vw >= 900
            ? 3
            : 1
          : vw >= 1100
            ? Math.min(4, Math.ceil(Math.sqrt(zoneCount)))
            : vw >= 700
              ? 2
              : 1;
  const gridRows = Math.ceil(zoneCount / gridCols);
  const sideBySide = gridCols > 1 && gridRows === 1;

  const bounds = options.bounds;
  const hasSubjectBounds = Boolean(
    isSubjectOnly && bounds && bounds.width >= 60 && bounds.height >= 80,
  );
  const hasBounds =
    hasSubjectBounds ||
    Boolean(bounds && bounds.width >= 200 && bounds.height >= 120);
  const topMargin = hasSubjectBounds
    ? Math.max(0, bounds!.top)
    : hasBounds
      ? Math.max(76, bounds!.top)
      : Math.max(132, vh * 0.21);
  const bottomMargin = hasSubjectBounds
    ? Math.max(0, vh - (bounds!.top + bounds!.height))
    : hasBounds
      ? Math.max(72, vh - (bounds!.top + bounds!.height))
      : Math.max(108, vh * 0.17);
  const availH = hasSubjectBounds
    ? Math.max(80, bounds!.height)
    : Math.max(140, vh - topMargin - bottomMargin);
  const availW = hasSubjectBounds
    ? Math.max(60, bounds!.width)
    : hasBounds
      ? Math.max(280, Math.min(vw * 0.94, bounds!.width))
      : Math.max(280, vw * 0.92);
  const availLeft = hasSubjectBounds
    ? bounds!.left
    : hasBounds
      ? Math.max(vw * 0.03, bounds!.left + (bounds!.width - availW) * 0.5)
      : (vw - availW) * 0.5;
  const zoneGapX = gridCols >= 3 ? 16 : gridCols === 2 ? 22 : 14;
  const zoneGapY = gridRows >= 3 ? 10 : 14;

  const zoneW = (availW - zoneGapX * (gridCols - 1)) / gridCols;
  const maxZoneH = (availH - zoneGapY * (gridRows - 1)) / gridRows;

  const maxCardsInAnyZone = Math.max(
    1,
    ...options.zones.map((z) => z.cards.length),
  );
  const headerReserve = hasSubjectBounds ? 0 : maxZoneH >= 240 ? 48 : maxZoneH >= 150 ? 34 : 24;
  const footerReserve = hasSubjectBounds ? 0 : maxZoneH >= 240 ? 28 : maxZoneH >= 150 ? 16 : 8;
  const targetCols = Math.min(
    maxCardsInAnyZone,
    gridCols >= 3 ? 3 : gridCols === 2 ? 4 : 6,
  );
  const estGap = 14;
  const maxCardWFromHeight = Math.max(
    hasSubjectBounds ? 56 : 52,
    (maxZoneH - headerReserve - footerReserve) / CARD_ASPECT,
  );
  const maxCardWFromWidth = hasSubjectBounds
    ? Math.max(56, availW)
    : Math.max(
        52,
        (zoneW - 28 - Math.max(0, targetCols - 1) * estGap) / targetCols,
      );
  let cardWidthPx = hasSubjectBounds
    ? Math.min(260, maxCardWFromHeight, maxCardWFromWidth)
    : Math.min(184, maxCardWFromHeight, maxCardWFromWidth);
  const cardGap = Math.max(8, Math.min(16, cardWidthPx * 0.09));
  const innerZoneW = Math.max(52, zoneW - (hasSubjectBounds ? 0 : 24));
  if (
    !hasSubjectBounds &&
    targetCols > 1 &&
    targetCols * cardWidthPx + (targetCols - 1) * cardGap > innerZoneW
  ) {
    cardWidthPx = Math.max(
      52,
      (innerZoneW - (targetCols - 1) * cardGap) / targetCols,
    );
  }
  const cardHeightPx = cardWidthPx * CARD_ASPECT;
  // Hug the single card row snugly instead of stretching empty glass panels
  // across the full viewport height on single-row and side-by-side layouts.
  const tightZoneH = hasSubjectBounds
    ? Math.round(availH)
    : Math.round(cardHeightPx + headerReserve + footerReserve + (gridRows > 1 ? 20 : 40));
  const zoneH = hasSubjectBounds
    ? availH
    : Math.min(maxZoneH, Math.max(Math.min(maxZoneH, 176), tightZoneH));
  const totalStackH = zoneH * gridRows + zoneGapY * (gridRows - 1);
  const stackTop = hasSubjectBounds
    ? topMargin
    : topMargin + Math.max(0, (availH - totalStackH) * (sideBySide ? 0.34 : 0.28));

  const zones: PhysicalDecisionZoneRect[] = [];
  const zonesById = new Map<string, PhysicalDecisionZoneRect>();
  const slots: PhysicalDecisionSlotPose[] = [];
  const slotsByKey = new Map<string, PhysicalDecisionSlotPose>();

  let orderCounter = 1;

  const isSubjectFallback = isSubjectOnly && !hasSubjectBounds && vw >= 760;

  for (let zi = 0; zi < options.zones.length; zi += 1) {
    const zone = options.zones[zi]!;
    const col = zi % gridCols;
    const row = Math.floor(zi / gridCols);
    const left = isSubjectFallback
      ? vw * 0.08
      : availLeft + col * (zoneW + zoneGapX);
    const effectiveZoneW = isSubjectFallback ? Math.min(340, vw * 0.34) : zoneW;
    const top = stackTop + row * (zoneH + zoneGapY);

    const baseInnerW = Math.max(cardWidthPx, effectiveZoneW - 24);
    const baseCapacity = Math.max(
      1,
      Math.floor((baseInnerW + cardGap + 0.5) / (cardWidthPx + cardGap)),
    );
    const count = zone.cards.length;
    // Reserve clean left/right gutters for scroll chevrons when the zone overflows
    // so buttons sit beside the cards rather than covering card art.
    const needsScroll = count > baseCapacity;
    const scrollInnerW = needsScroll
      ? Math.max(cardWidthPx, effectiveZoneW - 104)
      : baseInnerW;
    const visibleCapacity = Math.max(
      1,
      Math.floor((scrollInnerW + cardGap + 0.5) / (cardWidthPx + cardGap)),
    );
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
    const rowCenterY =
      top + headerReserve + Math.max(0, zoneH - headerReserve - footerReserve) * 0.5;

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

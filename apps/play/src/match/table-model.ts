import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";

/**
 * The match table: what sits on each seat's board, and where every card is
 * drawn for a camera view. Pure, so the layout can be tested without a
 * renderer. The approved views are the viewer's own board, another seat's
 * board, and the whole table from above (NP-01 to NP-03).
 */

export type TableView = { kind: "seat"; seatId: string } | { kind: "overview" };

/** One seat's public table: permanents by row, piles and hand. */
export interface SeatBoard {
  seatId: string;
  /** Creatures, and anything that is not a land. Auras and equipment follow their host. */
  front: PlayerObject[];
  lands: PlayerObject[];
  /** Noncreature, nonland permanents: artifacts, enchantments, planeswalkers. */
  others: PlayerObject[];
  command: PlayerObject[];
  graveyard: PlayerObject[];
  exile: PlayerObject[];
  libraryCount: number;
  /** Cards the viewer may see in this hand; the rest are counted. */
  hand: PlayerObject[];
  handCount: number;
}

const count = (text: string): number => {
  const value = Number(text);
  return Number.isSafeInteger(value) && value >= 0 ? value : 0;
};
const types = (object: PlayerObject): readonly string[] =>
  object.publicProperties?.cardTypes ?? [];

/** Everything public about one seat's side of the table. */
export function seatBoard(snapshot: PlayerSnapshot, seatId: string): SeatBoard {
  const byHandle = new Map(
    snapshot.visibleObjects.map((object) => [object.handle, object]),
  );
  const objectsOf = (zoneType: string, owner: string | null) => {
    const zone = snapshot.zones.find(
      (entry) => entry.zoneType === zoneType && entry.ownerSeatId === owner,
    );
    return zone && zone.visibility !== "hidden"
      ? zone.objects.flatMap((handle) => {
          const object = byHandle.get(handle);
          return object ? [object] : [];
        })
      : [];
  };
  const permanents = objectsOf("battlefield", null).filter(
    (object) => (object.controllerSeatId ?? object.ownerSeatId) === seatId,
  );
  const lands = permanents.filter((object) => types(object).includes("land"));
  const front = permanents.filter(
    (object) =>
      types(object).includes("creature") && !types(object).includes("land"),
  );
  const others = permanents.filter(
    (object) => !lands.includes(object) && !front.includes(object),
  );
  const seat = snapshot.players.find((player) => player.seatId === seatId);
  return {
    seatId,
    front,
    lands,
    others,
    command: objectsOf("command", null).filter(
      (object) => object.ownerSeatId === seatId,
    ),
    graveyard: objectsOf("graveyard", seatId),
    exile: objectsOf("exile", null).filter((object) => object.ownerSeatId === seatId),
    libraryCount: count(seat?.libraryCount ?? "0"),
    hand: objectsOf("hand", seatId),
    handCount: count(seat?.handCount ?? "0"),
  };
}

/** Where one thing is drawn, in stage pixels from the stage's top-left. */
export interface Placement {
  /** Stable across views, so a card travels instead of being redrawn. */
  key: string;
  kind: "card" | "back" | "library" | "graveyard" | "exile";
  seatId: string;
  object: PlayerObject | null;
  /** Centre of the card. */
  x: number;
  y: number;
  /** Card width; height follows the card's proportions. */
  width: number;
  /** Degrees. A tapped permanent lies on its side; a hand card leans in its fan. */
  rotate: number;
  zone: "battlefield" | "command" | "hand" | "pile";
  /** Cards in a pile, for its count. */
  count?: number;
  /** Later placements are drawn over earlier ones. */
  order: number;
}

export const CARD_RATIO = 1.4;
/** Standard MTG playmat physical aspect ratio: 24 in × 14 in. */
export const PLAYMAT_ASPECT = 24 / 14;

/** Centres for a row of slots, squeezed together when they outgrow the room. */
export function rowCentres(
  widths: readonly number[],
  centre: number,
  room: number,
  gap: number,
): number[] {
  if (widths.length === 0) return [];
  const natural =
    widths.reduce((sum, width) => sum + width, 0) + gap * (widths.length - 1);
  const last = widths.at(-1)!;
  // When squeezed, each card advances by a share of its width; the last is whole.
  const squeeze =
    natural <= room || widths.length === 1
      ? 1
      : Math.max(0.18, (room - last) / (natural - last));
  const advances = widths.map((width, index) =>
    index === widths.length - 1 ? width : (width + gap) * squeeze,
  );
  const total = advances.reduce((sum, advance) => sum + advance, 0);
  let cursor = centre - total / 2;
  return widths.map((width, index) => {
    const at = cursor + width / 2;
    cursor += advances[index]!;
    return at;
  });
}

/** Seats around the whole table, clockwise from the viewer at the lower left. */
export function overviewCells(
  seats: number,
): { column: number; row: "top" | "bottom" }[] {
  const layouts: Record<number, [number, "top" | "bottom"][]> = {
    1: [[1, "bottom"]],
    2: [
      [1, "bottom"],
      [1, "top"],
    ],
    3: [
      [1, "bottom"],
      [0, "top"],
      [2, "top"],
    ],
    4: [
      [0, "bottom"],
      [0, "top"],
      [2, "top"],
      [2, "bottom"],
    ],
    5: [
      [0, "bottom"],
      [0, "top"],
      [1, "top"],
      [2, "top"],
      [2, "bottom"],
    ],
    6: [
      [0, "bottom"],
      [0, "top"],
      [1, "top"],
      [2, "top"],
      [2, "bottom"],
      [1, "bottom"],
    ],
  };
  return (layouts[Math.min(6, Math.max(1, seats))] ?? []).map(
    ([column, row]) => ({ column, row }),
  );
}

interface BoardBox {
  /** Centre of the board, across. */
  centre: number;
  room: number;
  cardWidth: number;
  /** Centre line of the row nearest the board's owner, and of the row beyond it. */
  nearY: number;
  farY: number;
  /** Far corner Y for Graveyard + Library (tucked right into the lower-left / upper-right corner). */
  pileY: number;
  /** Mirror Library/Graveyard to the far-right corner (for opponents facing you across the table). */
  mirrorPiles?: boolean;
}

/** Playmat rectangle on the tabletop in stage CSS pixels, aligned 1:1 with cards. */
export interface TablePlaymatRect {
  seatId: string;
  /** Centre X in stage CSS pixels. */
  x: number;
  /** Centre Y in stage CSS pixels. */
  y: number;
  width: number;
  height: number;
  /** True for the viewer's own seat (uses equipped custom playmat when set). */
  isViewer: boolean;
  /** Visual seat index for distinct low-chroma Atelier mat palettes. */
  seatIndex: number;
}

/** One seat's permanents and piles inside its playmat box, MTG Arena corner layout. */
function placeBoard(
  board: SeatBoard,
  box: BoardBox,
  order: { next: number },
): Placement[] {
  const { cardWidth: width } = box;
  const slot = (object: PlayerObject) =>
    object.tapped ? width * CARD_RATIO : width;
  const gap = width * 0.14;
  const placed: Placement[] = [];
  const card = (
    object: PlayerObject,
    x: number,
    y: number,
    zone: "battlefield" | "command" = "battlefield",
  ): Placement => ({
    key: object.handle,
    kind: object.identity.kind === "concealed" ? "back" : "card",
    seatId: board.seatId,
    object,
    x,
    y,
    width,
    rotate: object.tapped ? 90 : 0,
    zone,
    order: order.next++,
  });

  const leftEdge = box.centre - box.room / 2;
  const rightEdge = box.centre + box.room / 2;
  const pileStep = width * 1.06;
  // Reserve the graveyard even when empty, so the library never slides when
  // the first card dies. Exile sits one row above it in each player's view.
  const direction = box.mirrorPiles ? -1 : 1;
  const outside = box.mirrorPiles ? rightEdge - width / 2 : leftEdge + width / 2;
  const pileReserve = 2 * pileStep + width * 0.26;
  for (const kind of ["graveyard", "library", "exile"] as const) {
    const pile = kind === "library" ? null : board[kind];
    const size = pile?.length ?? board.libraryCount;
    if (!size) continue;
    placed.push({
      key: `${board.seatId}:${kind}`,
      kind,
      seatId: board.seatId,
      object: pile?.at(-1) ?? null,
      x: outside + (kind === "library" ? direction * pileStep : 0),
      y: kind === "exile" ? box.pileY - direction * width * (CARD_RATIO + 0.12) : box.pileY,
      width,
      rotate: 0,
      zone: "pile",
      count: size,
      order: order.next++,
    });
  }

  // The command zone faces the library on the other side of the support row.
  // Fan partners toward the centre and reserve that space before laying out lands.
  const commandSpan = Math.min(1.65, Math.max(0, board.command.length - 1) * 1.08);
  const commandReserve = board.command.length ? width * (1.35 + commandSpan) : 0;
  board.command.forEach((object, index) => {
    const offset = width * (0.55 + (commandSpan * index) / Math.max(1, board.command.length - 1));
    const x = box.mirrorPiles ? leftEdge + offset : rightEdge - offset;
    placed.push(card(object, x, box.pileY, "command"));
  });

  const exileReserve = board.exile.length ? pileStep + gap : 0;
  rowCentres(board.front.map(slot), box.centre + direction * exileReserve / 2, box.room * 0.92 - exileReserve, gap).forEach(
    (x, index) => placed.push(card(board.front[index]!, x, box.farY)),
  );

  const mainLeft = leftEdge + (box.mirrorPiles ? commandReserve : pileReserve);
  const mainRight = rightEdge - (box.mirrorPiles ? pileReserve : commandReserve);
  const mainRoom = Math.max(width * 2, mainRight - mainLeft);
  const mainCentre = (mainLeft + mainRight) / 2;

  if (board.lands.length > 0 && board.others.length > 0) {
    // Lands on the main left-center span; artifacts/planeswalkers tucked on the outer right wing (MTG Arena style).
    const othersWidths = board.others.map(slot);
    const othersNeed = Math.min(
      mainRoom * 0.34,
      othersWidths.reduce((sum, w) => sum + w, 0) +
        gap * Math.max(0, othersWidths.length - 1),
    );
    const landsRoom = Math.max(width * 1.4, mainRoom - othersNeed - width * 0.45);
    const landsCentre = box.mirrorPiles
      ? mainRight - landsRoom / 2
      : mainLeft + landsRoom / 2;
    const othersCentre = box.mirrorPiles
      ? mainLeft + othersNeed / 2
      : mainRight - othersNeed / 2;
    rowCentres(board.lands.map(slot), landsCentre, landsRoom, gap).forEach(
      (x, index) => placed.push(card(board.lands[index]!, x, box.nearY)),
    );
    rowCentres(othersWidths, othersCentre, Math.max(width, othersNeed), gap).forEach(
      (x, index) => placed.push(card(board.others[index]!, x, box.nearY)),
    );
  } else {
    const combined = [...board.lands, ...board.others];
    rowCentres(combined.map(slot), mainCentre, mainRoom, gap).forEach(
      (x, index) => placed.push(card(combined[index]!, x, box.nearY)),
    );
  }

  return placed;
}

/** A hand as a clean fan along the lower edge, staying clear of the bottom-right dock. */
function placeHand(
  board: SeatBoard,
  stage: { width: number; height: number },
  cardWidth: number,
  order: { next: number },
): Placement[] {
  const known = board.hand;
  const hidden = Math.max(0, board.handCount - known.length);
  // A large concealed hand shows as a dozen backs at most.
  const backs = Math.min(hidden, 12);
  const total = known.length + backs;
  if (total === 0) return [];
  const width = cardWidth;
  // Keep hand proud & centered between the far bottom-left Library/Graveyard and bottom-right dock.
  const leftClearance = stage.width >= 960 ? 290 : 20;
  const rightClearance = stage.width >= 960 ? 310 : 20;
  const available = Math.max(
    width * 2.4,
    stage.width - leftClearance - rightClearance,
  );
  const room = Math.min(available * 0.94, width * 0.68 * (total + 0.5));
  const centreX =
    stage.width >= 960
      ? (leftClearance + (stage.width - rightClearance)) / 2
      : stage.width / 2;
  const centres = rowCentres(
    Array.from({ length: total }, () => width),
    centreX,
    room,
    -width * 0.26,
  );
  const lean = Math.min(4.0, 24 / Math.max(1, total));
  // Hand cards sit comfortably high along the bottom edge so names, costs, art, and text stay easy to read.
  const baseline = stage.height - handShownHeight(stage) + width * CARD_RATIO * 0.5;
  return centres.map((x, index) => {
    const offset = index - (total - 1) / 2;
    const object = known[index] ?? null;
    return {
      key: object ? object.handle : `${board.seatId}:hand:${index}`,
      kind: object && object.identity.kind === "known" ? "card" : "back",
      seatId: board.seatId,
      object,
      x,
      y: baseline + Math.abs(offset) ** 1.6 * width * 0.032,
      width,
      rotate: offset * lean,
      zone: "hand",
      order: order.next++,
    };
  });
}

/** Card sizes for a seat view: scaled strictly from a standard 24"×14" playmat. */
export function seatViewSizes(stage: { width: number; height: number }): {
  cardWidth: number;
  handWidth: number;
} {
  // Larger, bolder battlefield cards enabled by tighter table-edge playmats and lower land rows.
  const matHeight = Math.min(stage.height * 0.78, (stage.width * 0.94) / PLAYMAT_ASPECT);
  const cardWidth = Math.max(52, Math.min(126, matHeight / 5.7));
  const handWidth = Math.min(
    Math.max(92, Math.min(152, stage.width * 0.098)),
    Math.max(54, stage.height * 0.18),
  );
  return { cardWidth, handWidth };
}
/** The seat view's board leans away from the viewer by this angle, seen from this far. */
export const TILT_DEGREES = 16;
export const TILT_DISTANCE = 1500;
/** The gap flat things keep above a docked panel; `clearBottom` includes it. */
export const DOCK_MARGIN = 10;
/**
 * How far above the lower edge a line must be drawn on the flat board to
 * appear `shown` pixels above it once the board leans. The lean pulls a row
 * toward the lower edge by more the higher it sits.
 */
export function beforeTilt(shown: number): number {
  const angle = (TILT_DEGREES * Math.PI) / 180;
  return (
    (shown * TILT_DISTANCE) /
    (Math.cos(angle) * TILT_DISTANCE - shown * Math.sin(angle))
  );
}
/** How much of the fanned hand shows above the stage's lower edge. */
export const handShownHeight = (stage: {
  width: number;
  height: number;
}): number => seatViewSizes(stage).handWidth * CARD_RATIO * 0.92;

export interface TableLayout {
  placements: Placement[];
  roomReversed: boolean;
  /** Physical 3D playmat bounds on the tabletop; every seat shares identical 24"x14" dimensions. */
  playmats: TablePlaymatRect[];
  /** Seat names drawn on the whole-table view. */
  labels: { seatId: string; x: number; y: number }[];
  /** The focused seat when zoomed to one player, or null in whole-table overview. */
  focusedSeatId: string | null;
  /** The focused board is drawn tilted away from the viewer. */
  tilted: boolean;
}

/**
 * Build a uniform BoardBox strictly inside a standard 24"×14" playmat rectangle.
 * Every seat on the table shares the exact same matWidth, matHeight, and cardWidth.
 */
function boardBoxForMat(
  centreX: number,
  centreY: number,
  matWidth: number,
  matHeight: number,
  topRow: boolean,
  duel: boolean,
): BoardBox {
  // In duels both players' lanes meet near the centre line. Keep the outer
  // leather as breathing room in overview instead of shrinking the cards.
  const cardWidth = matHeight / (duel ? 6.1 : 5.7);
  const pileOffset = matHeight * (duel ? 0.055 : 0.27);
  const nearOffset = matHeight * (duel ? -0.095 : 0.19);
  const farOffset = matHeight * (duel ? 0.36 : 0.185);
  return {
    centre: centreX,
    room: matWidth * (duel ? 0.905 : 0.955),
    cardWidth,
    nearY: topRow ? centreY - nearOffset : centreY + nearOffset,
    farY: topRow ? centreY + farOffset : centreY - farOffset,
    pileY: topRow ? centreY - pileOffset : centreY + pileOffset,
    mirrorPiles: topRow,
  };
}

export interface FixedTableSlot {
  seatId: string;
  colOffset: number;
  top: boolean;
}

/**
 * Fixed physical dining-table slots in the server's seat order.
 * Seats never teleport or resize across camera views (your seat, an opponent's
 * seat, or whole-table overview); only the 3D camera pans and zooms.
 */
export function fixedTableSlots(
  around: readonly string[],
): FixedTableSlot[] {
  const countSeats = around.length;
  if (countSeats === 1) {
    return [{ seatId: around[0]!, colOffset: 0, top: false }];
  }
  if (countSeats === 2) {
    return [
      { seatId: around[0]!, colOffset: 0, top: false },
      { seatId: around[1]!, colOffset: 0, top: true },
    ];
  }
  if (countSeats === 3) {
    return [
      { seatId: around[0]!, colOffset: 0, top: false },
      { seatId: around[1]!, colOffset: -0.55, top: true },
      { seatId: around[2]!, colOffset: 0.55, top: true },
    ];
  }
  if (countSeats === 4) {
    return [
      { seatId: around[0]!, colOffset: -0.62, top: false },
      { seatId: around[1]!, colOffset: -0.62, top: true },
      { seatId: around[2]!, colOffset: 0.62, top: true },
      { seatId: around[3]!, colOffset: 0.62, top: false },
    ];
  }
  if (countSeats === 5) {
    return [
      { seatId: around[0]!, colOffset: -0.55, top: false },
      { seatId: around[1]!, colOffset: -1, top: true },
      { seatId: around[2]!, colOffset: 0, top: true },
      { seatId: around[3]!, colOffset: 1, top: true },
      { seatId: around[4]!, colOffset: 0.55, top: false },
    ];
  }
  // 6-player dining table: 3 identical 24"x14" mats on far side, 3 on near side.
  // The first seat sits at bottom-center with neighbors on left/right and 3 opponents across.
  return [
    { seatId: around[0]!, colOffset: 0, top: false },
    { seatId: around[1]!, colOffset: -1, top: false },
    { seatId: around[2]!, colOffset: -1, top: true },
    { seatId: around[3]!, colOffset: 0, top: true },
    { seatId: around[4]!, colOffset: 1, top: true },
    { seatId: around[5]!, colOffset: 1, top: false },
  ];
}

/** A half-turn is its own inverse. Keep the same physical neighbours for
 * every seat, including odd pods, and leave the user's view controls alone. */
export function tablePerspective(seats: readonly string[], viewer: string) {
  const canonical = fixedTableSlots(seats);
  const roomReversed = canonical.some((slot) => slot.seatId === viewer && slot.top);
  const slots = roomReversed
    ? canonical.map(({ seatId, top, colOffset }) => ({
        seatId, top: !top, colOffset: colOffset === 0 ? 0 : -colOffset,
      }))
    : canonical;
  return { slots, roomReversed };
}

/**
 * Every card's place and physical 24"x14" playmat rectangle for a view.
 * ALL seats occupy fixed physical chairs on the walnut dining table with
 * identical 24"x14" playmat dimensions and card scale across EVERY view
 * (your seat, opponent seats, and whole-table overview); only the 3D camera moves.
 */
export function layoutTable(
  snapshot: PlayerSnapshot,
  view: TableView,
  stage: { width: number; height: number },
  /** Height along the lower edge that controls cover, which the board stays above. */
  clearBottom = 0,
): TableLayout {
  const order = { next: 0 };
  const seats = snapshot.players.map((player) => player.seatId);
  const { slots, roomReversed } = tablePerspective(seats, snapshot.viewerSeatId);
  const seatIndexOf = (seatId: string) => Math.max(0, seats.indexOf(seatId));
  const { width: w, height: h } = stage;

  const { handWidth } = seatViewSizes(stage);
  const shown = handShownHeight(stage);
  const isPortrait = w < h;
  const duel = seats.length === 2;
  // Exact physical 3D walnut table dimensions (68.98 x 29.75 world units inside
  // WORLD_TABLE_HEIGHT = 32): 12.1-unit tall x 20.74-unit wide 24"x14" playmats
  // fit 3x2 dead-centered on the walnut table with ~2.1-unit margins on all 4 sides,
  // regardless of window aspect ratio.
  const pxPerWorldUnit = h / 32;
  let matHeight: number;
  let matWidth: number;
  let gapX: number;
  let gapY: number;
  let nearCy: number;
  let farCy: number;
  if (isPortrait) {
    gapX = Math.max(12, w * 0.016);
    gapY = duel ? h * 0.012 : Math.max(12, h * 0.024);
    const bottomLimit =
      clearBottom > shown
        ? h - beforeTilt(clearBottom - DOCK_MARGIN + 1)
        : h - shown - 12;
    matHeight = Math.min(
      h * 0.34,
      (w * 0.88) / PLAYMAT_ASPECT,
      Math.max(120, (bottomLimit - 24) * 0.45),
    );
    matWidth = matHeight * PLAYMAT_ASPECT;
    nearCy = bottomLimit - matHeight * 0.5;
    farCy = nearCy - matHeight - gapY;
  } else {
    matHeight = 12.1 * pxPerWorldUnit;
    matWidth = matHeight * PLAYMAT_ASPECT;
    gapX = 1.15 * pxPerWorldUnit;
    gapY = (duel ? 0.48 : 3.5) * pxPerWorldUnit;
    nearCy = h * 0.5 + (matHeight + gapY) * 0.5;
    farCy = h * 0.5 - (matHeight + gapY) * 0.5;
  }

  const placements: Placement[] = [];
  const playmats: TablePlaymatRect[] = [];
  const labels: TableLayout["labels"] = [];
  const isOverview = view.kind === "overview";

  for (const slot of slots) {
    const cx = w / 2 + slot.colOffset * (matWidth + gapX);
    const cy = slot.top ? farCy : nearCy;
    const box = boardBoxForMat(cx, cy, matWidth, matHeight, slot.top, duel);
    playmats.push({
      seatId: slot.seatId,
      x: cx,
      y: cy,
      width: matWidth,
      height: matHeight,
      isViewer: slot.seatId === snapshot.viewerSeatId,
      seatIndex: seatIndexOf(slot.seatId),
    });
    placements.push(...placeBoard(seatBoard(snapshot, slot.seatId), box, order));
    if (isOverview) {
      labels.push({
        seatId: slot.seatId,
        x: cx,
        y: slot.top ? cy - matHeight * 0.56 : cy + matHeight * 0.56,
      });
    }
  }

  // Keep your hand right where it is in overview and on your seat; show a focused
  // opponent's hand backs when zooming onto their board.
  const handSeatId = isOverview || snapshot.turn === null ? snapshot.viewerSeatId : view.seatId;
  const handBoard = seatBoard(snapshot, handSeatId);
  placements.push(...placeHand(handBoard, stage, handWidth, order));

  return {
    placements,
    roomReversed,
    playmats,
    labels,
    focusedSeatId: isOverview ? null : view.seatId,
    tilted: !isOverview,
  };
}

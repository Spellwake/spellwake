import { isPlayableFromZone } from "./action-wiring";
import { sameView } from "./snapshot-progress";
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
  /** Nonland creatures. Object attachments follow their host during layout. */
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

/** An accepted combat line can keep its screen slot across a rekey of
 * indistinguishable tokens. Never use this visual fallback for a command. */
export function combatTokenSlot(before: PlayerSnapshot, now: PlayerSnapshot, handle: string) {
  if (!sameView(before, now) || before.basis.epoch !== now.basis.epoch ||
    before.turn?.number !== now.turn?.number || now.turn?.phase !== "combat") return;
  const source = before.visibleObjects.find((card) => card.handle === handle);
  if (!source || source.identity.kind !== "known" ||
    !/\btoken\b/i.test(source.identity.characteristics.typeLine)) return;
  const seat = source.controllerSeatId ?? source.ownerSeatId;
  const face = JSON.stringify(source.identity);
  const copies = (view: PlayerSnapshot) => seatBoard(view, seat).front.filter(
    (card) => card.ownerSeatId === source.ownerSeatId && JSON.stringify(card.identity) === face,
  );
  const previous = copies(before);
  const current = copies(now);
  const alike = (card: PlayerObject) => !card.attachedTo && card.tapped === source.tapped &&
    card.damageMarked === source.damageMarked &&
    JSON.stringify(card.publicProperties) === JSON.stringify(source.publicProperties) &&
    JSON.stringify(card.counters) === JSON.stringify(source.counters);
  if (previous.length < 2 || previous.length !== current.length ||
    !previous.every(alike) || !current.every(alike)) return;
  return current[previous.indexOf(source)];
}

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
    exile: objectsOf("exile", null).filter(
      (object) => object.ownerSeatId === seatId,
    ),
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
  zone: "battlefield" | "command" | "exile" | "hand" | "pile";
  /** Screen-space shortcut to a card outside the viewer’s hand. */
  inHandFan?: boolean;
  /** A physical row outside the opponent mat, independent of the local fan. */
  opponentFan?: boolean;
  /** Related permanents in inspection order, top first. */
  group?: readonly PlayerObject[];
  /** Physical stack depth. Zero reserves only the hit area. */
  count?: number;
  /** Later placements are drawn over earlier ones. */
  order: number;
}

/** Layout is measured on a 24 by 14 mat, scaled once to the room's surface. */
const MAT_WIDTH = 24;
const MAT_HEIGHT = 14;
const SLEEVE_WIDTH = 2.62;
const SLEEVE_HEIGHT = 3.65;
const ROW_OFFSET = MAT_HEIGHT / 2 - SLEEVE_HEIGHT * 0.75;
export const CARD_RATIO = SLEEVE_HEIGHT / SLEEVE_WIDTH;
export const PLAYMAT_ASPECT = MAT_WIDTH / MAT_HEIGHT;

type Stage = { width: number; height: number; handRightInset?: number };

/** Group centres with smaller gutters first, followed by overlapped edges for packed rows. */
export function rowCentres(
  widths: readonly number[],
  centre: number,
  room: number,
  gap: number,
): number[] {
  if (!widths.length) return [];
  if (widths.length === 1) return [centre];
  const sum = widths.reduce((total, w) => total + w, 0);
  const gutter = Math.min(gap, Math.max(0, (room - sum) / (widths.length - 1)));
  const span = Math.min(room, sum + gutter * (widths.length - 1));
  // Always reserve enough room for the widest trailing group, even when a
  // tapped card is immediately followed by a narrower upright permanent.
  const advance =
    sum <= room ? 1 : (room - Math.max(...widths)) / (sum - widths.at(-1)!);
  let edge = centre - span / 2;
  return widths.map((width) => {
    const x = edge + width / 2;
    edge += width * advance + gutter;
    return x;
  });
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

type BoardGroup = {
  cards: PlayerObject[];
  attached: boolean;
};

function widthOf(object: PlayerObject): number {
  return object.tapped ? SLEEVE_HEIGHT : SLEEVE_WIDTH;
}

/** Keep different public card states distinct, even for identical printings. */
function stackKey(card: PlayerObject): string | null {
  if (
    card.identity.kind !== "known" ||
    card.faceDown ||
    card.commander ||
    card.attachedTo
  )
    return null;
  const { characteristics } = card.identity;
  // The projection has no token flag. Require an explicit public token type
  // line rather than treating every object without a printing as a token.
  if (
    !types(card).includes("land") &&
    !/\btoken\b/i.test(characteristics.typeLine)
  )
    return null;
  return JSON.stringify([
    card.identity,
    card.tapped,
    card.ownerSeatId,
    card.publicProperties,
    card.damageMarked,
    card.counters,
    card.saddled,
    card.timesMutated,
    card.abilities.map(({ kind, label }) => [kind, label]),
  ]);
}

/** Fold only matching crowded lands and tokens. Every member keeps its handle and hit target. */
function groupRow(
  cards: readonly PlayerObject[],
  attachments: ReadonlyMap<string, PlayerObject[]>,
  room: number,
  fighting: boolean,
): BoardGroup[] {
  const crowded =
    cards.reduce((span, card) => span + widthOf(card) + 0.18, 0) > room;
  const groups: BoardGroup[] = [];
  const matching = new Map<string, BoardGroup>();
  for (const card of cards) {
    const attached = attachments.get(card.handle);
    if (attached) {
      groups.push({ cards: [card, ...attached], attached: true });
      continue;
    }
    const separate = fighting && types(card).includes("creature");
    const key = !separate && (crowded || !types(card).includes("land"))
      ? stackKey(card) : null;
    const prior = key && matching.get(key);
    if (prior && prior.cards.length < 4) {
      prior.cards.push(card);
    } else {
      const group = { cards: [card], attached: false };
      groups.push(group);
      if (key) matching.set(key, group);
    }
  }
  return groups;
}

/** Resolve local object attachments before distributing hosts among the three rows. */
function boardRows(board: SeatBoard) {
  const cards = [...board.front, ...board.others, ...board.lands];
  const byHandle = new Map(cards.map((card) => [card.handle, card]));
  const attached = new Map<string, PlayerObject[]>();
  const isHost = (card: PlayerObject): boolean => {
    let host = card;
    const seen = new Set<string>();
    while (host.attachedTo?.kind === "object") {
      if (seen.has(host.handle)) return true;
      seen.add(host.handle);
      const parent = byHandle.get(host.attachedTo.handle);
      if (!parent) break;
      host = parent;
    }
    if (host === card) return true;
    const items = attached.get(host.handle) ?? [];
    items.push(card);
    attached.set(host.handle, items);
    return false;
  };
  return {
    front: board.front.filter(isHost),
    others: board.others.filter(isHost),
    lands: board.lands.filter(isHost),
    attached,
  };
}

/** Reserve rotation room for early lands. The narrow library gap is overflow only. */
function landCentres(
  widths: number[],
  left: number,
  right: number,
  gap: number,
) {
  const clearance = 2.1;
  const room = right - clearance;
  // A tapped sleeve is wider than the pocket between the deck and seal.
  // Filling that first made a single land jump across the seal on every tap.
  const slots = widths.map((width) => Math.max(width, SLEEVE_HEIGHT));
  const reserved = slots.reduce((sum, w) => sum + w, 0) +
    gap * Math.max(0, slots.length - 1);
  if (reserved <= room) {
    return rowCentres(slots, clearance + reserved / 2, room, gap);
  }
  const nearLibrary = widths.findIndex((width, index) =>
    index >= 2 && width <= -clearance - left,
  );
  const others = widths.filter((_, i) => i !== nearLibrary);
  const used = Math.min(
    room,
    others.reduce((sum, w) => sum + w, 0) +
      gap * Math.max(0, others.length - 1),
  );
  const centres = rowCentres(others, clearance + used / 2, room, gap);
  if (nearLibrary !== -1)
    centres.splice(nearLibrary, 0, (left - clearance) / 2);
  return centres;
}

/** Place the entire board in seat-local coordinates. Only the offsets mirror on the far side. */
function placeBoard(
  board: SeatBoard,
  mat: TablePlaymatRect,
  far: boolean,
  placed: Placement[],
  fighting: boolean,
): void {
  const unit = mat.height / MAT_HEIGHT;
  const sign = far ? -1 : 1;
  const xAt = (x: number) => mat.x + sign * unit * x;
  const yAt = (y: number) => mat.y + sign * unit * y;
  const width = unit * SLEEVE_WIDTH;
  // Empty piles keep their click targets and never displace a neighboring zone.
  for (const kind of ["graveyard", "library", "exile"] as const) {
    const pile = kind === "library" ? null : board[kind];
    placed.push({
      key: board.seatId + ":" + kind,
      kind,
      seatId: board.seatId,
      object: pile?.at(-1) ?? null,
      x: xAt(kind === "library" ? -6.76 : -9.87),
      y: yAt(kind === "exile" ? 0 : ROW_OFFSET),
      width,
      rotate: 0,
      zone: "pile",
      count: pile?.length ?? board.libraryCount,
      order: placed.length,
    });
  }

  const rows = boardRows(board);
  function row(
    cards: readonly PlayerObject[],
    y: number,
    left: number,
    right: number,
    preferred: number,
    gap: number,
  ): void {
    const room = right - left;
    const lands = cards === rows.lands;
    // The portrait occupies the back seam. Leave the middle of the land
    // row open, even when a tapped land is wider than a normal slot.
    const groups = groupRow(cards, rows.attached, lands ? room - 4 : room, fighting);
    const spreads = groups.map((group) =>
      Math.min(
        group.attached ? 0.62 : 0.315,
        2 / Math.max(1, group.cards.length - 1),
      ),
    );
    const widths = groups.map(
      ({ cards }, i) =>
        Math.max(...cards.map(widthOf)) + spreads[i]! * (cards.length - 1),
    );
    const span = Math.min(
      room,
      widths.reduce((total, w) => total + w, 0) +
        gap * Math.max(0, widths.length - 1),
    );
    const centre = Math.max(
      left + span / 2,
      Math.min(preferred, right - span / 2),
    );
    const centres = lands
      ? landCentres(widths, left, right, gap)
      : rowCentres(widths, centre, room, gap);
    groups.forEach((group, i) => {
      const end = group.cards.length - 1;
      const spread = spreads[i]!;
      // Underlying cards are mounted first. Their exposed edge and the host's
      // face follow the same order in WebGL, the hit layer and the pile viewer.
      for (let j = end; j >= 0; j--) {
        const object = group.cards[j]!;
        placed.push({
          key: object.handle,
          kind: object.identity.kind === "known" ? "card" : "back",
          seatId: board.seatId,
          object,
          x: xAt(centres[i]! + spread * (end / 2 - j)),
          y: yAt(y + (group.attached ? (j === 0 ? 0.21 : -0.21) : 0)),
          width,
          rotate: object.tapped ? 90 : 0,
          zone: "battlefield",
          order: placed.length,
          ...(end ? { group: group.cards } : {}),
        });
      }
    });
  }

  row(rows.front, -ROW_OFFSET, -11.25, 11.25, 0, 0.39);
  row(rows.others, 0, -7.94, 11.25, 0, 0.31);
  row(rows.lands, ROW_OFFSET, -5.03, 11.25, 2.75, 0.18);
}

/** Shared by physical zones and inspection. An authorized identity can still be face down. */
export function publicFace(card: PlayerObject): boolean {
  return (
    card.identity.kind === "known" &&
    !card.exiledFaceDown &&
    !card.faceDown &&
    card.foretoldOnTurn === undefined
  );
}

/** Keep all shortcuts in their own source zone. */
function sideCards(
  board: SeatBoard,
  includeExile: (card: PlayerObject) => boolean,
) {
  return [
    ...board.command
      .filter(publicFace)
      .map((object) => ({ object, zone: "command" as const })),
    ...board.exile
      .filter((card) => publicFace(card) && includeExile(card))
      .map((object) => ({ object, zone: "exile" as const })),
  ];
}

/**
 * Follow one shallow arc for hand cards and adjacent zone shortcuts.
 * Distances are in card widths. A shortcut continues the tangent at the
 * hand's edge, leaving one small break before the first gold or violet rim.
 */
function fanShape(
  count: number,
  extraCount: number,
  compact: boolean,
  limit = Infinity,
) {
  const half = Math.max(0, count - 1) / 2;
  const split = count ? 1.22 : 0.84;
  const extraStep = Math.min(
    compact ? 0.59 : 0.73,
    2.4 / Math.max(1, extraCount - 1),
  );
  const tail = Math.max(0, extraCount - 1) * extraStep;
  const side = extraCount ? split + tail : 0;
  const step = Math.min(
    compact ? 0.49 : 0.72,
    (compact ? 3.16 : 4.84) / Math.max(1, count - 1),
    Math.max(0, limit - side) / Math.max(1, count - 1),
  );
  const edge = half * step;
  const bend = Math.min(0.19, edge * 0.089);
  const tilt = Math.min(10.5, edge * 5.1);
  function position(index: number) {
    const slot = index - count;
    if (slot >= 0) {
      const fromFirst = slot * extraStep;
      const reach = edge + split + fromFirst;
      return {
        x: -reach,
        drop: bend + 0.082 + Math.min(0.084, fromFirst * 0.056),
        angle: -Math.min(15, tilt + 2.6 + fromFirst * 1.6),
      };
    }
    const lean = half ? (index - half) / half : 0;
    return {
      x: (index - half) * step,
      drop: bend * lean * lean,
      angle: tilt * lean,
    };
  }
  return { position, left: edge + side, right: edge };
}

/** A physical row at the rear edge of each opponent's mat. */
function placeOpponentHand(
  board: SeatBoard,
  mat: TablePlaymatRect,
  far: boolean,
  placed: Placement[],
  hasPet: boolean,
): void {
  const extras = sideCards(board, () => true);
  // Bound count-only zones by the maximum size of a player projection.
  const count = Math.max(board.hand.length, Math.min(board.handCount, 1000));
  if (!count && !extras.length) return;
  const world = mat.height / 12.1;
  const width = 3.05;
  const sign = far ? -1 : 1;
  // Hold the true hand on the portrait axis. Shortcuts can use the
  // remaining space out to the side edge of this seat.
  const extent = (mat.width / world / 2 - 0.22) / width - 0.69;
  // seatLanes reserves the outer end of the row for the companion. Leave
  // space for the rotated last card as well as the companion's silhouette.
  const handEnd = hasPet ? 6.5 / width - 0.69 : extent;
  const fan = fanShape(count, extras.length, false, extent + handEnd);
  const centre = Math.min(handEnd - fan.right, Math.max(0, fan.left - extent));
  for (let i = 0; i < count + extras.length; i++) {
    const slot = i - count;
    const extra = extras[slot];
    const card = extra?.object ?? board.hand[i];
    const object = card && publicFace(card) ? card : null;
    const pose = fan.position(i);
    // A hidden back carries no identity or object handle into the scene.
    placed.push({
      key: object?.handle ?? board.seatId + ":back:" + i,
      kind: object ? "card" : "back",
      seatId: board.seatId,
      object,
      x: mat.x + sign * (centre + pose.x) * width * world,
      y: mat.y + sign * (mat.height / 2 + world * (3.38 + width * pose.drop)),
      width: width * world,
      rotate: pose.angle,
      zone: extra?.zone ?? "hand",
      opponentFan: true,
      order: placed.length,
    });
  }
}

const HAND_REVEAL = 0.64;

/** The moving preview must never change who owns a resting hand slot. */
export function handHitSlots(placements: readonly Placement[], tucked: boolean) {
  const fan = placements
    .filter((p) => !p.opponentFan && (p.zone === "hand" || p.inHandFan))
    .sort((a, b) => a.x - b.x);
  return new Map(fan.map((p, i) => {
    const angle = Math.abs(p.rotate) * Math.PI / 180;
    const halfWidth = p.width * (Math.cos(angle) + CARD_RATIO * Math.sin(angle)) / 2;
    const halfHeight = p.width * (Math.sin(angle) + CARD_RATIO * Math.cos(angle)) / 2;
    const y = p.y + (tucked ? p.width * 0.24 : 0);
    const prev = fan[i - 1];
    const next = fan[i + 1];
    return [p.key, {
      left: Math.max(p.x - halfWidth, prev ? (p.x + prev.x) / 2 : -Infinity),
      right: Math.min(p.x + halfWidth, next ? (p.x + next.x) / 2 : Infinity),
      top: y - halfHeight,
      bottom: y + halfHeight,
    }] as const;
  }));
}

/** The frame reserves space for the highest possible fan at this viewport. */
function maxHandWidth(stage: Stage): number {
  return Math.min(
    188,
    stage.height * 0.19,
    stage.width * (stage.width < 760 ? 0.183 : 0.116),
  );
}
export function handShownHeight(stage: Stage): number {
  return maxHandWidth(stage) * HAND_REVEAL;
}
export const DOCK_MARGIN = 10;
const noOffers: ReadonlySet<string> = new Set();

/** Keep real hand slots centred. Shortcuts retain their own source zones and permissions. */
function placeHand(
  board: SeatBoard,
  stage: Stage,
  placed: Placement[],
  dock: number,
  isPlayable?: (object: PlayerObject) => boolean,
): number {
  // Keep ongoing exile permissions in place across priority changes. The
  // match still checks priority and the current offers before casting.
  const extras = sideCards(
    board,
    (object) =>
      Boolean(isPlayable?.(object)) ||
      isPlayableFromZone(object, "exile", board.seatId, noOffers, true),
  );
  const count = Math.max(
    board.hand.length,
    Math.min(board.handCount, board.hand.length + 12),
  );
  if (!count && !extras.length) return 0;
  const available = Math.max(
    1,
    stage.width - Math.max(0, stage.handRightInset ?? 0),
  );
  const compact = available < 760;
  const fan = fanShape(count, extras.length, compact);
  const right = fan.right + 0.68;
  const left = fan.left + 0.71;
  const margin = Math.min(available * 0.05, Math.max(10, available * 0.017));
  const width = Math.min(
    maxHandWidth(stage),
    dock ? stage.height * 0.115 : Infinity,
    (available - 2 * margin) / (left + right),
    compact ? Infinity : (stage.width * 0.485) / left,
  );
  // An upright phone has controls below the cards. Fit the lowest
  // rotated corner just above the dock. At a screen edge the fan can crop.
  const outer = fan.position(extras.length ? count + extras.length - 1 : 0);
  const angle = (Math.abs(outer.angle) * Math.PI) / 180;
  const lowerCorner = (Math.sin(angle) + CARD_RATIO * Math.cos(angle)) / 2;
  const lift = dock
    ? dock + width * (CARD_RATIO / 2 - HAND_REVEAL + outer.drop + lowerCorner)
    : 0;
  const centre = Math.min(
    available - margin - right * width,
    Math.max(stage.width / 2, margin + left * width),
  );
  for (let index = 0; index < count + extras.length; index++) {
    const slot = index - count;
    const extra = extras[slot];
    const object = extra?.object ?? board.hand[index] ?? null;
    const pose = fan.position(index);
    placed.push({
      key: object?.handle ?? board.seatId + ":hand:" + index,
      kind: object?.identity.kind === "known" ? "card" : "back",
      seatId: board.seatId,
      object,
      x: centre + width * pose.x,
      y:
        stage.height -
        lift +
        width * (CARD_RATIO / 2 - HAND_REVEAL + pose.drop),
      width,
      rotate: pose.angle,
      zone: extra?.zone ?? "hand",
      ...(extra ? { inHandFan: true } : {}),
      order: placed.length,
    });
  }
  return lift + width * HAND_REVEAL;
}

export interface TableLayout {
  placements: Placement[];
  roomReversed: boolean;
  handOrder: HandOrder | undefined;
  /** Screen-space bottom inset for fitting the view above the hand and dock. */
  clearBottom: number;
  /** Physical 3D playmat bounds on the tabletop; every seat shares identical 24"x14" dimensions. */
  playmats: TablePlaymatRect[];
  /** The focused seat when zoomed to one player, or null in whole-table overview. */
  focusedSeatId: string | null;
  /** The focused board is drawn tilted away from the viewer. */
  tilted: boolean;
}

/** Visual order only. Never retain an action handle or infer a concealed card. */
export type HandOrder = {
  gameId: string;
  viewer: string;
  faces: readonly string[];
};

/**
 * A new projection can issue new handles in a different order even on a pass.
 * Match occurrences of the same printing, then append new draws in received
 * order. Every object, including indistinguishable copies, comes from this view.
 */
function arrangeHand(
  board: SeatBoard,
  gameId: string,
  previous: HandOrder | undefined,
): HandOrder | undefined {
  if (!board.hand.length || board.hand.length !== board.handCount)
    return undefined;
  const viewer = board.seatId;
  const prior =
    previous?.gameId === gameId && previous.viewer === viewer
      ? previous.faces
      : [];
  const slots = new Map<string, number[]>();
  for (let index = prior.length - 1; index >= 0; index--) {
    const face = prior[index]!;
    const group = slots.get(face) ?? [];
    group.push(index);
    slots.set(face, group);
  }
  const ordered = [];
  for (const card of board.hand) {
    const id = card.identity;
    if (id.kind !== "known") return undefined;
    const face =
      id.printingId ??
      id.customCardRevisionId ??
      id.definitionId ??
      id.characteristics.name;
    ordered.push({ card, face, slot: slots.get(face)?.pop() ?? prior.length });
  }
  ordered.sort((a, b) => a.slot - b.slot);
  board.hand = ordered.map(({ card }) => card);
  const faces = ordered.map(({ face }) => face);
  if (
    faces.length === prior.length &&
    faces.every((face, i) => face === prior[i])
  )
    return previous;
  return { gameId, viewer, faces };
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
export function fixedTableSlots(around: readonly string[]): FixedTableSlot[] {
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
        seatId,
        top: !top,
        colOffset: colOffset === 0 ? 0 : -colOffset,
      }))
    : canonical;
  return { slots, roomReversed };
}

/** Project one fixed physical table and a screen-space hand for all camera views. */
export function layoutTable(
  snapshot: PlayerSnapshot,
  view: TableView,
  stage: Stage,
  clearBottom = 0,
  isPlayable?: (object: PlayerObject) => boolean,
  previousHand?: HandOrder,
  seatPets?: ReadonlyMap<string, string>,
): TableLayout {
  const seats = snapshot.players.map((player) => player.seatId);
  const { slots, roomReversed } = tablePerspective(seats, snapshot.viewerSeatId);
  const boards = new Map(
    seats.map((seatId) => [seatId, seatBoard(snapshot, seatId)]),
  );
  // The server shuffles unordered zones by opaque handle on every revision.
  // Keep visible rows stable across taps without carrying old action handles.
  const faceKey = ({ identity }: PlayerObject) => identity.kind === "known"
    ? identity.printingId ?? identity.customCardRevisionId ?? identity.definitionId ?? identity.characteristics.name
    : "";
  for (const board of boards.values()) {
    for (const row of [board.lands, board.front, board.others, board.command]) {
      row.sort((left, right) => {
        const a = faceKey(left);
        const b = faceKey(right);
        return a < b ? -1 : a > b ? 1 : 0;
      });
    }
  }
  // The walnut surface fits six mats and the rear hand rows. Preserve the
  // physical dimensions at every aspect ratio. The camera alone fits the HUD.
  const matHeight = (12.1 * stage.height) / 32;
  const unit = matHeight / MAT_HEIGHT;
  const matWidth = matHeight * PLAYMAT_ASPECT;
  const gapY = (seats.length === 2 ? 0.5 : 2.66) * unit;
  const placements: Placement[] = [];
  const playmats: TablePlaymatRect[] = [];
  const isOverview = view.kind === "overview";

  for (const slot of slots) {
    const { seatId, top, colOffset } = slot;
    const x = stage.width / 2 + colOffset * (matWidth + unit * 1.36);
    const y = stage.height / 2 + ((top ? -1 : 1) * (matHeight + gapY)) / 2;
    const mat = {
      seatId,
      x,
      y,
      width: matWidth,
      height: matHeight,
      isViewer: seatId === snapshot.viewerSeatId,
      seatIndex: seats.indexOf(seatId),
    };
    playmats.push(mat);
    const board = boards.get(seatId)!;
    placeBoard(board, mat, top, placements, snapshot.turn?.phase === "combat");
    if (!mat.isViewer) placeOpponentHand(board, mat, top, placements, !!seatPets?.get(seatId));
  }

  const viewer = boards.get(snapshot.viewerSeatId);
  const handOrder = viewer
    ? arrangeHand(viewer, snapshot.basis.gameId, previousHand)
    : undefined;
  const shown = viewer
    ? placeHand(viewer, stage, placements, clearBottom, isPlayable)
    : 0;
  return {
    placements,
    handOrder,
    roomReversed,
    playmats,
    clearBottom: Math.max(clearBottom, shown ? shown + 3 : 17),
    focusedSeatId: isOverview ? null : view.seatId,
    tilted: !isOverview,
  };
}

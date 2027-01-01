import { MAT_CENTER, MAT_DEPTH, THREE_SEAT_GAP } from "@spellwake/game-scene/table-dimensions";
import { hasExilePlayMarker } from "./action-wiring";
import { collectSeatHelperCards, type TabletopHelperCard } from "./helper-cards";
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
  /** Creatures, including animated lands. Attachments follow their host. */
  front: PlayerObject[];
  lands: PlayerObject[];
  /** Noncreature, nonland permanents: artifacts, enchantments, planeswalkers. */
  others: PlayerObject[];
  command: PlayerObject[];
  /** Physical tabletop helper cards: Emblems, The Monarch, City's Blessing. */
  helperCards: TabletopHelperCard[];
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
  const front = permanents.filter((object) => types(object).includes("creature"));
  const lands = permanents.filter(
    (object) => types(object).includes("land") && !front.includes(object),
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
    command: [
      ...objectsOf("command", null),
      ...objectsOf("outside-the-game", seatId).filter(obj => obj.revealedCompanion),
    ].filter(
      (object) => object.ownerSeatId === seatId &&
        !(snapshot.archenemy && object.identity.kind === "known" &&
          /^(?:Ongoing )?Scheme\b/i.test(object.identity.characteristics.typeLine)) &&
        !(snapshot.planechase && object.identity.kind === "known" &&
          /^(Plane|Phenomenon)\b/.test(object.identity.characteristics.typeLine)),
    ),
    graveyard: objectsOf("graveyard", seatId),
    helperCards: collectSeatHelperCards(seat),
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
  /** Local display only. This slot has no rules object or action handle. */
  roleCard?: true;
  /** Physical tabletop helper card (Emblem, Monarch, City's Blessing). */
  helperCard?: TabletopHelperCard;
  /** Shared face-up piles use the same physical plates as a graveyard. */
  planar?: "active" | "departed";
  scheme?: "deck" | "current" | "ongoing" | "departed";
  /** A physical row outside the opponent mat, independent of the local fan. */
  opponentFan?: boolean;
  /** Related permanents in inspection order, top first. */
  group?: readonly PlayerObject[];
  /** Only the leading land carries the count and anchors for copies under the fan. */
  landStack?: { count: number; folded: readonly PlayerObject[] };
  /** Compress the physical thickness of crowded, overlapping rows. */
  thickness?: number;
  /** Align rear permanents with the library face in the tilted view. */
  rearRow?: boolean;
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
// Leave room for the deck's projected thickness just inside the printed border.
// Smaller lands share the piles' centerline and finish a little farther in.
const ROW_OFFSET = MAT_HEIGHT / 2 - SLEEVE_HEIGHT / 2 - 1.1;
// Reserve the same corner even when both zones are empty. Keep the right
// lip just inside the graveyard so only the top of exile shows in perspective.
const PILE_RIGHT = -MAT_WIDTH / 2 + 0.15 + SLEEVE_HEIGHT;
const GRAVEYARD_X = PILE_RIGHT - SLEEVE_HEIGHT / 2;
const GRAVEYARD_Y = ROW_OFFSET + (SLEEVE_HEIGHT - SLEEVE_WIDTH) / 2;
const EXILE_X = PILE_RIGHT - SLEEVE_WIDTH / 2 - 0.08;
const LIBRARY_X = PILE_RIGHT + 0.3 + SLEEVE_WIDTH / 2;
const PILE_CLEARANCE = LIBRARY_X + SLEEVE_WIDTH / 2 + 0.42;
export const CARD_RATIO = SLEEVE_HEIGHT / SLEEVE_WIDTH;
export const PLAYMAT_ASPECT = MAT_WIDTH / MAT_HEIGHT;

type Stage = {
  width: number;
  height: number;
  handRightInset?: number;
  handBottomInset?: number;
  showRoleCard?: boolean;
};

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

export function permanentRotation(object: PlayerObject): number {
  // Landscape faces turn once for display. Tapping is a separate quarter turn.
  return (types(object).includes("battle") ? 90 : 0) + (object.tapped ? 90 : 0);
}

function widthOf(object: PlayerObject): number {
  return permanentRotation(object) % 180 ? SLEEVE_HEIGHT : SLEEVE_WIDTH;
}

function isToken(card: PlayerObject): boolean {
  return card.identity.kind === "known" && !card.faceDown &&
    /\btoken\b/i.test(card.identity.characteristics.typeLine);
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
  // The projection has no token flag. Require an explicit public token type
  // line rather than treating every object without a printing as a token.
  const land = types(card).includes("land");
  if (!land && !isToken(card)) return null;
  // Matching lands keep stable group membership independent of tapped state so
  // tapping or staging mana in a crowded row rotates cards in place without
  // regrouping or shifting adjacent mana sources.
  return JSON.stringify([
    card.identity,
    land ? null : card.tapped,
    card.ownerSeatId,
    card.controllerSeatId,
    card.protectorSeatId,
    card.transformFace,
    card.publicProperties,
    card.damageMarked,
    card.counters,
    card.saddled,
    card.ringBearer,
    card.goaded,
    card.spaceSector,
    card.timesMutated,
    card.abilities.map(({ kind, label, oracleText, input, manaColor, exhausted, activation, powerUpCost }) =>
      [kind, label, oracleText, input, manaColor, exhausted, !!activation, powerUpCost]),
  ]);
}

// Within a normal mana row each land owns its own pivot. Fold identical
// copies only once the lane would need to shrink past its minimum scale.
const individualLandLimit = Math.floor((11.25 - PILE_CLEARANCE + .18) / ((SLEEVE_WIDTH + .18) * .68));

/** Keep groups with different actions or selection states independently clickable. */
function groupRow(
  cards: readonly PlayerObject[],
  attachments: ReadonlyMap<string, PlayerObject[]>,
  fighting: boolean,
  groupState?: (object: PlayerObject) => string,
): BoardGroup[] {
  const groups: BoardGroup[] = [];
  const matching = new Map<string, BoardGroup>();
  for (const card of cards) {
    const attached = attachments.get(card.handle);
    if (attached) {
      groups.push({ cards: [card, ...attached], attached: true });
      continue;
    }
    const separate = types(card).includes("creature") && (fighting || types(card).includes("land"));
    const land = types(card).includes("land");
    const face = separate || (land && cards.length <= individualLandLimit) ? null : stackKey(card);
    const key = face && groupState ? face + groupState(card) : face;
    const prior = key && matching.get(key);
    if (prior && (land || prior.cards.length < 4)) {
      prior.cards.push(card);
    } else {
      const group = { cards: [card], attached: false };
      groups.push(group);
      if (key) matching.set(key, group);
    }
  }
  return groups;
}

/** Resolve attachments first so equipment and auras stay with their host. */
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

/** Place the entire board in seat-local coordinates. Only the offsets mirror on the far side. */
function placeBoard(
  board: SeatBoard,
  mat: TablePlaymatRect,
  far: boolean,
  placed: Placement[],
  fighting: boolean,
  hasPet: boolean,
  groupState?: (object: PlayerObject) => string,
): void {
  const unit = mat.height / MAT_HEIGHT;
  const sign = far ? -1 : 1;
  const xAt = (x: number) => mat.x + sign * unit * x;
  const yAt = (y: number) => mat.y + sign * unit * y;
  const width = unit * SLEEVE_WIDTH;
  // Paint and pick the sideways pile above the recess. An empty graveyard
  // must never intercept a click on an exposed exile marker.
  for (const kind of ["exile", "graveyard", "library"] as const) {
    const pile = kind === "library" ? null : board[kind];
    if (kind === "exile" && !pile?.length) continue;
    if (kind === "graveyard" && !pile?.length && board.exile.length) continue;
    placed.push({
      key: board.seatId + ":" + kind,
      kind,
      seatId: board.seatId,
      object: kind === "exile" ? null : pile?.at(-1) ?? null,
      x: xAt(kind === "library" ? LIBRARY_X : kind === "exile" ? EXILE_X : GRAVEYARD_X),
      y: yAt(kind === "graveyard" ? GRAVEYARD_Y : ROW_OFFSET),
      width,
      rotate: kind === "graveyard" ? -90 * sign : 0,
      zone: "pile",
      count: pile?.length ?? board.libraryCount,
      order: placed.length,
    });
  }

  const rows = boardRows(board);
  function measure(cards: readonly PlayerObject[], gap: number, available = 0) {
    const groups = groupRow(cards, rows.attached, fighting, groupState).map(group => {
      const lands = cards === rows.lands && !group.attached;
      const visible = lands ? Math.min(3, group.cards.length) : group.cards.length;
      // Reserve enough horizontal step in folded land groups so an untapped land
      // behind a tapped land still exposes a clickable leading edge.
      const spread = Math.min(group.attached ? 0.62 : lands ? 0.56 : 0.315,
        2 / Math.max(1, visible - 1));
      // Reserve turning room before a tap in both ordinary and crowded mana rows
      // so tapping or staging mana never shifts or resizes any land slot.
      const face = lands
        ? cards.length <= individualLandLimit
          ? Math.max(SLEEVE_WIDTH, Math.min(SLEEVE_HEIGHT, (available - gap * (cards.length - 1)) / cards.length))
          : SLEEVE_HEIGHT
        : Math.max(...group.cards.map(widthOf));
      return { ...group, lands, visible, spread, face, span: face + spread * (visible - 1) };
    });
    const span = groups.reduce((sum, group) => sum + group.span, 0) +
      gap * Math.max(0, groups.length - 1);
    return { groups, span, gap };
  }
  function row(
    line: ReturnType<typeof measure>,
    y: number,
    left: number,
    right: number,
    preferred: number,
    scale: number,
  ): void {
    const { groups } = line;
    if (!groups.length) return;
    const rearRow = y === ROW_OFFSET;
    const room = right - left;
    const widths = groups.map(group => group.span * scale);
    const span = Math.min(room, line.span * scale);
    // Allow the first mana source to turn in place without reserving a
    // sideways card's width between every pair of upright lands.
    const inset = groups[0]!.lands
      ? Math.max(0, (SLEEVE_HEIGHT * scale - widths[0]!) / 2) : 0;
    const centre = Math.max(
      left + Math.min(inset, room - span) + span / 2,
      Math.min(preferred, right - span / 2),
    );
    const centres = rowCentres(widths, centre, room, line.gap * scale);
    const members = groups.reduce((sum, group) => sum + group.visible, 0);
    const thickness = Math.min(1, 6 / Math.max(1, members));
    groups.forEach((group, i) => {
      const end = group.visible - 1;
      const edge = centres[i]! - widths[i]! / 2;
      const nextEdge = i + 1 < groups.length
        ? centres[i + 1]! - widths[i + 1]! / 2 : right;
      // Compress the fan with its lane, leaving a strip of every member
      // before the next group's leading edge even in a crowded mana row.
      const spread = Math.min(group.spread * scale, (nextEdge - edge) / group.visible);
      // Keep a land or artifact on the centerline, revealing its attachments above it.
      const hostY = group.attached && !rearRow ? y + 0.21 : y;
      // Underlying cards are mounted first. Their exposed edge and the host's
      // face follow the same order in WebGL, the hit layer and the pile viewer.
      for (let j = end; j >= 0; j--) {
        const object = group.cards[j]!;
        placed.push({
          key: object.handle,
          kind: object.identity.kind === "known" ? "card" : "back",
          seatId: board.seatId,
          object,
          x: xAt(edge + group.face * scale / 2 + spread * (end - j)),
          y: yAt(group.attached && j > 0 ? hostY - 0.42 : hostY),
          width: width * scale,
          rotate: permanentRotation(object),
          zone: "battlefield",
          order: placed.length,
          thickness,
          rearRow,
          ...(end ? { group: group.cards } : {}),
          ...(group.lands && j === 0 && end > 0 ? {
            landStack: { count: group.cards.length, folded: group.cards.slice(group.visible) },
          } : {}),
        });
      }
    });
  }

  const right = 11.25;
  const hasHelpers = board.helperCards.length > 0;
  if (hasHelpers) {
    // Place Emblems, Monarch, and City's Blessing as physical tabletop helper
    // cards on the left flank above Graveyard/Exile (symmetrical for opponents).
    // Fan downward so every card's top title bar stays visible and clickable.
    const helperCount = board.helperCards.length;
    const helperScale = 0.86;
    const stepY = Math.min(1.02, 3.6 / Math.max(1, helperCount - 1));
    const stepX = Math.min(0.28, 1.0 / Math.max(1, helperCount - 1));
    const startY = -0.35 - Math.max(0, helperCount - 1) * stepY;
    for (let i = 0; i < helperCount; i++) {
      const helper = board.helperCards[i]!;
      placed.push({
        key: helper.key,
        kind: "card",
        seatId: board.seatId,
        object: null,
        helperCard: helper,
        x: xAt(-10.55 + i * stepX),
        y: yAt(startY + i * stepY),
        width: width * helperScale,
        rotate: 0,
        zone: "command",
        order: placed.length,
      });
    }
  }
  const middleY = -0.2;
  const leftEdge = hasHelpers ? -8.15 : -right;
  const topRight = hasPet ? 7.5 : right;
  const topRoom = topRight - leftEdge;
  const middleRoom = right - leftEdge;
  const rearRoom = right - PILE_CLEARANCE;
  const isSide = (card: PlayerObject) =>
    types(card).includes("planeswalker") || types(card).includes("battle");
  const front = measure(rows.front, 0.39);
  const side = measure(rows.others.filter(isSide), 0.24);
  const support = measure(rows.others.filter(card => !isSide(card)), side.gap);
  const divider = 0.68;
  const lands = measure(rows.lands, 0.18, rearRoom - (support.span ? support.span + divider : 0));

  // Move whole groups from the inner edge of the artifact row to the
  // middle, beside walkers and battles. Stop when the rear has breathing
  // room or the move would leave less room per card across the two rows.
  let moved = 0;
  const middleLimit = front.span ? middleRoom / 2 : middleRoom;
  for (const group of support.groups) {
    const used = lands.span + support.span + (lands.span ? divider : 0);
    if (used <= rearRoom / 0.9) break;
    const next = side.span + (side.span ? side.gap : 0) + group.span;
    const available = middleRoom + (front.span ? topRoom : 0);
    if (next > middleLimit / 0.8 || (front.span + next) / available > used / rearRoom) break;
    side.span = next;
    support.span -= group.span + (moved + 1 < support.groups.length ? support.gap : 0);
    moved++;
  }
  side.groups = [...support.groups.splice(0, moved), ...side.groups];
  if (!support.groups.length) support.span = 0;

  // Share compression with the side group instead of squeezing creatures
  // into half a row beside a full-sized group of artifacts.
  const combined = front.span + side.span - front.gap;
  const sideScale = Math.max(0.68, Math.min(1, middleLimit / (side.span || 1),
    (topRoom + middleRoom - divider) / Math.max(1, combined)));
  const sideLeft = right - Math.min(middleLimit, side.span * sideScale);
  const middleRight = sideLeft - (side.span ? divider : 0);
  const creatureRoom = middleRight - leftEdge;
  const minFrontScale = 0.76;
  if (front.span * minFrontScale <= creatureRoom || front.groups.length < 2) {
    row(front, middleY, leftEdge, middleRight, 0, Math.min(1, creatureRoom / (front.span || 1)));
  } else {
    // Keep regular creatures in the middle first. Move token fans up first
    // and balance the two lines by actual widths, including attachments.
    const token = (group: typeof front.groups[number]) => isToken(group.cards[0]!);
    const groups = [...front.groups.filter(g => !token(g)), ...front.groups.filter(token)];
    let splitAt = 1;
    let firstSpan = 0;
    let pressure = Infinity;
    let prefix = 0;
    const total = front.span - front.gap;
    for (let i = 0; i < groups.length - 1; i++) {
      prefix += groups[i]!.span + (i ? front.gap : 0);
      const peak = Math.max(prefix / creatureRoom, (total - prefix) / topRoom);
      if (peak <= pressure) {
        splitAt = i + 1;
        firstSpan = prefix;
        pressure = peak;
      }
    }
    const scale = Math.max(minFrontScale, Math.min(1, 1 / pressure));
    const middle = { ...front, groups: groups.slice(0, splitAt), span: firstSpan };
    const top = { ...front, groups: groups.slice(splitAt), span: total - firstSpan };
    row(middle, middleY, leftEdge, middleRight, 0, scale);
    row(top, -4.45, leftEdge, topRight, 0, scale);
  }
  row(side, middleY, sideLeft, right, right, sideScale);

  // Both halves share a baseline and scale. Spend empty space between them
  // first, then shrink, then overlap within each half at the minimum size.
  const gap = lands.span && support.span ? divider : 0;
  const room = rearRoom - gap;
  const total = lands.span + support.span;
  if (!total) return;
  const scale = Math.max(0.68, Math.min(1, room / total));
  // Reserve a full face on each populated side even for very unequal counts.
  const minimum = (line: typeof lands) => Math.max(0, ...line.groups.map(g => g.span)) * scale;
  const split = Math.max(minimum(lands), Math.min(room - minimum(support), room * lands.span / total));
  row(lands, ROW_OFFSET, PILE_CLEARANCE, PILE_CLEARANCE + split, PILE_CLEARANCE, scale);
  row(support, ROW_OFFSET, PILE_CLEARANCE + split + gap, right, right, scale);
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
  privateOffers: ReadonlySet<string> = noOffers,
) {
  return [
    ...board.command
      .filter(publicFace)
      .map((object) => ({ object, zone: "command" as const })),
    ...board.exile
      .filter((card) => publicFace(card) ? includeExile(card) :
        card.identity.kind === "known" && card.ownerSeatId === board.seatId &&
        privateOffers.has(card.handle))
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
): void {
  const extras = sideCards(board, () => true);
  // Bound count-only zones by the maximum size of a player projection.
  const count = Math.max(board.hand.length, Math.min(board.handCount, 1000));
  if (!count && !extras.length) return;
  const world = mat.height / MAT_DEPTH;
  const width = 3.05;
  const sign = far ? -1 : 1;
  // Hold the true hand on the portrait axis. Shortcuts can use the
  // remaining space out to the side edge of this seat.
  const extent = (mat.width / world / 2 - 0.22) / width - 0.69;
  const fan = fanShape(count, extras.length, false, extent * 2);
  const centre = Math.min(extent - fan.right, Math.max(0, fan.left - extent));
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
      y: mat.y + sign * (mat.height / 2 + world * (3.96 + width * pose.drop)),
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
export function handHitSlots(placements: readonly Placement[], tucked: boolean, visibleBottom = Infinity) {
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
      // The replay transport owns the covered part of each card. Keep the
      // centre of the interactive area on the exposed part of the fan.
      bottom: Math.min(visibleBottom, y + halfHeight),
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
function dockedHandWidth(stage: Stage): number {
  return Math.min(maxHandWidth(stage), stage.height * 0.115);
}

/** Upright phones show the whole fan above the controls, including its rotated tips. */
export function dockedHandHeight(stage: Stage): number {
  return dockedHandWidth(stage) * (CARD_RATIO + 0.23);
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
  privateOffers: ReadonlySet<string>,
  isPlayable?: (object: PlayerObject) => boolean,
): number {
  // Keep ongoing exile permissions in place across priority changes. The
  // match still checks priority and the current offers before casting.
  const extras: { object: PlayerObject | null; zone: "command" | "exile" }[] = sideCards(
    board,
    (object) =>
      Boolean(isPlayable?.(object)) ||
      hasExilePlayMarker(object, board.seatId),
    privateOffers,
  );
  if (stage.showRoleCard) {
    // Keep partners together and never mix a role into the real hand or exile.
    const firstExile = extras.findIndex((slot) => slot.zone === "exile");
    extras.splice(firstExile < 0 ? extras.length : firstExile, 0, { object: null, zone: "command" });
  }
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
    dock ? dockedHandWidth(stage) : maxHandWidth(stage),
    (available - 2 * margin) / (left + right),
    compact ? Infinity : (stage.width * 0.485) / left,
  );
  // An upright phone has controls below the cards. Fit the lowest
  // rotated corner just above the dock. At a screen edge the fan can crop.
  const outer = fan.position(extras.length ? count + extras.length - 1 : 0);
  const angle = (Math.abs(outer.angle) * Math.PI) / 180;
  const lowerCorner = (Math.sin(angle) + CARD_RATIO * Math.cos(angle)) / 2;
  // A playback bar shifts the resting fan without switching to the compact phone layout.
  const lift = dock
    ? dock + width * (CARD_RATIO / 2 - HAND_REVEAL + outer.drop + lowerCorner)
    : (stage.handBottomInset ?? 0);
  const centre = Math.min(
    available - margin - right * width,
    Math.max(stage.width / 2, margin + left * width),
  );
  for (let index = 0; index < count + extras.length; index++) {
    const slot = index - count;
    const extra = extras[slot];
    const object = extra ? extra.object : board.hand[index] ?? null;
    const roleCard = extra?.object === null;
    const pose = fan.position(index);
    placed.push({
      key: roleCard ? board.seatId + ":role" : object?.handle ?? board.seatId + ":hand:" + index,
      kind: roleCard || object?.identity.kind === "known" ? "card" : "back",
      ...(roleCard ? { roleCard: true as const } : {}),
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

function placeSchemeDeck(
  snapshot: PlayerSnapshot, stage: Stage, placements: Placement[], focusX: number | undefined,
) {
  const game = snapshot.archenemy;
  if (!game || !snapshot.turn) return;
  const command = snapshot.zones.find(z => z.zoneType === "command");
  const schemes: { name: string; object: PlayerObject }[] = [];
  for (const card of snapshot.visibleObjects) {
    if (card.zone === command?.handle && publicFace(card) && card.identity.kind === "known" &&
        /^(?:Ongoing )?Scheme\b/i.test(card.identity.characteristics.typeLine)) {
      schemes.push({ name: card.identity.characteristics.name, object: card });
    }
  }
  // A single main phase can reveal multiple schemes. Only face-up
  // command objects are projected, including every pending scheme.
  const current = schemes.find(scheme => scheme.name === game.current)?.object;
  const alongside = schemes.filter(scheme => scheme.object !== current);
  const unit = stage.height / 32;
  const wide = focusX !== undefined && stage.width >= stage.height * 1.2;
  const width = unit * Math.min(2.22, (wide ? 9 : 6) / (1.65 + alongside.length * 1.08));
  const pitch = width * 1.08;
  // Keep both shared decks accessible when Planechase is also enabled.
  const center = focusX ?? stage.width / 2;
  const x = center + (wide ? -8.6 * unit + width : snapshot.planechase ? -5 * unit : -alongside.length * pitch / 2);
  const base = { seatId: game.seatId, zone: "pile", y: stage.height / 2,
    width, rotate: 0, kind: "graveyard" } as const;
  if (game.departed.length) placements.push({
    ...base, kind: "exile", key: "scheme:departed", scheme: "departed", object: null,
    x: x - width * .57, count: game.departed.length, order: placements.length,
  });
  placements.push({
    ...base, key: "scheme:top", scheme: current ? "current" : "deck",
    object: current ?? null, x, count: game.deckSize, order: placements.length,
  });
  alongside.forEach(({ name, object }, index) => {
    placements.push({
      ...base, key: "scheme:" + object.handle, scheme: game.ongoing.includes(name) ? "ongoing" : "current", object,
      x: x + (index + 1) * pitch, count: 1, order: placements.length,
    });
  });
}

function placePlanarDeck(
  snapshot: PlayerSnapshot, stage: Stage, placements: Placement[], focusX: number | undefined,
) {
  const game = snapshot.planechase;
  if (!game) return;
  const command = snapshot.zones.find(z => z.zoneType === "command");
  if (!command) return;
  const active = snapshot.visibleObjects.filter(object =>
    object.zone === command.handle && publicFace(object) && object.identity.kind === "known" &&
    /^(Plane|Phenomenon)\b/i.test(object.identity.characteristics.typeLine));
  if (!active.length) return;
  // Opaque handles rotate on every pass. Multiple active planes must not
  // exchange the top of the stack or the card under the pointer.
  const name = (card: PlayerObject) => card.identity.kind === "known"
    ? card.identity.characteristics.name : "";
  active.sort((a, b) => name(a) < name(b) ? -1 : name(a) > name(b) ? 1 : 0);
  const departed = game.departed ?? [];
  const unit = stage.height / 32;
  const y = stage.height / 2;
  // Reserve the discard recess before the first walk so the deck stays put.
  const width = unit * Math.min(2.35, 13 / ((active.length + 1) * CARD_RATIO + 1.6));
  const pitch = width * (CARD_RATIO + .12);
  const dieOffset = (active.length - 1) * pitch + width * CARD_RATIO / 2 + unit * .8;
  const exposed = width * .58;
  const left = exposed + width * CARD_RATIO / 2;
  const right = dieOffset + unit * .55;
  const clearance = (x: number) => placements.filter(c =>
    c.zone === "battlefield" && Math.abs(c.y - y) < (width + c.width * CARD_RATIO) / 2 &&
    c.x + c.width * CARD_RATIO / 2 > x - left &&
    c.x - c.width * CARD_RATIO / 2 < x + right).length;
  // Use the right edge of the focused mat when there is room. Keep
  // narrow screens and multi-plane encounters in the middle lane.
  const edge = unit * 9.7;
  const centerX = focusX ?? stage.width / 2;
  const positions = focusX !== undefined && stage.width >= stage.height * 1.2 && active.length === 1
    ? [centerX + edge - right, centerX - edge + left, centerX]
    : [centerX];
  const x = positions.reduce((best, candidate) =>
    clearance(candidate) < clearance(best) ? candidate : best);
  const base = { seatId: snapshot.viewerSeatId, kind: "graveyard", zone: "pile", y,
    width, rotate: 90 } as const;
  // Like exile under a graveyard, only the exposed lip accepts clicks.
  if (departed.length) placements.push({
    ...base, kind: "exile", key: "plane:departed", planar: "departed", object: null,
    x: x - exposed, count: departed.length, order: placements.length,
  });
  active.forEach((object, index) => placements.push({
    ...base, key: "plane:" + index, planar: "active", object, x: x + pitch * index,
    count: index ? 1 : Math.max(1, game.deckSize - departed.length + 1),
    order: placements.length,
  }));
  return { x: x + dieOffset, y };
}

export interface TableLayout {
  /** Navigation uses the same physical positions as the playmats. */
  slots: FixedTableSlot[];
  planarDie?: { x: number; y: number } | undefined;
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
  visualIds?: readonly (string | null)[];
};

/** Reorder a hand while keeping `faces` and `visualIds` strictly aligned. */
export function moveHandOrder(
  order: HandOrder,
  from: number,
  to: number,
): HandOrder {
  if (
    from === to ||
    from < 0 ||
    to < 0 ||
    from >= order.faces.length ||
    to >= order.faces.length
  ) {
    return order;
  }
  const shift = <T,>(items: readonly T[]): T[] => {
    const next = [...items];
    const [item] = next.splice(from, 1);
    if (item !== undefined) next.splice(to, 0, item);
    return next;
  };
  return {
    ...order,
    faces: shift(order.faces),
    ...(order.visualIds && order.visualIds.length === order.faces.length
      ? { visualIds: shift(order.visualIds) }
      : {}),
  };
}

/**
 * A new projection can issue new handles in a different order even on a pass.
 * Prefer authoritative `VisualCardId` continuity when supplied (disambiguating
 * identical printings cleanly). When both prior and current cards have
 * authoritative visual IDs, a newly arrived card with an unseen visual ID
 * always appends in received order instead of stealing a departed card's slot.
 */
function arrangeHand(
  board: SeatBoard,
  gameId: string,
  previous: HandOrder | undefined,
  visualIdOf?: (handle: string) => string | undefined,
): HandOrder | undefined {
  if (!board.hand.length || board.hand.length !== board.handCount)
    return undefined;
  const viewer = board.seatId;
  const matchingPrior =
    previous?.gameId === gameId && previous.viewer === viewer
      ? previous
      : undefined;
  const prior = matchingPrior?.faces ?? [];
  const priorVisuals = matchingPrior?.visualIds ?? [];
  const visualSlots = new Map<string, number>();
  for (let index = 0; index < priorVisuals.length; index++) {
    const vid = priorVisuals[index];
    if (vid && !visualSlots.has(vid)) {
      visualSlots.set(vid, index);
    }
  }
  const claimedVisualIndices = new Set<number>();
  const cardVisuals: (string | null)[] = [];
  const matchedByVisual: (number | undefined)[] = [];
  for (const card of board.hand) {
    if (card.identity.kind !== "known") return undefined;
    const vid = visualIdOf?.(card.handle) ?? null;
    cardVisuals.push(vid);
    const slot = vid ? visualSlots.get(vid) : undefined;
    if (slot !== undefined && !claimedVisualIndices.has(slot)) {
      claimedVisualIndices.add(slot);
      matchedByVisual.push(slot);
    } else {
      matchedByVisual.push(undefined);
    }
  }
  // Only allow face-key fallback when authoritative VisualCardId continuity is
  // unavailable on the prior slot or incoming card; never let a brand-new card
  // with an authoritative visualId steal a departed card's visual-tracked slot.
  const faceSlots = new Map<string, number[]>();
  for (let index = prior.length - 1; index >= 0; index--) {
    if (claimedVisualIndices.has(index)) continue;
    if (priorVisuals[index]) continue;
    const face = prior[index]!;
    const group = faceSlots.get(face) ?? [];
    group.push(index);
    faceSlots.set(face, group);
  }
  const ordered = [];
  for (let i = 0; i < board.hand.length; i++) {
    const card = board.hand[i]!;
    const id = card.identity;
    if (id.kind !== "known") return undefined;
    const face =
      id.printingId ??
      id.customCardRevisionId ??
      id.definitionId ??
      id.characteristics.name;
    const vid = cardVisuals[i] ?? null;
    const slot =
      matchedByVisual[i] ??
      (vid === null ? faceSlots.get(face)?.pop() : undefined) ??
      prior.length;
    ordered.push({ card, face, vid, slot });
  }
  ordered.sort((a, b) => a.slot - b.slot);
  board.hand = ordered.map(({ card }) => card);
  const faces = ordered.map(({ face }) => face);
  const visualIds = ordered.map(({ vid }) => vid);
  const hasVisuals = visualIds.some((v) => v !== null);
  if (
    faces.length === prior.length &&
    faces.every((face, i) => face === prior[i]) &&
    (!hasVisuals ||
      (visualIds.length === priorVisuals.length &&
        visualIds.every((vid, i) => vid === priorVisuals[i])))
  )
    return previous;
  return {
    gameId,
    viewer,
    faces,
    ...(hasVisuals ? { visualIds } : {}),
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

/** Public seating alone is sufficient to frame the room before the first game view. */
export function tableMats(seats: readonly string[], viewer: string, stage: Stage) {
  const { slots, roomReversed } = tablePerspective(seats, viewer);
  const height = (MAT_DEPTH * stage.height) / 32;
  const unit = height / MAT_HEIGHT;
  const width = height * PLAYMAT_ASPECT;
  const centerOffset = (MAT_CENTER * stage.height) / 32;
  // Only the outside seats of a three-abreast row need a wider gutter.
  const threeSeatPitch = width + THREE_SEAT_GAP * stage.height / 32;
  const playmats: TablePlaymatRect[] = slots.map(({ seatId, top, colOffset }) => ({
    seatId,
    x: stage.width / 2 + colOffset * (Math.abs(colOffset) === 1 ? threeSeatPitch : width + unit * 1.36),
    y: stage.height / 2 + (top ? -centerOffset : centerOffset),
    width,
    height,
    isViewer: seatId === viewer,
    seatIndex: seats.indexOf(seatId),
  }));
  return { playmats, roomReversed, slots };
}

/**
 * Order seat IDs for `fixedTableSlots` so physical team seating matches rules:
 * - 6p Emperor (`emperorPosition` 0..5 = `[Lt0L, Emp0, Lt0R, Lt1L, Emp1, Lt1R]`):
 *   maps onto `[BC, BL, TL, TC, TR, BR]` so each Emperor holds the center throne
 *   flanked by their own Lieutenants.
 * - 4p/6p Giant games and contiguous Team vs Team games place teammates
 *   side-by-side on the same side of the table facing the opposing team.
 * - Alternating Teams & FFA preserve turn order around the circle.
 */
export function tableSeatOrder(
  players: readonly Pick<
    PlayerSnapshot["players"][number],
    "seatId" | "emperorPosition" | "teamPosition" | "teamId" | "sharedTeamLife"
  >[],
): string[] {
  if (
    players.length === 6 &&
    players.every((p) => p.emperorPosition !== undefined)
  ) {
    const byPos = [...players].sort(
      (a, b) => (a.emperorPosition ?? 0) - (b.emperorPosition ?? 0),
    );
    return [
      byPos[1]!.seatId, // Team 0 Emperor -> bottom-center throne
      byPos[0]!.seatId, // Team 0 Left Lt -> bottom-left
      byPos[5]!.seatId, // Team 1 Right Lt -> top-left (facing Team 0 Left Lt)
      byPos[4]!.seatId, // Team 1 Emperor -> top-center throne
      byPos[3]!.seatId, // Team 1 Left Lt -> top-right (facing Team 0 Right Lt)
      byPos[2]!.seatId, // Team 0 Right Lt -> bottom-right
    ];
  }

  const byPosition =
    players.every((p) => p.teamPosition !== undefined)
      ? [...players].sort((a, b) => (a.teamPosition ?? 0) - (b.teamPosition ?? 0))
      : players;
  // Giant teams can join in any order. Keep each team's internal order
  // without changing turn order or grouping Alternating Teams by mistake.
  const ordered = players.every((p) => p.sharedTeamLife && p.teamId !== undefined)
    ? [...byPosition].sort((a, b) => a.teamId! - b.teamId!)
    : byPosition;

  if (
    ordered.length === 4 &&
    ordered.every((p) => p.teamId !== undefined) &&
    ordered[0]!.teamId === ordered[1]!.teamId &&
    ordered[2]!.teamId === ordered[3]!.teamId &&
    ordered[0]!.teamId !== ordered[2]!.teamId
  ) {
    // fixedTableSlots(4) = [BL, TL, TR, BR]; put Team A on [BL, BR] and Team B on [TL, TR].
    return [
      ordered[0]!.seatId,
      ordered[3]!.seatId,
      ordered[2]!.seatId,
      ordered[1]!.seatId,
    ];
  }

  if (
    ordered.length === 6 &&
    ordered.every((p) => p.teamId !== undefined) &&
    ordered[0]!.teamId === ordered[1]!.teamId &&
    ordered[1]!.teamId === ordered[2]!.teamId &&
    ordered[3]!.teamId === ordered[4]!.teamId &&
    ordered[4]!.teamId === ordered[5]!.teamId &&
    ordered[0]!.teamId !== ordered[3]!.teamId
  ) {
    // fixedTableSlots(6) = [BC, BL, TL, TC, TR, BR]; Team A on near side, Team B on far side.
    return [
      ordered[1]!.seatId,
      ordered[0]!.seatId,
      ordered[5]!.seatId,
      ordered[4]!.seatId,
      ordered[3]!.seatId,
      ordered[2]!.seatId,
    ];
  }

  return ordered.map((p) => p.seatId);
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
  groupState?: (object: PlayerObject) => string,
  visualIdOf?: (handle: string) => string | undefined,
): TableLayout {
  const seats = tableSeatOrder(snapshot.players);
  const { playmats, roomReversed, slots } = tableMats(seats, snapshot.viewerSeatId, stage);
  const boards = new Map(
    seats.map((seatId) => [seatId, seatBoard(snapshot, seatId)]),
  );
  // The server shuffles unordered zones by opaque handle on every revision.
  // Keep visible rows stable across taps without carrying old action handles.
  const faceKey = ({ identity }: PlayerObject) => identity.kind === "known"
    ? identity.printingId ?? identity.customCardRevisionId ?? identity.definitionId ?? identity.characteristics.name
    : "";
  // Combat lists follow declarations. Use that public order for matching
  // creatures even after a blocker dies and its link disappears.
  const combatRank = new Map<string, number>();
  for (const { attacker } of snapshot.combat?.attackers ?? [])
    combatRank.set(attacker, combatRank.size);
  for (const { blocker } of snapshot.combat?.blockers ?? [])
    if (!combatRank.has(blocker)) combatRank.set(blocker, combatRank.size);
  for (const board of boards.values()) {
    for (const row of [board.lands, board.front, board.others, board.command]) {
      row.sort((left, right) => {
        const a = faceKey(left);
        const b = faceKey(right);
        if (a !== b) return a < b ? -1 : 1;
        if (row === board.front && combatRank.size) {
          return (combatRank.get(left.handle) ?? combatRank.size) -
            (combatRank.get(right.handle) ?? combatRank.size);
        }
        // Keep land slots & group ordering independent of tapped state even in
        // crowded mana rows so ordinary taps and reversible staged mana taps
        // rotate cleanly in place without swapping visible copies.
        return 0;
      });
    }
  }
  const placements: Placement[] = [];
  const isOverview = view.kind === "overview";
  // A committed arrow still needs a distinct endpoint after the draft
  // selection clears, including for matching tokens and folded lands.
  const targeted = new Set(snapshot.stack.flatMap(entry =>
    entry.targets.flatMap(target => target.kind === "object" ? [target.handle] : [])));
  const groupKey = targeted.size ? (card: PlayerObject) =>
    targeted.has(card.handle) ? `target:${card.handle}` : groupState?.(card) ?? "" : groupState;
  for (const mat of playmats) {
    const { seatId } = mat;
    const top = mat.y < stage.height / 2;
    const board = boards.get(seatId)!;
    placeBoard(board, mat, top, placements, snapshot.turn?.phase === "combat", !!seatPets?.get(seatId), groupKey);
    if (!mat.isViewer) placeOpponentHand(board, mat, top, placements);
  }

  const focusX = view.kind === "seat"
    ? playmats.find(mat => mat.seatId === view.seatId)?.x : undefined;
  const planarDie = placePlanarDeck(snapshot, stage, placements, focusX);
  placeSchemeDeck(snapshot, stage, placements, focusX);
  const viewer = boards.get(snapshot.viewerSeatId);
  const handOrder = viewer
    ? arrangeHand(viewer, snapshot.basis.gameId, previousHand, visualIdOf)
    : undefined;
  const shown = viewer
    ? placeHand(viewer, stage, placements, clearBottom,
        new Set(snapshot.castOffers?.map(offer => offer.source)), isPlayable)
    : 0;
  return {
    placements,
    planarDie,
    handOrder,
    slots,
    roomReversed,
    playmats,
    clearBottom: Math.max(clearBottom, stage.handBottomInset ?? 0, shown ? shown + 3 : 17),
    focusedSeatId: isOverview ? null : view.seatId,
    tilted: !isOverview,
  };
}

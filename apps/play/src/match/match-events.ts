import type {
  PlayerObject,
  PlayerSnapshot,
  PlayerZone,
} from "@spellwake/application-contracts";
import type { BoardWipeVariant, DepartureKind, VfxImpactTier } from "@spellwake/game-scene";
import { combatStrikes, confirmedLines } from "./combat-lines";
import type { ReconciledMovementFrame } from "./movement-reconciler";

export type MatchEventTarget =
  | { kind: "card"; handle: string }
  | { kind: "seat"; seatId: string }
  | { kind: "center" };

export type MatchCombatStrike = {
  attacker: string;
  target: { seat: string } | { card: string };
  power: number;
  blocked: boolean;
};

/** One card leaving in a board wipe, with where it actually went. */
export type MatchDepartureItem = {
  handle: string;
  ownerSeatId: string;
  /** rip: graveyard, burn: exile, hand / library: returned. */
  departure: DepartureKind;
};

export type MatchFeedbackEvent =
  | { kind: "shuffle" }
  | { kind: "draw"; count: number; isViewer: boolean }
  | {
      kind: "tap";
      handles: readonly string[];
      isMana: boolean;
      colorHex: number;
      isViewer: boolean;
    }
  | {
      kind: "card-enter";
      handle: string;
      colorHex: number;
      impactTier: VfxImpactTier;
      isLand: boolean;
      isViewer: boolean;
    }
  | {
      kind: "spell-cast";
      controllerSeatId: string;
      sourceHandle: string | null;
      target: MatchEventTarget;
      colorHex: number;
      isAbility: boolean;
      impactTier: VfxImpactTier;
    }
  | { kind: "stack-resolve"; colorHex: number }
  | { kind: "counterspell"; target: MatchEventTarget }
  | { kind: "attack-declare"; count: number }
  | {
      kind: "combat-strikes";
      strikes: readonly MatchCombatStrike[];
      blockerCounterStrikes: readonly { from: string; to: string; power: number }[];
    }
  | {
      kind: "damage-hit";
      target: MatchEventTarget;
      amount: number;
      impactTier: VfxImpactTier;
      fromCombat: boolean;
    }
  | { kind: "life-gain"; seatId: string; amount: number }
  | {
      kind: "card-destroy";
      handles: readonly string[];
      colorHex: number;
      impactTier: VfxImpactTier;
    }
  | {
      kind: "card-exile";
      handles: readonly string[];
      impactTier: VfxImpactTier;
    }
  | { kind: "card-bounce"; items: readonly { handle: string; ownerSeatId: string }[] }
  | { kind: "card-tuck"; items: readonly { handle: string; ownerSeatId: string }[] }
  | {
      kind: "board-wipe";
      variant: BoardWipeVariant;
      handles: readonly string[];
      /** Each card's own departure, so a wipe tears or burns exactly what it did. */
      items: readonly MatchDepartureItem[];
    }
  | {
      kind: "turn-start";
      seatId: string;
      colorHex: number;
      isViewer: boolean;
    }
  | { kind: "dice-roll" }
  | { kind: "game-end"; outcome: "victory" | "defeat" };

type BattlefieldRecord = {
  handle: string;
  visualId?: string | undefined;
  ownerSeatId: string;
  controllerSeatId: string | null;
  name: string | null;
  tapped: boolean;
  damageMarked: number;
  isLand: boolean;
  isCreature: boolean;
  power: number;
  colorHex: number;
  impactTier: VfxImpactTier;
};

type StackRecord = {
  handle: string;
  visualId?: string | undefined;
  controllerSeatId: string;
  sourceObject: string | null;
  sourceName: string | null;
  sourceOwnerSeatId: string | null;
  isAbility: boolean;
  isPermanentSpell: boolean;
  colorHex: number;
  impactTier: VfxImpactTier;
  targets: readonly { kind: "object" | "seat" | "stack"; id: string }[];
};

type SeatRecord = {
  life: number;
  handCount: number;
  libraryCount: number;
  manaTotal: number;
  graveyardCount: number;
  exileCount: number;
};

export interface MatchEventCursor {
  readonly sessionKey: string;
  readonly sequence: bigint;
  readonly opening: boolean;
  readonly viewerHandFaces: string;
  readonly stagedMana: number;
  readonly striking: boolean;
  readonly turnKey: string | null;
  readonly hasResult: boolean;
  readonly planarRolls: number;
  readonly seats: ReadonlyMap<string, SeatRecord>;
  readonly battlefield: ReadonlyMap<string, BattlefieldRecord>;
  readonly stack: ReadonlyMap<string, StackRecord>;
  readonly attackers: ReadonlySet<string>;
  readonly confirmedCombat: readonly ReturnType<typeof confirmedLines>[number][];
  readonly graveyardFaces: ReadonlyMap<string, number>;
  readonly exileFaces: ReadonlyMap<string, number>;
  readonly commandFaces: ReadonlyMap<string, number>;
  readonly handFaces: ReadonlyMap<string, number>;
}

const COLOR_HEX: Record<string, number> = {
  white: 0xf3e8cb,
  blue: 0x6bc4ff,
  black: 0xa57ad6,
  red: 0xf2734f,
  green: 0x68cc84,
};
const GOLD_HEX = 0xe7cf9f;
const COLORLESS_HEX = 0xd2dce6;
const DESTROY_HEX = 0xe85a3c;

export function objectColorHex(object: PlayerObject | undefined): number {
  const colors = object?.publicProperties?.colors ?? [];
  if (colors.length === 0) return GOLD_HEX;
  if (colors.length === 1) return COLOR_HEX[colors[0]!] ?? COLORLESS_HEX;
  return GOLD_HEX;
}

function parseIntSafe(value: string | null | undefined): number {
  if (!value) return 0;
  const parsed = Number.parseInt(value, 10);
  return Number.isFinite(parsed) ? parsed : 0;
}

function permanentImpactTier(object: PlayerObject): VfxImpactTier {
  const props = object.publicProperties;
  if (!props) return "standard";
  if (props.cardTypes.includes("land") && !props.cardTypes.includes("creature")) {
    return "subtle";
  }
  const power = parseIntSafe(props.power);
  const isLegendary = props.supertypes.includes("legendary");
  const isPlaneswalker = props.cardTypes.includes("planeswalker");
  if (power >= 8 || (isLegendary && power >= 6)) return "epic";
  if (power >= 5 || isPlaneswalker || isLegendary) return "heavy";
  return "standard";
}

function highestTier(tiers: readonly VfxImpactTier[]): VfxImpactTier {
  const order: Record<VfxImpactTier, number> = {
    subtle: 0,
    standard: 1,
    heavy: 2,
    epic: 3,
  };
  let best: VfxImpactTier = "standard";
  for (const tier of tiers) {
    if (order[tier] > order[best]) best = tier;
  }
  return best;
}

function faceKey(ownerSeatId: string, name: string): string {
  return `${ownerSeatId}\u0000${name}`;
}

function zoneCount(zone: PlayerZone): number {
  if (zone.visibility === "hidden") return parseIntSafe(zone.hiddenCount);
  if (zone.visibility === "mixed") {
    return zone.objects.length + parseIntSafe(zone.hiddenCount);
  }
  return zone.objects.length;
}

function addFaceCount(map: Map<string, number>, ownerSeatId: string, name: string | null): void {
  if (!name) return;
  const key = faceKey(ownerSeatId, name);
  map.set(key, (map.get(key) ?? 0) + 1);
}

function subtractFaceCounts(
  next: ReadonlyMap<string, number>,
  prev: ReadonlyMap<string, number>,
): Map<string, number> {
  const delta = new Map<string, number>();
  for (const [key, count] of next) {
    const diff = count - (prev.get(key) ?? 0);
    if (diff > 0) delta.set(key, diff);
  }
  return delta;
}

function consumeFace(delta: Map<string, number>, key: string | null): boolean {
  if (!key) return false;
  const remaining = delta.get(key) ?? 0;
  if (remaining <= 0) return false;
  delta.set(key, remaining - 1);
  return true;
}

function buildCursor(
  snapshot: PlayerSnapshot,
  stagedMana: number,
  hasResult: boolean,
  movementFrame?: ReconciledMovementFrame | undefined,
): MatchEventCursor {
  const sessionKey = [
    snapshot.basis.gameId,
    snapshot.basis.contextId,
    snapshot.basis.epoch,
    snapshot.viewerSeatId,
  ].join("/");

  const zoneByHandle = new Map(snapshot.zones.map((z) => [z.handle, z]));
  const objectByHandle = new Map(snapshot.visibleObjects.map((o) => [o.handle, o]));

  const graveyardCountBySeat = new Map<string, number>();
  const exileCountBySeat = new Map<string, number>();
  for (const zone of snapshot.zones) {
    if (zone.zoneType === "graveyard" && zone.ownerSeatId) {
      graveyardCountBySeat.set(
        zone.ownerSeatId,
        (graveyardCountBySeat.get(zone.ownerSeatId) ?? 0) + zoneCount(zone),
      );
    } else if (zone.zoneType === "exile") {
      if (zone.ownerSeatId) {
        exileCountBySeat.set(
          zone.ownerSeatId,
          (exileCountBySeat.get(zone.ownerSeatId) ?? 0) + zoneCount(zone),
        );
      } else {
        // Shared exile zone: attribute visible objects to owners.
        if (zone.visibility !== "hidden") {
          for (const handle of zone.objects) {
            const obj = objectByHandle.get(handle);
            if (!obj) continue;
            exileCountBySeat.set(
              obj.ownerSeatId,
              (exileCountBySeat.get(obj.ownerSeatId) ?? 0) + 1,
            );
          }
        }
      }
    }
  }

  const seats = new Map<string, SeatRecord>();
  for (const seat of snapshot.players) {
    const manaTotal = seat.manaPool.reduce(
      (sum, entry) => sum + parseIntSafe(entry.amount),
      0,
    );
    seats.set(seat.seatId, {
      life: parseIntSafe(seat.life),
      handCount: parseIntSafe(seat.handCount),
      libraryCount: parseIntSafe(seat.libraryCount),
      manaTotal,
      graveyardCount: graveyardCountBySeat.get(seat.seatId) ?? 0,
      exileCount: exileCountBySeat.get(seat.seatId) ?? 0,
    });
  }

  const battlefield = new Map<string, BattlefieldRecord>();
  const graveyardFaces = new Map<string, number>();
  const exileFaces = new Map<string, number>();
  const commandFaces = new Map<string, number>();
  const handFaces = new Map<string, number>();
  const viewerHandNames: string[] = [];

  for (const obj of snapshot.visibleObjects) {
    const zoneType = zoneByHandle.get(obj.zone)?.zoneType;
    const name =
      obj.identity.kind === "known" ? obj.identity.characteristics.name : null;

    if (zoneType === "battlefield") {
      const cardTypes = obj.publicProperties?.cardTypes ?? [];
      battlefield.set(obj.handle, {
        handle: obj.handle,
        visualId: movementFrame?.objectVisualIds.get(obj.handle),
        ownerSeatId: obj.ownerSeatId,
        controllerSeatId: obj.controllerSeatId,
        name,
        tapped: obj.tapped,
        damageMarked: parseIntSafe(obj.damageMarked),
        isLand: cardTypes.includes("land") && !cardTypes.includes("creature"),
        isCreature: cardTypes.includes("creature"),
        power: parseIntSafe(obj.publicProperties?.power),
        colorHex: objectColorHex(obj),
        impactTier: permanentImpactTier(obj),
      });
    } else if (zoneType === "graveyard") {
      addFaceCount(graveyardFaces, obj.ownerSeatId, name);
    } else if (zoneType === "exile") {
      addFaceCount(exileFaces, obj.ownerSeatId, name);
    } else if (zoneType === "command") {
      addFaceCount(commandFaces, obj.ownerSeatId, name);
    } else if (zoneType === "hand") {
      addFaceCount(handFaces, obj.ownerSeatId, name);
      if (obj.ownerSeatId === snapshot.viewerSeatId && name) {
        viewerHandNames.push(name);
      }
    }
  }

  const stack = new Map<string, StackRecord>();
  for (const entry of snapshot.stack) {
    if (entry.awaitingPayment) continue;
    const sourceObj = entry.sourceObject
      ? objectByHandle.get(entry.sourceObject)
      : undefined;
    const sourceZone = sourceObj ? zoneByHandle.get(sourceObj.zone)?.zoneType : undefined;
    const isAbility = Boolean(entry.copyOf) || (sourceZone !== undefined && sourceZone !== "stack");
    const cardTypes = sourceObj?.publicProperties?.cardTypes ?? [];
    const isPermanentSpell =
      !isAbility &&
      cardTypes.some((type) =>
        type === "creature" ||
        type === "artifact" ||
        type === "enchantment" ||
        type === "planeswalker" ||
        type === "battle",
      );
    stack.set(entry.handle, {
      handle: entry.handle,
      visualId: movementFrame?.stackVisualIds.get(entry.handle),
      controllerSeatId: entry.controllerSeatId,
      sourceObject: entry.sourceObject,
      sourceName:
        sourceObj?.identity.kind === "known"
          ? sourceObj.identity.characteristics.name
          : null,
      sourceOwnerSeatId: sourceObj?.ownerSeatId ?? null,
      isAbility,
      isPermanentSpell,
      colorHex: objectColorHex(sourceObj),
      impactTier: sourceObj ? permanentImpactTier(sourceObj) : "standard",
      targets: entry.targets.map((target) => ({
        kind: target.kind,
        id: target.kind === "seat" ? target.seatId : target.handle,
      })),
    });
  }

  const attackers = new Set<string>(
    (snapshot.combat?.attackers ?? []).map((entry) => entry.attacker),
  );
  const confirmedCombat = snapshot.combat ? confirmedLines(snapshot.combat) : [];
  const striking =
    snapshot.turn?.step === "combat-damage" &&
    !snapshot.decisions.some((choice) => choice.domain.kind === "combat-damage");

  const turnKey = snapshot.turn
    ? `${snapshot.turn.number}:${snapshot.turn.activeSeatIds.join(",")}`
    : null;
  const planarRolls = snapshot.planechase?.rollsThisTurn ?? 0;

  return {
    sessionKey,
    sequence: BigInt(snapshot.throughEventSequence),
    opening: !snapshot.turn,
    viewerHandFaces: viewerHandNames.sort().join("|"),
    stagedMana,
    striking,
    turnKey,
    hasResult,
    planarRolls,
    seats,
    battlefield,
    stack,
    attackers,
    confirmedCombat,
    graveyardFaces,
    exileFaces,
    commandFaces,
    handFaces,
  };
}

/**
 * Derive deterministic 3D animation and audio cues by diffing two consecutive
 * `PlayerSnapshot` frames. Never fabricates events on initial mount, session
 * switch, or replay rewind.
 */
export function diffMatchFeedback(
  prev: MatchEventCursor | null,
  snapshot: PlayerSnapshot,
  options?: {
    stagedMana?: number | undefined;
    outcome?: "victory" | "defeat" | null | undefined;
    movementFrame?: ReconciledMovementFrame | undefined;
  },
): { cursor: MatchEventCursor; events: MatchFeedbackEvent[] } {
  const stagedMana = options?.stagedMana ?? 0;
  const outcome = options?.outcome ?? null;
  const movementFrame =
    options?.movementFrame?.toEventSequence === snapshot.throughEventSequence
      ? options.movementFrame
      : undefined;
  const next = buildCursor(snapshot, stagedMana, outcome !== null, movementFrame);
  const events: MatchFeedbackEvent[] = [];

  // First snapshot or different game/epoch/seat: seed silently (except initial opening deal).
  if (!prev || prev.sessionKey !== next.sessionKey) {
    const viewer = next.seats.get(snapshot.viewerSeatId);
    if (next.opening && viewer && viewer.handCount > 0) {
      events.push({ kind: "shuffle" });
    }
    return { cursor: next, events };
  }

  // Game outcome transition fires even if the snapshot sequence did not advance.
  if (!prev.hasResult && outcome) {
    events.push({ kind: "game-end", outcome });
  }

  // Replay rewind: reset cursor cleanly without firing backwards cues.
  if (next.sequence < prev.sequence) {
    return { cursor: next, events };
  }

  // Opening hand mulligan / fresh deal.
  if (next.opening) {
    const viewer = next.seats.get(snapshot.viewerSeatId);
    const prevViewer = prev.seats.get(snapshot.viewerSeatId);
    if (
      viewer &&
      prevViewer &&
      viewer.handCount > 0 &&
      next.viewerHandFaces !== prev.viewerHandFaces &&
      viewer.handCount >= prevViewer.handCount
    ) {
      events.push({ kind: "shuffle" });
    }
    return { cursor: next, events };
  }

  // Local mana staging tap while on the same server sequence.
  if (next.sequence === prev.sequence) {
    if (next.stagedMana > prev.stagedMana) {
      events.push({
        kind: "tap",
        handles: [],
        isMana: true,
        colorHex: GOLD_HEX,
        isViewer: true,
      });
    }
    return { cursor: next, events };
  }

  const viewerSeatId = snapshot.viewerSeatId;
  const nextZoneByHandle = new Map(snapshot.zones.map((z) => [z.handle, z.zoneType]));
  const nextObjectByHandle = new Map(snapshot.visibleObjects.map((o) => [o.handle, o]));
  // Translate stationary handles across opaque handle rotations via VisualCardId
  // and server handleContinuity so rotated permanents never fire false departures/entries!
  const nextBfByVisual = new Map<string, BattlefieldRecord>();
  for (const rec of next.battlefield.values()) {
    if (rec.visualId) nextBfByVisual.set(rec.visualId, rec);
  }
  const prevBfByVisual = new Map<string, BattlefieldRecord>();
  for (const rec of prev.battlefield.values()) {
    if (rec.visualId) prevBfByVisual.set(rec.visualId, rec);
  }
  const nextStackByVisual = new Map<string, StackRecord>();
  for (const rec of next.stack.values()) {
    if (rec.visualId) nextStackByVisual.set(rec.visualId, rec);
  }
  const prevStackByVisual = new Map<string, StackRecord>();
  for (const rec of prev.stack.values()) {
    if (rec.visualId) prevStackByVisual.set(rec.visualId, rec);
  }
  const rotatedHandleMap = new Map<string, string>();
  for (const link of snapshot.movements?.handleContinuity ?? []) {
    rotatedHandleMap.set(link.previousHandle, link.currentHandle);
  }
  const resolveRotatedHandle = (oldHandle: string): string => {
    const direct = rotatedHandleMap.get(oldHandle);
    if (direct) return direct;
    const prevRec = prev.battlefield.get(oldHandle);
    if (prevRec?.visualId) {
      const nextRec = nextBfByVisual.get(prevRec.visualId);
      if (nextRec) return nextRec.handle;
    }
    return oldHandle;
  };
  const matchPrevBf = (nextRec: BattlefieldRecord): BattlefieldRecord | undefined =>
    prev.battlefield.get(nextRec.handle) ??
    (nextRec.visualId ? prevBfByVisual.get(nextRec.visualId) : undefined);
  const matchNextBf = (prevRec: BattlefieldRecord): BattlefieldRecord | undefined =>
    next.battlefield.get(prevRec.handle) ??
    (prevRec.visualId ? nextBfByVisual.get(prevRec.visualId) : undefined);
  const matchPrevStack = (nextRec: StackRecord): StackRecord | undefined =>
    prev.stack.get(nextRec.handle) ??
    (nextRec.visualId ? prevStackByVisual.get(nextRec.visualId) : undefined);
  const matchNextStack = (prevRec: StackRecord): StackRecord | undefined =>
    next.stack.get(prevRec.handle) ??
    (prevRec.visualId ? nextStackByVisual.get(prevRec.visualId) : undefined);

  // 1. Turn start & Planechase planar die rolls.
  if (next.turnKey && next.turnKey !== prev.turnKey && snapshot.turn) {
    const activeSeat = snapshot.turn.activeSeatIds[0];
    if (activeSeat) {
      events.push({
        kind: "turn-start",
        seatId: activeSeat,
        colorHex: activeSeat === viewerSeatId ? GOLD_HEX : 0x8fb5d9,
        isViewer: activeSeat === viewerSeatId,
      });
    }
  }
  if (
    next.planarRolls > 0 &&
    (next.planarRolls > prev.planarRolls || next.turnKey !== prev.turnKey)
  ) {
    events.push({ kind: "dice-roll" });
  }

  // 2. Draws.
  const viewerPrev = prev.seats.get(viewerSeatId);
  const viewerNext = next.seats.get(viewerSeatId);
  if (
    viewerPrev &&
    viewerNext &&
    viewerNext.handCount > viewerPrev.handCount &&
    viewerNext.libraryCount < viewerPrev.libraryCount
  ) {
    events.push({
      kind: "draw",
      count: viewerNext.handCount - viewerPrev.handCount,
      isViewer: true,
    });
  }

  // 3. New attackers declared.
  let newAttackers = 0;
  for (const attacker of next.attackers) {
    if (!prev.attackers.has(attacker)) newAttackers += 1;
  }
  if (newAttackers > 0) {
    events.push({ kind: "attack-declare", count: newAttackers });
  }

  // 4. Combat damage strikes (entering combat-damage without pending assignment).
  const enteredCombatDamage = next.striking && !prev.striking;
  if (enteredCombatDamage) {
    const lines =
      next.confirmedCombat.length > 0 ? next.confirmedCombat : prev.confirmedCombat;
    const rawStrikes = combatStrikes(lines);
    const blockedSet = new Set(
      lines
        .filter((line) => line.tone === "gold" && line.to.startsWith("card:"))
        .map((line) => resolveRotatedHandle(line.to.slice(5))),
    );
    const strikes: MatchCombatStrike[] = rawStrikes.map((strike) => {
      const attacker = resolveRotatedHandle(strike.attacker);
      const target =
        "card" in strike.target
          ? { card: resolveRotatedHandle(strike.target.card) }
          : strike.target;
      const bf =
        next.battlefield.get(attacker) ??
        prev.battlefield.get(strike.attacker);
      return {
        attacker,
        target,
        power: Math.max(1, bf?.power ?? 1),
        blocked: blockedSet.has(attacker),
      };
    });
    const blockerCounterStrikes = lines
      .filter(
        (line) =>
          line.tone === "gold" &&
          line.from.startsWith("card:") &&
          line.to.startsWith("card:"),
      )
      .map((line) => {
        const rawBlocker = line.from.slice(5);
        const blocker = resolveRotatedHandle(rawBlocker);
        const bf =
          next.battlefield.get(blocker) ?? prev.battlefield.get(rawBlocker);
        return {
          from: blocker,
          to: resolveRotatedHandle(line.to.slice(5)),
          power: Math.max(1, bf?.power ?? 1),
        };
      });
    if (strikes.length > 0 || blockerCounterStrikes.length > 0) {
      events.push({
        kind: "combat-strikes",
        strikes,
        blockerCounterStrikes,
      });
    }
  }

  // 5. Battlefield departures: classify each into destroy / exile / bounce or board-wipe!
  const departed: BattlefieldRecord[] = [];
  for (const [, record] of prev.battlefield) {
    if (!matchNextBf(record)) {
      departed.push(record);
    }
  }

  const entered: BattlefieldRecord[] = [];
  for (const [, record] of next.battlefield) {
    if (!matchPrevBf(record)) {
      entered.push(record);
    }
  }

  let triggeredBoardWipe = false;
  if (departed.length > 0) {
    const exileFaceDelta = subtractFaceCounts(next.exileFaces, prev.exileFaces);
    const graveyardFaceDelta = subtractFaceCounts(
      next.graveyardFaces,
      prev.graveyardFaces,
    );
    const commandFaceDelta = subtractFaceCounts(next.commandFaces, prev.commandFaces);
    const handFaceDelta = subtractFaceCounts(next.handFaces, prev.handFaces);

    const remainingExileBySeat = new Map<string, number>();
    const remainingHandBounceBySeat = new Map<string, number>();
    const remainingLibraryTuckBySeat = new Map<string, number>();
    for (const [seatId, nextSeat] of next.seats) {
      const prevSeat = prev.seats.get(seatId);
      if (!prevSeat) continue;
      const exileGain = nextSeat.exileCount - prevSeat.exileCount;
      if (exileGain > 0) remainingExileBySeat.set(seatId, exileGain);
      const libDrop = Math.max(0, prevSeat.libraryCount - nextSeat.libraryCount);
      const nonDrawHandGain = Math.max(0, nextSeat.handCount - prevSeat.handCount - libDrop);
      if (nonDrawHandGain > 0) remainingHandBounceBySeat.set(seatId, nonDrawHandGain);
      const libGain = Math.max(0, nextSeat.libraryCount - prevSeat.libraryCount);
      if (libGain > 0) remainingLibraryTuckBySeat.set(seatId, libGain);
    }

    const destroyed: BattlefieldRecord[] = [];
    const exiled: BattlefieldRecord[] = [];
    const bounced: BattlefieldRecord[] = [];
    const tucked: BattlefieldRecord[] = [];

    for (const rec of departed) {
      const directObj = nextObjectByHandle.get(rec.handle);
      const directZone = directObj ? nextZoneByHandle.get(directObj.zone) : undefined;
      const key = rec.name ? faceKey(rec.ownerSeatId, rec.name) : null;

      if (directZone === "exile") {
        exiled.push(rec);
        consumeFace(exileFaceDelta, key);
        continue;
      }
      if (directZone === "graveyard") {
        destroyed.push(rec);
        consumeFace(graveyardFaceDelta, key);
        continue;
      }
      if (directZone === "hand") {
        bounced.push(rec);
        consumeFace(handFaceDelta, key);
        continue;
      }
      if (directZone === "library") {
        tucked.push(rec);
        continue;
      }
      if (directZone === "command") {
        const exileLeft = remainingExileBySeat.get(rec.ownerSeatId) ?? 0;
        if (exileLeft > 0) {
          exiled.push(rec);
          remainingExileBySeat.set(rec.ownerSeatId, exileLeft - 1);
        } else {
          destroyed.push(rec);
        }
        consumeFace(commandFaceDelta, key);
        continue;
      }

      if (consumeFace(exileFaceDelta, key)) {
        exiled.push(rec);
        const left = remainingExileBySeat.get(rec.ownerSeatId) ?? 0;
        if (left > 0) remainingExileBySeat.set(rec.ownerSeatId, left - 1);
      } else if (consumeFace(graveyardFaceDelta, key)) {
        destroyed.push(rec);
      } else if (consumeFace(handFaceDelta, key)) {
        bounced.push(rec);
        const left = remainingHandBounceBySeat.get(rec.ownerSeatId) ?? 0;
        if (left > 0) remainingHandBounceBySeat.set(rec.ownerSeatId, left - 1);
      } else if (consumeFace(commandFaceDelta, key)) {
        destroyed.push(rec);
      } else {
        const exileLeft = remainingExileBySeat.get(rec.ownerSeatId) ?? 0;
        const handLeft = remainingHandBounceBySeat.get(rec.ownerSeatId) ?? 0;
        const libLeft = remainingLibraryTuckBySeat.get(rec.ownerSeatId) ?? 0;
        if (exileLeft > 0) {
          exiled.push(rec);
          remainingExileBySeat.set(rec.ownerSeatId, exileLeft - 1);
        } else if (handLeft > 0) {
          bounced.push(rec);
          remainingHandBounceBySeat.set(rec.ownerSeatId, handLeft - 1);
        } else if (libLeft > 0) {
          tucked.push(rec);
          remainingLibraryTuckBySeat.set(rec.ownerSeatId, libLeft - 1);
        } else {
          destroyed.push(rec);
        }
      }
    }

    // 3+ permanents leaving simultaneously is a board wipe (except pure combat trades).
    const allCombatDeaths =
      (enteredCombatDamage || prev.striking) &&
      exiled.length === 0 &&
      bounced.length === 0 &&
      tucked.length === 0 &&
      destroyed.every((rec) => rec.isCreature);

    if (departed.length >= 3 && !allCombatDeaths) {
      triggeredBoardWipe = true;
      const bounceTotal = bounced.length + tucked.length;
      const variant: BoardWipeVariant =
        exiled.length >= destroyed.length && exiled.length >= bounceTotal
          ? "exile"
          : bounceTotal > destroyed.length
            ? "bounce"
            : "destroy";
      const departureOf = new Map<string, DepartureKind>();
      for (const rec of destroyed) departureOf.set(rec.handle, "rip");
      for (const rec of exiled) departureOf.set(rec.handle, "burn");
      for (const rec of bounced) departureOf.set(rec.handle, "hand");
      for (const rec of tucked) departureOf.set(rec.handle, "library");
      events.push({
        kind: "board-wipe",
        variant,
        handles: departed.map((rec) => rec.handle),
        items: departed.map((rec) => ({
          handle: rec.handle,
          ownerSeatId: rec.ownerSeatId,
          departure: departureOf.get(rec.handle) ?? "rip",
        })),
      });
    } else {
      if (destroyed.length > 0) {
        events.push({
          kind: "card-destroy",
          handles: destroyed.map((rec) => rec.handle),
          colorHex:
            destroyed.length === 1 && destroyed[0]!.colorHex !== GOLD_HEX
              ? destroyed[0]!.colorHex
              : DESTROY_HEX,
          impactTier: highestTier(destroyed.map((rec) => rec.impactTier)),
        });
      }
      if (exiled.length > 0) {
        events.push({
          kind: "card-exile",
          handles: exiled.map((rec) => rec.handle),
          impactTier: highestTier(exiled.map((rec) => rec.impactTier)),
        });
      }
      if (bounced.length > 0) {
        events.push({
          kind: "card-bounce",
          items: bounced.map((rec) => ({
            handle: rec.handle,
            ownerSeatId: rec.ownerSeatId,
          })),
        });
      }
      if (tucked.length > 0) {
        events.push({
          kind: "card-tuck",
          items: tucked.map((rec) => ({
            handle: rec.handle,
            ownerSeatId: rec.ownerSeatId,
          })),
        });
      }
    }
  }

  // 6. Permanents entering the battlefield.
  for (const rec of entered) {
    events.push({
      kind: "card-enter",
      handle: rec.handle,
      colorHex: rec.colorHex,
      impactTier: rec.impactTier,
      isLand: rec.isLand,
      isViewer: rec.controllerSeatId === viewerSeatId,
    });
  }

  // 7. Stack additions (spells cast & triggered/activated abilities).
  for (const [, entry] of next.stack) {
    if (matchPrevStack(entry)) continue;
    const firstTarget = entry.targets[0];
    const target: MatchEventTarget = !firstTarget
      ? { kind: "center" }
      : firstTarget.kind === "seat"
        ? { kind: "seat", seatId: firstTarget.id }
        : firstTarget.kind === "object"
          ? { kind: "card", handle: firstTarget.id }
          : { kind: "center" };
    events.push({
      kind: "spell-cast",
      controllerSeatId: entry.controllerSeatId,
      sourceHandle: entry.sourceObject,
      target,
      colorHex: entry.colorHex,
      isAbility: entry.isAbility,
      impactTier: entry.impactTier,
    });
  }

  // 8. Stack removals: distinguish counterspell vs normal resolution.
  const removedStack: StackRecord[] = [];
  for (const [, entry] of prev.stack) {
    if (!matchNextStack(entry)) removedStack.push(entry);
  }
  if (removedStack.length > 0) {
    const targetedByRemoved = new Set<string>();
    for (const item of removedStack) {
      for (const t of item.targets) {
        if (t.kind === "stack") targetedByRemoved.add(t.id);
      }
    }

    const enteredNames = new Set(
      entered
        .filter((rec) => rec.name)
        .map((rec) => faceKey(rec.ownerSeatId, rec.name!)),
    );
    const graveyardDelta = subtractFaceCounts(next.graveyardFaces, prev.graveyardFaces);
    const exileDelta = subtractFaceCounts(next.exileFaces, prev.exileFaces);

    let emittedCounter = false;
    let emittedResolve = false;
    for (const item of removedStack) {
      const sourceKey =
        item.sourceName && item.sourceOwnerSeatId
          ? faceKey(item.sourceOwnerSeatId, item.sourceName)
          : null;
      const permanentWentToBin =
        item.isPermanentSpell &&
        sourceKey !== null &&
        !enteredNames.has(sourceKey) &&
        ((graveyardDelta.get(sourceKey) ?? 0) > 0 || (exileDelta.get(sourceKey) ?? 0) > 0);
      const wasCountered = targetedByRemoved.has(item.handle) || permanentWentToBin;

      if (wasCountered && !emittedCounter) {
        emittedCounter = true;
        events.push({ kind: "counterspell", target: { kind: "center" } });
      } else if (
        !wasCountered &&
        !item.isAbility &&
        !emittedResolve &&
        !triggeredBoardWipe &&
        entered.length === 0
      ) {
        emittedResolve = true;
        events.push({ kind: "stack-resolve", colorHex: item.colorHex });
      }
    }
  }

  // 9. Taps (excluding newly declared attackers so attacks don't double-sound as taps).
  const newlyTappedViewer: BattlefieldRecord[] = [];
  const newlyTappedOther: BattlefieldRecord[] = [];
  for (const [handle, rec] of next.battlefield) {
    const old = matchPrevBf(rec);
    if (!old || old.tapped || !rec.tapped) continue;
    if (next.attackers.has(handle) && !prev.attackers.has(old.handle)) continue;
    if (rec.controllerSeatId === viewerSeatId) newlyTappedViewer.push(rec);
    else newlyTappedOther.push(rec);
  }
  if (newlyTappedViewer.length > 0) {
    const manaGained =
      (viewerNext?.manaTotal ?? 0) > (viewerPrev?.manaTotal ?? 0) ||
      newlyTappedViewer.every((rec) => rec.isLand);
    events.push({
      kind: "tap",
      handles: newlyTappedViewer.map((rec) => rec.handle),
      isMana: manaGained,
      colorHex: newlyTappedViewer[0]!.colorHex,
      isViewer: true,
    });
  } else if (next.stagedMana > prev.stagedMana) {
    events.push({
      kind: "tap",
      handles: [],
      isMana: true,
      colorHex: GOLD_HEX,
      isViewer: true,
    });
  } else if (newlyTappedOther.length > 0) {
    const controller = newlyTappedOther[0]!.controllerSeatId;
    const prevSeat = controller ? prev.seats.get(controller) : undefined;
    const nextSeat = controller ? next.seats.get(controller) : undefined;
    const manaGained =
      (nextSeat?.manaTotal ?? 0) > (prevSeat?.manaTotal ?? 0) ||
      newlyTappedOther.every((rec) => rec.isLand);
    events.push({
      kind: "tap",
      handles: newlyTappedOther.map((rec) => rec.handle),
      isMana: manaGained,
      colorHex: newlyTappedOther[0]!.colorHex,
      isViewer: false,
    });
  }

  // 10. Seat life loss / life gain & surviving creature damage.
  for (const [seatId, nextSeat] of next.seats) {
    const prevSeat = prev.seats.get(seatId);
    if (!prevSeat) continue;
    const delta = nextSeat.life - prevSeat.life;
    if (delta < 0) {
      const amount = -delta;
      events.push({
        kind: "damage-hit",
        target: { kind: "seat", seatId },
        amount,
        impactTier: amount >= 8 ? "epic" : amount >= 4 ? "heavy" : "standard",
        fromCombat: enteredCombatDamage,
      });
    } else if (delta > 0) {
      events.push({ kind: "life-gain", seatId, amount: delta });
    }
  }

  for (const [handle, rec] of next.battlefield) {
    const old = matchPrevBf(rec);
    if (!old) continue;
    const delta = rec.damageMarked - old.damageMarked;
    if (delta > 0) {
      events.push({
        kind: "damage-hit",
        target: { kind: "card", handle },
        amount: delta,
        impactTier: delta >= 6 ? "heavy" : "standard",
        fromCombat: enteredCombatDamage,
      });
    }
  }

  return { cursor: next, events };
}

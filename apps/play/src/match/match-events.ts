import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import type { VfxImpactTier } from "@spellwake/game-scene";
import { combatStrikes, confirmedLines } from "./combat-lines";
import { collectPlayerCounters } from "./seat-counters";
import type { ReconciledMovementFrame } from "./movement-reconciler";

export type MatchOutcomeSound = "victory" | "defeat" | "draw" | "no-result";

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

/**
 * Non-movement match state cues derived from authoritative `PlayerSnapshot`
 * transitions. All card movement cues (draw, land play, tap/untap, cast,
 * stack commit/resolve/counter, combat declarations/strikes/returns,
 * destroy/sacrifice/exile/bounce/tuck/board-wipes, shuffle, pile expand/collapse,
 * and inspection) are owned exclusively by the shared `MovementLifecycleBus`
 * (`packages/game-scene/src/physical-card/lifecycle-fx.ts`).
 */
export type MatchFeedbackEvent =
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
      kind: "turn-start";
      seatId: string;
      colorHex: number;
      isViewer: boolean;
    }
  | { kind: "counter-change" }
  | { kind: "dice-roll" }
  | { kind: "coin-flip" }
  | { kind: "game-end"; outcome: MatchOutcomeSound };

type BattlefieldDamageRecord = {
  handle: string;
  visualId?: string | undefined;
  counters: string;
  damageMarked: number;
  power: number;
};

type SeatLifeRecord = {
  counters: string;
  life: number;
};

export interface MatchEventCursor {
  readonly sessionKey: string;
  readonly sequence: bigint;
  readonly opening: boolean;
  readonly striking: boolean;
  readonly turnKey: string | null;
  readonly hasResult: boolean;
  readonly planarRolls: number;
  readonly seats: ReadonlyMap<string, SeatLifeRecord>;
  readonly battlefield: ReadonlyMap<string, BattlefieldDamageRecord>;
  readonly confirmedCombat: readonly ReturnType<typeof confirmedLines>[number][];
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

export function objectColorHex(object: PlayerObject | undefined): number {
  const colors = object?.publicProperties?.colors ?? [];
  if (colors.length === 0) return GOLD_HEX;
  if (colors.length === 1) return COLOR_HEX[colors[0]!] ?? COLORLESS_HEX;
  return GOLD_HEX;
}

function counterKey(counters: readonly { name: string; count: string }[]): string {
  if (!counters.length) return "";
  return JSON.stringify(counters.map(({ name, count }) => [name, count]).sort());
}

function parseIntSafe(value: string | null | undefined): number {
  if (!value) return 0;
  const parsed = Number.parseInt(value, 10);
  return Number.isFinite(parsed) ? parsed : 0;
}

export function permanentImpactTier(object: PlayerObject | undefined): VfxImpactTier {
  const props = object?.publicProperties;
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

function buildCursor(
  snapshot: PlayerSnapshot,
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

  const seats = new Map<string, SeatLifeRecord>();
  for (const seat of snapshot.players) {
    seats.set(seat.seatId, {
      life: parseIntSafe(seat.life),
      counters: counterKey(collectPlayerCounters(seat).map(c => ({ name: c.key, count: c.count }))),
    });
  }

  const battlefield = new Map<string, BattlefieldDamageRecord>();
  for (const obj of snapshot.visibleObjects) {
    if (zoneByHandle.get(obj.zone)?.zoneType !== "battlefield") continue;
    battlefield.set(obj.handle, {
      handle: obj.handle,
      visualId: movementFrame?.objectVisualIds.get(obj.handle),
      damageMarked: parseIntSafe(obj.damageMarked),
      counters: counterKey(obj.counters),
      power: parseIntSafe(obj.publicProperties?.power),
    });
  }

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
    striking,
    turnKey,
    hasResult,
    planarRolls,
    seats,
    battlefield,
    confirmedCombat,
  };
}

// The match record is delivered separately from movement history. An opponent
// conceding can end a live game with a final snapshot reset and no forward events.
export function liveResultArrived(
  previous: MatchEventCursor | null,
  current: MatchEventCursor,
  snapshot: PlayerSnapshot,
  frame?: ReconciledMovementFrame,
): boolean {
  return !!previous && previous.sessionKey === current.sessionKey &&
    !previous.hasResult && current.hasResult && current.sequence >= previous.sequence &&
    snapshot.movements?.continuityMode !== "replay-seek" &&
    frame?.continuityMode !== "replay-seek" &&
    frame?.delivery !== "replay" && frame?.delivery !== "reconnect";
}

/**
 * Derive deterministic non-movement game-state cues (turn-start, combat-damage
 * strike trigger, life gain, non-combat damage, Planechase planar roll, game-end)
 * by diffing consecutive `PlayerSnapshot` frames.
 *
 * Strictly silent on initial mount, session switch, replay seek/rewind, and
 * snapshot-reset reconciliation.
 */
export function diffMatchFeedback(
  prev: MatchEventCursor | null,
  snapshot: PlayerSnapshot,
  options?: {
    outcome?: MatchOutcomeSound | null | undefined;
    movementFrame?: ReconciledMovementFrame | undefined;
  },
): { cursor: MatchEventCursor; events: MatchFeedbackEvent[] } {
  const outcome = options?.outcome ?? null;
  const movementFrame =
    options?.movementFrame?.toEventSequence === snapshot.throughEventSequence
      ? options.movementFrame
      : undefined;
  const next = buildCursor(snapshot, outcome !== null, movementFrame);
  const events: MatchFeedbackEvent[] = [];

  // First snapshot or different game/epoch/seat: seed silently (zero initial load cues!).
  if (!prev || prev.sessionKey !== next.sessionKey) {
    return { cursor: next, events };
  }

  // Replay rewind, explicit non-forward server resets, reconnects, or mid-game
  // sequence-gap resets: reset cursor silently without firing cues (including game-end).
  if (
    next.sequence < prev.sequence ||
    snapshot.movements?.continuityMode === "replay-seek" ||
    snapshot.movements?.continuityMode === "snapshot-reset" ||
    movementFrame?.continuityMode === "replay-seek" ||
    movementFrame?.delivery === "reconnect" ||
    (movementFrame?.continuityMode === "snapshot-reset" &&
      snapshot.movements !== undefined)
  ) {
    return { cursor: next, events };
  }

  // Game outcome transition fires even if the snapshot sequence did not advance.
  if (!prev.hasResult && outcome) {
    events.push({ kind: "game-end", outcome });
  }

  if (next.opening || next.sequence === prev.sequence) {
    return { cursor: next, events };
  }

  const viewerSeatId = snapshot.viewerSeatId;
  const nextBfByVisual = new Map<string, BattlefieldDamageRecord>();
  for (const rec of next.battlefield.values()) {
    if (rec.visualId) nextBfByVisual.set(rec.visualId, rec);
  }
  const prevBfByVisual = new Map<string, BattlefieldDamageRecord>();
  for (const rec of prev.battlefield.values()) {
    if (rec.visualId) prevBfByVisual.set(rec.visualId, rec);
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
  const matchPrevBf = (nextRec: BattlefieldDamageRecord): BattlefieldDamageRecord | undefined =>
    prev.battlefield.get(nextRec.handle) ??
    (nextRec.visualId ? prevBfByVisual.get(nextRec.visualId) : undefined);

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
  // Chance flags contain no hidden values. Only consume the next contiguous batch.
  const batch = snapshot.movements;
  const forward = batch?.continuityMode === "forward" &&
    batch.toEventSequence === snapshot.throughEventSequence &&
    BigInt(batch.fromEventSequence) === prev.sequence;
  if (forward && batch.coinFlipped) events.push({ kind: "coin-flip" });
  const planar = next.planarRolls > 0 &&
    (next.planarRolls > prev.planarRolls || next.turnKey !== prev.turnKey);
  if (planar || (forward && batch.dieRolled)) {
    events.push({ kind: "dice-roll" });
  }

  // 2. Combat damage strikes (entering combat-damage without pending assignment).
  //    Drives `scene.playAttacks(...)`, which emits `combat-strike` lifecycle hooks
  //    for synchronized VFX and audio.
  //    Reconcile `prev.confirmedCombat` (translated via `resolveRotatedHandle`)
  //    with `next.confirmedCombat` (untranslated) so BOTH dead pre-damage
  //    blockers stripped from `next` AND newly confirmed blockers added in
  //    `next` are preserved without double-translating current handles.
  const enteredCombatDamage = next.striking && !prev.striking;
  if (enteredCombatDamage) {
    const rawPrevHandleByCurrent = new Map<string, string>();
    const translateEndpoint = (endpoint: string): string => {
      if (!endpoint.startsWith("card:")) return endpoint;
      const raw = endpoint.slice(5);
      const translated = resolveRotatedHandle(raw);
      if (!rawPrevHandleByCurrent.has(translated)) {
        rawPrevHandleByCurrent.set(translated, raw);
      }
      return `card:${translated}`;
    };
    const mergedLines: ReturnType<typeof confirmedLines>[number][] = [];
    const seenCopper = new Set<string>();
    const seenGold = new Set<string>();
    // Current-snapshot lines stay untranslated (never double-translate across A<->B swaps).
    for (const line of next.confirmedCombat) {
      if (line.tone === "copper") {
        if (!seenCopper.has(line.from)) {
          seenCopper.add(line.from);
          mergedLines.push(line);
        }
      } else if (line.tone === "gold") {
        const key = `${line.from}->${line.to}`;
        if (!seenGold.has(key)) {
          seenGold.add(key);
          mergedLines.push(line);
        }
      }
    }
    // Fold in translated pre-damage lines so dead attackers and dead blockers survive.
    for (const line of prev.confirmedCombat) {
      const translated = {
        ...line,
        from: translateEndpoint(line.from),
        to: translateEndpoint(line.to),
      };
      if (translated.tone === "copper") {
        if (!seenCopper.has(translated.from)) {
          seenCopper.add(translated.from);
          mergedLines.push(translated);
        }
      } else if (translated.tone === "gold") {
        const key = `${translated.from}->${translated.to}`;
        if (!seenGold.has(key)) {
          seenGold.add(key);
          mergedLines.push(translated);
        }
      }
    }
    const resolveCombatPower = (handle: string): number => {
      const rawPrev = rawPrevHandleByCurrent.get(handle);
      const bf =
        next.battlefield.get(handle) ??
        (rawPrev ? prev.battlefield.get(rawPrev) : undefined) ??
        prev.battlefield.get(handle);
      return Math.max(1, bf?.power ?? 1);
    };
    const rawStrikes = combatStrikes(mergedLines);
    const blockedSet = new Set(
      mergedLines
        .filter((line) => line.tone === "gold" && line.to.startsWith("card:"))
        .map((line) => line.to.slice(5)),
    );
    const strikes: MatchCombatStrike[] = rawStrikes.map((strike) => ({
      attacker: strike.attacker,
      target: strike.target,
      power: resolveCombatPower(strike.attacker),
      blocked: blockedSet.has(strike.attacker),
    }));
    const blockerCounterStrikes = mergedLines
      .filter(
        (line) =>
          line.tone === "gold" &&
          line.from.startsWith("card:") &&
          line.to.startsWith("card:"),
      )
      .map((line) => {
        const blocker = line.from.slice(5);
        return {
          from: blocker,
          to: line.to.slice(5),
          power: resolveCombatPower(blocker),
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

  // 3. Seat life loss / life gain & surviving creature marked damage.
  let countersChanged = false;
  for (const [seatId, nextSeat] of next.seats) {
    const prevSeat = prev.seats.get(seatId);
    if (!prevSeat) continue;
    if (nextSeat.counters !== prevSeat.counters) countersChanged = true;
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
    if (rec.counters !== old.counters) countersChanged = true;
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

  // One accent for the entire update. Damage, strikes and results already own their hit.
  if (countersChanged && !outcome && !events.some(e => e.kind === "damage-hit" || e.kind === "combat-strikes")) {
    events.push({ kind: "counter-change" });
  }
  return { cursor: next, events };
}

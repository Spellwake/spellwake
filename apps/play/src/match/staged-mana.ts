import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import type { MatchActionCommand } from "./match-sources";

export const MAX_STAGED_TAPS = 64;

export type StagedManaTap = {
  kind: "activate-mana";
  source: string;
  ability: string;
  color: NonNullable<PlayerObject["abilities"][number]["manaColor"]>;
};

/**
 * Guard against staging any mana ability that has extra costs before the colon
 * (e.g. `{T}, Pay 1 life:` or `{T}, Mill a card:`), produces more than one mana
 * (e.g. Basalt Monolith's `{C}{C}{C}`, Sol Ring's `{C}{C}`), is conditional or
 * dynamic (e.g. `Add {G} for each Elf`), or carries an additional sentence/side
 * effect (e.g. Ancient Tomb's 2 damage). Those must commit directly to the
 * authoritative engine rather than previewing +1.
 */
const SINGLE_UNCONDITIONAL_TAP_MANA_RE = /^\{T\}:\s*Add\s+\{[WUBRGC]\}\.?$/i;

function producesSingleUnconditionalMana(
  ab: PlayerObject["abilities"][number],
): boolean {
  const text = ab.oracleText?.trim();
  if (!text) return true;
  return SINGLE_UNCONDITIONAL_TAP_MANA_RE.test(text);
}

/**
 * Check whether an engine-projected mana ability can be staged locally as a
 * reversible uncommitted land tap (in-place rotation, stable land slot).
 * Relies strictly on engine-projected `EffectiveAbility` flags — zero client rules math.
 */
export function stageableManaTap(
  obj: PlayerObject,
  ability: string,
): StagedManaTap | null {
  const ab = obj.abilities.find((a) => a.handle === ability);
  if (
    obj.faceDown ||
    obj.tapped ||
    ab?.canActivate !== true ||
    ab.kind !== "mana" ||
    ab.activation ||
    !ab.manaColor ||
    ab.exhausted ||
    !ab.input?.tapsSource ||
    ab.input.selectedCost ||
    ab.input.chosenX ||
    ab.input.needsTarget ||
    !producesSingleUnconditionalMana(ab)
  ) {
    return null;
  }
  return {
    kind: "activate-mana",
    source: obj.handle,
    ability,
    color: ab.manaColor,
  };
}

/** Undo the indicated staged land tap, or the most recent tap for Undo/Z. */
export function withoutStagedTap(
  plan: readonly StagedManaTap[],
  handle = plan.at(-1)?.source,
): StagedManaTap[] {
  return plan.filter((tap) => tap.source !== handle);
}

/** Structural UI validity check for staged taps against the current snapshot. */
export function validStagedTaps(
  view: PlayerSnapshot,
  plan: readonly StagedManaTap[],
): boolean {
  return (
    plan.length <= MAX_STAGED_TAPS &&
    new Set(plan.map((t) => t.source)).size === plan.length &&
    plan.every((t) => {
      const object = view.visibleObjects.find((o) => o.handle === t.source);
      const tap = object && stageableManaTap(object, t.ability);
      return (
        object?.controllerSeatId === view.viewerSeatId &&
        tap?.color === t.color
      );
    })
  );
}

/** Optimistically rotate staged permanents in-place and preview their floating pips. */
export function previewStagedTaps(
  view: PlayerSnapshot,
  plan: readonly StagedManaTap[],
): PlayerSnapshot {
  if (!plan.length) return view;
  return {
    ...view,
    players: view.players.map((seat) => {
      if (seat.seatId !== view.viewerSeatId) return seat;
      const pool = new Map(
        seat.manaPool.map((m) => [m.color, BigInt(m.amount)]),
      );
      for (const tap of plan) {
        pool.set(tap.color, (pool.get(tap.color) ?? 0n) + 1n);
      }
      return {
        ...seat,
        manaPool: Array.from(pool, ([color, n]) => ({
          color,
          amount: String(n),
        })),
      };
    }),
    visibleObjects: view.visibleObjects.map((o) =>
      plan.some((t) => t.source === o.handle) ? { ...o, tapped: true } : o,
    ),
  };
}

/** Explicit mana converters depend on the authoritative committed pool. */
export function requiresCommittedManaBeforeDraft(
  action: MatchActionCommand,
): boolean {
  return (
    action.kind === "activate-mana-with-payment" ||
    action.kind === "activate-hybrid-mana" ||
    action.kind === "activate-mana-with-bundle" ||
    action.kind === "activate-mana-with-cost-objects" ||
    action.kind === "activate-mana-for-player"
  );
}

/** Flush staged taps by targeting the final staged mana activation. */
export function flushStagedTap(
  plan: readonly StagedManaTap[],
): MatchActionCommand | null {
  const last = plan.at(-1);
  return last
    ? { kind: "activate-mana", source: last.source, ability: last.ability }
    : null;
}

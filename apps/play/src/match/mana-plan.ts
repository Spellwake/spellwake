import type { PlayerCommand, PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import type { MatchActionCommand } from "./match-sources";
import { paymentOffer, paymentTaps } from "./automatic-payment";

type Activate = Extract<MatchActionCommand, { kind: "activate-mana" }>;
export type PlannedMana = Activate & {
  color: NonNullable<PlayerObject["abilities"][number]["manaColor"]>;
};

/** Preview one intrinsic basic-land tap. Other mana abilities can have
 * additional costs, variable output or a mandatory decision. */
export function basicTap(obj: PlayerObject, ability: string): PlannedMana | null {
  const props = obj.publicProperties;
  const ab = obj.abilities.find(a => a.handle === ability);
  if (!props?.supertypes.includes("basic") || !props.cardTypes.includes("land") ||
      obj.faceDown || obj.tapped || !ab?.canActivate || ab.kind !== "mana" || ab.activation ||
      !ab.input?.tapsSource || !ab.manaColor || ab.input.selectedCost ||
      ab.input.chosenX || ab.input.needsTarget || ab.exhausted) return null;
  return { kind: "activate-mana", source: obj.handle, ability, color: ab.manaColor };
}

/** A teammate may still act after passing, until the whole team passes.
 * Pass itself always uses prioritySeatIds. */
export function mayActWithPriority(view: PlayerSnapshot): boolean {
  return Boolean(view.turn && (
    view.turn.prioritySeatIds.includes(view.viewerSeatId) ||
    (view.hasPriorityAction && view.landPlayOffers !== undefined)
  ));
}

export function validManaPlan(view: PlayerSnapshot, plan: readonly PlannedMana[]) {
  return plan.length <= 32 && new Set(plan.map(t => t.source)).size === plan.length &&
    plan.every(t => {
      const object = view.visibleObjects.find(o => o.handle === t.source);
      return object?.controllerSeatId === view.viewerSeatId &&
        basicTap(object, t.ability)?.color === t.color;
    });
}

export function previewMana(view: PlayerSnapshot, plan: readonly PlannedMana[]): PlayerSnapshot {
  if (!plan.length) return view;
  return {
    ...view,
    players: view.players.map(seat => {
      if (seat.seatId !== view.viewerSeatId) return seat;
      const pool = new Map(seat.manaPool.map(m => [m.color, BigInt(m.amount)]));
      for (const tap of plan) pool.set(tap.color, (pool.get(tap.color) ?? 0n) + 1n);
      return { ...seat, manaPool: Array.from(pool, ([color, n]) => ({ color, amount: String(n) })) };
    }),
    visibleObjects: view.visibleObjects.map(o =>
      plan.some(t => t.source === o.handle) ? { ...o, tapped: true } : o),
  };
}

/** Preserve the selected lands and pay once, in the same issued view. Never
 * fall back to sequential taps when the server rejects the final command. */
export function plannedCommands(view: PlayerSnapshot, plan: readonly PlannedMana[],
  action: MatchActionCommand, autoTap: boolean): PlayerCommand[] | null {
  if (!plan.length || !validManaPlan(view, plan)) return null;
  const command = (action: MatchActionCommand): PlayerCommand =>
    ({ action, basis: view.basis, requestId: crypto.randomUUID() });
  const prefix = plan.map(({ kind, source, ability }) => command({ kind, source, ability }));
  if (action.kind === "activate-mana") {
    const last = plan.at(-1)!;
    if (last.source === action.source && last.ability === action.ability) return prefix;
    return plan.some(t => t.source === action.source) ? null : [...prefix, command(action)];
  }
  // These actions, like a spell, can finish an atomic mana batch. Retain
  // the exact offer identity so a stale or substituted payment cannot match.
  const extra = ["activate-emblem", "cast-face-down", "turn-face-up", "activate-modal-ability",
    "pay-to-ignore-static", "companion-put-into-hand", "augment"].includes(action.kind)
    ? view.actionOffers?.find(row => row.action === action) : undefined;
  const offer = extra ? {
    taps: extra.taps, paySources: extra.taps?.map(t => t.source), payment: undefined,
  } : paymentOffer(view, action);
  if (!offer || !("payment" in action)) return null;
  const taps = paymentTaps(view, offer);
  if (!taps) return null;
  const available = plan.filter(t => !taps.some(s => s.source === t.source));
  for (const tap of taps) {
    if (tap.chosenColor) return null;
    const exact = plan.find(t => t.source === tap.source);
    if (exact) {
      if (tap.ability !== exact.ability) return null;
      continue;
    }
    const obj = view.visibleObjects.find(o => o.handle === tap.source);
    const color = obj && basicTap(obj, tap.ability)?.color;
    const replacement = available.findIndex(t => t.color === color);
    if (replacement >= 0) {
      available.splice(replacement, 1);
      continue;
    }
    if (!autoTap || prefix.length >= 32) return null;
    prefix.push(command({ kind: "activate-mana", source: tap.source, ability: tap.ability }));
  }
  const final = !action.payment && offer.payment ? { ...action, payment: offer.payment } : action;
  return [...prefix, command(final)];
}

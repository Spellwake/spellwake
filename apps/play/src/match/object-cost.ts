import type { PlayerSnapshot } from "@spellwake/application-contracts";

import type { MatchActionCommand } from "./match-sources";
import { matchesManaPayment } from "./mana-bundle";

type Offer = NonNullable<PlayerSnapshot["actionOffers"]>[number];

/** A quoted payment is one way to pay an ability, not a separate ability.
 * Older and small offers enumerate individual cards. Merge only single-object
 * alternatives with identical payment, ability and automatic tap requirements.
 * Never take a cross product of distinct multi-object prices. */
export function objectPaymentOffers(offers: readonly Offer[] = []): Offer[] {
  const result: Offer[] = [];
  const groups = new Map<string, string[]>();
  for (const offer of offers) {
    const { action, objectCostSteps, objectCandidates } = offer;
    if (objectCandidates || objectCostSteps ||
        (action.kind !== "activate-mana-with-cost-objects" && action.kind !== "turn-face-up")) {
      result.push(offer);
      continue;
    }
    const mana = action.kind === "activate-mana-with-cost-objects";
    const handles = mana ? action.objects : action.selectedObjects;
    if (!handles?.length) {
      result.push(offer);
      continue;
    }
    if (handles.length === 1) {
      const key = JSON.stringify({ ...offer, action: { ...action, objects: undefined, selectedObjects: undefined } });
      const group = groups.get(key);
      if (group) {
        if (!group.includes(handles[0]!)) group.push(handles[0]!);
        continue;
      }
      const candidates = [...handles];
      groups.set(key, candidates);
      result.push({ ...offer, objectCandidates: candidates });
    } else {
      result.push({ ...offer, objectCandidates: [...handles] });
    }
  }
  return result;
}

/** Resolve the same grouped quote at submission, including automatic taps. */
export function paymentActionOffer(offers: readonly Offer[] | undefined, action: MatchActionCommand) {
  return objectPaymentOffers(offers).find(offer => matchesOfferedAction(offer, action));
}

/** The selected handles may replace the example, never its quoted payment. */
export function matchesOfferedAction(offer: Offer, action: MatchActionCommand) {
  const quoted = offer.action;
  if (quoted === action) return true;
  if (quoted.kind === "activate-mana-with-cost-objects" && action.kind === quoted.kind) {
    return quoted.source === action.source && quoted.ability === action.ability &&
      matchesManaPayment(offer, action.payment) &&
      (offer.objectCandidates
        ? !!objectCost(offer)?.complete(action.objects)
        : quoted.objects.length === action.objects.length && quoted.objects.every(h => action.objects.includes(h)));
  }
  if (
    quoted.kind !== "turn-face-up" ||
    action.kind !== quoted.kind ||
    action.source !== quoted.source ||
    action.ability !== quoted.ability ||
    action.payment !== quoted.payment
  )
    return false;
  return !!objectCost(offer)?.complete(action.selectedObjects ?? []);
}

type Step = NonNullable<Offer["objectCostSteps"]>[number];
const stepName = {
  tap: "Tap",
  untap: "Untap",
  reveal: "Reveal",
  discard: "Discard",
  sacrifice: "Sacrifice",
  return: "Return",
  exile: "Exile",
  mana: "Pay cost",
};

type Domain = Omit<Step, "kind"> & { kind: Step["kind"] | "mana" };

function domains(offer: Offer): Domain[] {
  const { action, objectCandidates, objectCostSteps } = offer;
  if (objectCostSteps) return objectCostSteps;
  if (!objectCandidates) return [];
  const count =
    action.kind === "activate-mana-with-cost-objects"
      ? action.objects.length
      : action.kind === "turn-face-up"
        ? action.selectedObjects?.length
        : 0;
  if (!count || count > objectCandidates.length) return [];
  return [{
    kind: action.kind === "activate-mana-with-cost-objects"
      ? "mana"
      : offer.sacrificeToTurnUp ? "sacrifice" : "reveal",
    count,
    candidates: objectCandidates,
  }];
}

/** A price can have several overlapping lists. Match the remaining slots to
 * distinct objects, then find every object that is indispensable in every
 * matching. One alternating-path search covers all possible next picks. */
export function indispensable(
  slots: readonly { candidates: readonly string[] }[], spent: Set<string>,
): Set<string> | null {
  const owners = new Map<string, number>();
  const eligible = slots.map((s) => s.candidates.filter(h => !spent.has(h)));
  for (let start = 0; start < slots.length; start++) {
    const queue = [start];
    const via = new Map<number, [number, string]>();
    let filled = false;
    for (const slot of queue) {
      for (const handle of eligible[slot]!) {
        const owner = owners.get(handle);
        if (owner === undefined) {
          owners.set(handle, slot);
          let cursor = slot;
          while (cursor !== start) {
            const [previous, displaced] = via.get(cursor)!;
            owners.set(displaced, previous);
            cursor = previous;
          }
          filled = true;
          break;
        }
        if (!via.has(owner)) {
          via.set(owner, [slot, handle]);
          queue.push(owner);
        }
      }
      if (filled) break;
    }
    if (!filled) return null;
  }
  // A matched card can be freed whenever its owner can take an unmatched
  // alternative or one freed by another slot.
  const needed = new Set(owners.keys());
  const alternatives = new Map<string, string[]>();
  const free: string[] = [];
  for (const [handle, owner] of owners) {
    for (const other of eligible[owner]!) {
      if (!owners.has(other)) {
        free.push(handle);
        break;
      }
      const displaced = alternatives.get(other) ?? [];
      displaced.push(handle);
      alternatives.set(other, displaced);
    }
  }
  for (const handle of free) {
    if (!needed.delete(handle)) continue;
    for (const prior of alternatives.get(handle) ?? []) free.push(prior);
  }
  return needed;
}

// The engine sends ordered object demands. A reveal reserves its cards
// against earlier removals only. Search those reservations and use one
// matching for *all* removals, so a large payment never has to enumerate
// its combinations. The frontier contains only the current reservations.
function mixedCompletion(groups: Domain[], spent: Set<string>): boolean {
  const removals = groups.flatMap((group, index) => group.kind === "reveal"
    ? [] : Array<{group: Domain; index: number}>(group.count).fill({group, index}));
  const reservations = groups.flatMap((group, index) => {
    if (group.kind !== "reveal") return [];
    const candidates = group.candidates.filter(h => !spent.has(h));
    return Array<{index: number; candidates: string[]}>(group.count)
      .fill({index, candidates});
  });
  const selected: number[] = [];
  const fits = () => {
    const until = new Map<string, number>();
    for (const [i, picked] of selected.entries()) {
      const {index, candidates} = reservations[i]!;
      until.set(candidates[picked]!, index);
    }
    const filtered = new Map<number, Domain>();
    return indispensable(removals.map(({group, index}) => {
      let step = filtered.get(index);
      if (!step) {
        step = {...group, candidates: group.candidates.filter(h => (until.get(h) ?? -1) < index)};
        filtered.set(index, step);
      }
      return step;
    }), spent) !== null;
  };
  let next = 0;
  while (selected.length < reservations.length) {
    const depth = selected.length;
    const current = reservations[depth]!;
    const end = reservations.lastIndexOf(current);
    if (next + end - depth >= current.candidates.length) {
      const previous = selected.pop();
      if (previous === undefined) return false;
      next = previous + 1;
      continue;
    }
    selected.push(next);
    if (!fits()) {
      selected.pop();
      next++;
      continue;
    }
    next = depth < end ? next + 1 : 0;
  }
  return true;
}

/** A reveal spends no object. Each other step removes its selected objects
 * from all later domains. Only the current step can toggle individual picks. */
function progress(steps: Domain[], picks: string[]) {
  const spent = new Set<string>();
  let start = 0;
  for (const [index, step] of steps.entries()) {
    const end = start + step.count;
    const chosen = picks.slice(start, end);
    const allowed = new Set(step.candidates.filter(h => !spent.has(h)));
    if (
      new Set(chosen).size !== chosen.length ||
      chosen.some(h => !allowed.has(h))
    ) return null;
    if (picks.length < end || index === steps.length - 1) {
      if (picks.length > end) return null;
      if (step.kind !== "reveal" && index + 1 < steps.length) {
        for (const h of chosen) spent.add(h);
        const pending = Array<Domain>(end - picks.length - 1).fill(step);
        const reserve = (slots: Domain[]) => {
          const required = indispensable(slots, spent);
          if (!required) return false;
          for (const h of required) allowed.delete(h);
          return true;
        };
        for (const later of steps.slice(index + 1)) {
          const group = Array<Domain>(later.count).fill(later);
          // A revealed card must still be present up to that step, but
          // can pay a subsequent cost.
          if (later.kind === "reveal") {
            if (!reserve(pending.concat(group))) return null;
          } else pending.push(...group);
        }
        if (!reserve(pending)) return null;
        const later = steps.slice(index + 1);
        // Leading reveals are covered by their prefix matching. A final
        // reveal can share only with other reveals, not earlier removals.
        if (later.some(s => s.kind === "reveal")) {
          const remaining = end - picks.length - 1;
          const groups = remaining ? [{ ...step, count: remaining }, ...later] : later;
          for (const h of allowed) {
            if (spent.has(h)) continue;
            spent.add(h);
            if (!mixedCompletion(groups, spent)) allowed.delete(h);
            spent.delete(h);
          }
        }
      }
      return { start, allowed, chosen, step, ready: picks.length === end };
    }
    if (step.kind !== "reveal") for (const h of chosen) spent.add(h);
    start = end;
  }
  return null;
}

export function objectSelection(steps: Domain[], current: string[] = []) {
  const active = progress(steps, current);
  if (!active) return null;
  return {
    count: active.step.count,
    chosen: active.chosen,
    allowed: active.allowed,
    label: stepName[active.step.kind],
    summary: steps.map(s => `${stepName[s.kind]} ${s.count}`).join(" · "),
    toggle(picks: string[], handle: string) {
      const step = progress(steps, picks);
      if (!step?.allowed.has(handle)) return picks;
      if (step.chosen.includes(handle))
        return picks.filter((h, i) => i < step.start || h !== handle);
      return step.chosen.length < step.step.count ? [...picks, handle] : picks;
    },
    ready: active.ready,
  };
}

/** A tap and a zone change can use the same permanent, in that order.
 * Reserve each kind separately and exclude objects already removed. */
export function combatObjectSelection(
  costs: readonly {kind: "tap" | "return-to-hand" | "sacrifice"; count: number; candidates?: string[] | undefined}[],
  picks: string[],
) {
  const removed = new Set<string>(), tapped = new Set<string>();
  let start = 0;
  for (const [index, step] of costs.entries()) {
    const end = start + step.count;
    const active = picks.slice(start, end);
    const tap = step.kind === "tap";
    const available = (id: string) => !removed.has(id) && !(tap && tapped.has(id));
    if (active.some(id => !step.candidates?.includes(id) || !available(id)) ||
        new Set(active).size !== active.length) return null;
    if (picks.length < end || index === costs.length - 1) {
      const rest = costs.slice(index).filter(c => (c.kind === "tap") === tap);
      const group = rest.map(c => ({
        kind: c.kind === "tap" ? "mana" as const : c.kind === "return-to-hand" ? "return" as const : c.kind,
        candidates: (c.candidates ?? []).filter(available),
        count: c.count,
      }));
      const state = objectSelection(group, active);
      if (!state) return null;
      return {
        ...state,
        label: tap ? "Tap" : state.label,
        toggle: (id: string) => [...picks.slice(0, start), ...state.toggle(active, id)],
      };
    }
    for (const id of active) (tap ? tapped : removed).add(id);
    start = end;
  }
  return null;
}

export function objectCost(offer?: Offer, current: string[] = []) {
  if (!offer) return null;
  const { action } = offer;
  const steps = domains(offer);
  const selection = objectSelection(steps, current);
  if (!selection) return null;
  return {
    ...selection,
    complete(picks: string[]) {
      if (!progress(steps, picks)?.ready) return null;
      if (action.kind === "turn-face-up")
        return { ...action, selectedObjects: picks };
      if (action.kind === "activate-mana-with-cost-objects")
        return { ...action, objects: picks };
      return null;
    },
  };
}

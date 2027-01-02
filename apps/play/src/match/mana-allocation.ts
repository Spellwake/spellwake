import {
  sameManaPayment,
  type PlayerDecisionProbe,
  type PlayerPayment,
  type PlayerSnapshot,
} from "@spellwake/application-contracts";
import type { MatchActionCommand } from "./match-sources";

type Offer = NonNullable<PlayerSnapshot["actionOffers"]>[number];
type ManaInputRow = NonNullable<Offer["manaInputs"]>[number];
type ObjectCostProbe = Extract<PlayerDecisionProbe, { kind: "object-cost" }>;
type ManaStepProbe = Extract<PlayerDecisionProbe, { kind: "mana-step" }>;

const STEP_LABELS: Record<string, string> = {
  tap: "Tap",
  untap: "Untap",
  reveal: "Reveal",
  discard: "Discard",
  sacrifice: "Sacrifice",
  return: "Return",
  exile: "Exile",
  mana: "Pay cost",
};

export function objectCostLabel(kind?: string): string {
  return (kind && STEP_LABELS[kind]) || "Pay cost";
}

/** Group identical single-object action offers for display without inventing rules. */
export function groupActionOffers(offers: readonly Offer[] = []): Offer[] {
  const result: Offer[] = [];
  const groups = new Map<string, string[]>();
  for (const offer of offers) {
    const { action, objectCostSteps, objectCandidates } = offer;
    if (
      objectCandidates ||
      objectCostSteps ||
      (action.kind !== "activate-mana-with-cost-objects" &&
        action.kind !== "turn-face-up")
    ) {
      result.push(offer);
      continue;
    }
    const handles =
      action.kind === "activate-mana-with-cost-objects"
        ? action.objects
        : action.selectedObjects;
    if (!handles?.length) {
      result.push(offer);
      continue;
    }
    if (handles.length === 1) {
      const key = JSON.stringify({
        ...offer,
        action: { ...action, objects: undefined, selectedObjects: undefined },
      });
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

/** Look up the matching offered action for submission (including automatic taps). */
export function findActionOffer(
  offers: readonly Offer[] | undefined,
  action: MatchActionCommand,
): Offer | undefined {
  return groupActionOffers(offers).find((offer) =>
    matchesActionOffer(offer, action),
  );
}

export function matchesActionOffer(
  offer: Offer,
  action: MatchActionCommand,
): boolean {
  const quoted = offer.action;
  if (quoted === action) return true;
  if (
    quoted.kind === "activate-mana-with-cost-objects" &&
    action.kind === quoted.kind
  ) {
    if (quoted.source !== action.source || quoted.ability !== action.ability) {
      return false;
    }
    const paymentMatches =
      quoted.payment === action.payment ||
      (Boolean(quoted.payment) &&
        Boolean(action.payment) &&
        (Boolean(offer.manaInputs?.length) ||
          sameManaPayment(quoted.payment!, action.payment!)));
    if (!paymentMatches) return false;
    const expectedCount =
      offer.objectCostSteps?.reduce((sum, s) => sum + s.count, 0) ??
      quoted.objects.length;
    return (
      action.objects.length === expectedCount &&
      (!offer.objectCandidates ||
        action.objects.every((h) => offer.objectCandidates!.includes(h)))
    );
  }
  if (
    quoted.kind !== "turn-face-up" ||
    action.kind !== quoted.kind ||
    action.source !== quoted.source ||
    action.ability !== quoted.ability ||
    action.payment !== quoted.payment
  ) {
    return false;
  }
  const expectedCount =
    offer.objectCostSteps?.reduce((sum, s) => sum + s.count, 0) ??
    quoted.selectedObjects?.length ??
    0;
  const picks = action.selectedObjects ?? [];
  return (
    picks.length === expectedCount &&
    (!offer.objectCandidates ||
      picks.every((h) => offer.objectCandidates!.includes(h)))
  );
}

export type ObjectCostStepItem = {
  kind: string;
  count: number;
  candidates: readonly string[];
};

export function offerObjectCostSteps(
  offer: Offer | undefined,
): ObjectCostStepItem[] {
  if (!offer) return [];
  if (offer.objectCostSteps?.length) return offer.objectCostSteps;
  if (!offer.objectCandidates?.length) return [];
  const { action } = offer;
  const count =
    action.kind === "activate-mana-with-cost-objects"
      ? action.objects.length
      : action.kind === "turn-face-up"
        ? (action.selectedObjects?.length ?? 0)
        : 0;
  if (!count || count > offer.objectCandidates.length) return [];
  return [
    {
      kind:
        action.kind === "activate-mana-with-cost-objects"
          ? "mana"
          : offer.sacrificeToTurnUp
            ? "sacrifice"
            : "reveal",
      count,
      candidates: offer.objectCandidates,
    },
  ];
}

export function objectCostSummary(steps: readonly ObjectCostStepItem[]): string {
  return steps.map((s) => `${objectCostLabel(s.kind)} ${s.count}`).join(" · ");
}

/**
 * Thin UI view over an engine `ObjectCostProbe` (or direct candidate list when
 * running without a live probe). Contains ZERO bipartite-matching or set-cover math.
 */
export function objectCostView(
  steps: readonly ObjectCostStepItem[],
  picks: readonly string[],
  probe?: ObjectCostProbe | null,
) {
  if (!steps.length) return null;
  const totalNeeded = steps.reduce((sum, s) => sum + s.count, 0);
  if (probe) {
    const activeIndex = probe.currentStepIndex ?? steps.length - 1;
    const step = steps[activeIndex] ?? steps.at(-1)!;
    const start = steps
      .slice(0, activeIndex)
      .reduce((sum, s) => sum + s.count, 0);
    const chosen = picks.slice(start, start + step.count);
    const allowed = new Set([...chosen, ...probe.legalNextCandidates]);
    return {
      count: step.count,
      chosen,
      allowed,
      label: objectCostLabel(probe.currentStepKind ?? step.kind),
      summary: objectCostSummary(steps),
      ready: probe.canSubmit,
      toggle(current: readonly string[], handle: string): string[] {
        if (chosen.includes(handle)) {
          return current.filter((h, i) => i < start || h !== handle);
        }
        if (!probe.legalNextCandidates.includes(handle)) return [...current];
        return current.length < totalNeeded ? [...current, handle] : [...current];
      },
    };
  }
  // Thin UI fallback when no live probe is attached (offline preview / initial frame).
  let start = 0;
  for (let i = 0; i < steps.length; i++) {
    const step = steps[i]!;
    const end = start + step.count;
    const chosen = picks.slice(start, end);
    if (picks.length < end || i === steps.length - 1) {
      const priorUsed = new Set(picks.slice(0, start));
      const allowed = new Set(
        step.candidates.filter(
          (h) => chosen.includes(h) || !priorUsed.has(h),
        ),
      );
      return {
        count: step.count,
        chosen,
        allowed,
        label: objectCostLabel(step.kind),
        summary: objectCostSummary(steps),
        ready: picks.length === totalNeeded,
        toggle(current: readonly string[], handle: string): string[] {
          if (chosen.includes(handle)) {
            return current.filter((h, idx) => idx < start || h !== handle);
          }
          if (!allowed.has(handle)) return [...current];
          return chosen.length < step.count ? [...current, handle] : [...current];
        },
      };
    }
    start = end;
  }
  return null;
}

export function completeObjectCostAction(
  offer: Offer | undefined,
  picks: readonly string[],
  ready: boolean,
) {
  if (!offer || !ready) return null;
  const { action } = offer;
  if (action.kind === "turn-face-up") {
    return { ...action, selectedObjects: [...picks] };
  }
  if (action.kind === "activate-mana-with-cost-objects") {
    return { ...action, objects: [...picks] };
  }
  return null;
}

export type ManaStepUi = {
  color: ManaInputRow["color"];
  label?: string | undefined;
  min: bigint;
  max: bigint;
  edit: string;
  amount: bigint | null;
  valid: boolean;
  complete: boolean;
  command: MatchActionCommand | null;
};

const QUANTITY_RE = /^(0|[1-9][0-9]*)$/;

/** Thin UI output-bundle quantity stepper using server-issued `manaBundle` bounds. */
export function manaOutputStep(
  offer: Offer | undefined,
  prior: readonly string[],
  draft?: string,
): ManaStepUi | null {
  const action = offer?.action;
  const domain = offer?.manaBundle;
  if (
    offer?.quoteManaOutput ||
    !domain ||
    !action ||
    (action.kind !== "activate-hybrid-mana" &&
      action.kind !== "activate-mana-with-bundle" &&
      action.kind !== "activate-mana-with-cost-objects")
  ) {
    return null;
  }
  const { colors, minimum, maximum } = domain;
  const color = colors[prior.length];
  if (!color || prior.some((v) => !QUANTITY_RE.test(v))) return null;
  const used = prior.reduce((sum, v) => sum + BigInt(v), 0n);
  const max = BigInt(maximum) - used;
  const last = prior.length + 1 === colors.length;
  const min = last && used < BigInt(minimum) ? BigInt(minimum) - used : 0n;
  if (max < min) return null;
  const edit = draft ?? String(min);
  const amount = QUANTITY_RE.test(edit) ? BigInt(edit) : null;
  const valid = amount !== null && amount >= min && amount <= max;
  const complete =
    last ||
    (minimum === maximum && prior.length + 2 === colors.length) ||
    amount === max;
  const values = [...prior, edit];
  if (!last && valid && complete) values.push(String(max - amount));
  const spend = colors.flatMap((c, i) => {
    const val = values[i];
    return val && val !== "0" ? [{ color: c, amount: val }] : [];
  });
  const baseBundle =
    action.kind === "activate-mana-with-cost-objects"
      ? (action.bundle ?? { spend: [] })
      : action.bundle;
  const command =
    complete && valid ? { ...action, bundle: { ...baseBundle, spend } } : null;
  return { color, edit, amount, min, max, valid, complete, command };
}

/**
 * Thin UI input-mana stepper driven by engine-projected `manaInputs` & `ManaStepProbe`.
 * All restricted-lot and generic-spend legality is owned by the engine via
 * `/decision-probe` (`mana-step`) and `/mana-quote`.
 */
export function manaPaymentStep(
  offer: Offer | undefined,
  prior: readonly string[],
  draft?: string,
  probe?: ManaStepProbe | null,
): ManaStepUi | null {
  const action = offer?.action;
  const rows = offer?.manaInputs;
  if (
    !rows?.length ||
    !action ||
    (action.kind !== "activate-hybrid-mana" &&
      action.kind !== "activate-mana-with-payment" &&
      action.kind !== "activate-mana-with-cost-objects") ||
    !action.payment
  ) {
    return null;
  }
  const total = action.payment.spend.reduce(
    (sum, row) => sum + BigInt(row.amount),
    0n,
  );
  const fixedTotal = rows.reduce(
    (sum, r) =>
      BigInt(r.maximum) === BigInt(r.minimum) ? sum + BigInt(r.minimum) : sum,
    0n,
  );
  const activeRows = rows.filter((r) => BigInt(r.maximum) > BigInt(r.minimum));
  const stepIndex = prior.length;
  const row = activeRows[stepIndex] ?? rows[stepIndex];
  if (!row) return null;

  const usedSoFar = prior.reduce((sum, v) => sum + BigInt(v), 0n);
  const futureFlexMin = activeRows
    .slice(stepIndex + 1)
    .reduce((sum, r) => sum + BigInt(r.minimum), 0n);
  const remainingTotal =
    total > fixedTotal + usedSoFar ? total - fixedTotal - usedSoFar : 0n;
  const maxForRow =
    remainingTotal > futureFlexMin ? remainingTotal - futureFlexMin : 0n;
  const probeRow = probe?.inputs.find((r) => r.color === row.color);
  const min = BigInt(probeRow?.minimum ?? row.minimum);
  const rawMax = BigInt(probeRow?.maximum ?? row.maximum);
  const max = rawMax < maxForRow ? rawMax : maxForRow;
  if (min > max) return null;

  const edit = draft ?? String(min);
  const amount = QUANTITY_RE.test(edit) ? BigInt(edit) : null;
  const valid = amount !== null && amount >= min && amount <= max;
  const isLast =
    stepIndex + 1 >= activeRows.length ||
    (amount !== null && amount === remainingTotal);
  const complete = Boolean(probe?.canSubmit) || (valid && isLast);

  const values = [...prior, edit];
  const spend: PlayerPayment["spend"] = [];
  let assigned = 0n;
  let cursor = 0;
  for (const r of rows) {
    const isFlex = BigInt(r.maximum) > BigInt(r.minimum);
    let paid = BigInt(r.minimum);
    if (isFlex) {
      const entry = values[cursor++];
      if (entry !== undefined && QUANTITY_RE.test(entry)) {
        paid = BigInt(entry);
      } else if (complete) {
        const left = total - assigned;
        const cap = BigInt(r.maximum);
        paid = left > cap ? cap : left > paid ? left : paid;
      }
    }
    assigned += paid;
    if (paid > 0n) spend.push({ color: r.color, amount: String(paid) });
  }
  const payment: PlayerPayment = { ...action.payment, spend };
  const command =
    complete && valid && assigned === total
      ? { ...action, payment }
      : null;

  return {
    color: row.color,
    min,
    max,
    edit,
    amount,
    valid,
    complete: Boolean(command),
    command,
  };
}

export function applyManaInputValues(
  offer: Offer | undefined,
  values?: readonly string[],
): Offer | undefined {
  if (!values?.length) return offer;
  const step = manaPaymentStep(offer, values.slice(0, -1), values.at(-1));
  if (!offer || !step?.command) return undefined;
  return { ...offer, action: step.command as Offer["action"] };
}

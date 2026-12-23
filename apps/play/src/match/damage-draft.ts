import { validTrampleAllocation, type PlayerDomain } from "@spellwake/application-contracts";
import { targetKey, type CombatTarget } from "./combat-draft";

/**
 * Assigning combat damage, as approved (DA-01 to DA-10): each source starts
 * from a suggested split, and a minus or plus beside each target moves one
 * point at a time. Only Confirm submits, and it sends every source together.
 * Pure, so every press can be tested.
 */

export type DamageDomain = Extract<PlayerDomain, { kind: "combat-damage" }>;
export type DamageSource = DamageDomain["sources"][number];

export interface DamageDraft {
  /** The source whose targets carry the controls. */
  active: string | null;
  /** Each source's points, in the order its targets were offered. */
  amounts: ReadonlyMap<string, readonly bigint[]>;
}

const count = (text: string): bigint => BigInt(text);
const sum = (values: readonly bigint[]): bigint =>
  values.reduce((total, value) => total + value, 0n);
const sourceOf = (domain: DamageDomain, handle: string) =>
  domain.sources.find((source) => source.source === handle);

/** Minimums for the suggested allocation to the furthest available defender. */
function lethalFloors(source: DamageSource): bigint[] {
  return source.targets.map((target) =>
    target.kind === "object"
      ? count(
          source.trampleLethal?.find((row) => row.blocker === target.handle)
            ?.amount ?? "0",
        )
      : 0n,
  );
}
function defenderIndex(source: DamageSource): number {
  if (!source.trampleLethal?.length) return -1;
  const seat = source.targets.findIndex(target => target.kind === "seat");
  return seat >= 0 ? seat : source.targets.findIndex(
    target => target.kind === "object" && target.handle === source.defendingObject,
  );
}

const allTo = (source: DamageSource, target: number) =>
  source.targets.map((_, index) => index === target ? count(source.total) : 0n);

/** Damage reaches a defender only past lethal damage to every blocker. */
function tramplesLegally(
  source: DamageSource,
  amounts: readonly bigint[],
): boolean {
  return (!source.alternative && !source.trampleLethal?.length) || validTrampleAllocation(
    source,
    source.targets.map((target, index) => ({ target, amount: String(amounts[index] ?? 0n) })),
  );
}

/**
 * A legal starting split: lethal damage to each blocker in the order offered
 * and the rest to the defender when the source tramples, otherwise everything
 * on the first target. The game stays the judge of what is legal.
 */
export function suggestDamage(source: DamageSource): bigint[] {
  const total = count(source.total);
  const amounts = source.targets.map(() => 0n);
  if (amounts.length === 0) return amounts;
  if (source.singleRecipientOnly || source.alternative) {
    const first = source.targets.findIndex((_, i) => tramplesLegally(source, allTo(source, i)));
    return first < 0 ? amounts : allTo(source, first);
  }
  const defender = defenderIndex(source);
  if (defender < 0) {
    amounts[0] = total;
    return amounts;
  }
  let left = total;
  lethalFloors(source).forEach((floor, index) => {
    const given = floor < left ? floor : left;
    amounts[index] = given;
    left -= given;
  });
  // Anything left only after every blocker holds lethal goes to the defender.
  amounts[defender]! += left;
  return amounts;
}

/** A new decision: every source suggested, the first one active. */
export function startDamage(domain: DamageDomain): DamageDraft {
  return {
    active: domain.sources[0]?.source ?? null,
    amounts: new Map(
      domain.sources.map((source) => [source.source, suggestDamage(source)]),
    ),
  };
}

export const amountsOf = (
  draft: DamageDraft,
  source: DamageSource,
): readonly bigint[] =>
  draft.amounts.get(source.source) ?? source.targets.map(() => 0n);
export const assignedOf = (draft: DamageDraft, source: DamageSource): bigint =>
  sum(amountsOf(draft, source));

/** Choose which source's targets carry the controls. Nothing else changes. */
export function selectSource(
  draft: DamageDraft,
  domain: DamageDomain,
  handle: string,
): DamageDraft {
  return sourceOf(domain, handle) && draft.active !== handle
    ? { ...draft, active: handle }
    : draft;
}

/**
 * The target a plus would take a point from once everything is assigned: the
 * last offered target that can spare one, never the receiver, and never a
 * blocker that would drop below lethal while damage reaches a defender.
 */
function donor(
  source: DamageSource,
  amounts: readonly bigint[],
  receiver: number,
): number {
  for (let index = amounts.length - 1; index >= 0; index -= 1) {
    if (index === receiver || (amounts[index] ?? 0n) === 0n) continue;
    const next = amounts.map((value, at) =>
      at === index ? value - 1n : at === receiver ? value + 1n : value,
    );
    if (!tramplesLegally(source, next)) continue;
    return index;
  }
  return -1;
}

export const canMinus = (
  draft: DamageDraft,
  source: DamageSource,
  target: number,
): boolean => !source.singleRecipientOnly && (amountsOf(draft, source)[target] ?? 0n) > 0n;

export function canPlus(
  draft: DamageDraft,
  source: DamageSource,
  target: number,
): boolean {
  const amounts = amountsOf(draft, source);
  if (target < 0 || target >= amounts.length) return false;
  const total = count(source.total);
  if (source.singleRecipientOnly)
    return amounts[target] !== total && tramplesLegally(source, allTo(source, target));
  const assigned = sum(amounts);
  if (assigned > total) return false;
  if (assigned < total) {
    // Multiple unassigned points may leave several blockers short of lethal.
    // Let each shortfall be repaired before the entire split is confirmable.
    if (defenderIndex(source) >= 0 && amounts[target]! < lethalFloors(source)[target]!) return true;
    const next = amounts.map((value, at) =>
      at === target ? value + 1n : value,
    );
    return tramplesLegally(source, next);
  }
  // Disjoint assignment routes can have no legal one-point transfer.
  return donor(source, amounts, target) >= 0 ||
    (!!source.alternative && amounts[target] !== total && tramplesLegally(source, allTo(source, target)));
}

/** Press minus or plus beside one target of one source. */
export function adjustDamage(
  draft: DamageDraft,
  domain: DamageDomain,
  handle: string,
  target: number,
  delta: 1 | -1,
): DamageDraft {
  const source = sourceOf(domain, handle);
  if (!source) return draft;
  const amounts = [...amountsOf(draft, source)];
  if (delta < 0) {
    if (!canMinus(draft, source, target)) return draft;
    amounts[target]! -= 1n;
  } else {
    if (!canPlus(draft, source, target)) return draft;
    if (source.singleRecipientOnly)
      return { ...draft, amounts: new Map(draft.amounts).set(handle, allTo(source, target)) };
    if (sum(amounts) >= count(source.total)) {
      const from = donor(source, amounts, target);
      if (from < 0) {
        return { ...draft, amounts: new Map(draft.amounts).set(handle, allTo(source, target)) };
      }
      amounts[from]! -= 1n;
    }
    amounts[target]! += 1n;
  }
  const next = new Map(draft.amounts);
  next.set(handle, amounts);
  return { ...draft, amounts: next };
}

/** Direct decimal entry avoids a press per point for very large totals.
 * Each edit changes one recipient. Confirmation still checks the full split. */
export function setDamageAmount(
  draft: DamageDraft,
  domain: DamageDomain,
  handle: string,
  target: number,
  text: string,
): DamageDraft {
  const source = sourceOf(domain, handle);
  if (!source || source.singleRecipientOnly || !Number.isInteger(target) ||
      target < 0 || target >= source.targets.length || !/^[0-9]*$/.test(text)) return draft;
  const digits = text.replace(/^0+/, "") || "0";
  if (digits.length > source.total.length) return draft;
  const amount = BigInt(digits);
  const amounts = [...amountsOf(draft, source)];
  if (amount > count(source.total) || amounts[target] === amount) return draft;
  amounts[target] = amount;
  return { ...draft, amounts: new Map(draft.amounts).set(handle, amounts) };
}

/** One source is complete: all of its damage assigned, legally. */
export function sourceComplete(
  draft: DamageDraft,
  source: DamageSource,
): boolean {
  const amounts = amountsOf(draft, source);
  return (
    amounts.length === source.targets.length &&
    amounts.every(amount => amount >= 0n) &&
    sum(amounts) === count(source.total) &&
    (!source.singleRecipientOnly || amounts.filter(value => value > 0n).length <= 1) &&
    tramplesLegally(source, amounts)
  );
}
/** Confirm can be sent: every source is complete. */
export const canConfirmDamage = (
  draft: DamageDraft,
  domain: DamageDomain,
): boolean => domain.sources.every((source) => sourceComplete(draft, source));

/** What Confirm sends: one row for each target that receives damage. */
export function damageAssignments(
  draft: DamageDraft,
  domain: DamageDomain,
): { source: string; target: CombatTarget; amount: string }[] {
  return domain.sources.flatMap((source) =>
    amountsOf(draft, source).flatMap((amount, index) => {
      const target = source.targets[index];
      return target && amount > 0n
        ? [{ source: source.source, target, amount: String(amount) }]
        : [];
    }),
  );
}

const shape = (source: DamageSource): string =>
  `${JSON.stringify(source.alternative ?? null)}|${source.defendingObject ?? ""}|${!!source.singleRecipientOnly}|${source.total}|${source.targets.map(targetKey).join(",")}|${(
    source.trampleLethal ?? []
  )
    .map((row) => `${row.blocker}:${row.amount}`)
    .join(",")}`;

/**
 * After the game changes under the same decision: a source offered exactly as
 * before keeps its split; any other starts again from its suggestion.
 */
export function reconcileDamage(
  draft: DamageDraft,
  previous: DamageDomain | null,
  domain: DamageDomain,
): { draft: DamageDraft; changed: boolean } {
  let changed = false;
  const amounts = new Map<string, readonly bigint[]>();
  for (const source of domain.sources) {
    const before = previous ? sourceOf(previous, source.source) : undefined;
    const kept = draft.amounts.get(source.source);
    if (kept && before && shape(before) === shape(source)) {
      amounts.set(source.source, kept);
    } else {
      amounts.set(source.source, suggestDamage(source));
      changed = true;
    }
  }
  if (amounts.size !== draft.amounts.size) changed = true;
  const active =
    draft.active && sourceOf(domain, draft.active)
      ? draft.active
      : (domain.sources[0]?.source ?? null);
  if (active !== draft.active) changed = true;
  return { draft: changed ? { active, amounts } : draft, changed };
}

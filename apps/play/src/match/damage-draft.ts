import type {
  PlayerDecisionProbe,
  PlayerDomain,
} from "@spellwake/application-contracts";
import { targetKey, type CombatTarget } from "./combat-draft";

/**
 * Thin UI slider/input state for assigning combat damage.
 * All trample, lethal, deathtouch, and alternative-route legality rules are owned
 * by Rust `DecisionSession::query_combat_damage` via `/decision-probe` (`combat-damage`).
 */

export type DamageDomain = Extract<PlayerDomain, { kind: "combat-damage" }>;
export type DamageSource = DamageDomain["sources"][number];
export type DamageProbe = Extract<
  PlayerDecisionProbe,
  { kind: "combat-damage" }
>;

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
const allTo = (source: DamageSource, target: number) =>
  source.targets.map((_, index) => (index === target ? count(source.total) : 0n));

/** Apply engine-computed `suggestedAssignments` into local slider state. */
export function applySuggestedDamage(
  domain: DamageDomain,
  suggested: DamageProbe["suggestedAssignments"],
  active?: string | null,
): DamageDraft {
  const amounts = new Map<string, readonly bigint[]>();
  for (const source of domain.sources) {
    const rows = suggested.filter((r) => r.source === source.source);
    if (rows.length > 0) {
      amounts.set(
        source.source,
        source.targets.map((target) => {
          const match = rows.find(
            (r) => targetKey(r.target) === targetKey(target),
          );
          return match ? count(match.amount) : 0n;
        }),
      );
    } else {
      amounts.set(source.source, defaultSourceSplit(source));
    }
  }
  return {
    active:
      active && sourceOf(domain, active)
        ? active
        : (domain.sources[0]?.source ?? null),
    amounts,
  };
}

/** Simple initial UI split (all damage to first offered target until engine suggestion arrives). */
function defaultSourceSplit(source: DamageSource): bigint[] {
  const amounts = source.targets.map(() => 0n);
  if (amounts.length > 0) amounts[0] = count(source.total);
  return amounts;
}

/** A new decision: initialized cleanly, the first source active. */
export function startDamage(
  domain: DamageDomain,
  suggested?: DamageProbe["suggestedAssignments"],
): DamageDraft {
  if (suggested?.length) return applySuggestedDamage(domain, suggested);
  return {
    active: domain.sources[0]?.source ?? null,
    amounts: new Map(
      domain.sources.map((source) => [
        source.source,
        defaultSourceSplit(source),
      ]),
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

/** Last non-zero recipient other than `receiver` to transfer one point from when full. */
function donor(amounts: readonly bigint[], receiver: number): number {
  for (let index = amounts.length - 1; index >= 0; index -= 1) {
    if (index !== receiver && (amounts[index] ?? 0n) > 0n) return index;
  }
  return -1;
}

export const canMinus = (
  draft: DamageDraft,
  source: DamageSource,
  target: number,
): boolean =>
  !source.singleRecipientOnly && (amountsOf(draft, source)[target] ?? 0n) > 0n;

export function canPlus(
  draft: DamageDraft,
  source: DamageSource,
  target: number,
): boolean {
  const amounts = amountsOf(draft, source);
  if (target < 0 || target >= amounts.length) return false;
  const total = count(source.total);
  if (source.singleRecipientOnly) return amounts[target] !== total;
  const assigned = sum(amounts);
  if (assigned > total) return false;
  return assigned < total || donor(amounts, target) >= 0;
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
    if (source.singleRecipientOnly) {
      return {
        ...draft,
        amounts: new Map(draft.amounts).set(handle, allTo(source, target)),
      };
    }
    if (sum(amounts) >= count(source.total)) {
      const from = donor(amounts, target);
      if (from < 0) return draft;
      amounts[from]! -= 1n;
    }
    amounts[target]! += 1n;
  }
  const next = new Map(draft.amounts);
  next.set(handle, amounts);
  return { ...draft, amounts: next };
}

/** Direct decimal entry avoids a press per point for very large totals. */
export function setDamageAmount(
  draft: DamageDraft,
  domain: DamageDomain,
  handle: string,
  target: number,
  text: string,
): DamageDraft {
  const source = sourceOf(domain, handle);
  if (
    !source ||
    source.singleRecipientOnly ||
    !Number.isInteger(target) ||
    target < 0 ||
    target >= source.targets.length ||
    !/^[0-9]*$/.test(text)
  ) {
    return draft;
  }
  const digits = text.replace(/^0+/, "") || "0";
  if (digits.length > source.total.length) return draft;
  const amount = BigInt(digits);
  const amounts = [...amountsOf(draft, source)];
  if (amount > count(source.total) || amounts[target] === amount) return draft;
  amounts[target] = amount;
  return { ...draft, amounts: new Map(draft.amounts).set(handle, amounts) };
}

/** Basic numeric total completeness for one source (engine probe checks trample/routes). */
export function sourceComplete(
  draft: DamageDraft,
  source: DamageSource,
): boolean {
  const amounts = amountsOf(draft, source);
  return (
    amounts.length === source.targets.length &&
    amounts.every((amount) => amount >= 0n) &&
    sum(amounts) === count(source.total) &&
    (!source.singleRecipientOnly ||
      amounts.filter((value) => value > 0n).length <= 1)
  );
}

/** Confirm readiness: local total check AND authoritative engine probe (when connected). */
export function canConfirmDamage(
  draft: DamageDraft,
  domain: DamageDomain,
  probe?: DamageProbe | null,
): boolean {
  if (!domain.sources.every((source) => sourceComplete(draft, source))) {
    return false;
  }
  return probe ? probe.canSubmit : true;
}

/** Human-readable status directly from engine `query_combat_damage` response. */
export function damageProbeStatus(probe: DamageProbe | null | undefined): string | null {
  if (!probe || probe.canSubmit) return null;
  const deficit = probe.trampleDeficits?.[0];
  if (deficit) {
    return `Assign at least ${deficit.required} lethal damage to blocker before trampling`;
  }
  const reason = probe.reasons?.[0];
  if (!reason) return "Adjust damage assignment";
  switch (reason.kind) {
    case "incorrect-total":
      return `Assign all ${reason.expected} damage (${reason.assigned} assigned)`;
    case "single-recipient-only-violation":
      return "Assign all damage to one target";
    case "mixed-unblocked-and-ordinary-route":
      return "Assign damage to blockers or unblocked defender, not both";
    case "insufficient-trample":
      return `Assign at least ${reason.required} lethal damage to blocker before trampling`;
    default:
      return "Adjust damage assignment";
  }
}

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
  `${JSON.stringify(source.alternative ?? null)}|${source.defendingObject ?? ""}|${!!source.singleRecipientOnly}|${source.total}|${source.targets.map(targetKey).join(",")}`;

/**
 * After the game changes under the same decision: a source offered exactly as
 * before keeps its split; any other starts again.
 */
export function reconcileDamage(
  draft: DamageDraft,
  previous: DamageDomain | null,
  domain: DamageDomain,
  suggested?: DamageProbe["suggestedAssignments"],
): { draft: DamageDraft; changed: boolean } {
  const fallback = startDamage(domain, suggested);
  let changed = false;
  const amounts = new Map<string, readonly bigint[]>();
  for (const source of domain.sources) {
    const before = previous ? sourceOf(previous, source.source) : undefined;
    const kept = draft.amounts.get(source.source);
    if (kept && before && shape(before) === shape(source)) {
      amounts.set(source.source, kept);
    } else {
      amounts.set(source.source, fallback.amounts.get(source.source) ?? defaultSourceSplit(source));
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

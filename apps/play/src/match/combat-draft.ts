import type {
  PlayerCombatProbe,
  PlayerDomain,
} from "@spellwake/application-contracts";

/**
 * Thin UI selection state for declaring attackers and blockers.
 * All MTG combat legality (caps, parity, Menace, banding, taxes, requirements)
 * is owned exclusively by Rust `DecisionSession::query_combat_declaration` via `/combat-probe`.
 */

export type AttackDomain = Extract<PlayerDomain, { kind: "attackers" }>;
export type BlockDomain = Extract<PlayerDomain, { kind: "blockers" }>;
export type CombatTarget = AttackDomain["choices"][number]["defenders"][number];

/** One key per target, so a seat and a card are never confused. */
export const targetKey = (target: CombatTarget): string =>
  target.kind === "seat"
    ? `seat:${target.seatId}`
    : target.kind === "object"
      ? `object:${target.handle}`
      : "stack";

export interface AttackDraft {
  /** Exact creatures awaiting one defender, including an editable All Attack. */
  pending: ReadonlySet<string> | null;
  /** Each attacking creature's one defender. */
  assigned: ReadonlyMap<string, CombatTarget>;
}
export const EMPTY_ATTACK: AttackDraft = { pending: null, assigned: new Map() };

const offeredAttacker = (domain: AttackDomain, handle: string) =>
  domain.choices.find((choice) => choice.attacker === handle);

/** UI highlight set for offered attackers (uses engine `remainingCaps` when present). */
export function eligibleAttackers(
  draft: AttackDraft,
  domain: AttackDomain,
  targets = attackTargets(draft, domain),
  probe?: PlayerCombatProbe | null,
): Set<string> {
  const eligible = new Set([
    ...draft.assigned.keys(),
    ...(draft.pending ?? []),
  ]);
  const maxRemaining = probe?.remainingCaps?.maxAttackers;
  if (
    !domain.singleAttacker &&
    maxRemaining !== undefined &&
    maxRemaining <= (draft.pending?.size ?? 0)
  ) {
    return eligible;
  }
  const shared = draft.pending
    ? new Set(targets.map(targetKey))
    : null;
  for (const { attacker, defenders } of domain.choices) {
    if (
      defenders.some((target) => !shared || shared.has(targetKey(target)))
    ) {
      eligible.add(attacker);
    }
  }
  return eligible;
}

/** Build an editable All Attack draft from offered choices. */
export function attackWithAll(domain: AttackDomain): AttackDraft | null {
  if (!domain.choices.length || domain.singleAttacker) return null;
  if (domain.maxAttackers === 0) return null;
  if (domain.choices.every(({ defenders }) => defenders.length === 1)) {
    const assigned = new Map<string, CombatTarget>();
    for (const { attacker, defenders } of domain.choices) {
      assigned.set(attacker, defenders[0]!);
    }
    return { pending: null, assigned };
  }
  const pending = new Set(domain.choices.map(({ attacker }) => attacker));
  const draft = { ...EMPTY_ATTACK, pending };
  return attackTargets(draft, domain).length ? draft : null;
}

/** Click one of your creatures while declaring attackers. */
export function attackWithCreature(
  draft: AttackDraft,
  domain: AttackDomain,
  handle: string,
): AttackDraft {
  const choice = offeredAttacker(domain, handle);
  if (!choice) return draft;
  if (draft.assigned.has(handle)) {
    const assigned = new Map(draft.assigned);
    assigned.delete(handle);
    return { ...draft, assigned };
  }
  if (draft.pending?.has(handle)) {
    const pending = new Set(draft.pending);
    pending.delete(handle);
    return { ...draft, pending: pending.size ? pending : null };
  }
  const pendingSet = new Set(domain.singleAttacker ? null : draft.pending);
  pendingSet.add(handle);
  const next: AttackDraft = {
    pending: pendingSet,
    assigned: domain.singleAttacker ? EMPTY_ATTACK.assigned : draft.assigned,
  };
  const targets = attackTargets(next, domain);
  if (!targets.length) return draft;
  return pendingSet.size === 1 && choice.defenders.length === 1
    ? attackTarget(next, domain, targets[0]!)
    : next;
}

/** Common defenders offered by the engine for the pending attacker selection. */
export function attackTargets(
  draft: AttackDraft,
  domain: AttackDomain,
): readonly CombatTarget[] {
  const { pending } = draft;
  if (!pending?.size) return [];
  const selected = domain.choices.filter(({ attacker }) =>
    pending.has(attacker),
  );
  const [first, ...rest] = selected;
  if (!first || selected.length !== pending.size) return [];
  const others = rest.map(({ defenders }) => new Set(defenders.map(targetKey)));
  return first.defenders.filter((target) =>
    others.every((keys) => keys.has(targetKey(target))),
  );
}

/** Assign to the whole selection atomically, preserving previous groups. */
export function attackTarget(
  draft: AttackDraft,
  domain: AttackDomain,
  target: CombatTarget,
): AttackDraft {
  if (!draft.pending) return draft;
  const offered = attackTargets(draft, domain).some(
    (entry) => targetKey(entry) === targetKey(target),
  );
  if (!offered) return draft;
  const assigned = new Map(draft.assigned);
  for (const attacker of draft.pending) assigned.set(attacker, target);
  return { pending: null, assigned };
}

/** Thin UI readiness check (authoritative legality comes from `/combat-probe`). */
export function canAttack(
  draft: AttackDraft,
  _domain: AttackDomain,
  probe?: PlayerCombatProbe | null,
): boolean {
  if (!draft.assigned.size || draft.pending !== null) return false;
  return probe ? probe.canSubmit : true;
}

/**
 * Thin UI grouping helper for attacking bands.
 * Engine `/combat-probe` (`banding.valid` / `invalidBands`) is authoritative on band legality.
 */
export function attackBands(
  draft: AttackDraft,
  domain: AttackDomain,
  groups: readonly (readonly string[])[],
  selection: readonly string[],
) {
  const assignments = [...draft.assigned].map(([attacker, defender]) => ({
    attacker,
    defender,
  }));
  const byId = new Map(assignments.map((row) => [row.attacker, row]));
  const sameDefender = (members: readonly string[]) => {
    const first = members[0] && byId.get(members[0]);
    if (!first) return false;
    return members.every((id) => {
      const row = byId.get(id);
      return row && targetKey(row.defender) === targetKey(first.defender);
    });
  };
  const saved = groups.filter((group) => group.length >= 2 && sameDefender(group));
  const membership = new Map<string, number>();
  saved.forEach((group, i) => group.forEach((member) => membership.set(member, i)));
  const available = assignments.filter((row) => !membership.has(row.attacker));
  const hasBanding = domain.choices.some(
    (c) => c.banding || c.bandsWithOther?.length,
  );
  const offered = new Set<string>();
  if (available.length >= 2 && hasBanding) {
    for (const { attacker } of available) {
      if (selection.includes(attacker)) continue;
      if (selection.length > 0 && !sameDefender([...selection, attacker])) continue;
      offered.add(attacker);
    }
  }
  return {
    saved,
    membership,
    offered,
    canForm:
      selection.length >= 2 &&
      selection.every((id) => !membership.has(id)) &&
      sameDefender(selection),
    assignments: assignments.map((row) => {
      const band = membership.get(row.attacker);
      return band === undefined ? row : { ...row, band };
    }),
  };
}

/** Declaring no attackers is offered when engine does not require an attack. */
export const canSkipAttack = (
  domain: AttackDomain,
  probe?: PlayerCombatProbe | null,
): boolean =>
  probe?.requiresDeclaration !== undefined
    ? !probe.requiresDeclaration
    : !domain.requiresAttack && !domain.required.length;

/** After the game changes: keep what is still offered, and never pick a new defender. */
export function reconcileAttack(
  draft: AttackDraft,
  domain: AttackDomain,
): { draft: AttackDraft; changed: boolean } {
  const assigned = new Map<string, CombatTarget>();
  for (const [handle, target] of draft.assigned) {
    const choice = offeredAttacker(domain, handle);
    if (
      choice?.defenders.some((entry) => targetKey(entry) === targetKey(target))
    ) {
      assigned.set(handle, target);
    }
  }
  const pending =
    draft.pending && attackTargets({ ...draft, assigned }, domain).length
      ? draft.pending
      : null;
  const changed =
    assigned.size !== draft.assigned.size || pending !== draft.pending;
  return { draft: changed ? { pending, assigned } : draft, changed };
}

export interface BlockDraft {
  pending: string | null;
  /** Each blocker's attackers, in the order chosen. */
  assigned: ReadonlyMap<string, readonly string[]>;
}
export const EMPTY_BLOCK: BlockDraft = { pending: null, assigned: new Map() };

const offeredBlocker = (domain: BlockDomain, handle: string) =>
  domain.choices.find((choice) => choice.blocker === handle);
const limit = (text: string): number => Number(text) || 0;

/** Thin UI check for clicking a blocker creature. */
export function canSelectBlocker(
  draft: BlockDraft,
  domain: BlockDomain,
  handle: string,
  probe?: PlayerCombatProbe | null,
): boolean {
  if (draft.assigned.has(handle)) return true;
  if (domain.singleBlocker) return true;
  const remaining = probe?.remainingCaps?.maxBlockers;
  return remaining === undefined || remaining > 0;
}

/** Click one of your creatures while declaring blockers. */
export function blockWithCreature(
  draft: BlockDraft,
  domain: BlockDomain,
  handle: string,
): BlockDraft {
  const choice = offeredBlocker(domain, handle);
  if (!choice || !limit(choice.maximum)) return draft;
  if (draft.pending === handle && !draft.assigned.has(handle)) {
    return { ...draft, pending: null };
  }
  if (draft.assigned.has(handle)) {
    const assigned = new Map(draft.assigned);
    assigned.delete(handle);
    return {
      pending: draft.pending === handle ? null : draft.pending,
      assigned,
    };
  }
  if (domain.singleBlocker && draft.assigned.size > 0) {
    return { pending: handle, assigned: new Map() };
  }
  return { ...draft, pending: handle };
}

/** The attacking creatures the selected blocker may block. */
export function blockTargets(
  draft: BlockDraft,
  domain: BlockDomain,
): readonly string[] {
  if (!draft.pending) return [];
  const choice = offeredBlocker(domain, draft.pending);
  if (!choice) return [];
  const chosen = draft.assigned.get(draft.pending) ?? [];
  return chosen.length >= limit(choice.maximum) ? chosen : choice.attackers;
}

/** Click an attacking creature for the selected blocker. */
export function blockAttacker(
  draft: BlockDraft,
  domain: BlockDomain,
  attacker: string,
): BlockDraft {
  const choice = draft.pending ? offeredBlocker(domain, draft.pending) : null;
  if (!draft.pending || !choice || !choice.attackers.includes(attacker)) {
    return draft;
  }
  const current = draft.assigned.get(draft.pending) ?? [];
  const assigned = new Map(draft.assigned);
  const many = limit(choice.maximum) > 1;
  if (current.includes(attacker)) {
    const rest = current.filter((entry) => entry !== attacker);
    if (rest.length > 0) assigned.set(draft.pending, rest);
    else assigned.delete(draft.pending);
    return { pending: draft.pending, assigned };
  }
  if (current.length >= limit(choice.maximum)) return draft;
  assigned.set(draft.pending, [...current, attacker]);
  return { pending: many ? draft.pending : null, assigned };
}

/** Escape leaves selection, keeping every link already made. */
export const cancelPending = <Draft extends AttackDraft | BlockDraft>(
  draft: Draft,
): Draft => (draft.pending === null ? draft : { ...draft, pending: null });

/** Thin UI readiness check (authoritative legality comes from `/combat-probe`). */
export function canBlock(
  draft: BlockDraft,
  _domain: BlockDomain,
  probe?: PlayerCombatProbe | null,
): boolean {
  if (draft.assigned.size === 0) return false;
  if (draft.pending && !draft.assigned.has(draft.pending)) return false;
  return probe ? probe.canSubmit : true;
}

export const canSkipBlock = (
  domain: BlockDomain,
  probe?: PlayerCombatProbe | null,
): boolean =>
  probe?.requiresDeclaration !== undefined
    ? !probe.requiresDeclaration
    : !domain.requiresBlock && !domain.required.length;

export function reconcileBlock(
  draft: BlockDraft,
  domain: BlockDomain,
): { draft: BlockDraft; changed: boolean } {
  let changed = false;
  const assigned = new Map<string, readonly string[]>();
  for (const [handle, attackers] of draft.assigned) {
    const choice = offeredBlocker(domain, handle);
    const kept =
      choice && limit(choice.maximum) > 0
        ? attackers.filter((attacker) => choice.attackers.includes(attacker))
        : [];
    if (kept.length !== attackers.length) changed = true;
    if (kept.length > 0) assigned.set(handle, kept);
  }
  const pending =
    draft.pending && blockTargets({ ...draft, assigned }, domain).length
      ? draft.pending
      : null;
  if (pending !== draft.pending) changed = true;
  return { draft: changed ? { pending, assigned } : draft, changed };
}

/** Only attackers named by at least one block option. */
export const publishedAttackers = (domain: BlockDomain): string[] => [
  ...new Set(domain.choices.flatMap((choice) => choice.attackers)),
];

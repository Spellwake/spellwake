import {
  attackLimit,
  blockLimit,
  validBlocks,
  remainingAttackPlaces,
  validAttackBand,
  validAttackCount,
  type PlayerDomain,
} from "@spellwake/application-contracts";

/**
 * Declaring attackers and blockers, as approved (AT-01 to AT-11, BL-01 to
 * BL-09): a local draft built by clicking, which only Attack, Block, No
 * Attacks or No Blocks submits. Pure, so every gesture can be tested.
 *
 * Attack: select creatures, then choose a defender they can all attack.
 * Clicking an assigned creature removes its assignment.
 * Block: click an offered creature of yours, then an attacking creature. A
 * blocker that may block several keeps its selection while links toggle.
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

/** Compute legal click targets once, without simulating a draft for each rim. */
export function eligibleAttackers(
  draft: AttackDraft,
  domain: AttackDomain,
  targets = attackTargets(draft, domain),
): Set<string> {
  // Single-attacker mode replaces the prior selection on the next click.
  const { assigned, pending } = domain.singleAttacker ? EMPTY_ATTACK : draft;
  const eligible = new Set([...draft.assigned.keys(), ...(draft.pending ?? [])]);
  const needed = (pending?.size ?? 0) + 1;
  if (assigned.size + needed > attackLimit(domain)) return eligible;
  const remaining = remainingAttackPlaces(domain, assigned.values());
  if (!remaining) return eligible;
  const shared = pending
    ? new Set(targets.filter(target => remaining(target) >= needed).map(targetKey))
    : null;
  const required = domain.singleAttacker && domain.required.length ? new Set(domain.required) : null;
  for (const { attacker, defenders } of domain.choices) {
    if (required && !required.has(attacker)) continue;
    if (defenders.some(target => shared ? shared.has(targetKey(target)) : remaining(target) >= needed))
      eligible.add(attacker);
  }
  return eligible;
}

/** Build a draft only. Never choose among multiple defenders for the player. */
export function attackWithAll(domain: AttackDomain): AttackDraft | null {
  if (!domain.choices.length || !validAttackCount(domain, domain.choices.length))
    return null;
  if (domain.choices.every(({ defenders }) => defenders.length === 1)) {
    const assigned = new Map<string, CombatTarget>();
    for (const { attacker, defenders } of domain.choices)
      assigned.set(attacker, defenders[0]!);
    const draft = { pending: null, assigned };
    return canAttack(draft, domain) ? draft : null;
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
  if (
    domain.singleAttacker &&
    domain.required.length &&
    !domain.required.includes(handle)
  )
    return draft;
  const next = {
    pending: new Set(domain.singleAttacker ? null : draft.pending).add(handle),
    assigned: domain.singleAttacker ? EMPTY_ATTACK.assigned : draft.assigned,
  };
  const targets = attackTargets(next, domain);
  if (!targets.length) return draft;
  // Adding a constrained creature to a group must never commit the group.
  return next.pending.size === 1 && choice.defenders.length === 1
    ? attackTarget(next, domain, targets[0]!)
    : next;
}

/** Only offer defenders that can receive the entire pending selection. */
export function attackTargets(
  draft: AttackDraft,
  domain: AttackDomain,
): readonly CombatTarget[] {
  const { pending } = draft;
  // Reserve pending places but allow either parity while splitting defenders.
  if (!pending?.size || draft.assigned.size + pending.size > attackLimit(domain)) return [];
  const selected = domain.choices.filter(({ attacker }) =>
    pending.has(attacker),
  );
  const [first, ...rest] = selected;
  if (!first || selected.length !== pending.size) return [];
  if (
    domain.singleAttacker &&
    domain.required.length &&
    !domain.required.includes(first.attacker)
  )
    return [];
  const others = rest.map(({ defenders }) => new Set(defenders.map(targetKey)));
  const remaining = remainingAttackPlaces(domain, draft.assigned.values());
  if (!remaining) return [];
  return first.defenders.filter(
    (target) =>
      remaining(target) >= pending.size &&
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

/** Attack can be sent: something attacks, nothing waits, and every required creature attacks. */
export function canAttack(draft: AttackDraft, domain: AttackDomain): boolean {
  if (!draft.assigned.size || draft.pending !== null || !validAttackCount(domain, draft.assigned.size)) return false;
  if (!remainingAttackPlaces(domain, draft.assigned.values())) return false;
  for (const [id, defender] of draft.assigned) {
    if (!offeredAttacker(domain, id)?.defenders.some(t => targetKey(t) === targetKey(defender)))
      return false;
  }
  if (domain.singleAttacker) {
    return !domain.required.length || domain.required.some((handle) => draft.assigned.has(handle));
  }
  return domain.required.every((handle) => draft.assigned.has(handle));
}
/** A band belongs to a particular attack draft. Start with a leader, then
 * offer only attackers that preserve a common defender and qualification. */
export function attackBands(
  draft: AttackDraft,
  domain: AttackDomain,
  groups: readonly (readonly string[])[],
  selection: readonly string[],
) {
  const assignments = [...draft.assigned].map(([attacker, defender]) => ({ attacker, defender }));
  const valid = (members: readonly string[]) => {
    const rows = assignments.filter(row => members.includes(row.attacker));
    return rows.length === members.length && validAttackBand(domain.choices, rows);
  };
  const saved = groups.filter(group => group.length >= 2 && valid(group));
  const membership = new Map<string, number>();
  saved.forEach((group, i) => group.forEach(member => membership.set(member, i)));
  const available = assignments.filter(row => !membership.has(row.attacker));
  const offered = new Set<string>();
  if (available.length >= 2 && domain.choices.some(c => c.banding || c.bandsWithOther?.length)) {
    for (const { attacker } of available) {
      if (selection.includes(attacker)) continue;
      if (!valid([...selection, attacker])) continue;
      if (!selection.length && !available.some(peer =>
        peer.attacker !== attacker && valid([attacker, peer.attacker]))) continue;
      offered.add(attacker);
    }
  }
  return {
    saved,
    membership,
    offered,
    canForm: selection.length >= 2 && selection.every(id => !membership.has(id)) && valid(selection),
    assignments: assignments.map(row => {
      const band = membership.get(row.attacker);
      return band === undefined ? row : { ...row, band };
    }),
  };
}

/** Declaring no attackers is offered only when no creature must attack. */
export const canSkipAttack = (domain: AttackDomain): boolean =>
  validAttackCount(domain, 0);

/** Explain count restrictions when a completed assignment cannot be sent. */
export function attackCountIssue(draft: AttackDraft, domain: AttackDomain): string | null {
  const count = draft.assigned.size;
  const limit = attackLimit(domain);
  if (domain.maxAttackers === 0) return "No more attackers allowed";
  if (count > limit) return `Choose at most ${limit} attacker${limit === 1 ? "" : "s"}`;
  if (!remainingAttackPlaces(domain, draft.assigned.values()))
    return "Too many attackers for one defender";
  if (!count || validAttackCount(domain, count)) return null;
  return domain.forbidOddAttackCount
    ? "Choose an even number of attackers"
    : "Choose an odd number of attackers";
}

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
    )
      assigned.set(handle, target);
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

/** At a one-creature limit, selecting another blocker replaces the first. */
export function canSelectBlocker(draft: BlockDraft, domain: BlockDomain, handle: string): boolean {
  const cap = blockLimit(domain);
  return draft.assigned.has(handle) || cap === 1 || draft.assigned.size < cap;
}

/** Click one of your creatures while declaring blockers. */
export function blockWithCreature(
  draft: BlockDraft,
  domain: BlockDomain,
  handle: string,
): BlockDraft {
  const choice = offeredBlocker(domain, handle);
  if (!choice || !limit(choice.maximum)) return draft;
  // A blocker being edited is left alone by its own click only once it has no links.
  if (draft.pending === handle && !draft.assigned.has(handle))
    return { ...draft, pending: null };
  if (draft.assigned.has(handle)) {
    const assigned = new Map(draft.assigned);
    assigned.delete(handle);
    return {
      pending: draft.pending === handle ? null : draft.pending,
      assigned,
    };
  }
  if (!canSelectBlocker(draft, domain, handle)) return draft;
  if (blockLimit(domain) === 1 && draft.assigned.size > 0)
    return { pending: handle, assigned: new Map() };
  return { ...draft, pending: handle };
}

function availableAttacker(domain: BlockDomain, assigned: BlockDraft["assigned"], attacker: string, blocker: string) {
  const cap = domain.atMostOneBlocker?.includes(attacker)
    ? 1 : domain.blockLimits?.find(row => row.attacker === attacker)?.maximum;
  if (cap === undefined) return true;
  let count = 0;
  for (const [other, targets] of assigned)
    if (other !== blocker && targets.includes(attacker) && ++count >= cap) return false;
  return true;
}

/** The attacking creatures the selected blocker may block. */
export function blockTargets(
  draft: BlockDraft,
  domain: BlockDomain,
): readonly string[] {
  if (!draft.pending || (!draft.assigned.has(draft.pending) && draft.assigned.size >= blockLimit(domain))) return [];
  const choice = offeredBlocker(domain, draft.pending);
  if (!choice) return [];
  const chosen = draft.assigned.get(draft.pending) ?? [];
  // At capacity only linked attackers can be clicked to remove a link.
  return chosen.length >= limit(choice.maximum) ? chosen :
    choice.attackers.filter(a => availableAttacker(domain, draft.assigned, a, draft.pending!));
}

/** Click an attacking creature for the selected blocker. */
export function blockAttacker(
  draft: BlockDraft,
  domain: BlockDomain,
  attacker: string,
): BlockDraft {
  const choice = draft.pending ? offeredBlocker(domain, draft.pending) : null;
  if (!draft.pending || !choice || !choice.attackers.includes(attacker))
    return draft;
  const current = draft.assigned.get(draft.pending) ?? [];
  const assigned = new Map(draft.assigned);
  const many = limit(choice.maximum) > 1;
  if (current.includes(attacker)) {
    // A blocker of several toggles one link; the rest stay.
    const rest = current.filter((entry) => entry !== attacker);
    if (rest.length > 0) assigned.set(draft.pending, rest);
    else assigned.delete(draft.pending);
    return { pending: draft.pending, assigned };
  }
  if ((!current.length && assigned.size >= blockLimit(domain)) ||
      current.length >= limit(choice.maximum) ||
      !availableAttacker(domain, draft.assigned, attacker, draft.pending)) return draft;
  assigned.set(draft.pending, [...current, attacker]);
  // An ordinary blocker is finished by its one link.
  return { pending: many ? draft.pending : null, assigned };
}

/** Escape leaves selection, keeping every link already made. */
export const cancelPending = <Draft extends AttackDraft | BlockDraft>(
  draft: Draft,
): Draft => (draft.pending === null ? draft : { ...draft, pending: null });

/** Block can be sent: the whole set meets every count the source set. */
export function canBlock(draft: BlockDraft, domain: BlockDomain): boolean {
  if (draft.assigned.size === 0) return false;
  if (draft.pending && !draft.assigned.has(draft.pending)) return false;
  return validBlocks(domain, [...draft.assigned].map(([blocker, attackers]) => ({ blocker, attackers })));
}

/** Staged groups are already blocked, even with no links from this seat yet. */
export function missingBlockers(draft: BlockDraft, domain: BlockDomain) {
  const staged = new Set(domain.stagedAttackers);
  for (const rule of domain.minimumIfBlocked ?? []) {
    let count = 0;
    for (const targets of draft.assigned.values())
      if (targets.includes(rule.attacker)) count++;
    const missing = limit(rule.minimum) - count;
    if ((count || staged.has(rule.attacker)) && missing > 0)
      return { attacker: rule.attacker, missing };
    staged.delete(rule.attacker);
  }
  for (const targets of draft.assigned.values())
    for (const target of targets) staged.delete(target);
  for (const attacker of staged) return { attacker, missing: 1 };
  return null;
}
export const canSkipBlock = (domain: BlockDomain): boolean =>
  validBlocks(domain, []);

export function reconcileBlock(
  draft: BlockDraft,
  domain: BlockDomain,
): { draft: BlockDraft; changed: boolean } {
  let changed = false;
  const assigned = new Map<string, readonly string[]>();
  for (const [handle, attackers] of draft.assigned) {
    const choice = offeredBlocker(domain, handle);
    const kept =
      choice && assigned.size < blockLimit(domain) && limit(choice.maximum) > 0
        ? attackers.filter((attacker) => choice.attackers.includes(attacker) && availableAttacker(domain, assigned, attacker, handle))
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

/** Sum each defender's price and the assigned creature's own surcharge.
 * The server locks the actual total after declaration taps. */
export function defenderTax(draft: AttackDraft, domain: AttackDomain): string | null {
  const prices = new Map(domain.prices?.map(price => [targetKey(price.defender), price]));
  const byAttacker = new Map(domain.choices.map(c => [c.attacker, c.prices]));
  let mana = 0n, phyrexian = 0n, life = 0n;
  const extras = { sacrifice: 0, tap: 0, "return-to-hand": 0 };
  for (const [attacker, defender] of draft.assigned) {
    const target = targetKey(defender);
    const extra = byAttacker.get(attacker)?.find(p => targetKey(p.defender) === target);
    for (const price of [prices.get(target), extra]) {
      if (!price) continue;
      mana += BigInt(price.generic);
      phyrexian += BigInt(price.whitePhyrexian);
      life += BigInt(price.life ?? 0);
      for (const { kind, count } of price.extraCosts ?? []) extras[kind] += count;
    }
  }
  const parts: string[] = [];
  if (mana) parts.push(`${mana} mana`);
  if (phyrexian) parts.push(`${phyrexian} Phyrexian white`);
  if (life) parts.push(`${life} life`);
  if (extras.sacrifice) parts.push(`sacrifice ${extras.sacrifice}`);
  if (extras.tap) parts.push(`tap ${extras.tap}`);
  if (extras["return-to-hand"]) parts.push(`return ${extras["return-to-hand"]} to hand`);
  return parts.length ? "Attack cost · " + parts.join(" · ") : null;
}

/** Only attackers named by at least one block option. */
export const publishedAttackers = (domain: BlockDomain): string[] => [
  ...new Set(domain.choices.flatMap((choice) => choice.attackers)),
];

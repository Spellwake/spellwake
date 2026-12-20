import { validAttackBand, type PlayerDomain } from "@spellwake/application-contracts";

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

/** A capped seat can receive at most one attacking creature. */
function capped(domain: AttackDomain, target: CombatTarget): boolean {
  return (
    target.kind === "seat" && !!domain.cappedDefenders?.includes(target.seatId)
  );
}

/** Compute legal click targets once, without simulating a draft for each rim. */
export function eligibleAttackers(
  draft: AttackDraft,
  domain: AttackDomain,
  targets = attackTargets(draft, domain),
): Set<string> {
  if (domain.singleAttacker && domain.required.length)
    return new Set(domain.required);
  const shared =
    draft.pending && !domain.singleAttacker
      ? new Set(
          targets.filter((target) => !capped(domain, target)).map(targetKey),
        )
      : null;
  const taken = new Set<string>();
  if (!domain.singleAttacker && domain.cappedDefenders?.length) {
    for (const target of draft.assigned.values())
      if (capped(domain, target)) taken.add(targetKey(target));
  }
  return new Set(
    domain.choices
      .filter(
        ({ attacker, defenders }) =>
          draft.pending?.has(attacker) ||
          defenders.some((target) =>
            shared
              ? shared.has(targetKey(target))
              : !taken.has(targetKey(target)),
          ),
      )
      .map(({ attacker }) => attacker),
  );
}

/** Build a draft only. Never choose among multiple defenders for the player. */
export function attackWithAll(domain: AttackDomain): AttackDraft | null {
  if (
    !domain.choices.length ||
    (domain.singleAttacker && domain.choices.length > 1)
  )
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
  if (!pending?.size || (domain.singleAttacker && pending.size > 1)) return [];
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
  const taken = new Set([...draft.assigned.values()].map(targetKey));
  return first.defenders.filter(
    (target) =>
      (!capped(domain, target) ||
        (!rest.length && !taken.has(targetKey(target)))) &&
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
  if (!draft.assigned.size || draft.pending !== null) return false;
  for (const [id, defender] of draft.assigned) {
    if (!offeredAttacker(domain, id)?.defenders.some(t => targetKey(t) === targetKey(defender)))
      return false;
  }
  if (domain.singleAttacker) {
    return (
      draft.assigned.size === 1 &&
      (!domain.required.length ||
        domain.required.some((handle) => draft.assigned.has(handle)))
    );
  }
  const taken = new Set<string>();
  for (const target of draft.assigned.values()) {
    if (!capped(domain, target)) continue;
    const key = targetKey(target);
    if (taken.has(key)) return false;
    taken.add(key);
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
  domain.required.length === 0;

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
  if (domain.singleBlocker && draft.assigned.size > 0)
    return { pending: handle, assigned: new Map() };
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
  // At capacity only linked attackers can be clicked to remove a link.
  return chosen.length >= limit(choice.maximum) ? chosen : choice.attackers;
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
  if (current.length >= limit(choice.maximum)) return draft;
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
  if (domain.singleBlocker && draft.assigned.size > 1) return false;
  // A selected blocker with no link yet is still waiting for its first.
  if (draft.pending && !draft.assigned.has(draft.pending)) return false;
  for (const [handle, attackers] of draft.assigned) {
    const choice = offeredBlocker(domain, handle);
    if (!choice || new Set(attackers).size !== attackers.length ||
        !attackers.every(target => choice.attackers.includes(target))) return false;
    if (attackers.length < Math.max(1, limit(choice.minimum))) return false;
    if (attackers.length > limit(choice.maximum)) return false;
  }
  if (!domain.required.every((handle) => draft.assigned.has(handle)))
    return false;
  return !missingBlockers(draft, domain);
}

/** Only partially satisfied restrictions matter. An unblocked creature
 * with menace is not a reason to reject an otherwise valid declaration. */
export function missingBlockers(draft: BlockDraft, domain: BlockDomain) {
  for (const rule of domain.minimumIfBlocked ?? []) {
    let count = 0;
    for (const targets of draft.assigned.values())
      if (targets.includes(rule.attacker)) count++;
    const missing = limit(rule.minimum) - count;
    if (count && missing > 0) return { attacker: rule.attacker, missing };
  }
  return null;
}
export const canSkipBlock = (domain: BlockDomain): boolean =>
  domain.required.length === 0;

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

/** Base costs published per defender. A later payment decision includes
 * additional costs specific to the individual attackers. */
export function defenderTax(draft: AttackDraft, domain: AttackDomain): string | null {
  if (!domain.prices?.length) return null;
  const prices = new Map(domain.prices.map(price => [targetKey(price.defender), price]));
  let mana = 0n, phyrexian = 0n, life = 0n;
  const extras = { sacrifice: 0, tap: 0, "return-to-hand": 0 };
  for (const defender of draft.assigned.values()) {
    const price = prices.get(targetKey(defender));
    if (!price) continue;
    mana += BigInt(price.generic);
    phyrexian += BigInt(price.whitePhyrexian);
    life += BigInt(price.life ?? 0);
    for (const { kind, count } of price.extraCosts ?? []) extras[kind] += count;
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

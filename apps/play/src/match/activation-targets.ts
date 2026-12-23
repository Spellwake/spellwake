import { playerTargetKey, type PlayerTarget } from "@spellwake/application-contracts";

export function targetGroupLabel(current: number, width: number) {
  return width > 1 ? `Group ${current} / ${width}` : "Targets";
}

export function activationTargets(plans: PlayerTarget[][][], groups: PlayerTarget[][], singleSet = false) {
  const index = groups.length - 1;
  const width = plans[0]?.length ?? 0;
  const next = new Map<string, PlayerTarget>();
  // A spell with a single fixed large group carries one verified ordering
  // per set. Keep click order for Undo, and submit the server's ordering.
  const size = plans[0]?.[0]?.length ?? 0;
  if (singleSet && width === 1 && index === 0 && size >= 3 &&
      plans.every(plan => plan.length === 1 && plan[0]?.length === size)) {
    const picked = new Set(groups[0]!.map(playerTargetKey));
    let witness: PlayerTarget[][] | undefined;
    for (const plan of plans) {
      const remaining = plan[0]!.filter(target => !picked.has(playerTargetKey(target)));
      if (remaining.length + groups[0]!.length !== size) continue;
      if (!remaining.length) witness = plan;
      for (const target of remaining) next.set(playerTargetKey(target), target);
    }
    return { targets: [...next.values()], ready: !!witness, last: true, width, witness };
  }
  let ready = false;
  for (const plan of plans) {
    if (index < 0 || index >= width || plan.length !== width) continue;
    if (!groups.every((group, i) => {
      const offered = plan[i]!;
      return (i === index || group.length === offered.length) &&
        group.every((target, j) => offered[j] && playerTargetKey(target) === playerTargetKey(offered[j]!));
    })) continue;
    const target = plan[index]![groups[index]!.length];
    if (target) next.set(playerTargetKey(target), target);
    else ready = true;
  }
  return { targets: [...next.values()], ready, last: groups.length === width, width };
}

export function undoActivationTarget(groups: PlayerTarget[][]) {
  const current = groups.at(-1);
  if (!current?.length) return groups.length > 1 ? groups.slice(0, -1) : undefined;
  return [...groups.slice(0, -1), current.slice(0, -1)];
}

/** Project the issued requirement rows over the remaining positions. Targets
 * covering the same rows are equivalent for this check. No possible unions
 * are precomputed, and only one path through unmet rows is retained. */
export function requiredTargetProgress(
  rows: readonly (readonly PlayerTarget[])[] | undefined,
  picked: readonly (PlayerTarget | null)[],
  remaining: readonly { targets: readonly PlayerTarget[]; count: number }[],
) {
  if (!rows?.length) return;
  const masks = new Map<string, bigint>();
  rows.forEach((row, i) => {
    for (const t of row) {
      const key = playerTargetKey(t);
      masks.set(key, (masks.get(key) ?? 0n) | (1n << BigInt(i)));
    }
  });
  const mask = (t: PlayerTarget) => masks.get(playerTargetKey(t)) ?? 0n;
  const full = (1n << BigInt(rows.length)) - 1n;
  let selected = 0n;
  for (const t of picked) if (t) selected |= mask(t);
  const domains = new Map<string, { choices: bigint[]; capacity: number }>();
  for (const { targets, count } of remaining) {
    if (count <= 0) continue;
    const choices = [...new Set(targets.map(mask))].filter(n => (n & ~selected) !== 0n).sort();
    if (!choices.length) continue;
    const key = choices.join(",");
    const group = domains.get(key) ?? { choices, capacity: 0 };
    group.capacity += count;
    domains.set(key, group);
  }
  const groups = [...domains.values()];
  const open = rows.map((row, i) => ({ size: row.length, bit: 1n << BigInt(i) }))
    .filter(row => !(row.bit & selected)).sort((a, b) => a.size - b.size);
  const capacity = groups.reduce((n, g) => n + g.capacity, 0);
  const width = (bits: bigint) => {
    let count = 0;
    for (; bits; bits &= bits - 1n) count++;
    return count;
  };
  const widest = groups.reduce((n, g) => g.choices.reduce((m, b) => Math.max(m, width(b & ~selected)), n), 0);
  function* options(bit: bigint) {
    for (const [index, group] of groups.entries())
      for (const choice of group.choices) if (choice & bit) yield { index, choice };
  }
  const feasible = (start: bigint) => {
    if (start === full) return true;
    if (width(full ^ start) > capacity * widest) return false;
    const left = groups.map(g => g.capacity);
    const stack = [{ covered: start, owner: -1, choices: options(open.find(r => !(r.bit & start))!.bit) }];
    while (stack.length) {
      const current = stack.at(-1)!;
      const next = current.choices.next();
      if (next.done) {
        stack.pop();
        if (current.owner >= 0) left[current.owner]!++;
        continue;
      }
      const { index, choice } = next.value;
      if (!left[index]) continue;
      const covered = current.covered | choice;
      if (covered === full) return true;
      if (width(full ^ covered) > (capacity - stack.length) * widest) continue;
      left[index]!--;
      stack.push({ covered, owner: index, choices: options(open.find(r => !(r.bit & covered))!.bit) });
    }
    return false;
  };
  const cache = new Map<bigint, boolean>();
  const canFinish = (bits: bigint) => {
    if (!cache.has(bits)) cache.set(bits, feasible(bits));
    return cache.get(bits)!;
  };
  return {
    fulfilled: selected === full,
    ready: canFinish(selected),
    allows: (target: PlayerTarget) => canFinish(selected | mask(target)),
  };
}

/** A single repeated group without tuples represents independent picks
 * without replacement. Explicit plans still own all dependent groups. */
export function independentGroup(route: {
  slots?: readonly {
    group?: number | undefined;
    minimum?: number | undefined;
    maximum?: number | undefined;
    requireEachOf?: readonly (readonly PlayerTarget[])[] | undefined;
    tuples?: readonly unknown[] | undefined;
    division?: unknown;
    targets: readonly PlayerTarget[];
  }[] | undefined;
  useSlotTargets?: boolean | undefined;
  targetPlans?: readonly unknown[] | undefined;
}) {
  const { slots } = route;
  const first = slots?.[0];
  if (!first || first.group === undefined || route.useSlotTargets || route.targetPlans?.length ||
      !slots.every(slot => slot.group === first.group && !slot.tuples?.length && !slot.division &&
        slot.targets.length === first.targets.length && slot.targets.every((t, i) =>
          playerTargetKey(t) === playerTargetKey(first.targets[i]!)))) return;
  // Large independent groups carry the count once instead of repeating
  // their candidate list for every possible click.
  const maximum = first.maximum ?? slots.length;
  const minimum = first.minimum ?? maximum;
  if (minimum > maximum || (first.maximum !== undefined &&
      (slots.length !== 1 || first.minimum === undefined || maximum > first.targets.length))) return;
  const legal = new Map(first.targets.map(t => [playerTargetKey(t), t]));
  return (picked: readonly PlayerTarget[]) => {
    const remaining = new Map(legal);
    const valid = picked.length <= maximum && picked.every(t => remaining.delete(playerTargetKey(t)));
    const targets = [...remaining.values()];
    const rule = requiredTargetProgress(first.requireEachOf, picked,
      [{ targets, count: maximum - picked.length - 1 }]);
    const ready = valid && picked.length >= minimum && (!picked.length || !rule || rule.fulfilled);
    return { ready, last: true, width: 1, targets: valid && picked.length < maximum
      ? rule ? targets.filter(rule.allows) : targets : [],
      witness: undefined };
  };
}

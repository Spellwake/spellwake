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

/** A single repeated group without tuples represents independent picks
 * without replacement. Explicit plans still own all dependent groups. */
export function independentGroup(route: {
  slots?: readonly {
    group?: number | undefined;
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
  const legal = new Map(first.targets.map(t => [playerTargetKey(t), t]));
  return (picked: readonly PlayerTarget[]) => {
    const remaining = new Map(legal);
    const valid = picked.length <= slots.length && picked.every(t => remaining.delete(playerTargetKey(t)));
    const ready = valid && picked.length === slots.length;
    return { ready, last: true, width: 1, targets: valid && !ready ? [...remaining.values()] : [],
      witness: undefined };
  };
}

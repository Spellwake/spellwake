import {
  playerTargetKey,
  divisionAmount,
  validDivision,
  type DivisionAmount,
  type PlayerChoice,
  type PlayerDomain,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import { targetListReady, toggledTarget } from "./decision-drafts";

type Domain = Extract<PlayerDomain, { kind: "target-list" }>;
type Reply = Extract<PlayerChoice, { kind: "target-list" }>;
type Row = Omit<NonNullable<Domain["targetSlots"]>[number], "slotIndex">;
export type TargetDraft = { chosen: PlayerTarget[][]; shares?: DivisionAmount[] };

/** Slot order matters, including repeated clauses and empty optional slots. */
function targetRows(domain: Domain, draft: TargetDraft): Row[] {
  if (domain.targetSlots) return domain.targetSlots;
  const { targets, secondaryTargets } = domain;
  const maximum = Number(domain.maximum);
  if (!secondaryTargets?.length || maximum === 1) {
    return [{ targets, minimum: Number(domain.minimum), maximum }];
  }
  const rows: Row[] = [{ targets, minimum: 1, maximum: 1 }];
  const first = draft.chosen[0]?.[0];
  if (first) {
    const key = playerTargetKey(first);
    const next = secondaryTargets
      .find(({ primary }) => playerTargetKey(primary) === key)
      ?.targets.filter((target) => playerTargetKey(target) !== key);
    if (next?.length) rows.push({ targets: next, minimum: 0, maximum: 1 });
  }
  return rows;
}

/** The engine assigns one total across all expansions of the divided clause. */
export function targetListView(domain: Domain, draft: TargetDraft) {
  const rows = targetRows(domain, draft);
  const chosen = rows.map((_, index) => draft.chosen[index] ?? []);
  const divided = rows.flatMap((row, index) =>
    row.divisionTotal === undefined ? [] : (chosen[index] ?? []),
  );
  const total =
    rows.find((row) => row.divisionTotal !== undefined)?.divisionTotal ?? 0;
  const shares = draft.shares ?? divided.map((_, index) => {
    const count = BigInt(divided.length);
    return divisionAmount(BigInt(total) / count + (BigInt(index) < BigInt(total) % count ? 1n : 0n));
  });
  const left = divisionAmount(BigInt(total) - shares.reduce((sum, value) => sum + BigInt(value), 0n));
  const targets = chosen.flat();
  let reply: Reply | null = null;
  if (domain.targetSlots) {
    const complete = rows.every(({ minimum, maximum }, index) => {
      const count = chosen[index]?.length ?? 0;
      return count >= minimum && count <= maximum;
    });
    const allocated = validDivision(shares, divided.length, total);
    if (complete && allocated) {
      reply = {
        kind: "target-list",
        targets: [],
        slotTargets: chosen,
        ...(divided.length ? { targetDivision: shares } : {}),
      };
    }
  } else if (targetListReady(domain, targets)) {
    reply = { kind: "target-list", targets };
  }
  return {
    rows,
    chosen,
    count: targets.length,
    divided,
    total,
    shares,
    left,
    reply,
  };
}

export function toggleTargetRow(
  domain: Domain,
  draft: TargetDraft,
  index: number,
  target: PlayerTarget,
): TargetDraft {
  const { rows, chosen, divided, total } = targetListView(domain, draft);
  const row = rows[index];
  if (!row) return draft;
  const key = playerTargetKey(target);
  if (!row.targets.some((other) => playerTargetKey(other) === key))
    return draft;
  const selected = chosen[index] ?? [];
  const active = selected.some((other) => playerTargetKey(other) === key);
  const replace = row.maximum === 1 && selected.length === 1 && !active;
  if (
    !active &&
    !replace &&
    row.divisionTotal !== undefined &&
    BigInt(divided.length) >= BigInt(total)
  )
    return draft;
  const next = toggledTarget(
    { ...domain, targets: row.targets, maximum: String(row.maximum) },
    replace ? [] : selected,
    target,
  );
  if (index === 0 && domain.secondaryTargets?.length) return { chosen: [next] };
  chosen[index] = next;
  return row.divisionTotal === undefined ? { ...draft, chosen } : { chosen };
}

/** Editing a share uses the unassigned amount before drawing from the other
 * recipients. Preserve the required one point on every chosen target. */
export function setDivisionShare(
  total: DivisionAmount,
  shares: readonly DivisionAmount[],
  index: number,
  text: string,
): DivisionAmount[] | null {
  if (!shares[index] || !/^[1-9][0-9]*$/.test(text) || text.length > String(total).length) return null;
  const next = BigInt(text);
  if (next + BigInt(shares.length - 1) > BigInt(total)) return null;
  const values = shares.map(n => BigInt(n));
  values[index] = next;
  let owed = values.reduce((sum, n) => sum + n, 0n) - BigInt(total);
  for (let i = values.length - 1; i >= 0 && owed > 0n; i--) {
    if (i === index) continue;
    const available = values[i]! - 1n;
    const take = available < owed ? available : owed;
    values[i] = values[i]! - take;
    owed -= take;
  }
  return values.map(divisionAmount);
}

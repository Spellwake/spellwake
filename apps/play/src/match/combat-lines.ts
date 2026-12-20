import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { publishedAttackers, type BlockDomain, type BlockDraft, type CombatTarget } from "./combat-draft";

export interface CombatLine {
  from: string;
  to: string;
  tone: "copper" | "gold" | "preview";
  /** A known seat attack may collapse to a direction marker at rest. */
  directional?: boolean;
}

export function attackLine(attacker: string, defender: CombatTarget): CombatLine {
  return {
    from: "card:" + attacker,
    to: defender.kind === "seat" ? "seat:" + defender.seatId : "card:" + defender.handle,
    directional: defender.kind === "seat",
    tone: "copper",
  };
}

export function blockLines(blocker: string, attackers: readonly string[]): CombatLine[] {
  return attackers.map(attacker => ({
    from: "card:" + blocker, to: "card:" + attacker, tone: "gold",
  }));
}

export function confirmedLines(combat: NonNullable<PlayerSnapshot["combat"]>): CombatLine[] {
  return [
    ...(combat.attackers ?? []).map(({ attacker, defender }) => attackLine(attacker, defender)),
    ...(combat.blockers ?? []).flatMap(({ blocker, attackers }) => blockLines(blocker, attackers)),
  ];
}

/** A block offer describes legal links only. It cannot replace the published
 * attacks, including attacks on other seats, battles and planeswalkers. */
export function blockPreview(
  confirmed: readonly CombatLine[],
  domain: BlockDomain,
  draft: BlockDraft,
  viewer: string,
) {
  const attackers = new Set<string>();
  const defenders = new Set<string>();
  // During a block choice the defending player needs all destinations
  // without hover, even on a touch-only device.
  const lines = confirmed.map(line => line.directional ? { ...line, directional: false } : line);
  const links = new Map<string, Set<string>>();
  for (const line of confirmed) {
    if (line.tone === "copper") {
      attackers.add(line.from.slice("card:".length));
      if (line.to.startsWith("seat:")) defenders.add(line.to.slice("seat:".length));
    } else if (line.tone === "gold") {
      const targets = links.get(line.from) ?? new Set<string>();
      targets.add(line.to);
      links.set(line.from, targets);
    }
  }
  // Older projections may provide only the block offer.
  for (const attacker of publishedAttackers(domain)) {
    if (attackers.has(attacker)) continue;
    const seatId = domain.defendingSeatId ?? viewer;
    attackers.add(attacker);
    defenders.add(seatId);
    lines.push({ ...attackLine(attacker, { kind: "seat", seatId }), directional: false });
  }
  for (const [blocker, chosen] of draft.assigned) {
    for (const line of blockLines(blocker, chosen)) {
      if (!links.get(line.from)?.has(line.to)) lines.push(line);
    }
  }
  return { lines, attackers, defenders };
}

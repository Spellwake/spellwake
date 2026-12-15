import type { PlayerSnapshot } from "@spellwake/application-contracts";

type View = Pick<PlayerSnapshot, "viewerSeatId" | "basis">;
type Basis = View["basis"];

/** A keep can leave the viewer waiting before turn one exists. A missing
 * stream update here needs the same read-back as a missed priority change. */
export function waitingOnTable(
  snapshot: Pick<PlayerSnapshot, "viewerSeatId" | "decisions" | "turn">,
): boolean {
  const { viewerSeatId, decisions, turn } = snapshot;
  if (decisions.length) {
    return !decisions.some((d) => d.respondingSeatIds.includes(viewerSeatId));
  }
  return !turn?.prioritySeatIds.includes(viewerSeatId);
}

export function sameView(a: View, b: View): boolean {
  return a.viewerSeatId === b.viewerSeatId &&
    a.basis.gameId === b.basis.gameId &&
    a.basis.contextId === b.basis.contextId;
}

/** Only a snapshot on this exact timeline can confirm the command. */
export function coversBasis(view: View, basis: Basis): boolean {
  const seen = view.basis;
  return seen.gameId === basis.gameId &&
    seen.contextId === basis.contextId &&
    seen.epoch === basis.epoch &&
    BigInt(seen.revision) >= BigInt(basis.revision);
}

/** Keep a delayed read from rolling the stream back. Equal revisions may
 * still update private offers or presentation, so accept them. */
export function staleSnapshot(previous: View | null, next: View): boolean {
  if (!previous || !sameView(previous, next)) return false;
  if (previous.basis.epoch !== next.basis.epoch) {
    return BigInt(previous.basis.epoch) > BigInt(next.basis.epoch);
  }
  return BigInt(previous.basis.revision) > BigInt(next.basis.revision);
}

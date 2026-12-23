import { followDecisionRead } from "./decision-read";
import type { PlayerChoice, PlayerCombatProbeRequest } from "@spellwake/application-contracts";
import type { MatchAction } from "./combat-actions";

export type CombatDeclaration = Extract<PlayerChoice, { kind: "attackers" | "blockers" }>;

export function checkDeclaration(
  probe: (request: PlayerCombatProbeRequest, signal: AbortSignal) => Promise<boolean | null>,
  request: PlayerCombatProbeRequest,
  receive: (result: boolean | null) => void,
) {
  return followDecisionRead(signal => probe(request, signal), receive);
}

/** A negative answer only rules out this exact submission. Keep editing and Back available. */
export function checkedDeclaration<T extends { primary: MatchAction; status: string | null }>(
  controls: T,
  kind: CombatDeclaration["kind"],
  result: boolean | null | undefined,
): T {
  if (result === true) return controls;
  return {
    ...controls,
    primary: { ...controls.primary, disabled: true, pending: result == null, onActivate: () => {} },
    status: result === false ? "Adjust " + kind : result === null ? "Checking " + kind + "…" : controls.status,
  };
}

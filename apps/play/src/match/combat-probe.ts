import { followDecisionRead } from "./decision-read";
import type {
  PlayerChoice,
  PlayerCombatProbe,
  PlayerCombatProbeRequest,
} from "@spellwake/application-contracts";
import type { MatchAction } from "./combat-actions";

export type CombatDeclaration = Extract<
  PlayerChoice,
  { kind: "attackers" | "blockers" }
>;

export function checkDeclaration(
  probe: (
    request: PlayerCombatProbeRequest,
    signal: AbortSignal,
  ) => Promise<PlayerCombatProbe | null>,
  request: PlayerCombatProbeRequest,
  receive: (result: PlayerCombatProbe | null) => void,
) {
  return followDecisionRead((signal) => probe(request, signal), receive);
}

/** Format engine-authored structured combat feedback directly from `/combat-probe`. */
export function combatProbeStatus(
  probe: PlayerCombatProbe | null | undefined,
  kind: CombatDeclaration["kind"],
): string | null {
  if (!probe) return null;
  const deficit = probe.menaceDeficits?.[0];
  if (deficit && deficit.missing > 0) {
    return `Choose ${deficit.missing} more blocker${deficit.missing === 1 ? "" : "s"}`;
  }
  for (const reason of probe.reasons ?? []) {
    switch (reason.kind) {
      case "attacker-cap-exceeded":
        return `Choose at most ${reason.maximum} attacker${reason.maximum === 1 ? "" : "s"}`;
      case "defender-cap-exceeded":
        return "Too many attackers for one defender";
      case "forbidden-attack-parity":
        return reason.forbidOdd
          ? "Choose an even number of attackers"
          : "Choose an odd number of attackers";
      case "attack-requirement-unsatisfied":
        return "Assign required attackers";
      case "band-invalid":
        return "Adjust attacking band";
      case "unpayable-combat-tax":
        return "Cannot pay combat tax";
      case "blocker-cap-exceeded":
        return `Choose at most ${reason.maximum} blocker${reason.maximum === 1 ? "" : "s"}`;
      case "attacker-blocker-cap-exceeded":
        return `At most ${reason.maximum} blocker${reason.maximum === 1 ? "" : "s"} on that attacker`;
      case "menace-deficit": {
        const missing = Math.max(1, reason.required - reason.assigned);
        return `Choose ${missing} more blocker${missing === 1 ? "" : "s"}`;
      }
      case "staged-minimum-unsatisfied":
        return "Assign at least 1 more blocker";
      case "block-requirement-unsatisfied":
        return "Assign required blockers";
      case "duplicate-attacker":
      case "illegal-attacker":
      case "illegal-defender":
      case "duplicate-blocker":
      case "illegal-blocker":
      case "illegal-block-target":
      case "invalid-declaration":
        return "Adjust " + kind;
    }
  }
  const tax = probe.taxes;
  if (tax) {
    const parts: string[] = [];
    if (tax.generic !== "0") parts.push(`${tax.generic} mana`);
    if (tax.whitePhyrexian !== "0") {
      parts.push(`${tax.whitePhyrexian} Phyrexian white`);
    }
    if (tax.life !== "0") parts.push(`${tax.life} life`);
    if (tax.extraCostCount > 0) {
      parts.push(
        `${tax.extraCostCount} extra cost${tax.extraCostCount === 1 ? "" : "s"}`,
      );
    }
    if (parts.length > 0) {
      return (
        (kind === "attackers" ? "Attack cost · " : "Block cost · ") +
        parts.join(" · ")
      );
    }
  }
  return probe.canSubmit ? null : "Adjust " + kind;
}

/** A negative answer only rules out this exact submission. Keep editing and Back available. */
export function checkedDeclaration<
  T extends { primary: MatchAction; status: string | null },
>(
  controls: T,
  kind: CombatDeclaration["kind"],
  result: PlayerCombatProbe | null | undefined,
): T {
  const engineStatus = combatProbeStatus(result, kind);
  if (result?.canSubmit === true) {
    return engineStatus ? { ...controls, status: engineStatus } : controls;
  }
  return {
    ...controls,
    primary: {
      ...controls.primary,
      disabled: true,
      pending: result == null,
      onActivate: () => {},
    },
    status:
      result === null
        ? "Checking " + kind + "…"
        : engineStatus ?? controls.status,
  };
}

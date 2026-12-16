import type { PlayerObject } from "@spellwake/application-contracts";

/** Wording belongs to the handle. Rules-derived actions can lack a printed paragraph. */
export function abilityRulesText(ability: PlayerObject["abilities"][number]): string {
  return ability.oracleText ?? ability.label;
}

import type { PlayerObject } from "@spellwake/application-contracts";
import { LoyaltyBadge } from "../../components/CardIcon";
import { abilityRulesText } from "../../match/ability-rules";
import { RulesText, type StageChoice } from "./DecisionStage";

/** Keep the activated cost with its effect in both ways of opening a card. */
export function abilityChoice(
  ability: PlayerObject["abilities"][number],
): StageChoice {
  const text = abilityRulesText(ability);
  const split = text.indexOf(": ");
  const cost = split > 0 ? text.slice(0, split) : undefined;
  return {
    id: ability.handle,
    label: split > 0 ? text.slice(split + 2) : text,
    cost: cost && /^[+−-]?(?:\d+|X)$/i.test(cost)
      ? <LoyaltyBadge value={cost} />
      : cost ? <RulesText text={cost} /> : undefined,
  };
}

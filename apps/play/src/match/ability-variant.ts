import type { PlayerObject } from "@spellwake/application-contracts";

type Ability = PlayerObject["abilities"][number];

/** Each X offer is a complete alternative, including its own targets and taps. */
export function abilityVariant(ability: Ability, index: number) {
  const offer = ability.activation;
  const choices = offer?.xChoices;
  const choice = choices?.[index];
  if (!Number.isSafeInteger(index) || index < 0 || (choices && !choice)) return null;
  return {
    value: choice?.x ?? index,
    less: index > 0,
    more: choices ? index + 1 < choices.length : index < Number.MAX_SAFE_INTEGER,
    cost: choice?.cost ?? offer?.cost ?? "",
    targets: choice ? choice.targets : offer?.targets,
    paySources: (choice ? choice.paySources : offer?.paySources) ?? [],
  };
}

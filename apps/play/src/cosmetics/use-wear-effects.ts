import { useAtomValue } from "jotai";
import type { WearEffectSelection } from "spellwake-renderer-benchmark/wear-effects";
import {
  connectedWearDefaultsAtom,
  useWearSeeds,
  wearTierOf,
} from "./wear-effects";

/** Read the viewer's active Card Effect and Sleeve Effect for the 3D match tabletop. */
export function useActiveWearEffects(): {
  cardEffect: WearEffectSelection;
  sleeveEffect: WearEffectSelection;
} {
  const connected = useAtomValue(connectedWearDefaultsAtom);
  const { seedFor } = useWearSeeds();

  const cardTier = wearTierOf(connected.cardEffectId, "card");
  const sleeveTier = wearTierOf(connected.sleeveEffectId, "sleeve");

  return {
    cardEffect: { tier: cardTier, seed: seedFor("card", cardTier) },
    sleeveEffect: { tier: sleeveTier, seed: seedFor("sleeve", sleeveTier) },
  };
}

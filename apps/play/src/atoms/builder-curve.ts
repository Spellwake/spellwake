import { atomWithStorage } from "jotai/utils";

/**
 * Remembers whether the shared BuilderListPane mana curve dock is expanded per
 * builder surface key (e.g. "deck", "limited-deck", "draft-pool", "cube").
 */
export const builderCurveExpandedAtom = atomWithStorage<
  Record<string, boolean>
>("spellwake:builder:curve-expanded:v1", {});

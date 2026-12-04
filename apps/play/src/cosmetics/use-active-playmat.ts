import { useAtomValue } from "jotai";
import type { PlaymatEffectSelection } from "spellwake-renderer-benchmark/playmat-effects";
import { useAccountSummary } from "../data/account";
import {
  connectedPlaymatEffectDefaultAtom,
  playmatEffectIdOf,
  usePlaymatEffectSeeds,
} from "./playmat-effects";

/**
 * Read the viewer's equipped playmat ID (null when none is equipped, which is the
 * default because no playmats are granted free).
 */
export function useActivePlaymat(): string | null {
  const account = useAccountSummary();
  return account.data?.defaults.playmatId ?? null;
}

/**
 * Read the viewer's equipped 3D dice cosmetic ID (defaults to Classic Charcoal / starter die).
 */
export function useActiveDiceId(): string | null {
  const account = useAccountSummary();
  return account.data?.defaults.diceId ?? null;
}

/**
 * Read the viewer's active Playmat Effect and persisted pattern seed for the 3D tabletop.
 * Defaults cleanly to Clean (zero overhead / bypassed).
 */
export function useActivePlaymatEffect(): PlaymatEffectSelection {
  const connectedId = useAtomValue(connectedPlaymatEffectDefaultAtom);
  const { seedFor } = usePlaymatEffectSeeds();
  const effectId = playmatEffectIdOf(connectedId);
  return { id: effectId, seed: seedFor(effectId) };
}

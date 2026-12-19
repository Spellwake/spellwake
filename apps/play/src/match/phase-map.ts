import type { PlayerTurn } from "@spellwake/application-contracts";

export type MatchPhase =
  | "beginning"
  | "first-main"
  | "combat"
  | "second-main"
  | "end";

/** Maps authoritative engine turn phases to UI phase identifiers and labels (used by Replay & Spectator). */
export const PHASE_MAP: Record<
  PlayerTurn["phase"],
  { phase: MatchPhase; label: string }
> = {
  beginning: { phase: "beginning", label: "Beginning" },
  "precombat-main": { phase: "first-main", label: "First main" },
  combat: { phase: "combat", label: "Combat" },
  "postcombat-main": { phase: "second-main", label: "Second main" },
  ending: { phase: "end", label: "Ending" },
};

import type { ActiveMatchSummary } from "@spellwake/application-contracts";

/** A failed read may recover. Suppress rejoin only for the game explicitly retired by the server. */
export function rejoinState(
  match: Pick<ActiveMatchSummary, "opening" | "structure" | "state">,
  marker: string | null,
): "prompt" | "dismissible" | "superseded" {
  if (!marker) return "prompt";
  if (marker === "1") return "dismissible";
  if (match.state !== "active") return "prompt";
  if (match.opening) return match.opening.gameId === marker ? "superseded" : "prompt";
  // Single-game matches may omit the opening. Never hide another game in a series.
  return match.structure === "bo1" ? "superseded" : "dismissible";
}

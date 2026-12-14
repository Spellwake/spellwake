import type { ApiResponse } from "../data/application-api";
import type { PlayerSnapshot } from "@spellwake/application-contracts";

type Game = { id: string; contextId: string | null };

export type SpectatorFrame = {
  gameId: string;
  snapshot: PlayerSnapshot;
  revealed: boolean;
};

/** The match list advances in real time. Only an authorized snapshot advances a delayed broadcast. */
export async function newestSpectatorFrame(
  games: readonly Game[],
  revealFor: string | null,
  read: (
    gameId: string,
    context: string,
    reveal: boolean,
  ) => Promise<ApiResponse<PlayerSnapshot>>,
): Promise<SpectatorFrame | "waiting" | "denied"> {
  for (let i = games.length - 1; i >= 0; i--) {
    const game = games[i];
    if (!game?.contextId) continue;
    const revealed = game.id === revealFor;
    const result = await read(game.id, game.contextId, revealed);
    if (result.status === "success")
      return { gameId: game.id, snapshot: result.data, revealed };
    if (result.status === "error" || result.data["basis"] === "stale")
      throw new Error("Unable to refresh the broadcast.");
    // A later game can exist for minutes before its first event clears the delay.
    if (result.data["game"] !== "unavailable") return "denied";
  }
  return "waiting";
}

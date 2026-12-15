import type { ApiResponse } from "../data/application-api";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { canReopenStream } from "./connection-heartbeat";

class SpectatorRevisionChanged extends Error {}

export function retrySpectatorRead(count: number, error: unknown): boolean {
  return count === 0 && error instanceof SpectatorRevisionChanged;
}

type Game = { id: string; contextId: string | null };

export type SpectatorFrame = {
  gameId: string;
  snapshot: PlayerSnapshot;
};

/** The match list advances in real time. Only an authorized snapshot advances a delayed broadcast. */
export async function newestSpectatorFrame(
  games: readonly Game[],
  showHands: boolean,
  read: (
    gameId: string,
    context: string,
    reveal: boolean,
  ) => Promise<ApiResponse<PlayerSnapshot>>,
): Promise<SpectatorFrame | "waiting" | "denied"> {
  for (let i = games.length - 1; i >= 0; i--) {
    const game = games[i];
    if (!game?.contextId) continue;
    const result = await read(game.id, game.contextId, showHands);
    if (result.status === "success")
      return { gameId: game.id, snapshot: result.data };
    if (result.status === "error")
      throw new Error("Unable to refresh the broadcast.");
    if (canReopenStream(result.data))
      throw new SpectatorRevisionChanged("Unable to refresh the broadcast.");
    // A later game can exist for minutes before its first event clears the delay.
    if (result.data["game"] !== "unavailable" || Object.keys(result.data).length !== 1)
      return "denied";
  }
  return "waiting";
}

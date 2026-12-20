import type { ApiResponse } from "../data/application-api";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { canReopenStream } from "./connection-heartbeat";
import {
  resolveEffectiveSpectatorDelaySeconds,
  type SpectatorWindowPolicy,
} from "./spectator-overlay";

class SpectatorRevisionChanged extends Error {}

export function retrySpectatorRead(count: number, error: unknown): boolean {
  return count === 0 && error instanceof SpectatorRevisionChanged;
}

/**
 * Adaptive polling interval for live spectator snapshots:
 * - Stops polling once access is definitively denied.
 * - Backs off while waiting for a delayed broadcast window to open so we do
 *   not flood the API with 1 Hz 404s during the anti-snipe delay.
 * - Polls every 1s once live frames are flowing.
 */
export function spectatorRefetchIntervalMs(
  status: "pending" | "error" | "success",
  data: SpectatorFrame | "waiting" | "denied" | undefined,
  policy: SpectatorWindowPolicy,
  startedAtMs?: number | null,
  nowMs: number = Date.now(),
): number | false {
  if (data === "denied") return false;
  if (status === "error") return 4000;
  if (data === "waiting") {
    const delaySeconds = resolveEffectiveSpectatorDelaySeconds(policy);
    if (delaySeconds <= 0) return 2000;
    if (startedAtMs != null && Number.isFinite(startedAtMs)) {
      const remainingMs = startedAtMs + delaySeconds * 1000 - nowMs;
      if (remainingMs > 15_000) {
        return Math.min(15_000, Math.max(5_000, Math.floor(remainingMs / 2)));
      }
      if (remainingMs > 0) {
        return Math.max(2_000, Math.min(5_000, remainingMs));
      }
    }
    return 5_000;
  }
  return 1000;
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

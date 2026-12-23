import type { PlayerSnapshot } from "@spellwake/application-contracts";
import type { ApiResponse } from "../data/application-api";
import { canReopenStream, HEARTBEAT_STALE_MS } from "./connection-heartbeat";
import type { GameRow } from "./game-result";
import { coversBasis, sameView } from "./snapshot-progress";

/** The result and player view travel independently. Only read a missing final
 * revision on the original seat's timeline, never replay the last command. */
export async function catchUpFinalView({
  target, row, signal, current, read, pause, receive,
}: {
  target: Pick<PlayerSnapshot["basis"], "gameId" | "contextId">;
  row: Pick<GameRow, "id" | "contextId" | "acceptedRevision">;
  signal: AbortSignal;
  current: () => PlayerSnapshot | null;
  read: (signal: AbortSignal) => Promise<ApiResponse<PlayerSnapshot>>;
  pause: (delay: number) => Promise<void>;
  receive: (snapshot: PlayerSnapshot) => void;
}) {
  const base = current();
  if (!base || row.id !== target.gameId || row.contextId !== target.contextId ||
      base.basis.gameId !== target.gameId || base.basis.contextId !== target.contextId) return;
  const final = { ...base.basis, revision: row.acceptedRevision };
  const behind = () => {
    const latest = current();
    return !signal.aborted && latest && sameView(base, latest) &&
      latest.basis.epoch === final.epoch && !coversBasis(latest, final);
  };
  for (const delay of [0, 500, 1500]) {
    if (!behind()) return;
    if (delay) await pause(delay);
    if (!behind()) return;
    let reply: ApiResponse<PlayerSnapshot>;
    try {
      reply = await read(AbortSignal.any([signal, AbortSignal.timeout(HEARTBEAT_STALE_MS)]));
    } catch {
      continue;
    }
    if (!behind()) return;
    if (reply.status === "fail" && !canReopenStream(reply.data)) return;
    if (reply.status !== "success") continue;
    if (!sameView(base, reply.data) || reply.data.basis.epoch !== final.epoch) return;
    if (!coversBasis(reply.data, final)) continue;
    receive(reply.data);
    return;
  }
}

import {
  samePlayerBasis,
  validPlayerCursorProgress,
  type PlayerCursor,
  type PlayerSnapshot,
} from "@spellwake/application-contracts";
import type { ApplicationApi } from "../data/application-api";
import { canReopenStream, HEARTBEAT_STALE_MS } from "./connection-heartbeat";
import { sameView, staleSnapshot } from "./snapshot-progress";

type Target = Pick<PlayerSnapshot["basis"], "gameId" | "contextId">;

/** Compare the public coordinates only. The service owns cursor issuance,
 * seat authorization and projection of private information. */
export function checkConnectedView(
  target: Target,
  current: PlayerSnapshot | null,
  previous: PlayerCursor | null,
  snapshot: PlayerSnapshot,
  cursor: PlayerCursor | null,
) {
  if (
    snapshot.basis.gameId !== target.gameId ||
    snapshot.basis.contextId !== target.contextId ||
    (current && !sameView(current, snapshot)) ||
    (previous && !sameView(previous, snapshot))
  )
    return "invalid";
  if (
    cursor &&
    (!samePlayerBasis(cursor.basis, snapshot.basis) ||
      cursor.viewerSeatId !== snapshot.viewerSeatId ||
      cursor.throughEventSequence !== snapshot.throughEventSequence ||
      (previous && !validPlayerCursorProgress(cursor, previous)))
  )
    return "invalid";
  for (const seen of [current, previous]) {
    if (
      seen &&
      (staleSnapshot(seen, snapshot) ||
        BigInt(snapshot.throughEventSequence) <
          BigInt(seen.throughEventSequence))
    )
      return "stale";
  }
  return "current";
}

/** Publish a board and its cursor together. A failed resume can recover
 * through a fresh player read, never by replaying the player's command. */
export async function recoverConnectedMatch({
  api,
  bearer,
  signal,
  target,
  current,
  cursor,
  publish,
}: {
  api: Pick<ApplicationApi, "gameReconnect" | "gameView">;
  bearer: string;
  signal: AbortSignal;
  target: Target;
  current: () => PlayerSnapshot | null;
  cursor: PlayerCursor | null;
  publish: (snapshot: PlayerSnapshot, cursor: PlayerCursor | null) => void;
}): Promise<"live" | "retry" | "ended"> {
  const { gameId, contextId } = target;
  const timeout = () =>
    AbortSignal.any([signal, AbortSignal.timeout(HEARTBEAT_STALE_MS)]);
  if (signal.aborted) return "retry";
  if (cursor) {
    const reply = await api.gameReconnect(
      bearer,
      {
        receipts: { gameId, contextId, outstanding: [] },
        cursor,
      },
      timeout(),
    );
    if (signal.aborted) return "retry";
    if (reply.status === "fail" && !canReopenStream(reply.data)) return "ended";
    if (reply.status === "success") {
      const { snapshot, cursor: next, receipts } = reply.data;
      if (
        !receipts.length &&
        checkConnectedView(target, current(), cursor, snapshot, next) ===
          "current"
      ) {
        publish(snapshot, next);
        return "live";
      }
    }
  }
  const view = await api.gameView(bearer, gameId, contextId, timeout());
  if (signal.aborted) return "retry";
  if (view.status === "fail" && !canReopenStream(view.data)) return "ended";
  if (
    view.status !== "success" ||
    checkConnectedView(target, current(), cursor, view.data, null) !== "current"
  )
    return "retry";
  publish(view.data, null);
  return "live";
}

import {
  samePlayerBasis,
  validPlayerCursorProgress,
  type PlayerCursor,
  type PlayerSnapshot,
} from "@spellwake/application-contracts";
import type { ApplicationApi } from "../data/application-api";
import { canReopenStream, HEARTBEAT_STALE_MS } from "./connection-heartbeat";
import { coversBasis, sameView, staleSnapshot } from "./snapshot-progress";

/**
 * Bounded grace window waiting for an already-connected live SSE stream push
 * before issuing a fallback `POST /view` read when a command response omits an
 * inline authoritative `snapshot` (`command-view`). Never runs when an inline
 * `command-view` snapshot already covers the accepted basis.
 */
export const COMMAND_SYNC_SSE_GRACE_MS = 120;

export type AwaitingViewHandle = {
  basis: PlayerSnapshot["basis"];
  controller: AbortController;
  onCovered?: () => void;
};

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
  discardCursor,
  publish,
}: {
  api: Pick<ApplicationApi, "gameReconnect" | "gameView">;
  bearer: string;
  signal: AbortSignal;
  target: Target;
  current: () => PlayerSnapshot | null;
  cursor: PlayerCursor | null;
  discardCursor?: (cursor: PlayerCursor) => void;
  publish: (snapshot: PlayerSnapshot, cursor: PlayerCursor | null) => void;
}): Promise<"live" | "retry" | "ended" | "superseded"> {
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
    // Retire a refused resume token before the full read. That read may
    // independently time out, in which case the next attempt starts fresh.
    if (reply.status === "fail") discardCursor?.(cursor);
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
  // Only a fresh, unambiguous game view can rule out resuming this game.
  if (view.status === "fail" && view.data.game === "superseded" && Object.keys(view.data).length === 1)
    return "superseded";
  if (view.status === "fail" && !canReopenStream(view.data)) return "ended";
  if (
    view.status !== "success" ||
    checkConnectedView(target, current(), cursor, view.data, null) !== "current"
  )
    return "retry";
  publish(view.data, null);
  return "live";
}

/**
 * Synchronize table state after an accepted command response.
 *
 * Fast paths (0ms wait, 0 fallback HTTP reads):
 * 1. The command response carries an inline authoritative `snapshot` covering
 *    `accepted` (`command-view`).
 * 2. The live SSE stream already delivered a snapshot covering `accepted`.
 *
 * Fallback path (only when no inline snapshot covers `accepted`):
 * Gives an active live SSE stream at most `graceMs` (default 120ms) to push the
 * revision before issuing `POST /view`, with deterministic timer & abort cleanup.
 */
export async function syncAcceptedCommandView({
  api,
  bearer,
  target,
  current,
  accepted,
  inlineSnapshot,
  isLive,
  latestSnapshot,
  receiveSnapshot,
  onAcceptedBasis,
  setAwaitingView,
  getAwaitingView,
  signal,
  graceMs = COMMAND_SYNC_SSE_GRACE_MS,
}: {
  api: Pick<ApplicationApi, "gameView">;
  bearer: string;
  target: Target;
  current: PlayerSnapshot;
  accepted?: PlayerSnapshot["basis"] | undefined;
  inlineSnapshot?: PlayerSnapshot | undefined;
  isLive: () => boolean;
  latestSnapshot: () => PlayerSnapshot | null;
  receiveSnapshot: (
    next: PlayerSnapshot,
    delivery?: "live" | "command" | "stream" | "reconnect",
  ) => PlayerSnapshot;
  onAcceptedBasis?: ((basis: PlayerSnapshot["basis"], viewerSeatId: string) => void) | undefined;
  setAwaitingView: (handle: AwaitingViewHandle | null) => void;
  getAwaitingView: () => AwaitingViewHandle | null;
  signal?: AbortSignal | undefined;
  graceMs?: number | undefined;
}): Promise<{ synced: boolean; snapshot: PlayerSnapshot }> {
  let active = current;
  if (inlineSnapshot && sameView(inlineSnapshot, active)) {
    active = receiveSnapshot(inlineSnapshot, "command");
    if (!accepted || coversBasis(active, accepted)) {
      return { synced: true, snapshot: active };
    }
  }
  const observed = () => {
    const next = latestSnapshot();
    if (!accepted || !next || !sameView(next, active) || !coversBasis(next, accepted)) {
      return false;
    }
    active = next;
    return true;
  };
  if (observed()) return { synced: true, snapshot: active };
  if (accepted) onAcceptedBasis?.(accepted, active.viewerSeatId);
  const controller = new AbortController();
  const onExternalAbort = () => controller.abort();
  if (signal) {
    if (signal.aborted) {
      controller.abort();
      return { synced: false, snapshot: active };
    }
    signal.addEventListener("abort", onExternalAbort, { once: true });
  }
  try {
    if (accepted && isLive() && graceMs > 0) {
      await new Promise<void>((resolve) => {
        let settled = false;
        let timer: ReturnType<typeof setTimeout> | null = null;
        const finish = () => {
          if (settled) return;
          settled = true;
          if (timer !== null) {
            clearTimeout(timer);
            timer = null;
          }
          controller.signal.removeEventListener("abort", finish);
          resolve();
        };
        timer = setTimeout(finish, graceMs);
        controller.signal.addEventListener("abort", finish, { once: true });
        setAwaitingView({
          basis: accepted,
          controller,
          onCovered: finish,
        });
      });
      if (observed()) return { synced: true, snapshot: active };
      if (controller.signal.aborted) return { synced: false, snapshot: active };
    }
    if (accepted) setAwaitingView({ basis: accepted, controller });
    const view = await api.gameView(
      bearer,
      target.gameId,
      target.contextId,
      controller.signal,
    );
    if (observed()) return { synced: true, snapshot: active };
    const last = latestSnapshot();
    if (
      view.status !== "success" ||
      !last ||
      !sameView(last, active) ||
      !sameView(view.data, active)
    ) {
      return { synced: false, snapshot: active };
    }
    active = receiveSnapshot(view.data);
    return {
      synced: !accepted || coversBasis(active, accepted),
      snapshot: active,
    };
  } finally {
    signal?.removeEventListener("abort", onExternalAbort);
    if (getAwaitingView()?.controller === controller) setAwaitingView(null);
  }
}

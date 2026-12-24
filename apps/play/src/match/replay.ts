import {
  playerBasisRegresses,
  playerHistoryQuerySchema,
  playerReplayRequestSchema,
  samePlayerWireValue,
  validPlayerCursorProgress,
  type PlayerCursor,
  type PlayerHistoryQuery,
  type PlayerReplayFrame,
  type PlayerReplayRequest,
  type PlayerVisibleEvent,
} from "@spellwake/application-contracts";
import type { ApplicationApi } from "../data/application-api";

/** A page of a game's history, read from its start. Null where the contract would refuse it. */
export function historyQuery(input: {
  gameId: string;
  contextId: string;
  cursor: PlayerCursor | null;
}): PlayerHistoryQuery | null {
  const query = playerHistoryQuerySchema.safeParse({ ...input, limit: "100" });
  return query.success ? query.data : null;
}

/**
 * The request for the table as it stood after one event, seen from the
 * player's own seat, or with every hand shown once the game is over. Null
 * where the contract would refuse it, so nothing invalid is sent.
 */
export function replayRequest(input: {
  gameId: string;
  contextId: string;
  atEventSequence: string;
  fromEventSequence?: string | null;
  perspectiveSeatId: string;
  everyHand: boolean;
}): PlayerReplayRequest | null {
  const request = playerReplayRequestSchema.safeParse({
    gameId: input.gameId,
    contextId: input.contextId,
    atEventSequence: input.atEventSequence,
    ...(input.fromEventSequence ? { fromEventSequence: input.fromEventSequence } : {}),
    perspectiveSeatId: input.perspectiveSeatId,
    mode: input.everyHand ? "completed-full-information" : "historical-seat",
    history: {
      gameId: input.gameId,
      contextId: input.contextId,
      cursor: null,
      limit: "1",
    },
  });
  return request.success ? request.data : null;
}

/**
 * Resolve the prior event sequence for a strict forward single-step replay
 * transition (`N -> N+1`). Returns `null` for initial loads, backward seeks,
 * non-adjacent jumps, or silent-event gaps so the server emits `replay-seek`.
 */
export function replayForwardFromSequence(
  steps: readonly string[],
  fromStep: number | null,
  toStep: number,
): string | null {
  if (fromStep === null || toStep !== fromStep + 1) return null;
  const fromSeq = steps[fromStep];
  const toSeq = steps[toStep];
  if (!fromSeq || !toSeq) return null;
  try {
    return BigInt(fromSeq) + 1n === BigInt(toSeq) ? fromSeq : null;
  } catch {
    return null;
  }
}

/** Keep cached snapshots and in-flight placeholders within one disclosure scope. */
export function replayFrameKey(
  account: string | undefined,
  game: string | undefined,
  context: string | null | undefined,
  seat: string | null,
  sequence: string | null,
  full: boolean,
  fromSequence?: string | null,
) {
  return fromSequence
    ? (["replay-frame", account, game, context, seat, full, sequence, fromSequence] as const)
    : (["replay-frame", account, game, context, seat, full, sequence] as const);
}

export function mayKeepReplayFrame(
  previous: readonly unknown[] | undefined,
  next: ReturnType<typeof replayFrameKey>,
): boolean {
  return !!previous && next[6] !== null &&
    previous.length >= 7 &&
    next.length >= 7 &&
    next.slice(0, 6).every((part, i) => previous[i] === part);
}

/** Bind the decoded response to this query before caching. Only the archive
 * reader can verify the underlying disclosure authority and release lineage. */
function matchesReplayRequest(frame: PlayerReplayFrame, request: PlayerReplayRequest) {
  const { snapshot, history } = frame;
  const scan = history.scannedThrough;
  const sameView = (value: Pick<PlayerCursor, "basis" | "viewerSeatId">) =>
    value.basis.gameId === request.gameId &&
    value.basis.contextId === request.contextId &&
    value.viewerSeatId === request.perspectiveSeatId;
  // The history page can stop earlier than the requested snapshot.
  return samePlayerWireValue(frame.request, request) &&
    sameView(snapshot) && snapshot.throughEventSequence === request.atEventSequence &&
    samePlayerWireValue(history.query, request.history) &&
    history.viewerSeatId === request.perspectiveSeatId && sameView(scan) &&
    BigInt(scan.throughEventSequence) <= BigInt(request.atEventSequence) &&
    !(history.hasMore && scan.throughEventSequence === request.atEventSequence) &&
    !playerBasisRegresses(scan.basis, snapshot.basis) &&
    history.events.every(event => sameView(event) &&
      BigInt(event.eventSequence) <= BigInt(scan.throughEventSequence) &&
      !playerBasisRegresses(event.basis, scan.basis));
}

export async function readReplayFrame(
  api: Pick<ApplicationApi, "gameReplay">,
  bearer: string,
  request: PlayerReplayRequest,
  signal: AbortSignal,
  onFullUnavailable: () => void,
) {
  signal.throwIfAborted();
  const result = await api.gameReplay(bearer, request, signal);
  signal.throwIfAborted();
  if (result.status === "success" && matchesReplayRequest(result.data, request))
    return result.data.snapshot;
  // A timeout can leave archive publication running. Only an explicit
  // disclosure refusal warrants a new query with its own seat-scoped cache.
  if (request.mode === "completed-full-information" &&
      result.status === "fail" && result.data.mode === "unavailable")
    onFullUnavailable();
  throw new Error("Step unavailable.");
}

/** A game's events as steps to move through, with where each turn begins. */
export type Timeline = {
  /** Each step's event sequence, in order. */
  steps: readonly string[];
  /** The step each turn begins at, in order. */
  turnStarts: readonly number[];
};

/** History pages can contain far fewer than 100 events. Keep only the step
 * index and turn boundaries, and never publish a prefix as a finished game. */
export async function readReplayTimeline(
  api: Pick<ApplicationApi, "gameHistory">,
  bearer: string,
  game: { gameId: string; contextId: string; viewerSeatId: string },
  signal: AbortSignal,
): Promise<Timeline> {
  const { gameId, contextId, viewerSeatId } = game;
  const index = timelineIndex();
  let cursor: PlayerCursor | null = null;
  let retried = false;
  // Bound requests independently of response size, even for empty, sparse scans.
  const requestLimit = 10_000;
  for (let attempt = 0; attempt < requestLimit; attempt++) {
    signal.throwIfAborted();
    const query = historyQuery({ gameId, contextId, cursor });
    if (!query) throw new Error("Invalid history cursor.");
    const result = await api.gameHistory(bearer, query, signal);
    signal.throwIfAborted();
    // Retry the same cursor once across the entire timeline, within the request budget.
    if (!retried && result.status === "error" && result.code === "unavailable") {
      retried = true;
      continue;
    }
    if (result.status !== "success") throw new Error("History unavailable.");
    const { scannedThrough: scan, events, hasMore } = result.data;
    if (!samePlayerWireValue(result.data.query, query) ||
        result.data.viewerSeatId !== viewerSeatId || scan.viewerSeatId !== viewerSeatId ||
        scan.basis.gameId !== gameId || scan.basis.contextId !== contextId ||
        (cursor && !validPlayerCursorProgress(scan, cursor))) {
      throw new Error("History does not match this replay.");
    }
    let previous = BigInt(cursor?.throughEventSequence ?? "0");
    let basis = cursor?.basis;
    const through = BigInt(scan.throughEventSequence);
    if (hasMore && through <= previous) throw new Error("History cursor did not advance.");
    for (const event of events) {
      const at = BigInt(event.eventSequence);
      if (event.viewerSeatId !== viewerSeatId || event.basis.gameId !== gameId ||
          event.basis.contextId !== contextId || at <= previous || at > through ||
          (basis && playerBasisRegresses(basis, event.basis)) ||
          playerBasisRegresses(event.basis, scan.basis)) {
        throw new Error("History event does not match this replay.");
      }
      index.append(event);
      previous = at;
      basis = event.basis;
    }
    if (!hasMore) return index.line;
    cursor = scan;
  }
  throw new Error("Replay history exceeded the request limit.");
}

/** The steps of a game from its events, oldest first; repeated events count once. */
export function timeline(events: readonly PlayerVisibleEvent[]): Timeline {
  const ordered = [
    ...new Map(events.map((event) => [event.eventSequence, event])).values(),
  ].sort((a, b) =>
    BigInt(a.eventSequence) < BigInt(b.eventSequence) ? -1 : 1,
  );
  const index = timelineIndex();
  ordered.forEach(index.append);
  return index.line;
}

function timelineIndex() {
  const steps: string[] = [];
  const turnStarts: number[] = [];
  let turn: string | null = null;
  function append(event: PlayerVisibleEvent) {
    for (const change of event.changes) {
      if (change.kind !== "turn" || !change.turn) continue;
      if (change.turn.number !== turn) {
        turn = change.turn.number;
        turnStarts.push(steps.length);
      }
    }
    steps.push(event.eventSequence);
  }
  return { line: { steps, turnStarts }, append };
}

/** The first step of the turn after the given step's turn; the last step where there is none. */
export function nextTurn(line: Timeline, at: number): number {
  return (
    line.turnStarts.find((start) => start > at) ??
    Math.max(0, line.steps.length - 1)
  );
}

/**
 * The first step of the given step's turn, or of the turn before it when the
 * step already is its turn's first; the opening step where there is none.
 */
export function previousTurn(line: Timeline, at: number): number {
  const earlier = line.turnStarts.filter((start) => start < at);
  return earlier.at(-1) ?? 0;
}

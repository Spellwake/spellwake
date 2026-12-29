import type { ApiResponse } from "../../data/application-api";

type StartResponse = ApiResponse<Record<string, unknown>>;

// Use a stable offset per tab. Changing the interval on every render can
// continuously reset React Query's timer during a countdown.
const pollOffset = Math.floor(Math.random() * 1000);

export function eventPollMs(
  state: { status: string; errorUpdateCount: number; dataUpdatedAt: number; errorUpdatedAt: number },
  normal: number | false = 3000,
): number | false {
  if (normal === false || state.status !== "error") return normal;
  // fetchFailureCount resets on each poll. Use elapsed time since the last
  // successful snapshot, or failed reads on a cold start.
  const misses = state.dataUpdatedAt
    ? Math.floor((state.errorUpdatedAt - state.dataUpdatedAt) / 6000)
    : state.errorUpdateCount - 1;
  return Math.min(15_000, 5000 * 2 ** Math.max(0, misses)) + pollOffset;
}

function eventEnded(state: unknown) {
  return state === "canceled" || state === "cancelled" || state === "completed";
}

export function eventDetailInterval(
  state: Parameters<typeof eventPollMs>[0],
  event: Record<string, unknown> | undefined,
) {
  return eventPollMs(state, eventEnded(event?.state) ? false : 3000);
}

/** A ready player needs to see another seat's vote within the first second.
 * Keep idle, unready and scheduled tables on the ordinary refresh interval. */
export function lobbyRefreshMs(
  event: Record<string, unknown> | undefined,
  seats: readonly Record<string, unknown>[],
  accountId: string | undefined,
): number | false {
  const state = event?.state;
  if (eventEnded(state)) return false;
  if (state === "running") return 1_500;
  if (state === "lobby" && event?.origin === "player" && accountId) {
    const watching = event.host_is_spectator === true && event.host_account_id === accountId;
    const ready = seats.some((seat) =>
      (seat.is_self === true || seat.account_id === accountId) && seat.is_ready === true,
    );
    if (watching || ready || event.countdown_ends_at) return 1_500;
  }
  return event?.countdown_ends_at ? 1_500 : 3_000;
}

/** Editing another seat or waiting for a roster refresh never locks my vote. */
export function blocksReadiness(action: string | null): boolean {
  return action === "deck" || action === "start" || action === "cancel" || action === "leave";
}

/**
 * A positive delay belongs only to the same live player countdown.
 * Zero means refresh a cancelled/replaced clock. All other errors stay
 * visible and never grant permission to repeat a start request.
 */
export function countdownResponse(
  failure: Readonly<Record<string, string>>,
  expected: string | null | undefined,
): number | null {
  if (failure.countdownCancelled) return 0;
  const deadline = failure.countdownEndsAt;
  const delay = Number(failure.remainingMs);
  if (!deadline || !Number.isInteger(delay) || delay < 1 || delay > 5000)
    return null;
  if (!Number.isFinite(Date.parse(deadline))) return null;
  if (!expected || Date.parse(deadline) !== Date.parse(expected)) return 0;
  return delay;
}

/** A stopped or superseded countdown returns control to the refreshed lobby. */
export async function startAfterCountdown(
  expected: string | null | undefined,
  start: () => Promise<StartResponse>,
  refresh: () => Promise<string | null | undefined>,
  signal: AbortSignal,
): Promise<StartResponse | null> {
  for (let attempt = 0; !signal.aborted; attempt++) {
    const result = await start();
    if (signal.aborted) return null;
    if (result.status !== "fail") return result;
    const delay = countdownResponse(result.data, expected);
    if (delay === null) return result;
    if (delay > 0 && attempt === 0) {
      await new Promise((resolve) => setTimeout(resolve, delay + 250));
      if (signal.aborted) return null;
    }
    const current = await refresh();
    if (!delay || current !== expected || signal.aborted) return null;
    // A second refusal on an unchanged clock is a real error. Never loop.
    if (attempt > 0) return result;
  }
  return null;
}

import type { ActiveSessionResponse } from "@spellwake/application-contracts";
import type { ApiResponse } from "../../data/application-api";

type LaunchResult = ApiResponse<Record<string, unknown>>;

interface Launch {
  eventId: string;
  signal: AbortSignal;
  start: () => Promise<LaunchResult>;
  session: () => Promise<ActiveSessionResponse | null>;
}

/** A fresh server decision takes precedence over a previous transport error. */
export function awaitingStarter(session: ActiveSessionResponse | null | undefined, eventId: string) {
  const event = session?.activeSyncEvent;
  return event?.eventId === eventId && event.awaitingStarter === true;
}

/** A paused query or a stalled auth refresh can wait before fetch even runs. */
export async function launchRead<T>(read: Promise<T>, signal: AbortSignal): Promise<T> {
  signal.throwIfAborted();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let abort: (() => void) | undefined;
  try {
    return await Promise.race([
      read,
      new Promise<never>((_, reject) => {
        abort = () => reject(new Error("Launch interrupted"));
        signal.addEventListener("abort", abort, { once: true });
        timer = setTimeout(() => reject(new Error("Table status unavailable")), 5_000);
      }),
    ]);
  } finally {
    if (abort) signal.removeEventListener("abort", abort);
    clearTimeout(timer);
  }
}

/** Distinguish a pending reservation from the 120-second play/draw decision.
 * Only a host can advance provisioning. Reading the session never does that. */
export async function followLaunch(
  initial: LaunchResult,
  { eventId, signal, start, session }: Launch,
): Promise<LaunchResult | null> {
  let result = initial;
  let committed = false;
  let resumeDelay = 500;
  let resumeAt = Date.now() + resumeDelay;
  let prepareUntil = Date.now() + 45_000;
  const finishBy = prepareUntil + 125_000;
  let choiceUntil: number | undefined;
  let missedReads = 0;
  let conflictReads = 0;
  while (!signal.aborted) {
    if (result.status === "success" && result.data.preparing !== true) return result;

    const current = await launchRead(session(), signal).catch(() => null);
    if (signal.aborted) return null;
    const match = current?.activeMatch;
    if (match?.eventId === eventId && match.state === "active") {
      return { status: "success", data: { state: "running", matchId: match.matchId } };
    }
    // The lifecycle worker can open the reservation while the host POST
    // returns a conflict. Only a matching live session can supersede it.
    // Never repeat a rejected mutation or wait on an unrelated reservation.
    if (result.status === "fail") {
      if (match?.eventId !== eventId || match.state !== "ready" || ++conflictReads >= 4) return result;
      await new Promise((resolve) => setTimeout(resolve, 350));
      continue;
    }
    const event = current?.activeSyncEvent;
    const choosing = awaitingStarter(current, eventId);
    const now = Date.now();
    if (now >= finishBy || (!choosing && choiceUntil === undefined && now >= prepareUntil)) {
      return { status: "fail", data: { event: "Table setup is taking too long." } };
    }
    if (event && event.eventId !== eventId) {
      if (result.status === "error") return result;
      return { status: "fail", data: { event: "You’re already at another table." } };
    }
    // The event commits before deck admission for tournaments, while player-hosted
    // constructed single matches keep the lobby open (`state: "lobby"`) and return
    // `state: "preparing"` until bots finish provisioning. Confirm the same lobby
    // or running event before resuming.
    const preCommitPreparing =
      result.status === "success" &&
      result.data.preparing === true &&
      result.data.state === "preparing" &&
      event?.eventId === eventId &&
      event.state === "lobby";
    if (!preCommitPreparing && event?.state !== "running" && match?.eventId !== eventId) {
      if (++missedReads >= 3) {
        if (result.status === "error") return result;
        throw new Error("Table status unavailable");
      }
    } else if (choosing) {
      missedReads = 0;
      committed = true;
      choiceUntil ??= now + 125_000;
      if (now >= choiceUntil) throw new Error("Starting player decision expired");
      // Give the opening-choice request time to open the game itself.
      resumeAt = now + 4_000;
    } else {
      missedReads = 0;
      if (result.status === "error" && !committed) {
        committed = true;
        resumeAt = now + 4_000;
      }
      if (choiceUntil !== undefined) {
        prepareUntil = now + 45_000;
        choiceUntil = undefined;
      }
      if (now >= resumeAt) {
        committed = false;
        result = await start();
        resumeDelay = Math.min(4_000, resumeDelay * 2);
        resumeAt = Date.now() + resumeDelay;
        continue;
      }
    }
    await new Promise((resolve) => setTimeout(resolve, 500));
  }
  return null;
}

/** Releasing a failed launch must not undo a new countdown or an admitted match. */
export function releaseFailedVote(
  failedDeadline: string | null | undefined,
  current: { state: string; countdownEndsAt?: string | null | undefined } | null,
): boolean {
  return !!failedDeadline && current?.state === "lobby" &&
    current.countdownEndsAt === failedDeadline;
}

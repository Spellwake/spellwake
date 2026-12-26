import type { PlayerSnapshot } from "@spellwake/application-contracts";

export type TurnClockPolicy = "bo1" | "bo3";
export type TurnClockUrgency = "gold" | "amber" | "critical";

export const BO1_WARNING_WINDOW_MS = 15_000;
export const BO1_FREE_WINDOW_MS = 25_000;
export const BO1_STRIKE1_WINDOW_MS = 15_000;
export const BO1_STRIKE2_WINDOW_MS = 8_000;
export const BO1_MAX_BANK_MS = 120_000;
export const BO1_BANK_PIPS = 2;
export const BO1_MAX_STRIKES = 2;
export const BO3_SINGLE_DECISION_CAP_MS = 180_000;
export const BO3_WARNING_WINDOW_MS = 30_000;
export const CRITICAL_REMAINING_MS = 5_000;

/**
 * Authoritative turn-clock state for a single seat.
 * Rendered by the Portrait Seal Arc Fuse whenever the seat is on the clock
 * and remaining time enters its reveal window.
 */
export interface SeatTurnClock {
  seatId: string;
  policy: TurnClockPolicy;
  /** Wall-clock timestamp (ms) when the visible fuse window begins. */
  startedAtMs: number;
  /** Wall-clock timestamp (ms) when the current turn/rope window expires. */
  deadlineAtMs: number;
  /** Total duration (ms) of the visible arc window. */
  windowMs: number;
  /** Remaining time-bank (ms) at `startedAtMs` (or static bank if not draining). */
  bankMs: number;
  /** Maximum time-bank capacity (ms) used to scale the bank pips. */
  maxBankMs: number;
  /** Number of bank pips to display (0 to hide). */
  bankPipCount: number;
  /** Consecutive timeout strikes already incurred (0, 1, or 2). */
  strikes: number;
  /** Strikes threshold that marks the final warning before auto-concede. */
  maxStrikes: number;
  /** Whether the time bank drains synchronously alongside the current fuse window. */
  bankDrainsWithWindow?: boolean;
  /** Remaining-ms threshold at which the fuse becomes visible (defaults to `windowMs`). */
  revealAtRemainingMs?: number;
  /**
   * True when derived from per-seat `turnClock` metadata that applies to whichever
   * seat currently holds priority or a pending decision in `PlayerSnapshot`.
   */
  requiresPriorityOrDecision?: boolean;
}

export interface SeatTurnClockFrame {
  seatId: string;
  policy: TurnClockPolicy;
  /** Remaining milliseconds in the current window (clamped >= 0). */
  remainingMs: number;
  /** Normalized remaining fraction in `[0, 1]` (1 = full rim, 0 = expired). */
  progress: number;
  /** Effective remaining bank milliseconds at `nowMs`. */
  effectiveBankMs: number;
  /** Normalized fill `[0, 1]` for each time-bank pip from left to right. */
  bankPips: readonly number[];
  strikes: number;
  maxStrikes: number;
  urgency: TurnClockUrgency;
  /** Formatted tabular countdown (`M:SS`), e.g. `0:09`. */
  countdown: string;
  /** Short status suffix (`"Strike 1"`, `"Final"`, or `null`). */
  statusTag: string | null;
  /** Full accessible label, e.g. `0:09` or `0:09 · Strike 1` or `0:04 · Final`. */
  label: string;
}

function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(1, value));
}

export function formatTurnCountdown(remainingMs: number): string {
  const totalSeconds = Math.max(0, Math.ceil(remainingMs / 1000));
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

export function computeBankPips(
  bankMs: number,
  maxBankMs: number,
  pipCount: number,
): readonly number[] {
  if (pipCount <= 0 || maxBankMs <= 0) return [];
  const clampedBank = Math.max(0, Math.min(maxBankMs, bankMs));
  const msPerPip = maxBankMs / pipCount;
  const pips: number[] = [];
  for (let i = 0; i < pipCount; i += 1) {
    const pipStart = i * msPerPip;
    pips.push(clamp01((clampedBank - pipStart) / msPerPip));
  }
  return pips;
}

export function evaluateSeatTurnClock(
  clock: SeatTurnClock,
  nowMs: number,
): SeatTurnClockFrame | null {
  const remainingMs = Math.max(0, clock.deadlineAtMs - nowMs);
  const revealThreshold = clock.revealAtRemainingMs ?? clock.windowMs;
  if (remainingMs > revealThreshold) {
    return null;
  }

  const windowMs = Math.max(1, clock.windowMs);
  const progress = clamp01(remainingMs / windowMs);
  const elapsedMs = Math.max(0, nowMs - clock.startedAtMs);
  const effectiveBankMs = clock.bankDrainsWithWindow
    ? Math.max(0, clock.bankMs - elapsedMs)
    : Math.max(0, clock.bankMs);
  const bankPips = computeBankPips(
    effectiveBankMs,
    clock.maxBankMs,
    clock.bankPipCount,
  );

  const isFinal =
    clock.maxStrikes > 0 && clock.strikes >= clock.maxStrikes;
  let urgency: TurnClockUrgency = "gold";
  if (isFinal || remainingMs <= CRITICAL_REMAINING_MS) {
    urgency = "critical";
  } else if (clock.strikes >= 1 || progress <= 0.45) {
    urgency = "amber";
  }

  let statusTag: string | null = null;
  if (isFinal) {
    statusTag = "Final";
  } else if (clock.strikes >= 1) {
    statusTag = `Strike ${clock.strikes}`;
  }

  const countdown = formatTurnCountdown(remainingMs);
  const label = statusTag ? `${countdown} · ${statusTag}` : countdown;

  return {
    seatId: clock.seatId,
    policy: clock.policy,
    remainingMs,
    progress,
    effectiveBankMs,
    bankPips,
    strikes: clock.strikes,
    maxStrikes: clock.maxStrikes,
    urgency,
    countdown,
    statusTag,
    label,
  };
}

function readNumber(
  record: Record<string, unknown>,
  ...keys: readonly string[]
): number | null {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === "number" && Number.isFinite(value)) return value;
    if (typeof value === "string" && value.trim() !== "") {
      const parsed = Number(value);
      if (Number.isFinite(parsed)) return parsed;
    }
  }
  return null;
}

function readTimestampMs(
  record: Record<string, unknown>,
  ...keys: readonly string[]
): number | null {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === "number" && Number.isFinite(value)) return value;
    if (typeof value === "string" && value.trim() !== "") {
      const parsed = Date.parse(value);
      if (Number.isFinite(parsed)) return parsed;
    }
  }
  return null;
}

function parseLiveTurnClockProjection(
  seatId: string,
  clock: Record<string, unknown>,
): SeatTurnClock | null {
  if (clock["status"] !== undefined && clock["status"] !== "active") {
    return null;
  }
  const windowStartedAtMs = readTimestampMs(
    clock,
    "windowStartedAt",
    "window_started_at",
  );
  if (windowStartedAtMs === null) return null;

  const rawPolicy = clock["policyRef"] ?? clock["policy_ref"] ?? clock["policy"];
  const policy: TurnClockPolicy =
    rawPolicy === "bo3" || rawPolicy === "bo3-overall-bank-v2" ? "bo3" : "bo1";

  const actedSinceClockTick =
    clock["actedSinceClockTick"] === true ||
    clock["acted_since_clock_tick"] === true;
  const rawStrikes = Math.max(
    0,
    Math.floor(
      readNumber(clock, "timeoutStrikes", "timeout_strikes", "strikes") ?? 0,
    ),
  );
  const strikes = actedSinceClockTick ? 0 : rawStrikes;
  const maxStrikes = Math.max(
    0,
    Math.floor(
      readNumber(clock, "maxStrikes", "max_strikes") ??
        (policy === "bo1" ? BO1_MAX_STRIKES : 0),
    ),
  );
  const timeBankMs = Math.max(
    0,
    readNumber(clock, "timeBankMs", "time_bank_ms", "bankMs", "bank_ms") ??
      (policy === "bo1" ? 60_000 : 1_800_000),
  );
  const maxBankMs = Math.max(
    1,
    readNumber(
      clock,
      "maxTimeBankMs",
      "max_time_bank_ms",
      "maxBankMs",
      "max_bank_ms",
    ) ?? (policy === "bo1" ? BO1_MAX_BANK_MS : 1_800_000),
  );

  if (policy === "bo3") {
    const capMs = Math.max(
      1,
      Math.min(BO3_SINGLE_DECISION_CAP_MS, timeBankMs),
    );
    const revealMs = Math.min(BO3_WARNING_WINDOW_MS, capMs);
    const deadlineAtMs = windowStartedAtMs + capMs;
    return {
      seatId,
      policy: "bo3",
      startedAtMs: deadlineAtMs - revealMs,
      deadlineAtMs,
      windowMs: revealMs,
      bankMs: timeBankMs,
      maxBankMs,
      bankPipCount: 0,
      strikes,
      maxStrikes,
      revealAtRemainingMs: revealMs,
      requiresPriorityOrDecision: true,
    };
  }

  const baseWindowMs =
    readNumber(clock, "priorityWindowMs", "priority_window_ms") ??
    BO1_FREE_WINDOW_MS;
  const effectiveWindowMs =
    strikes === 0
      ? baseWindowMs
      : strikes === 1
        ? BO1_STRIKE1_WINDOW_MS
        : BO1_STRIKE2_WINDOW_MS;
  const revealMs = Math.min(BO1_WARNING_WINDOW_MS, effectiveWindowMs);
  const deadlineAtMs = windowStartedAtMs + effectiveWindowMs;

  return {
    seatId,
    policy: "bo1",
    startedAtMs: deadlineAtMs - revealMs,
    deadlineAtMs,
    windowMs: revealMs,
    bankMs: timeBankMs,
    maxBankMs,
    bankPipCount: BO1_BANK_PIPS,
    strikes,
    maxStrikes,
    revealAtRemainingMs: revealMs,
    requiresPriorityOrDecision: true,
  };
}

/**
 * Parses server-reported seat clock objects from `/v1/matches/:id/seats` rows.
 * Supports both live `turnClock` projections (`windowStartedAt` + policy state)
 * and explicit `deadlineAt` clock payloads.
 */
export function parseSeatTurnClocks(
  seatRows: readonly Record<string, unknown>[] | undefined,
): Map<string, SeatTurnClock> {
  const clocks = new Map<string, SeatTurnClock>();
  if (!seatRows) return clocks;

  for (const row of seatRows) {
    const seatId =
      typeof row["seatId"] === "string"
        ? row["seatId"]
        : typeof row["id"] === "string"
          ? row["id"]
          : null;
    if (!seatId) continue;

    const rawClock = row["turnClock"] ?? row["clock"];
    if (!rawClock || typeof rawClock !== "object") continue;
    const clock = rawClock as Record<string, unknown>;

    const liveProjection = parseLiveTurnClockProjection(seatId, clock);
    if (liveProjection) {
      clocks.set(seatId, liveProjection);
      continue;
    }

    const deadlineAtMs = readTimestampMs(
      clock,
      "deadlineAtMs",
      "deadlineAt",
      "deadline_at",
      "ropeDeadlineAt",
      "rope_deadline_at",
    );
    if (deadlineAtMs === null) continue;

    const rawPolicy = clock["policy"] ?? clock["policyRef"] ?? clock["policy_ref"];
    const policy: TurnClockPolicy =
      rawPolicy === "bo3" || rawPolicy === "bo3-overall-bank-v2"
        ? "bo3"
        : "bo1";

    const windowMs =
      readNumber(clock, "windowMs", "window_ms") ?? BO1_WARNING_WINDOW_MS;
    const startedAtMs =
      readTimestampMs(clock, "startedAtMs", "startedAt", "started_at") ??
      deadlineAtMs - windowMs;
    const maxBankMs =
      readNumber(clock, "maxBankMs", "max_bank_ms") ??
      (policy === "bo1" ? BO1_MAX_BANK_MS : 1_800_000);
    const bankMs =
      readNumber(clock, "bankMs", "bank_ms", "remainingMs", "remaining_ms") ??
      maxBankMs;
    const bankPipCount =
      readNumber(clock, "bankPipCount", "bank_pip_count") ??
      (policy === "bo1" ? BO1_BANK_PIPS : 0);
    const strikes = Math.max(
      0,
      Math.floor(readNumber(clock, "strikes", "timeoutStrikes", "timeout_strikes") ?? 0),
    );
    const maxStrikes = Math.max(
      0,
      Math.floor(
        readNumber(clock, "maxStrikes", "max_strikes") ??
          (policy === "bo1" ? BO1_MAX_STRIKES : 0),
      ),
    );
    const revealAtRemainingMs =
      readNumber(clock, "revealAtRemainingMs", "reveal_at_remaining_ms") ??
      windowMs;
    const bankDrainsWithWindow =
      clock["bankDrainsWithWindow"] === true ||
      clock["bank_drains_with_window"] === true;

    clocks.set(seatId, {
      seatId,
      policy,
      startedAtMs,
      deadlineAtMs,
      windowMs,
      bankMs,
      maxBankMs,
      bankPipCount,
      strikes,
      maxStrikes,
      bankDrainsWithWindow,
      revealAtRemainingMs,
    });
  }

  return clocks;
}

/**
 * Returns the set of seat IDs currently on the clock according to `PlayerSnapshot`:
 * pending decision responders take precedence over priority holders.
 */
export function seatsOnClock(snapshot: PlayerSnapshot): Set<string> {
  const waiting = new Set<string>();
  if (snapshot.decisions.length > 0) {
    for (const decision of snapshot.decisions) {
      for (const seatId of decision.respondingSeatIds) {
        waiting.add(seatId);
      }
    }
    return waiting;
  }
  for (const seatId of snapshot.turn?.prioritySeatIds ?? []) {
    waiting.add(seatId);
  }
  return waiting;
}

/**
 * Merges server seat clocks with any active `PlayerSnapshot.decisions[*].deadlineAt`,
 * filtering `windowStartedAt`-based seat clocks so only seat(s) currently holding
 * priority or a pending decision display the Portrait Seal Arc Fuse.
 */
export function resolveMatchSeatTurnClocks(
  snapshot: PlayerSnapshot,
  serverClocks?: ReadonlyMap<string, SeatTurnClock>,
  isSingleGame = true,
): Map<string, SeatTurnClock> {
  const merged = new Map<string, SeatTurnClock>();
  const activeSeats = seatsOnClock(snapshot);
  if (serverClocks) {
    for (const [seatId, clock] of serverClocks) {
      if (clock.requiresPriorityOrDecision && !activeSeats.has(seatId)) {
        continue;
      }
      merged.set(seatId, clock);
    }
  }

  for (const decision of snapshot.decisions) {
    if (!decision.deadlineAt) continue;
    const deadlineAtMs = Date.parse(decision.deadlineAt);
    if (!Number.isFinite(deadlineAtMs)) continue;
    for (const seatId of decision.respondingSeatIds) {
      if (merged.has(seatId)) continue;
      const policy: TurnClockPolicy = isSingleGame ? "bo1" : "bo3";
      merged.set(seatId, {
        seatId,
        policy,
        startedAtMs: deadlineAtMs - BO1_WARNING_WINDOW_MS,
        deadlineAtMs,
        windowMs: BO1_WARNING_WINDOW_MS,
        bankMs: policy === "bo1" ? 60_000 : 0,
        maxBankMs: policy === "bo1" ? BO1_MAX_BANK_MS : 0,
        bankPipCount: policy === "bo1" ? BO1_BANK_PIPS : 0,
        strikes: 0,
        maxStrikes: policy === "bo1" ? BO1_MAX_STRIKES : 0,
        revealAtRemainingMs: BO1_WARNING_WINDOW_MS,
      });
    }
  }

  return merged;
}

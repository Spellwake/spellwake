import { describe, expect, test } from "bun:test";
import {
  BO1_WARNING_WINDOW_MS,
  computeBankPips,
  evaluateSeatTurnClock,
  formatTurnCountdown,
  parseSeatTurnClocks,
  type SeatTurnClock,
} from "./seat-turn-clock";

describe("seat-turn-clock", () => {
  test("formats countdown as tabular M:SS rounding up partial seconds", () => {
    expect(formatTurnCountdown(15_000)).toBe("0:15");
    expect(formatTurnCountdown(9_001)).toBe("0:10");
    expect(formatTurnCountdown(8_900)).toBe("0:09");
    expect(formatTurnCountdown(400)).toBe("0:01");
    expect(formatTurnCountdown(0)).toBe("0:00");
    expect(formatTurnCountdown(-500)).toBe("0:00");
    expect(formatTurnCountdown(75_000)).toBe("1:15");
  });

  test("splits time bank into fractional pip fills from left to right", () => {
    expect(computeBankPips(60_000, 60_000, 2)).toEqual([1, 1]);
    expect(computeBankPips(45_000, 60_000, 2)).toEqual([1, 0.5]);
    expect(computeBankPips(30_000, 60_000, 2)).toEqual([1, 0]);
    expect(computeBankPips(15_000, 60_000, 2)).toEqual([0.5, 0]);
    expect(computeBankPips(0, 60_000, 2)).toEqual([0, 0]);
  });

  test("evaluates BO1 strike escalation from gold to amber Strike 1 to critical Final", () => {
    const base = 1_000_000;
    const initial: SeatTurnClock = {
      seatId: "seat-1",
      policy: "bo1",
      startedAtMs: base,
      deadlineAtMs: base + BO1_WARNING_WINDOW_MS,
      windowMs: BO1_WARNING_WINDOW_MS,
      bankMs: 60_000,
      maxBankMs: 60_000,
      bankPipCount: 2,
      strikes: 0,
      maxStrikes: 2,
    };

    const hidden = evaluateSeatTurnClock(initial, base - 1_000);
    expect(hidden).toBeNull();

    const goldFrame = evaluateSeatTurnClock(initial, base + 3_000);
    expect(goldFrame).not.toBeNull();
    expect(goldFrame?.urgency).toBe("gold");
    expect(goldFrame?.label).toBe("0:12");
    expect(goldFrame?.bankPips).toEqual([1, 1]);

    const strike1Frame = evaluateSeatTurnClock(
      {
        ...initial,
        strikes: 1,
        bankMs: 45_000,
      },
      base + 6_200,
    );
    expect(strike1Frame?.urgency).toBe("amber");
    expect(strike1Frame?.label).toBe("0:09 · Strike 1");
    expect(strike1Frame?.bankPips).toEqual([1, 0.5]);

    const finalFrame = evaluateSeatTurnClock(
      {
        ...initial,
        strikes: 2,
        bankMs: 0,
      },
      base + 11_100,
    );
    expect(finalFrame?.urgency).toBe("critical");
    expect(finalFrame?.label).toBe("0:04 · Final");
    expect(finalFrame?.bankPips).toEqual([0, 0]);
  });

  test("drains bank pips smoothly when bankDrainsWithWindow is set", () => {
    const base = 2_000_000;
    const clock: SeatTurnClock = {
      seatId: "seat-1",
      policy: "bo1",
      startedAtMs: base,
      deadlineAtMs: base + 15_000,
      windowMs: 15_000,
      bankMs: 45_000,
      maxBankMs: 60_000,
      bankPipCount: 2,
      strikes: 1,
      maxStrikes: 2,
      bankDrainsWithWindow: true,
    };

    const midway = evaluateSeatTurnClock(clock, base + 7_500);
    expect(midway?.effectiveBankMs).toBe(37_500);
    expect(midway?.bankPips).toEqual([1, 0.25]);
  });

  test("parses live turnClock projections from /v1/matches/:id/seats", () => {
    const startedIso = "2026-12-25T21:10:00.000Z";
    const startedMs = Date.parse(startedIso);
    const parsed = parseSeatTurnClocks([
      {
        id: "seat-bo1",
        turnClock: {
          policyRef: "bo1-anti-rope-v1",
          priorityWindowMs: 25_000,
          timeBankMs: 60_000,
          maxTimeBankMs: 120_000,
          timeoutStrikes: 0,
          maxStrikes: 2,
          status: "active",
          windowStartedAt: startedIso,
          actedSinceClockTick: false,
        },
      },
      {
        id: "seat-strike1",
        turnClock: {
          policyRef: "bo1-anti-rope-v1",
          priorityWindowMs: 25_000,
          timeBankMs: 45_000,
          maxTimeBankMs: 120_000,
          timeoutStrikes: 1,
          maxStrikes: 2,
          status: "active",
          windowStartedAt: startedIso,
          actedSinceClockTick: false,
        },
      },
      {
        id: "seat-bo3",
        turnClock: {
          policyRef: "bo3-overall-bank-v2",
          priorityWindowMs: 180_000,
          timeBankMs: 1_500_000,
          maxTimeBankMs: 1_800_000,
          timeoutStrikes: 0,
          maxStrikes: 2,
          status: "active",
          windowStartedAt: startedIso,
          actedSinceClockTick: false,
        },
      },
    ]);

    const bo1 = parsed.get("seat-bo1")!;
    expect(bo1.requiresPriorityOrDecision).toBe(true);
    expect(bo1.deadlineAtMs).toBe(startedMs + 25_000);
    // Silent during first 10s of a 25s Strike 0 window, visible in final 15s:
    expect(evaluateSeatTurnClock(bo1, startedMs + 5_000)).toBeNull();
    const visible = evaluateSeatTurnClock(bo1, startedMs + 13_000);
    expect(visible?.urgency).toBe("gold");
    expect(visible?.countdown).toBe("0:12");

    const strike1 = parsed.get("seat-strike1")!;
    expect(strike1.deadlineAtMs).toBe(startedMs + 15_000);
    expect(strike1.strikes).toBe(1);
    const strike1Frame = evaluateSeatTurnClock(strike1, startedMs + 2_000);
    expect(strike1Frame?.urgency).toBe("amber");

    const bo3 = parsed.get("seat-bo3")!;
    expect(bo3.deadlineAtMs).toBe(startedMs + 180_000);
    expect(evaluateSeatTurnClock(bo3, startedMs + 60_000)).toBeNull();
    const bo3Warn = evaluateSeatTurnClock(bo3, startedMs + 160_000);
    expect(bo3Warn?.countdown).toBe("0:20");
  });

  test("parses explicit deadlineAt clock payloads in camelCase or snake_case", () => {
    const deadlineIso = "2026-12-25T21:10:00.000Z";
    const parsed = parseSeatTurnClocks([
      {
        id: "seat-a",
        clock: {
          policy: "bo1-anti-rope-v1",
          deadline_at: deadlineIso,
          window_ms: 15_000,
          bank_ms: 45_000,
          strikes: 1,
          bank_drains_with_window: true,
        },
      },
      {
        id: "seat-b",
        clock: null,
      },
    ]);

    expect(parsed.size).toBe(1);
    const seatA = parsed.get("seat-a");
    expect(seatA?.policy).toBe("bo1");
    expect(seatA?.deadlineAtMs).toBe(Date.parse(deadlineIso));
    expect(seatA?.bankMs).toBe(45_000);
    expect(seatA?.strikes).toBe(1);
    expect(seatA?.bankDrainsWithWindow).toBe(true);
  });
});

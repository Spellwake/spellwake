import { describe, expect, it } from "bun:test";
import {
  buildUpcomingCollectionCalendar,
  formatEventEntrySummary,
  initialDayColumnScrollTop,
  openWindowsOverlap,
} from "./event-calendar";

describe("event-calendar", () => {
  it("materializes daily Collection Play calendar, rotates Saturday Majors, and injects Pre-Prerelease + Phantom Preview events", () => {
    const events = buildUpcomingCollectionCalendar(
      "2026-11-30",
      28,
      {
        setCode: "fdn",
        setName: "Foundations",
        startDateIso: "2026-12-03", // Pre-Prerelease Thursday
        durationDays: 4, // Thu-Sun
      },
      {
        setCode: "fdn",
        setName: "Foundations",
        startDateIso: "2026-11-30",
        endDateIso: "2026-12-03", // Ends when Pre-Prerelease Thursday begins
      },
    );
    // 4 weeks * 47 weekly slots (188) + 12 prerelease (Thu-Sun 18/20/21 UTC) - 6 overlapping slots + 3 phantom preview = 197
    expect(events.length).toBe(197);
    const uniqueKeys = new Set(events.map((e) => e.idempotencyKey));
    expect(uniqueKeys.size).toBe(197);

    // Non-overlapping 30-minute open-window invariant holds across every scheduled pair.
    for (let i = 1; i < events.length; i++) {
      const prev = Date.parse(events[i - 1]!.startsAtIso);
      const curr = Date.parse(events[i]!.startsAtIso);
      expect(openWindowsOverlap(prev, curr)).toBe(false);
    }

    // Pauper runs twice weekly (Mon EU 18:00 UTC + Thu NA = Fri 01:00 UTC).
    const pauperSlots = events.filter(
      (e) =>
        e.formatKey === "pauper" &&
        Date.parse(e.startsAtIso) < Date.parse("2026-12-07T00:00:00Z"),
    );
    expect(pauperSlots.map((e) => `${e.weekday}:${new Date(e.startsAtIso).getUTCHours()}`)).toEqual([
      "monday:18",
      "friday:1",
    ]);

    const weekendMajors = new Set(
      events
        .filter((e) => e.kind === "weekend_major_swiss")
        .map((e) => e.formatKey),
    );
    expect(weekendMajors.has("standard")).toBe(true);
    expect(weekendMajors.has("modern")).toBe(true);
    expect(weekendMajors.has("vintage")).toBe(true);

    // Sunday includes Canadian Highlander (18:00), Commander B4 (19:00), Old School 93/94 (20:00),
    // Tiny Leaders Reborn (21:00), and Unlimited B5 (22:00 UTC).
    const sundayBrackets = new Set(
      events
        .filter(
          (e) =>
            e.weekday === "sunday" &&
            e.kind === "commander_bracket_showcase" &&
            e.commanderBracket !== null,
        )
        .map((e) => e.commanderBracket),
    );
    expect(Array.from(sundayBrackets).sort()).toEqual([4, 5]);
    const canlander = events.find(
      (e) => e.weekday === "sunday" && e.formatKey === "canadian-highlander",
    );
    expect(canlander).toBeDefined();
    expect(new Date(canlander!.startsAtIso).getUTCHours()).toBe(18);
    const oldschool = events.find(
      (e) => e.weekday === "sunday" && e.formatKey === "oldschool",
    );
    expect(oldschool).toBeDefined();
    expect(new Date(oldschool!.startsAtIso).getUTCHours()).toBe(20);
    const tlr = events.find(
      (e) => e.weekday === "sunday" && e.formatKey === "tlr",
    );
    expect(tlr).toBeDefined();
    expect(new Date(tlr!.startsAtIso).getUTCHours()).toBe(21);

    const prerelease = events.find(
      (e) => e.kind === "quarterly_prerelease_sealed",
    );
    expect(prerelease).toBeDefined();
    expect(formatEventEntrySummary(prerelease!)).toBe(
      "1x prerelease pack + 600 coins",
    );
    const preDraft = events.find((e) => e.kind === "quarterly_prerelease_draft");
    expect(preDraft).toBeDefined();
    expect(formatEventEntrySummary(preDraft!)).toBe("3x play booster + 600 coins");
    const phantom = events.filter(
      (e) => e.kind === "phantom_preview_constructed",
    );
    expect(phantom).toHaveLength(3);

    // Event titles should never start with a redundant day-of-week prefix.
    const weekdayPrefix = /^(Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday)\b/i;
    for (const ev of events) {
      expect(weekdayPrefix.test(ev.title)).toBe(false);
    }
  });

  it("auto-scrolls overflowing day columns to top early in the day and bottom later in the day", () => {
    // Non-overflowing columns always stay at 0.
    expect(initialDayColumnScrollTop(500, 600, new Date(2026, 5, 1, 20, 0))).toBe(0);
    // Morning (09:00) -> top
    expect(initialDayColumnScrollTop(1200, 600, new Date(2026, 5, 1, 9, 0))).toBe(0);
    // Midday (14:00) -> midpoint
    expect(initialDayColumnScrollTop(1200, 600, new Date(2026, 5, 1, 14, 0))).toBe(300);
    // Evening (19:00) -> bottom
    expect(initialDayColumnScrollTop(1200, 600, new Date(2026, 5, 1, 19, 0))).toBe(600);
  });
});

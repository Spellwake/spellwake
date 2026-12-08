import { describe, expect, it } from "bun:test";
import {
  buildUpcomingCollectionCalendar,
  formatEventEntrySummary,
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
    // 4 weeks * 39 weekly slots (156) + 12 prerelease - 4 overlapping weekend slots + 3 phantom preview = 167
    expect(events.length).toBe(167);
    const uniqueKeys = new Set(events.map((e) => e.idempotencyKey));
    expect(uniqueKeys.size).toBe(167);

    // Non-overlapping 30-minute open-window invariant holds across every scheduled pair.
    for (let i = 1; i < events.length; i++) {
      const prev = Date.parse(events[i - 1]!.startsAtIso);
      const curr = Date.parse(events[i]!.startsAtIso);
      expect(openWindowsOverlap(prev, curr)).toBe(false);
    }

    // Weekdays (e.g. Wednesday Premodern) run 5 global flights: 01:00, 03:00, 06:00, 09:00, 17:00 UTC.
    const wedPremodern = events.filter(
      (e) =>
        e.weekday === "wednesday" &&
        e.formatKey === "premodern" &&
        e.startsAtIso.startsWith("2026-12-02"),
    );
    expect(wedPremodern.map((e) => new Date(e.startsAtIso).getUTCHours())).toEqual([
      1, 3, 6, 9, 17,
    ]);

    const majors = new Set(
      events
        .filter((e) => e.kind === "weekend_major_swiss")
        .map((e) => e.formatKey),
    );
    expect(majors.has("legacy")).toBe(true);
    expect(majors.has("pioneer")).toBe(true);
    expect(majors.has("premodern")).toBe(true);
    expect(majors.has("vintage")).toBe(true);

    // Sunday Commander Day has Brackets 3, 4, and 5 (cEDH) + EU-prime Canadian Highlander.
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
    expect(Array.from(sundayBrackets).sort()).toEqual([3, 4, 5]);
    const canlander = events.find(
      (e) => e.weekday === "sunday" && e.formatKey === "canadian-highlander",
    );
    expect(canlander).toBeDefined();
    expect(new Date(canlander!.startsAtIso).getUTCHours()).toBe(18);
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
});

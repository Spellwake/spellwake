import { describe, expect, it } from "bun:test";
import {
  buildUpcomingCollectionCalendar,
  formatEventEntrySummary,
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
    // 4 weeks * 23 weekly slots (92) + 4*3 prerelease (12) + 3 phantom preview = 107
    expect(events.length).toBe(107);
    const uniqueKeys = new Set(events.map((e) => e.idempotencyKey));
    expect(uniqueKeys.size).toBe(107);

    // Weekdays (e.g. Wednesday Premodern) run 3 evenly spaced 8h flights: 01:00, 09:00, 17:00 UTC.
    const wedPremodern = events.filter(
      (e) =>
        e.weekday === "wednesday" &&
        e.formatKey === "premodern" &&
        e.startsAtIso.startsWith("2026-12-02"),
    );
    expect(wedPremodern.map((e) => new Date(e.startsAtIso).getUTCHours())).toEqual([
      1, 9, 17,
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
  });
});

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
    // 28 daily + 4*3 prerelease (Sealed, Draft, 2HG) + 3 phantom preview = 43
    expect(events.length).toBe(43);
    const uniqueKeys = new Set(events.map((e) => e.idempotencyKey));
    expect(uniqueKeys.size).toBe(43);

    const majors = new Set(
      events
        .filter((e) => e.kind === "weekend_major_swiss")
        .map((e) => e.formatKey),
    );
    expect(majors.has("legacy")).toBe(true);
    expect(majors.has("pioneer")).toBe(true);
    expect(majors.has("canadian-highlander")).toBe(true);
    expect(majors.has("vintage")).toBe(true);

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

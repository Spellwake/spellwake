import { describe, expect, it } from "bun:test";
import { pickCurrentSeason } from "./league-sources";

describe("pickCurrentSeason", () => {
  const q4 = {
    id: "season-26-q4",
    startAt: "2026-10-01T00:00:00Z",
    endAt: "2027-01-01T00:00:00Z",
    state: "active",
  };
  const q1 = {
    id: "season-27-q1",
    startAt: "2027-01-01T00:00:00Z",
    endAt: "2027-04-01T00:00:00Z",
    state: "planned",
  };

  it("picks the spanning quarter after UTC rollover even if the previous season is still marked active", () => {
    const afterRollover = Date.parse("2027-01-01T01:55:00Z");
    expect(pickCurrentSeason([q4, q1], afterRollover)?.id).toBe("season-27-q1");
    expect(pickCurrentSeason([q1, q4], afterRollover)?.id).toBe("season-27-q1");
  });

  it("picks the active quarter while still inside its window", () => {
    const insideQ4 = Date.parse("2026-12-15T12:00:00Z");
    expect(pickCurrentSeason([q1, q4], insideQ4)?.id).toBe("season-26-q4");
  });

  it("prefers active over planned if two rows overlap, and returns null for empty lists", () => {
    const activeQ1 = { ...q1, state: "active" };
    const afterRollover = Date.parse("2027-01-01T01:55:00Z");
    expect(pickCurrentSeason([q1, activeQ1], afterRollover)?.state).toBe("active");
    expect(pickCurrentSeason([], afterRollover)).toBeNull();
  });
});

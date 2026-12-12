import { describe, expect, test } from "bun:test";
import { activeEventPath, matchPath } from "./event-paths";

describe("Rejoin destinations", () => {
  const table = { eventId: "duel", tournamentStructure: "single_match" } as const;

  test("a running single match without a match ID keeps the lobby retry action", () => {
    expect(activeEventPath({ ...table, state: "running" })).toBe("/events/duel");
  });

  test("a player resumes by match ID, not the game ID path parameter", () => {
    expect(matchPath("match-1")).toBe("/match?match=match-1");
    expect(matchPath("match-1", true)).toBe("/spectate/match-1");
  });

  test("the tournament hub is still used for multi-round play", () => {
    expect(activeEventPath({
      eventId: "league",
      tournamentStructure: "swiss",
      state: "running",
    })).toBe("/events/league/hub");
  });

  test("pre-game phases keep their dedicated routes", () => {
    expect(activeEventPath({ ...table, state: "lobby" })).toBe("/events/duel");
    expect(activeEventPath({ ...table, state: "drafting" })).toBe("/events/duel/draft");
    expect(activeEventPath({ ...table, state: "deckbuilding" })).toBe("/events/duel/deckbuild");
  });
});

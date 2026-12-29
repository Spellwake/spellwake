import { expect, test } from "bun:test";
import { rejoinState } from "./rejoin-state";

const match = { state: "active", structure: "bo1" } as const;

test("transient failures allow dismissal without hiding the rejoin option", () => {
  expect(rejoinState(match, null)).toBe("prompt");
  expect(rejoinState(match, "1")).toBe("dismissible");
});

test("a superseded game cannot hide the next game in a series", () => {
  const series = { ...match, structure: "bo3" } as const;
  expect(rejoinState(match, "old")).toBe("superseded");
  expect(rejoinState(series, "old")).toBe("dismissible");
  expect(rejoinState({ ...series, state: "ready" }, "old")).toBe("prompt");
  const opening = { gameId: "old", chooserSeatId: null, firstSeatId: null,
    yourChoice: false, seats: [], rollRounds: [] };
  expect(rejoinState({ ...series, opening }, "old")).toBe("superseded");
  expect(rejoinState({ ...series, opening: { ...opening, gameId: "new" } }, "old")).toBe("prompt");
});

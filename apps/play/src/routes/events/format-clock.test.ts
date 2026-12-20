import { expect, test } from "bun:test";
import { formatClock } from "./format-clock";

test("draft and deckbuilding clocks clamp elapsed time and pad the seconds", () => {
  expect(formatClock(-2)).toBe("00:00");
  expect(formatClock(61.8)).toBe("01:01");
});

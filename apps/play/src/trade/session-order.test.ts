import { expect, test } from "bun:test";
import { latestTrade } from "./session-order";

test("a late poll cannot undo readiness or reopen a settled room", () => {
  const old = {
    id: "a",
    revision: "9",
    state: "active" as const,
    ready: false,
  };
  const ready = { ...old, revision: "10", ready: true };
  expect(latestTrade(ready, old)).toBe(ready);
  expect(latestTrade(old, ready)).toBe(ready);
  const settled = { ...ready, state: "completed" as const };
  expect(latestTrade<typeof settled | typeof ready>(settled, ready)).toBe(
    settled,
  );
});

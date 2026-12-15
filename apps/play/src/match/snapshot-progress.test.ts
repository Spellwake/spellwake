import { expect, test } from "bun:test";
import { coversBasis, sameView, staleSnapshot, waitingOnTable } from "./snapshot-progress";
import { previewScene } from "./preview-table";

test("a missed opening or priority update is recoverable only while waiting", () => {
  const frame = previewScene("ask-modes");
  expect(waitingOnTable({ ...frame, turn: null, decisions: [] })).toBe(true);
  expect(waitingOnTable({ ...frame, turn: null })).toBe(false);
  expect(waitingOnTable({ ...frame, turn: null, viewerSeatId: "another" })).toBe(true);
  expect(waitingOnTable({ ...frame, decisions: [] })).toBe(false);
  expect(waitingOnTable(previewScene("stack-waiting"))).toBe(true);
});

const view = (revision: string, epoch = "0") => ({
  viewerSeatId: "player",
  basis: { gameId: "game", contextId: "context", epoch, revision },
});

test("a live frame at or beyond the command receipt replaces a redundant read", () => {
  const accepted = view("10").basis;
  expect(coversBasis(view("9"), accepted)).toBe(false);
  expect(coversBasis(view("10"), accepted)).toBe(true);
  expect(coversBasis(view("11"), accepted)).toBe(true);
  expect(coversBasis(view("11", "1"), accepted)).toBe(false);
  expect(coversBasis(view("11"), { ...accepted, contextId: "other" })).toBe(false);
  expect(coversBasis(view("11"), { ...accepted, gameId: "other" })).toBe(false);
});

test("late table reads cannot rewind stream progress or cross seats", () => {
  const current = view("9007199254740993");
  expect(staleSnapshot(current, view("9007199254740992"))).toBe(true);
  expect(staleSnapshot(current, current)).toBe(false);
  expect(staleSnapshot(null, current)).toBe(false);
  expect(staleSnapshot(view("1", "1"), current)).toBe(true);
  expect(staleSnapshot(current, view("1", "1"))).toBe(false);
  expect(sameView(current, { ...current, viewerSeatId: "another" })).toBe(false);
});

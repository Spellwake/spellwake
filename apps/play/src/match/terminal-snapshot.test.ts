import { expect, test } from "bun:test";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { previewSnapshot } from "./preview-table";
import { catchUpFinalView } from "./terminal-snapshot";

const table = previewSnapshot(6);
const before: PlayerSnapshot = {
  ...table,
  basis: { ...table.basis, revision: "37" },
  players: table.players.map((seat, i) => ({
    ...seat,
    kingdomsRole: i === 0 ? "assassin" : i === 1 ? "king" : undefined,
    kingdomsRevealed: i === 1,
  })),
};
const final: PlayerSnapshot = {
  ...before,
  basis: { ...before.basis, revision: "38" },
  players: before.players.map((seat, i) => ({
    ...seat,
    kingdomsRole: (["assassin", "king", "usurper", "knight", "bandit", "bandit"] as const)[i]!,
    kingdomsRevealed: true,
    eliminated: i !== 5,
  })),
};

function race() {
  const controller = new AbortController();
  const { gameId, contextId } = before.basis;
  const received: PlayerSnapshot[] = [];
  const pauses: number[] = [];
  let latest: PlayerSnapshot | null = before;
  let calls = 0;
  const options = {
    signal: controller.signal,
    target: { gameId, contextId },
    row: { id: gameId, contextId, acceptedRevision: "38" },
    current: () => latest,
    pause: async (delay: number) => { pauses.push(delay); },
    receive: (snapshot: PlayerSnapshot) => { latest = snapshot; received.push(snapshot); },
    read: async () => { calls++; return { status: "success" as const, data: final }; },
  };
  return { options, controller, received, pauses, calls: () => calls,
    advance: (view: PlayerSnapshot | null) => { latest = view; } };
}

test("result beats the last stream frame and the final read reveals all roles and eliminations", async () => {
  const { options, received, pauses } = race();
  let calls = 0;
  await catchUpFinalView({ ...options, read: async () => {
    if (++calls === 1) throw new Error("temporary network failure");
    if (calls === 2) return { status: "success", data: before };
    return options.read();
  } });
  expect(pauses).toEqual([500, 1500]);
  expect(received).toEqual([final]);
  expect(options.current()?.players.every(p => p.kingdomsRevealed)).toBe(true);
  expect(options.current()?.players.filter(p => !p.eliminated)).toHaveLength(1);
});

test("a covered result or a foreign game row never starts a final read", async () => {
  const { options, calls, advance } = race();
  await catchUpFinalView({ ...options, row: { ...options.row, id: "next" } });
  await catchUpFinalView({ ...options, row: { ...options.row, contextId: "other" } });
  advance(final);
  await catchUpFinalView(options);
  expect(calls()).toBe(0);
});

test("in-flight final replies cannot cross a handoff, owner cleanup or newer table update", async () => {
  for (const next of [
    null, final,
    { ...before, basis: { ...before.basis, gameId: "next" } },
    { ...before, basis: { ...before.basis, contextId: "other" } },
    { ...before, basis: { ...before.basis, epoch: "999" } },
    { ...before, viewerSeatId: "other" },
    "owner-change" as const,
  ]) {
    const { options, advance, received, calls, controller } = race();
    const pending = catchUpFinalView(options);
    expect(calls()).toBe(1);
    if (next === "owner-change") controller.abort();
    else advance(next);
    await pending;
    expect(received).toEqual([]);
  }
});

test("foreign responses and authorization denials fail closed, transient retries are bounded", async () => {
  const { options, received, pauses } = race();
  for (const data of [
    { ...final, viewerSeatId: "other" },
    { ...final, basis: { ...final.basis, gameId: "other" } },
    { ...final, basis: { ...final.basis, contextId: "other" } },
    { ...final, basis: { ...final.basis, epoch: "999" } },
  ]) await catchUpFinalView({ ...options, read: async () => ({ status: "success", data }) });
  await catchUpFinalView({ ...options, read: async () => ({ status: "fail", data: { account: "unauthorized" } }) });
  expect(pauses).toEqual([]);
  await catchUpFinalView({ ...options, read: async () => ({ status: "error", message: "offline" }) });
  expect(pauses).toEqual([500, 1500]);
  expect(received).toEqual([]);
});

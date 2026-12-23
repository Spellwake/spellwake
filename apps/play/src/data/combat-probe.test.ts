import { expect, test } from "bun:test";
import type { PlayerCombatProbeRequest } from "@spellwake/application-contracts";
import { combatActions, railActions } from "../match/combat-actions";
import { checkDeclaration, checkedDeclaration } from "../match/combat-probe";

const request: PlayerCombatProbeRequest = {
  viewerSeatId: "00000000-0000-4000-8000-000000000001",
  command: {
    requestId: "00000000-0000-4000-8000-000000000002",
    basis: {
      gameId: "00000000-0000-4000-8000-000000000003",
      contextId: "00000000-0000-4000-8000-000000000004",
      epoch: "5", revision: "19",
    },
    action: {
      kind: "choose", decision: "block",
      response: { kind: "blockers", assignments: [{ blocker: "b", attackers: ["a", "c"] }] },
    },
  },
};

test("changing a declaration aborts the check and discards a late success after an undo", async () => {
  const received: (boolean | null)[] = [];
  let complete!: (result: boolean) => void;
  const delayed = new Promise<boolean>(resolve => { complete = resolve; });
  let aborted = false;
  const dispose = checkDeclaration((query, signal) => {
    expect(query).toBe(request);
    signal.addEventListener("abort", () => { aborted = true; });
    return delayed;
  }, request, result => received.push(result));
  dispose();
  expect(aborted).toBe(true);
  checkDeclaration(async () => false, request, result => received.push(result));
  complete(true);
  await Bun.sleep(0);
  expect(received).toEqual([false]);
  const stop = checkDeclaration(async () => { throw new Error("disconnected"); }, request, result => received.push(result));
  await Bun.sleep(0);
  stop();
  expect(received).toEqual([false, null]);
});

test("a negative declaration check preserves Back and editing, a failed check retries without submitting", () => {
  for (const kind of ["attackers", "blockers"] as const) {
    const actions: string[] = [];
    const controls = {
      ...combatActions({
        kind, count: 2, choosing: false, busy: false, canDeclare: true, onSkip: null,
        onUndo: () => actions.push("undo"), onDeclare: () => actions.push("submit"),
      }),
      status: "Tax", onCard: () => actions.push("edit"),
    };
    for (const result of [undefined, false]) {
      const checked = checkedDeclaration(controls, kind, result);
      expect(checked.primary.disabled).toBe(true);
      expect(checked.primary.pending).toBe(result === undefined);
      checked.primary.onActivate();
      railActions(checked).undo?.();
      checked.onCard();
    }
    checkedDeclaration(controls, kind, null).primary.onActivate();
    expect(actions).toEqual(["undo", "edit", "undo", "edit"]);
    const approved = checkedDeclaration(controls, kind, true);
    expect(approved).toBe(controls);
    approved.primary.onActivate();
    expect(actions.at(-1)).toBe("submit");
  }
});

test("restoring the network rechecks the current declaration without submitting", async () => {
  const { followDecisionRead } = await import("../match/decision-read");
  const network = new EventTarget();
  const answers: (boolean | null)[] = [];
  const stop = followDecisionRead(async () => answers.length ? false : null,
    answer => answers.push(answer), network);
  await Bun.sleep(0);
  network.dispatchEvent(new Event("online"));
  await Bun.sleep(0);
  stop();
  expect(answers).toEqual([null, false]);
});

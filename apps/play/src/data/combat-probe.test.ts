import { expect, test } from "bun:test";
import type {
  PlayerCombatProbe,
  PlayerCombatProbeRequest,
} from "@spellwake/application-contracts";
import { combatActions, railActions } from "../match/combat-actions";
import {
  checkDeclaration,
  checkedDeclaration,
  combatProbeStatus,
} from "../match/combat-probe";

const request: PlayerCombatProbeRequest = {
  viewerSeatId: "00000000-0000-4000-8000-000000000001",
  command: {
    requestId: "00000000-0000-4000-8000-000000000002",
    basis: {
      gameId: "00000000-0000-4000-8000-000000000003",
      contextId: "00000000-0000-4000-8000-000000000004",
      epoch: "5",
      revision: "19",
    },
    action: {
      kind: "choose",
      decision: "block",
      response: {
        kind: "blockers",
        assignments: [{ blocker: "b", attackers: ["a", "c"] }],
      },
    },
  },
};

const makeProbe = (
  canSubmit: boolean,
  extra: Partial<PlayerCombatProbe> = {},
): PlayerCombatProbe => ({
  viewerSeatId: request.viewerSeatId,
  basis: request.command.basis,
  decision: "block",
  requestId: request.command.requestId,
  canSubmit,
  ...extra,
});

test("changing a declaration aborts the check and discards a late success after an undo", async () => {
  const received: (PlayerCombatProbe | null)[] = [];
  let complete!: (result: PlayerCombatProbe) => void;
  const delayed = new Promise<PlayerCombatProbe>((resolve) => {
    complete = resolve;
  });
  let aborted = false;
  const dispose = checkDeclaration(
    (query, signal) => {
      expect(query).toBe(request);
      signal.addEventListener("abort", () => {
        aborted = true;
      });
      return delayed;
    },
    request,
    (result) => received.push(result),
  );
  dispose();
  expect(aborted).toBe(true);
  const denied = makeProbe(false);
  checkDeclaration(async () => denied, request, (result) =>
    received.push(result),
  );
  complete(makeProbe(true));
  await Bun.sleep(0);
  expect(received).toEqual([denied]);
  const stop = checkDeclaration(
    async () => {
      throw new Error("disconnected");
    },
    request,
    (result) => received.push(result),
  );
  await Bun.sleep(0);
  stop();
  expect(received).toEqual([denied, null]);
});

test("a negative declaration check preserves Back and editing, and surfaces structured engine reasons", () => {
  for (const kind of ["attackers", "blockers"] as const) {
    const actions: string[] = [];
    const controls = {
      ...combatActions({
        kind,
        count: 2,
        choosing: false,
        busy: false,
        canDeclare: true,
        onSkip: null,
        onUndo: () => actions.push("undo"),
        onDeclare: () => actions.push("submit"),
      }),
      status: "Tax",
      onCard: () => actions.push("edit"),
    };
    const rejected = makeProbe(false, {
      reasons: [{ kind: "attack-requirement-unsatisfied" }],
    });
    for (const result of [undefined, rejected] as const) {
      const checked = checkedDeclaration(controls, kind, result);
      expect(checked.primary.disabled).toBe(true);
      expect(checked.primary.pending).toBe(result === undefined);
      checked.primary.onActivate();
      railActions(checked).undo?.();
      checked.onCard();
    }
    checkedDeclaration(controls, kind, null).primary.onActivate();
    expect(actions).toEqual(["undo", "edit", "undo", "edit"]);
    const approved = checkedDeclaration(controls, kind, makeProbe(true));
    expect(approved).toBe(controls);
    approved.primary.onActivate();
    expect(actions.at(-1)).toBe("submit");
  }
});

test("combatProbeStatus formats structured menace, cap, parity, and tax feedback from the engine", () => {
  expect(
    combatProbeStatus(
      makeProbe(false, {
        menaceDeficits: [{ attacker: "a", required: 2, assigned: 1, missing: 1 }],
      }),
      "blockers",
    ),
  ).toBe("Choose 1 more blocker");
  expect(
    combatProbeStatus(
      makeProbe(false, {
        reasons: [{ kind: "attacker-cap-exceeded", assigned: 2, maximum: 1 }],
      }),
      "attackers",
    ),
  ).toBe("Choose at most 1 attacker");
  expect(
    combatProbeStatus(
      makeProbe(false, {
        reasons: [{ kind: "forbidden-attack-parity", assigned: 1, forbidOdd: true }],
      }),
      "attackers",
    ),
  ).toBe("Choose an even number of attackers");
  expect(
    combatProbeStatus(
      makeProbe(true, {
        taxes: {
          generic: "4",
          whitePhyrexian: "2",
          life: "1",
          extraCostCount: 1,
          payable: true,
        },
      }),
      "attackers",
    ),
  ).toBe("Attack cost · 4 mana · 2 Phyrexian white · 1 life · 1 extra cost");
});

test("restoring the network rechecks the current declaration without submitting", async () => {
  const { followDecisionRead } = await import("../match/decision-read");
  const network = new EventTarget();
  const answers: (PlayerCombatProbe | null)[] = [];
  const denied = makeProbe(false);
  const stop = followDecisionRead(
    async () => (answers.length ? denied : null),
    (answer) => answers.push(answer),
    network,
  );
  await Bun.sleep(0);
  network.dispatchEvent(new Event("online"));
  await Bun.sleep(0);
  stop();
  expect(answers).toEqual([null, denied]);
});

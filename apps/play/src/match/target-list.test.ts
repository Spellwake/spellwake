import { expect, test } from "bun:test";
import {
  playerChoiceSchema,
  playerDecisionSchema,
  validPlayerChoice,
  type PlayerDomain,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  targetListView,
  toggleTargetRow,
  type TargetDraft,
} from "./target-list";

const viewer = "11111111-1111-4111-8111-111111111111";
const opponent = "22222222-2222-4222-8222-222222222222";
const a: PlayerTarget = { kind: "object", handle: "obj:a" };
const b: PlayerTarget = { kind: "object", handle: "obj:b" };
const seat: PlayerTarget = { kind: "seat", seatId: opponent };
type Domain = Extract<PlayerDomain, { kind: "target-list" }>;
const plain: Domain = {
  kind: "target-list",
  targets: [a, b],
  minimum: "1",
  maximum: "2",
};
const empty: TargetDraft = { chosen: [] };

function accepted(domain: Domain, draft: TargetDraft) {
  const basis = {
    gameId: "33333333-3333-4333-8333-333333333333",
    contextId: "44444444-4444-4444-8444-444444444444",
    epoch: "1",
    revision: "12",
  };
  const decision = playerDecisionSchema.parse({
    basis,
    decision: "d-1",
    kind: "trigger-target",
    respondingSeatIds: [viewer],
    visibility: "responding-seat",
    deadlineAt: null,
    domain,
  });
  const response = playerChoiceSchema.parse(
    targetListView(domain, draft).reply,
  );
  expect(
    validPlayerChoice(
      decision,
      {
        requestId: "55555555-5555-4555-8555-555555555555",
        basis,
        action: { kind: "choose", decision: decision.decision, response },
      },
      viewer,
      [viewer, opponent],
    ),
  ).toBe(true);
  return response;
}

test("dependent choices belong only to the selected primary and are optional", () => {
  const domain = {
    ...plain,
    secondaryTargets: [{ primary: a, targets: [seat] }],
  };
  expect(targetListView(domain, empty).reply).toBeNull();
  const first = toggleTargetRow(domain, empty, 0, a);
  expect(targetListView(domain, first).rows[1]?.targets).toEqual([seat]);
  expect(accepted(domain, first)).toEqual({
    kind: "target-list",
    targets: [a],
  });
  expect(toggleTargetRow(domain, first, 1, b)).toBe(first);
  const both = toggleTargetRow(domain, first, 1, seat);
  expect(accepted(domain, both)).toEqual({
    kind: "target-list",
    targets: [a, seat],
  });
  const changed = toggleTargetRow(domain, both, 0, b);
  expect(targetListView(domain, changed).rows).toHaveLength(1);
  expect(accepted(domain, changed)).toEqual({
    kind: "target-list",
    targets: [b],
  });
  expect(
    targetListView(domain, toggleTargetRow(domain, both, 0, a)).reply,
  ).toBeNull();
});

test("empty optional slots and repeated per-player clauses retain server order", () => {
  const domain = {
    ...plain,
    targets: [],
    maximum: "3",
    targetSlots: [
      { slotIndex: 0, minimum: 0, maximum: 1, targets: [a] },
      {
        slotIndex: 1,
        minimum: 1,
        maximum: 1,
        targets: [a, b],
        perPlayerSeatId: viewer,
      },
      {
        slotIndex: 1,
        minimum: 0,
        maximum: 1,
        targets: [b],
        perPlayerSeatId: opponent,
      },
    ],
  };
  const optional = toggleTargetRow(domain, empty, 2, b);
  expect(targetListView(domain, optional).reply).toBeNull();
  const required = toggleTargetRow(domain, optional, 1, a);
  const replaced = toggleTargetRow(domain, required, 1, b);
  expect(accepted(domain, replaced)).toEqual({
    kind: "target-list",
    targets: [],
    slotTargets: [[], [b], [b]],
  });
});

test("only divided slots receive shares, in selection order and summing to the total", () => {
  const domain = {
    ...plain,
    targets: [],
    maximum: "3",
    targetSlots: [
      { slotIndex: 0, minimum: 0, maximum: 1, targets: [seat] },
      {
        slotIndex: 1,
        minimum: 1,
        maximum: 2,
        targets: [a, b],
        divisionTotal: 5,
      },
    ],
  };
  const one = toggleTargetRow(domain, empty, 1, b);
  expect(accepted(domain, one)).toMatchObject({ targetDivision: [5] });
  const both = toggleTargetRow(domain, one, 1, a);
  expect(targetListView(domain, both).shares).toEqual([3, 2]);
  for (const shares of [[2, 2], [5, 0], [5]]) {
    expect(targetListView(domain, { ...both, shares }).reply).toBeNull();
  }
  const added = toggleTargetRow(domain, { ...both, shares: [2, 3] }, 0, seat);
  expect(accepted(domain, added)).toEqual({
    kind: "target-list",
    targets: [],
    slotTargets: [[seat], [b, a]],
    targetDivision: [2, 3],
  });
});

test("flat target lists keep click order and permit choosing none only when optional", () => {
  const domain = { ...plain, minimum: "0" };
  expect(accepted(domain, empty)).toEqual({ kind: "target-list", targets: [] });
  const first = toggleTargetRow(domain, empty, 0, b);
  expect(accepted(domain, toggleTargetRow(domain, first, 0, a))).toEqual({
    kind: "target-list",
    targets: [b, a],
  });
});

test("expanded slots share one exact total even above a machine integer", () => {
  const total = "90071992547409930000000001";
  const domain = { ...plain, targets: [], maximum: "2", targetSlots: [a, b].map(target => ({
    slotIndex: 0, minimum: 1, maximum: 1, targets: [target], divisionTotal: total,
  })) };
  const both = toggleTargetRow(domain, toggleTargetRow(domain, empty, 0, a), 1, b);
  const view = targetListView(domain, both);
  expect(view.left).toBe(0);
  expect(view.shares).toEqual(["45035996273704965000000001", "45035996273704965000000000"]);
  expect(accepted(domain, both)).toMatchObject({ targetDivision: view.shares });
  expect(targetListView(domain, { ...both, shares: [1, 65534] }).reply).toBeNull();
});

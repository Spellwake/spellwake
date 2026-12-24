import { expect, test } from "bun:test";
import {
  playerCombatProbeRequestSchema,
  playerCombatProbeSchema,
  validPlayerCombatProbe,
} from "./player-combat-probe";

const viewerSeatId = "00000000-0000-4000-8000-000000000001";
const basis = {
  gameId: "00000000-0000-4000-8000-000000000002",
  contextId: "00000000-0000-4000-8000-000000000003",
  epoch: "5", revision: "19",
};
const requestId = "00000000-0000-4000-8000-000000000004";
const decision = "current-decision";
const defender = { kind: "seat", seatId: viewerSeatId };
const attacker = { attacker: "a", defender, band: 0 };
const blocker = { blocker: "b", attackers: ["a", "c"] };
const request = (response: unknown) => ({
  viewerSeatId, command: { basis, requestId, action: { kind: "choose", decision, response } },
});

test("the combat read uses unchanged player commands, including bands and ordered links", () => {
  for (const response of [
    { kind: "attackers", assignments: [attacker, { ...attacker, attacker: "c" }] },
    { kind: "blockers", assignments: [blocker] },
    { kind: "blockers", assignments: [] },
  ]) {
    expect<unknown>(playerCombatProbeRequestSchema.parse(request(response))).toEqual(request(response));
  }
  for (const response of [
    { kind: "decline" },
    { kind: "attackers", assignments: [attacker, attacker] },
    { kind: "blockers", assignments: [blocker, blocker] },
    { kind: "blockers", assignments: [{ ...blocker, attackers: ["a", "a"] }] },
  ]) {
    expect(playerCombatProbeRequestSchema.safeParse(request(response)).success).toBe(false);
  }
});

test("an answer cannot be reused for a changed declaration, viewer, decision or basis", () => {
  const issued = playerCombatProbeRequestSchema.parse(request({ kind: "blockers", assignments: [blocker] }));
  const response = { viewerSeatId, basis, decision, requestId, canSubmit: false };
  for (const canSubmit of [true, false]) {
    const answer = playerCombatProbeSchema.parse({ ...response, canSubmit });
    expect(validPlayerCombatProbe(answer, issued)).toBe(true);
    for (const changed of [
      { viewerSeatId: basis.gameId }, { decision: "other" }, { requestId: basis.gameId },
      { basis: { ...basis, gameId: viewerSeatId } }, { basis: { ...basis, contextId: viewerSeatId } },
      { basis: { ...basis, epoch: "6" } }, { basis: { ...basis, revision: "20" } },
    ]) expect(validPlayerCombatProbe({ ...answer, ...changed }, issued)).toBe(false);
  }
  expect(playerCombatProbeSchema.safeParse({ ...response, hiddenAssignments: [blocker] }).success).toBe(false);
  expect(playerCombatProbeSchema.safeParse({ ...response, canSubmit: null }).success).toBe(false);

  const structured = playerCombatProbeSchema.parse({
    ...response,
    requiresDeclaration: true,
    reasons: [
      { kind: "menace-deficit", attacker: "a", required: 2, assigned: 1 },
      { kind: "unpayable-combat-tax" },
    ],
    menaceDeficits: [{ attacker: "a", required: 2, assigned: 1, missing: 1 }],
    banding: { valid: false, bandCount: 1, invalidBands: [0] },
    remainingCaps: {
      maxAttackers: 1,
      defenderLimits: [{ defender, remaining: 1 }],
      blockerLimits: [{ attacker: "a", remaining: 1 }],
    },
    taxes: { generic: "2", whitePhyrexian: "0", life: "0", extraCostCount: 0, payable: false },
    legalAttackers: [{ attacker: "a", defenders: [defender], banding: false, required: true }],
    legalBlockers: [{ blocker: "b", attackers: ["a"], maximumBlocks: 1, required: false }],
  });
  expect(validPlayerCombatProbe(structured, issued)).toBe(true);
});

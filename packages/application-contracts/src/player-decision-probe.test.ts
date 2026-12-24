import { describe, expect, test } from "bun:test";
import {
  playerDecisionProbeRequestSchema,
  playerDecisionProbeSchema,
  validPlayerDecisionProbe,
} from "./player-decision-probe";

const viewer = "00000000-0000-4000-8000-000000000001";
const opponent = "00000000-0000-4000-8000-000000000002";
const requestId = "00000000-0000-4000-8000-000000000009";
const basis = {
  gameId: viewer,
  contextId: opponent,
  epoch: "2",
  revision: "17",
};

describe("player decision probe contracts", () => {
  test("parses and correlates all six engine decision-probe request and response kinds", () => {
    const cases = [
      {
        request: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "combat-damage" as const,
          decision: "dec-dmg",
          assignments: [
            {
              source: "atk-1",
              target: { kind: "object" as const, handle: "blk-1" },
              amount: "2",
            },
          ],
        },
        response: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "combat-damage" as const,
          decision: "dec-dmg",
          canSubmit: true,
          suggestedAssignments: [
            {
              source: "atk-1",
              target: { kind: "object" as const, handle: "blk-1" },
              amount: "2",
            },
          ],
          assignedTotals: [{ source: "atk-1", amount: "2" }],
          remainingDamage: [{ source: "atk-1", amount: "0" }],
        },
      },
      {
        request: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "object-cost" as const,
          source: "altar-1",
          ability: "ab-1",
          selected: ["obj-1"],
        },
        response: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "object-cost" as const,
          complete: false,
          canSubmit: false,
          currentStepIndex: 0,
          currentStepKind: "sacrifice" as const,
          currentStepCount: 2,
          remainingInCurrentStep: 1,
          totalRemaining: 1,
          perStepRemaining: [1],
          legalNextCandidates: ["obj-2"],
        },
      },
      {
        request: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "mana-step" as const,
          source: "filter-land",
          ability: "ab-filter",
          selectedSpend: [{ color: "blue" as const, amount: "1" }],
          selectedRestricted: [],
        },
        response: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "mana-step" as const,
          totalRequired: "2",
          remainingTotal: "1",
          canSubmit: false,
          inputs: [
            {
              color: "blue" as const,
              minimum: "1",
              maximum: "2",
              unrestricted: "2",
              restricted: [],
            },
          ],
        },
      },
      {
        request: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "mana-plan" as const,
          stagedTaps: [{ source: "land-1", ability: "tap-u" }],
          action: { kind: "cast-untargeted" as const, source: "spell-1", payment: null },
          autoTap: true,
        },
        response: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "mana-plan" as const,
          valid: true,
          actions: [
            { kind: "activate-mana" as const, source: "land-1", ability: "tap-u" },
            { kind: "cast-untargeted" as const, source: "spell-1", payment: null },
          ],
        },
      },
      {
        request: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "target-step" as const,
          source: "spell-1",
          picked: [],
        },
        response: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "target-step" as const,
          complete: false,
          canSubmit: false,
          remainingMin: 1,
          remainingMax: 1,
          legalNextTargets: [{ kind: "object" as const, handle: "c-1" }],
        },
      },
      {
        request: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "decision-check" as const,
          command: {
            requestId,
            basis,
            action: {
              kind: "choose" as const,
              decision: "dec-1",
              response: { kind: "objects" as const, objects: ["c-1"] },
            },
          },
        },
        response: {
          viewerSeatId: viewer,
          basis,
          requestId,
          kind: "decision-check" as const,
          canSubmit: false,
        },
      },
    ];

    for (const { request, response } of cases) {
      const parsedReq = playerDecisionProbeRequestSchema.parse(request);
      const parsedRes = playerDecisionProbeSchema.parse(response);
      expect(validPlayerDecisionProbe(parsedRes, parsedReq)).toBe(true);
      expect(
        validPlayerDecisionProbe(
          { ...parsedRes, basis: { ...basis, revision: "18" } },
          parsedReq,
        ),
      ).toBe(false);
      expect(
        validPlayerDecisionProbe(
          { ...parsedRes, viewerSeatId: opponent },
          parsedReq,
        ),
      ).toBe(false);
      expect(
        validPlayerDecisionProbe(
          { ...parsedRes, requestId: viewer },
          parsedReq,
        ),
      ).toBe(false);
    }
  });
});

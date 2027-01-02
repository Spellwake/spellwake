import { describe, expect, test } from "bun:test";
import type { PlayerDecisionProbe, PlayerSnapshot } from "@spellwake/application-contracts";
import {
  applyManaInputValues,
  completeObjectCostAction,
  groupActionOffers,
  manaOutputStep,
  manaPaymentStep,
  objectCostView,
  offerObjectCostSteps,
} from "./mana-allocation";

type Offer = NonNullable<PlayerSnapshot["actionOffers"]>[number];
const viewer = "00000000-0000-4000-8000-000000000001";
const basis = { gameId: viewer, contextId: viewer, epoch: "0", revision: "1" };

describe("mana-allocation thin UI helpers backed by engine /decision-probe", () => {
  test("objectCostView consumes authoritative engine legalNextCandidates and readiness", () => {
    const steps = [
      { kind: "tap", count: 1, candidates: ["a", "b"] },
      { kind: "sacrifice", count: 1, candidates: ["b", "c"] },
    ];
    const probe: Extract<PlayerDecisionProbe, { kind: "object-cost" }> = {
      viewerSeatId: viewer,
      basis,
      requestId: viewer,
      kind: "object-cost",
      complete: false,
      canSubmit: false,
      currentStepIndex: 0,
      currentStepKind: "tap",
      currentStepCount: 1,
      remainingInCurrentStep: 1,
      totalRemaining: 2,
      perStepRemaining: [1, 1],
      legalNextCandidates: ["a"],
    };
    const view = objectCostView(steps, [], probe)!;
    expect(view.label).toBe("Tap");
    expect(view.ready).toBe(false);
    expect([...view.allowed]).toEqual(["a"]);
    // Candidate rejected by engine probe cannot be picked.
    expect(view.toggle([], "b")).toEqual([]);
    expect(view.toggle([], "a")).toEqual(["a"]);
  });

  test("groupActionOffers collapses identical single-object quotes and completes selected action", () => {
    const offers: Offer[] = [
      {
        action: {
          kind: "activate-mana-with-cost-objects",
          source: "altar",
          ability: "sac",
          objects: ["c1"],
        },
      },
      {
        action: {
          kind: "activate-mana-with-cost-objects",
          source: "altar",
          ability: "sac",
          objects: ["c2"],
        },
      },
    ];
    const grouped = groupActionOffers(offers);
    expect(grouped).toHaveLength(1);
    expect(offerObjectCostSteps(grouped[0])[0]?.candidates).toEqual(["c1", "c2"]);
    expect(completeObjectCostAction(grouped[0], ["c2"], false)).toBeNull();
    expect(completeObjectCostAction(grouped[0], ["c2"], true)).toMatchObject({
      kind: "activate-mana-with-cost-objects",
      objects: ["c2"],
    });
  });

  test("manaPaymentStep and manaOutputStep step through engine bounds without client lot math", () => {
    const payOffer: Offer = {
      action: {
        kind: "activate-mana-with-payment",
        source: "filter",
        ability: "ab",
        payment: { spend: [{ color: "blue", amount: "2" }] },
      },
      manaInputs: [
        { color: "blue", minimum: "0", maximum: "2", unrestricted: "2", restricted: [] },
        { color: "red", minimum: "0", maximum: "2", unrestricted: "2", restricted: [] },
      ],
    };
    const step1 = manaPaymentStep(payOffer, [], "1")!;
    expect(step1.valid).toBe(true);
    expect(step1.complete).toBe(false);
    const step2 = manaPaymentStep(payOffer, ["1"], "1")!;
    expect(step2.complete).toBe(true);
    expect(step2.command).toMatchObject({
      kind: "activate-mana-with-payment",
      payment: {
        spend: [
          { color: "blue", amount: "1" },
          { color: "red", amount: "1" },
        ],
      },
    });
    expect(applyManaInputValues(payOffer, ["1", "1"])?.action).toEqual(step2.command as Offer["action"]);

    const bundleOffer: Offer = {
      action: {
        kind: "activate-mana-with-bundle",
        source: "filter",
        ability: "ab",
        bundle: { spend: [] },
      },
      manaBundle: { colors: ["blue", "red"], minimum: "2", maximum: "2" },
    };
    const out = manaOutputStep(bundleOffer, [], "1")!;
    expect(out.complete).toBe(true);
    expect(out.command).toMatchObject({
      kind: "activate-mana-with-bundle",
      bundle: {
        spend: [
          { color: "blue", amount: "1" },
          { color: "red", amount: "1" },
        ],
      },
    });

    // Fixed mandatory color row (min === max === 1) must count against remainingTotal
    // so flexible rows cannot over-allocate and deadlock confirmation.
    const mixedOffer: Offer = {
      action: {
        kind: "activate-mana-with-payment",
        source: "filter",
        ability: "ab",
        payment: {
          spend: [
            { color: "white", amount: "1" },
            { color: "blue", amount: "1" },
          ],
        },
      },
      manaInputs: [
        { color: "white", minimum: "1", maximum: "1", unrestricted: "1", restricted: [] },
        { color: "blue", minimum: "0", maximum: "2", unrestricted: "2", restricted: [] },
        { color: "red", minimum: "0", maximum: "2", unrestricted: "2", restricted: [] },
      ],
    };
    const mixedStep = manaPaymentStep(mixedOffer, [], "1")!;
    expect(mixedStep.color).toBe("blue");
    expect(mixedStep.max).toBe(1n);
    expect(mixedStep.valid).toBe(true);
    expect(mixedStep.complete).toBe(true);
    expect(mixedStep.command).toMatchObject({
      kind: "activate-mana-with-payment",
      payment: {
        spend: [
          { color: "white", amount: "1" },
          { color: "blue", amount: "1" },
        ],
      },
    });
  });
});

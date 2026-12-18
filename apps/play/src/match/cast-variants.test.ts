import { expect, test } from "bun:test";
import {
  playerActionSchema, playerCastOfferSchema, type PlayerSnapshot,
} from "@spellwake/application-contracts";
import { paymentOffer } from "./automatic-payment";
import {
  beginCast, chooseCastCostOption, chooseCastResource, chooseCastTarget,
  chooseCastX, confirmCastResources, mapCastOffers, reconcileCast, type CastStep,
} from "./cast-draft";

function draft(step: CastStep) {
  if (step.kind !== "draft") throw new Error("expected a choice");
  return step.draft;
}

function submit(step: CastStep) {
  if (step.kind !== "submit") throw new Error("expected a submission");
  return playerActionSchema.parse(step.action);
}

const source = "spell";
const one = { kind: "object", handle: "a" } as const;
const two = { kind: "object", handle: "b" } as const;

test("Delve sends exactly seven selected cards and rejects stale or partial choices", () => {
  const candidates = Array.from({ length: 9 }, (_, i) => "card-" + i);
  const resources = candidates.slice(0, 7).map(source => ({ kind: "delve", source }));
  const offer = playerCastOfferSchema.parse({ source, costOptions: [
    { id: "seven", label: "Delve", resources, candidates },
  ] });
  const offers = mapCastOffers([offer], true);
  let d = draft(chooseCastCostOption(offers, draft(beginCast(offers, source)), "seven"));
  expect(chooseCastResource(offers, d, "hidden").kind).toBe("ignored");
  expect(confirmCastResources(offers, d).kind).toBe("ignored");
  const selected = candidates.slice(2).reverse();
  for (const handle of selected) d = draft(chooseCastResource(offers, d, handle));
  expect(chooseCastResource(offers, d, candidates[0]!).kind).toBe("ignored");
  const stale = playerCastOfferSchema.parse({ source, costOptions: [
    { id: "seven", label: "Delve", resources, candidates: candidates.slice(0, 8) },
  ] });
  expect(reconcileCast(mapCastOffers([stale], true), d)).toBeNull();
  const action = submit(confirmCastResources(offers, d));
  expect(action).toMatchObject({ kind: "cast-with-resources",
    resources: selected.map(source => ({ kind: "delve", source })) });
  expect(paymentOffer({ castOffers: [offer] } as PlayerSnapshot, action)).toBeDefined();
});

test("colored Convoke on the same creature uses the correct remaining mana plan", () => {
  const offer = playerCastOfferSchema.parse({ source, costOptions: [
    { id: "generic", label: "Generic", cost: "{G}", candidates: ["elf", "bear"],
      resources: [{ kind: "convoke", source: "elf", color: null }], paySources: ["forest"] },
    { id: "green", label: "Green", cost: "{1}",
      resources: [{ kind: "convoke", source: "elf", color: "green" }], paySources: ["island"] },
  ] });
  const offers = mapCastOffers([offer], true);
  const action = submit(chooseCastCostOption(offers, draft(beginCast(offers, source)), "green"));
  expect(paymentOffer({ castOffers: [offer] } as PlayerSnapshot, action)?.paySources).toEqual(["island"]);
});

test("Fuse restricts subsequent picks to verified target combinations", () => {
  const targets = [one, two];
  const offer = playerCastOfferSchema.parse({ source, costOptions: [
    { id: "both", label: "Fuse", face: "split-both", useSlotTargets: true,
      slots: [{ ask: "Left", targets, tuples: [[one, two], [two, one]] }, { ask: "Right", targets }] },
  ] });
  const offers = mapCastOffers([offer], true);
  const d = draft(chooseCastCostOption(offers, draft(beginCast(offers, source)), "both"));
  const next = draft(chooseCastTarget(offers, d, two));
  expect(chooseCastTarget(offers, next, two).kind).toBe("ignored");
  expect(submit(chooseCastTarget(offers, next, one))).toMatchObject({
    face: "split-both", slotTargets: [[two], [one]],
  });
});

test("a chosen X preserves its hybrid payment independently of the base spell", () => {
  const offer = playerCastOfferSchema.parse({ source, hybridChoices: ["first"],
    xChoices: [{ x: 2, cost: "{2}{U}", hybridChoices: ["second"] }] });
  const offers = mapCastOffers([offer], true);
  expect(submit(chooseCastX(offers, draft(beginCast(offers, source)), 2))).toMatchObject({
    chosenX: "2", hybridChoices: ["second"],
  });
});

const resourceCases = [
  "exile-graveyard-creature-for-spell", "exile-graveyard-card-for-spell",
  "exile-hand-for-alternative", "tap-creature-for-spell", "extra-cost", "offering",
  "casualty", "remove-counter-for-reduction", "splice", "convoke", "improvise",
  "retrace", "jump-start", "web-slinging", "emerge", "sneak", "bargain", "escape",
  "reveal-colorless-creature", "tap-for-flashback", "tap-for-alternative",
  "sacrifice-for-spell", "discard-for-spell", "flashback-sacrifice",
  "exile-creature-for-reduction", "delve",
];

for (const kind of resourceCases) {
  test("offered " + kind + " survives selection, submission and payment lookup", () => {
    const resource = {
      kind, source: "helper",
      ...(kind === "convoke" ? { color: "blue" } : {}),
      ...(kind === "splice" ? { target: one } : {}),
      ...(kind === "remove-counter-for-reduction" ? { count: 3 } : {}),
    };
    const offer = playerCastOfferSchema.parse({ source, costOptions: [
      { id: "pay", label: kind, cost: "{U}", resources: [resource],
        targets: [two], paySources: ["island"] },
    ] });
    const offers = mapCastOffers([offer], true);
    const d = draft(chooseCastCostOption(offers, draft(beginCast(offers, source)), "pay"));
    const action = submit(chooseCastTarget(offers, d, two));
    expect(action).toMatchObject({ target: two, resources: [resource] });
    expect(paymentOffer({ castOffers: [offer] } as PlayerSnapshot, action)?.paySources).toEqual(["island"]);
  });
}

test("X activations bind the selected payment and never fall back to a different X", () => {
  const activation = playerCastOfferSchema.parse({ source, xChoices: [
    { x: 0, cost: "" }, { x: 1, cost: "{2}", paySources: ["a", "b"] },
  ] });
  const view = { visibleObjects: [{ handle: source, abilities: [
    { handle: "ability", activation },
  ] }] } as unknown as PlayerSnapshot;
  for (const kind of ["cycle", "activate-untargeted-x", "activate-loyalty-x"]) {
    const action = (chosenX: string) => playerActionSchema.parse({
      kind, source, ability: "ability", chosenX, payment: null,
      ...(kind === "activate-loyalty-x" ? { target: one } : {}),
    });
    expect(paymentOffer(view, action("1"))?.paySources).toEqual(["a", "b"]);
    expect(paymentOffer(view, action("0"))?.paySources).toEqual([]);
    expect(paymentOffer(view, action("2"))).toBeUndefined();
  }
});

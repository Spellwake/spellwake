import { expect, test } from "bun:test";
import {
  playerCastOfferSchema,
  playerTargetKey,
  type PlayerCastOffer,
  type PlayerSnapshot,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  backCast,
  beginCast,
  castTargets,
  chooseCastTarget,
  chooseCastX,
  finishCastGroup,
  mapCastOffers,
  needsTargetStepProbe,
  type CastStep,
} from "./cast-draft";
import { paymentOffer } from "./automatic-payment";

const domain: PlayerTarget[] = Array.from({ length: 12 }, (_, i) => ({
  kind: "object",
  handle: "unit-" + i,
}));
const expected = Array.from({ length: 4096 }, (_, i) => i).filter(
  (mask) => mask.toString(2).split("1").length === 7,
);
const picks = (mask: number, objects = domain) =>
  objects.filter((_, i) => mask & (1 << i));
const fixture = playerCastOfferSchema.parse({
  source: "spell",
  cost: "{4}{B}{B}",
  slots: Array.from({ length: 6 }, () => ({
    group: 0,
    targets: domain,
    ask: "Choose a creature",
  })),
});

function missing(
  offer: PlayerCastOffer,
  objects: PlayerTarget[],
  legal: number[],
  reverse = false,
  x?: number,
) {
  const offers = mapCastOffers([offer], true);
  const snapshot = { castOffers: [offer] } as PlayerSnapshot;
  let start = beginCast(offers, offer.source);
  if (x !== undefined) {
    if (start.kind !== "draft") throw Error("expected X selection");
    start = chooseCastX(offers, start.draft, x);
  }
  return legal.filter((mask) => {
    const group = picks(mask, objects);
    if (reverse) group.reverse();
    let step: CastStep = start;
    for (const target of group) {
      if (step.kind !== "draft") return true;
      step = chooseCastTarget(offers, step.draft, target);
    }
    if (step.kind === "draft") step = finishCastGroup(offers[0]!, step.draft);
    if (
      step.kind !== "submit" ||
      step.action.kind !== "cast-with-resources" ||
      (x !== undefined && step.action.chosenX !== String(x)) ||
      !paymentOffer(snapshot, step.action)
    )
      return true;
    const actual = step.action.permanentTargets?.map(playerTargetKey).sort();
    return (
      JSON.stringify(actual) !==
      JSON.stringify(group.map(playerTargetKey).sort())
    );
  });
}

test("all six-of-twelve unconstrained sets survive selection, quote validation and submission", () => {
  expect(expected).toHaveLength(924);
  expect(needsTargetStepProbe(fixture)).toBe(false);
  expect(missing(fixture, domain, expected)).toEqual([]);
  const offers = mapCastOffers([fixture], true);
  const step = (s: CastStep, position: number) => {
    if (s.kind !== "draft") throw Error("expected another choice");
    return chooseCastTarget(offers, s.draft, domain[position - 1]!);
  };
  let current = beginCast(offers, fixture.source);
  for (const i of [2, 4, 6, 8, 10]) current = step(current, i);
  if (current.kind !== "draft") throw Error("early submission");
  expect(step(current, 2).kind).toBe("ignored");
  expect(finishCastGroup(offers[0]!, current.draft).kind).toBe("ignored");
  const undone = backCast(current.draft);
  const result = step(step(undone, 12), 10);
  expect(result).toMatchObject({
    kind: "submit",
    action: {
      permanentTargets: [2, 4, 6, 8, 12, 10].map((i) => domain[i - 1]),
    },
  });
  if (result.kind !== "submit" || result.action.kind !== "cast-with-resources")
    throw Error("expected cast");
  for (const ids of [
    [1, 2, 3, 4, 5],
    [1, 1, 2, 3, 4, 5],
  ]) {
    expect(
      paymentOffer({ castOffers: [fixture] } as PlayerSnapshot, {
        ...result.action,
        permanentTargets: ids.map((i) => domain[i - 1]!),
      }),
    ).toBeUndefined();
  }
});

test("a deliberately missing legal set is detected even when all its members appear", () => {
  const reduced = playerCastOfferSchema.parse({
    source: "spell",
    cost: "{0}",
    targetPlans: [0x555, 0xaaa, 0x03f].map((mask) => [picks(mask)]),
  });
  expect(missing(reduced, domain, [0x555, 0xaaa, 0x03f, 0xfc0])).toEqual([
    0xfc0,
  ]);
});

const upToThree = Array.from({ length: 1024 }, (_, i) => i).filter(
  (mask) => mask.toString(2).split("1").length <= 4,
);

test("an independent variable group can stop at zero, one, two or three distinct picks", () => {
  const objects = domain.slice(0, 10);
  const offer = playerCastOfferSchema.parse({
    source: "variable",
    cost: "{0}",
    slots: Array.from({ length: 3 }, (_, i) => ({
      group: 0,
      ...(i === 0 ? { minimum: 0 } : {}),
      targets: objects,
      ask: "Choose a creature",
    })),
  });
  expect(upToThree).toHaveLength(176);
  expect(missing(offer, objects, upToThree)).toEqual([]);
  const view = { castOffers: [offer] } as PlayerSnapshot;
  for (const group of [
    objects.slice(0, 4),
    [objects[1]!, objects[1]!],
    [domain[11]!],
  ]) {
    expect(
      paymentOffer(view, {
        kind: "cast-with-resources",
        source: offer.source,
        permanentTargets: group,
        target: null,
        payment: null,
        resources: [],
      }),
    ).toBeUndefined();
  }
});

test("constrained slots (requireEachOf, distinctSlots, bitmasks) defer to engine /decision-probe(target-step)", () => {
  const a = domain[0]!;
  const b = domain[1]!;
  const c = domain[2]!;
  const reqOffer = playerCastOfferSchema.parse({
    ...fixture,
    slots: fixture.slots!.map((slot, i) =>
      i === 0 ? { ...slot, requireEachOf: [[domain[11]]] } : slot,
    ),
  });
  expect(needsTargetStepProbe(reqOffer)).toBe(true);

  const distinctOffer = playerCastOfferSchema.parse({
    source: "spell",
    useSlotTargets: true,
    slots: [
      { ask: "First", group: 0, targets: [a, b, c], distinctSlots: true },
      { ask: "Second", group: 1, targets: [a, b, c] },
      { ask: "Third", group: 2, targets: [a, b, c] },
    ],
  });
  expect(needsTargetStepProbe(distinctOffer)).toBe(true);

  const maskOffer = playerCastOfferSchema.parse({
    source: "spell",
    useSlotTargets: true,
    slots: [
      { ask: "First", group: 0, targets: [a, b], secondTargetMasks: [[2], [1]] },
      { ask: "Second", group: 1, targets: [a, b] },
    ],
  });
  expect(needsTargetStepProbe(maskOffer)).toBe(true);
});

test("undo reopens both target prices while overlapping payment options remain explicit", () => {
  const a = domain[0]!;
  const b = domain[1]!;
  const c = domain[2]!;
  const offer = (overlap: boolean) =>
    mapCastOffers(
      [
        playerCastOfferSchema.parse({
          source: "spell",
          costOptions: [false, true].map((reduced) => ({
            id: reduced ? "discount" : "full",
            label: "Pay",
            cost: reduced ? "{U}" : "{4}{U}",
            useSlotTargets: true,
            slots: [0, 1].map((group) => ({
              group,
              targets: [a, b, c],
              ask: "Pick",
              ...(group
                ? {}
                : { tuples: [[reduced && !overlap ? b : a, c]] }),
            })),
          })),
        }),
      ],
      true,
    );
  expect(beginCast(offer(true), "spell")).toMatchObject({
    kind: "draft",
    draft: { stage: "cost-option" },
  });
  const offers = offer(false);
  const start = beginCast(offers, "spell");
  if (start.kind !== "draft") throw Error("missing group");
  const first = chooseCastTarget(offers, start.draft, a);
  if (first.kind !== "draft") throw Error("missing first target");
  expect(castTargets(offers, first.draft)).toEqual([c]);
  const back = backCast(first.draft);
  if (back.kind !== "draft") throw Error("missing undo");
  expect(castTargets(offers, back.draft)).toEqual([a, b]);
  expect(castTargets(offer(true), back.draft)).toEqual([]);
  const alternative = chooseCastTarget(offers, back.draft, b);
  if (alternative.kind !== "draft") throw Error("missing alternative");
  expect(chooseCastTarget(offers, alternative.draft, c)).toMatchObject({
    kind: "submit",
    draft: { costOptionId: "discount" },
  });
});

test("a recipient discount can exceed the printed X ceiling without lending its price to another target", () => {
  const [blue, other] = domain;
  const price = (x: number, paid: number, targets: PlayerTarget[]) => ({
    x,
    targets,
    cost: paid === 1 ? "{R}" : "{" + (paid - 1) + "}{R}",
    payment: { spend: [{ color: "red", amount: String(paid) }] },
  });
  const offer = playerCastOfferSchema.parse({
    source: "spell",
    xChoices: [
      price(0, 1, [blue!, other!]),
      price(1, 2, [other!]),
      price(2, 3, [other!]),
      price(3, 2, [blue!]),
      price(4, 3, [blue!]),
    ],
    costOptions: [1, 2].map((x) => ({
      ...price(x, 1, [blue!]),
      id: "discount-" + x,
      label: "Reduced cost",
    })),
  });
  const view = { castOffers: [offer] } as PlayerSnapshot;
  const offers = mapCastOffers([offer], true);
  for (const [index, target] of [blue!, other!].entries()) {
    for (let x = 0; x <= 5; x++) {
      const start = beginCast(offers, offer.source);
      if (start.kind !== "draft") throw Error("missing X");
      let step = chooseCastX(offers, start.draft, x);
      if (step.kind === "draft") expect(step.draft.stage).toBe("target");
      if (step.kind === "draft") step = chooseCastTarget(offers, step.draft, target);
      const action = {
        kind: "cast-with-resources" as const,
        source: offer.source,
        target,
        chosenX: String(x),
        resources: [],
        payment: null,
      };
      const expectedCost = 1 + Math.max(0, x - (index ? 0 : 2));
      expect(step.kind === "submit").toBe(expectedCost <= 3);
      if (step.kind === "submit") {
        expect(step.action).toMatchObject({
          kind: "cast-with-resources",
          chosenX: String(x),
          target,
        });
      }
      expect(paymentOffer(view, action)?.payment?.spend[0]?.amount).toBe(
        expectedCost <= 3 ? String(expectedCost) : undefined,
      );
    }
  }
});

const twelveMasks = Array.from({ length: 4096 }, (_, i) => i);
const nine = twelveMasks.filter((mask) => picks(mask).length === 9);

test("one independent range supports late picks, undo and strict payment matching", () => {
  const slot = {
    group: 0,
    minimum: 9,
    maximum: 9,
    ask: "Pick a creature",
    targets: domain,
  };
  const offer = playerCastOfferSchema.parse({ source: "spell", slots: [slot] });
  expect(nine).toHaveLength(220);
  expect(missing(offer, domain, nine, true)).toEqual([]);
  const optional = playerCastOfferSchema.parse({
    source: "spell",
    slots: [{ ...slot, minimum: 0 }],
  });
  expect(missing(optional, domain, [0, 1, 0xaaa, 0xff8, 0xfff])).toEqual([
    0xfff,
  ]);
  const offers = mapCastOffers([offer], true);
  const pick = (step: CastStep, position: number): CastStep => {
    if (step.kind !== "draft") throw Error("expected another choice");
    return chooseCastTarget(offers, step.draft, domain[position - 1]!);
  };
  let step = beginCast(offers, offer.source);
  for (const i of [12, 11, 10, 9, 8, 7, 6, 5]) step = pick(step, i);
  if (step.kind !== "draft") throw Error("eight picks cannot finish");
  expect(finishCastGroup(offers[0]!, step.draft).kind).toBe("ignored");
  expect(pick(step, 12).kind).toBe("ignored");
  const last = pick(pick(backCast(step.draft), 4), 5);
  if (last.kind !== "submit" || last.action.kind !== "cast-with-resources")
    throw Error("expected cast");
  const selected = [12, 11, 10, 9, 8, 7, 6, 4, 5].map((i) => domain[i - 1]!);
  expect(last.action.permanentTargets).toEqual(selected);
  for (const invalid of [
    selected.slice(1),
    [...selected, domain[0]!],
    [...selected.slice(1), domain[4]!],
  ]) {
    expect(
      paymentOffer({ castOffers: [offer] } as PlayerSnapshot, {
        ...last.action,
        permanentTargets: invalid,
      }),
    ).toBeUndefined();
  }
});

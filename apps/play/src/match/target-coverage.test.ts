import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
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
  chooseCastTarget,
  finishCastGroup,
  mapCastOffers,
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
) {
  const offers = mapCastOffers([offer], true);
  const snapshot = { castOffers: [offer] } as PlayerSnapshot;
  const start = beginCast(offers, offer.source);
  return legal.filter((mask) => {
    const group = picks(mask, objects);
    let step: CastStep = start;
    for (const target of group) {
      if (step.kind !== "draft") return true;
      step = chooseCastTarget(offers, step.draft, target);
    }
    if (
      step.kind !== "submit" ||
      step.action.kind !== "cast-with-resources" ||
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

test("all six-of-twelve sets survive selection, quote validation and submission", () => {
  expect(expected).toHaveLength(924);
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

// The previous bounded proposal list began with one circular window per
// candidate, then visited the other combinations in lexicographic order.
// It included every individual card, yet missed the alternating six.
test("the coverage check catches the 256-proposal truncation", () => {
  const masks = new Set<number>();
  for (let start = 0; start < domain.length; start++) {
    let mask = 0;
    for (let i = 0; i < 6; i++) mask |= 1 << ((start + i) % domain.length);
    masks.add(mask);
  }
  const visit = (from: number, remaining: number, mask: number) => {
    if (!remaining) masks.add(mask);
    else
      for (
        let i = from;
        i <= domain.length - remaining && masks.size < 256;
        i++
      )
        visit(i + 1, remaining - 1, mask | (1 << i));
  };
  visit(0, 6, 0);
  expect(masks.size).toBe(256);
  const partial = playerCastOfferSchema.parse({
    source: "spell",
    cost: "{4}{B}{B}",
    targetPlans: [...masks].map((mask) => [picks(mask)]),
  });
  expect(missing(partial, domain, [0x03f, 0xaaa])).toEqual([0xaaa]);
});

const proof = process.env.SPELLWAKE_TARGET_COVERAGE_OUTPUT;
if (proof)
  test("the actual service offer covers every accepted native action", () => {
    const row = JSON.parse(readFileSync(proof, "utf8"));
    const offer = playerCastOfferSchema.parse(row.offer);
    expect(row.accepted).toEqual(expected);
    expect(missing(offer, offer.slots![0]!.targets, row.accepted)).toEqual([]);
  });

import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import {
  PLAYER_ITEMS, playerActionSchema, playerCastOfferSchema, type PlayerCastOffer, type PlayerSnapshot, type PlayerTarget,
} from "@spellwake/application-contracts";
import { manaLotChoices, paymentOffer } from "./automatic-payment";
import { submittedSpell } from "./stack-layout";
import {
  backCast, chooseCastMode, confirmCastModes, adjustShare, confirmShares, toggleShare, beginCast, chooseCastCostOption, chooseCastResource, chooseCastTarget,
  chooseCastKicker, chooseCastX, confirmCastResources, effectiveCastVariant, kickerChoices, mapCastOffers, payCast,
  castXChoices, selectCastX, finishCastGroup, reconcileCast, paymentSegments, quotedModeLabel, modifierChoices, type CastStep,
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

test("a split face carries its own X and exact price through submission", () => {
  const costOptions = [0, 1, 2].map(x => ({
    id: "right-" + x, label: "Ribbons · X = " + x, x, face: "split-right", cost: "{" + x + "}{B}{B}",
    payment: { spend: [{ color: "black", amount: String(x + 2) }] },
  }));
  const wire = playerCastOfferSchema.parse({ source, costOptions });
  const offers = mapCastOffers([wire], true);
  const choices = draft(beginCast(offers, source));
  expect(choices).toMatchObject({ stage: "choose-x", chosenX: 2, costOptionId: "right-2" });
  const view = { castOffers: [wire] } as PlayerSnapshot;
  for (const option of costOptions) {
    const step = chooseCastX(offers, choices, option.x);
    const action = submit(step);
    if (step.kind !== "submit") throw new Error("expected priced face");
    expect(step.draft.costOptionId).toBe(option.id);
    const pending = submittedSpell(step.draft, offers[0]!, { zone: "graveyard" }, "viewer", false);
    expect(pending.entry.chosenX).toBe(String(option.x));
    expect(action).toMatchObject({ face: "split-right", chosenX: String(option.x) });
    expect(paymentOffer(view, action)).toMatchObject({ cost: option.cost, payment: option.payment });
    if (action.kind !== "cast-with-resources") throw new Error("expected priced face");
    expect(paymentOffer(view, { ...action, face: "split-left" })).toBeUndefined();
    expect(paymentOffer(view, { ...action, chosenX: "3" })).toBeUndefined();
  }
  expect(chooseCastX(offers, choices, 3).kind).toBe("ignored");
});

test("sparse adventure prices move their targets, identity and payment with the X stepper", () => {
  const costOptions = [4, 0].map(x => ({
    id: "variant-" + x, label: "Adventure", x, adventure: true, cost: "{" + x + "}{U}",
    paySources: ["land-" + x], targets: [x ? two : one],
  }));
  const wire = playerCastOfferSchema.parse({ source, costOptions });
  const offers = mapCastOffers([wire], false);
  const rows = castXChoices(offers[0]!);
  expect(rows.map(row => row.x)).toEqual([0, 4]);
  const start = draft(beginCast(offers, source));
  expect(start).toMatchObject({ stage: "choose-x", chosenX: 4, costOptionId: "variant-4" });
  expect(chooseCastX(offers, start, 1).kind).toBe("ignored");
  const low = selectCastX(start, rows[0]!);
  expect(effectiveCastVariant(offers[0]!, low)).toEqual({ cost: "{0}{U}", paySources: ["land-0"] });
  const targeting = draft(chooseCastX(offers, low, 0));
  expect(chooseCastTarget(offers, targeting, two).kind).toBe("ignored");
  const back = draft(backCast(targeting));
  expect(back).toMatchObject({ stage: "choose-x", chosenX: 0, costOptionId: "variant-0" });
  const high = draft(chooseCastX(offers, back, 4));
  const payment = draft(chooseCastTarget(offers, high, two));
  const action = submit(payCast(offers, payment));
  expect(action).toMatchObject({ adventure: true, chosenX: "4", target: two });
  expect(paymentOffer({ castOffers: [wire] } as PlayerSnapshot, action)?.paySources).toEqual(["land-4"]);
  for (const edit of [{ id: "other" }, { adventure: false, face: "split-right" }, { x: 3 },
    { cost: "{4}{B}" }, { paySources: ["other"] },
    { payment: { spend: [{ color: "black", amount: "5" }] } }]) {
    const updated = playerCastOfferSchema.parse({ source, costOptions: [{ ...costOptions[0], ...edit }] });
    const changed = mapCastOffers([updated], false);
    expect(reconcileCast(changed, start)).toBeNull();
    expect(payCast(changed, payment).kind).toBe("ignored");
  }
});

test("a target cannot switch X faces when a refreshed price reuses its ID", () => {
  const priced = (face: string, optional = false) => mapCastOffers([playerCastOfferSchema.parse({
    source, costOptions: [{ id: "variant-0", label: face, face, x: 0, cost: "{B}",
      ...(optional ? { targetPlans: [[[]], [[one]]] } : { targets: [one] }) }],
  })], true);
  const right = priced("split-right");
  const target = draft(chooseCastX(right, draft(beginCast(right, source)), 0));
  const left = priced("split-left");
  expect(reconcileCast(left, target)).toBeNull();
  expect(chooseCastTarget(left, target, one).kind).toBe("ignored");
  expect(submit(chooseCastTarget(priced("split-right"), target, one)))
    .toMatchObject({ face: "split-right", chosenX: "0", target: one });

  const optional = priced("split-right", true);
  const group = draft(chooseCastX(optional, draft(beginCast(optional, source)), 0));
  expect(finishCastGroup(priced("split-left", true)[0]!, group).kind).toBe("ignored");
  expect(submit(finishCastGroup(optional[0]!, group)))
    .toMatchObject({ face: "split-right", chosenX: "0", permanentTargets: [] });
});

test("reused price IDs cannot change a mixed face, its amount or its payment", () => {
  const right = { id: "variant-1", label: "Right", face: "split-right", x: 2,
    cost: "{2}{B}", paySources: ["land"], targets: [one] };
  const routes = (edit = {}) => mapCastOffers([playerCastOfferSchema.parse({ source, costOptions: [
    { id: "variant-0", label: "Left", face: "split-left", cost: "{1}{B}" },
    { ...right, ...edit },
  ] })], false);
  const offers = routes();
  const target = draft(chooseCastCostOption(offers, draft(beginCast(offers, source)), right.id));
  const payment = draft(chooseCastTarget(offers, target, one));
  expect(submit(payCast(routes(), payment))).toMatchObject({ face: "split-right", chosenX: "2", target: one });
  for (const edit of [{ x: 1 }, { cost: "{2}{R}" }, { face: "split-left" },
    { face: undefined, adventure: true }, { paySources: ["other"] }]) {
    const changed = routes(edit);
    expect(reconcileCast(changed, target)).toBeNull();
    expect(chooseCastTarget(changed, target, one).kind).toBe("ignored");
    expect(payCast(changed, payment).kind).toBe("ignored");
  }
});

test("an automatic single face still binds its full quote while awaiting payment", () => {
  const only = (face: string) => mapCastOffers([playerCastOfferSchema.parse({ source, costOptions: [
    { id: "variant-0", label: "Single", cost: "{B}", face },
  ] })], false);
  const paying = draft(beginCast(only("split-right"), source));
  expect(submit(payCast(only("split-right"), paying))).toMatchObject({ face: "split-right" });
  expect(payCast(only("split-left"), paying).kind).toBe("ignored");
});

test("X cannot silently pick a second side, duplicate price, optional cost or mode", () => {
  const base = { id: "right", label: "Right", face: "split-right", x: 1, cost: "{1}{B}" };
  for (const extra of [
    { x: 1 }, { face: "split-left" }, { adventure: true, face: undefined }, { x: undefined },
    { intent: { lifeSource: "card" } }, { useAlternative: true }, { hybridChoices: ["first"] },
    { resources: [{ kind: "extra-cost", source: "food" }] }, { additional: [{ index: 0, times: "1" }] },
    { modeSlots: [[0, false]] }, { payment: { spend: [], useGrantedFlashback: true } },
  ]) {
    const costOptions = [base, { ...base, id: "other", x: 2, ...extra }];
    const offers = mapCastOffers([playerCastOfferSchema.parse({ source, costOptions })], true);
    expect(castXChoices(offers[0]!)).toEqual([]);
    const start = draft(beginCast(offers, source));
    expect(start.stage).toBe("cost-option");
    expect(chooseCastX(offers, start, 1).kind).toBe("ignored");
    expect(submit(chooseCastCostOption(offers, start, base.id))).toMatchObject({ face: base.face, chosenX: "1" });
  }
});

test("kicker subsets preserve independent counter prices through undo and payment", () => {
  const kickers = [{ index: 0, times: "1" }, { index: 1, times: "1" }];
  const costOptions = [[], [kickers[0]], [kickers[1]], kickers].flatMap((additional, i) =>
    [0, 1].map(counterMana => ({
      id: !i && !counterMana ? "normal" : i + "-" + counterMana, label: "Route " + i,
      cost: "{" + (3 + additional.length + counterMana) + "}",
      ...(additional.length && { additional }),
      ...(counterMana && { intent: { counterSource: "chorus", counterMana } }),
    })));
  const wire = playerCastOfferSchema.parse({ source, costOptions });
  const offers = mapCastOffers([wire], false);
  const prices = offers[0]!.costOptions!;
  const routes = modifierChoices(prices)!;
  expect(routes.routes).toHaveLength(4);
  const draftBefore = draft(beginCast(offers, source));
  for (const [i, route] of routes.routes.entries()) {
    const amount = modifierChoices(prices, route.id)!.amounts[0]!;
    expect(amount.more?.id).toBe(i + "-1");
    expect(modifierChoices(prices, amount.more!.id)!.amounts[0]!.less?.id).toBe(route.id);
    for (const price of [route, amount.more!]) {
      const payment = draft(chooseCastCostOption(offers, draftBefore, price.id));
      const action = submit(payCast(offers, payment));
      if (action.kind !== "cast-with-resources") throw new Error("expected priced route");
      expect(action.additional).toEqual(price.additional);
      expect(action.intent).toEqual(price.intent);
      const view = { castOffers: [wire] } as PlayerSnapshot;
      expect(paymentOffer(view, action)?.cost).toBe(price.cost);
      const stale = { ...wire, costOptions: wire.costOptions!.filter(o => o.id !== price.id) };
      expect(paymentOffer({ castOffers: [stale] } as PlayerSnapshot, action)).toBeUndefined();
    }
  }
});

test("a division and two distinct fixed picks retain group order and reject incomplete payments", () => {
  const bear = { kind: "object", handle: "bear" };
  const seat = { kind: "seat", seatId: "00000000-0000-4000-8000-000000000001" } as const;
  for (const first of [true, false]) {
    const divide = { group: first ? 0 : 1, ask: "Divide 4", targets: [one, bear, seat],
      division: { total: 4, maximum: 3 } };
    const fixed = { group: first ? 1 : 0, ask: "Choose a permanent", targets: [one, two, bear] };
    const slots = first ? [divide, fixed, fixed] : [fixed, fixed, divide];
    const wire = playerCastOfferSchema.parse({ source, slots, useSlotTargets: true });
    const offers = mapCastOffers([wire], false);
    const start = draft(beginCast(offers, source));
    let allocation = draft(toggleShare(offers, start, seat));
    allocation = draft(toggleShare(offers, allocation, one));
    expect(confirmShares(offers, allocation).kind).toBe("ignored");
    allocation = draft(adjustShare(offers, allocation, one, 1));
    allocation = draft(adjustShare(offers, allocation, seat, 1));
    const after = draft(confirmShares(offers, allocation));
    expect(draft(backCast(after)).stage).toBe("divide");
    expect(reconcileCast(offers, after)).toEqual(after);
    const last = draft(chooseCastTarget(offers, after, one));
    expect(chooseCastTarget(offers, last, one).kind).toBe("ignored");
    const paid = draft(chooseCastTarget(offers, last, two));
    const action = submit(payCast(offers, paid));
    const expected = [[one, seat], [one, two]];
    if (!first) expected.reverse();
    expect(action).toMatchObject({ targetDivision: [2, 2], slotTargets: expected });
    expect(submittedSpell(paid, offers[0]!, { zone: "hand" }, "viewer", false).entry.targets)
      .toEqual(expected.flat());
    const view = { castOffers: [wire] } as PlayerSnapshot;
    expect(paymentOffer(view, action)).toBeDefined();
    if (action.kind !== "cast-with-resources") throw new Error("expected grouped payment");
    expect(paymentOffer(view, { ...action, targetDivision: [1, 2] })).toBeUndefined();
    expect(paymentOffer(view, { ...action, slotTargets: [[one, two]] })).toBeUndefined();
    expect(paymentOffer(view, { ...action, slotTargets: [[one, one], [one, one]] })).toBeUndefined();
    const stale = playerCastOfferSchema.parse({ source, slots: slots.map(slot =>
      slot === fixed ? { ...slot, targets: [one, bear] } : slot), useSlotTargets: true });
    expect(reconcileCast(mapCastOffers([stale], false), paid)).toBeNull();
    expect(paymentOffer({ castOffers: [stale] } as PlayerSnapshot, action)).toBeUndefined();
  }
});

test("one required target can appear in either group, in both, or in neither after control changes", () => {
  const bearer = { kind: "object", handle: "flag" } as const;
  const offer = (required: boolean, fixedEligible = true) => {
    const fixed = { group: 1, ask: "Tap", targets: fixedEligible ? [one, two, bearer] : [one, two] };
    const divide = { group: 0, ask: "Divide", targets: [one, bearer],
      division: { total: 1, maximum: 1, ...(required && { requireOneOf: [bearer] }) } };
    return playerCastOfferSchema.parse({ source, slots: [divide, fixed, fixed], useSlotTargets: true });
  };
  const restricted = offer(true);
  const blocked = mapCastOffers([restricted], false);
  for (const required of [true, false]) {
    const wire = offer(required);
    const offers = mapCastOffers([wire], false);
    const view = { castOffers: [wire] } as PlayerSnapshot;
    for (const damage of [one, bearer]) {
      const start = draft(beginCast(offers, source));
      expect(confirmShares(offers, start).kind).toBe("ignored");
      const tap = draft(confirmShares(offers, draft(toggleShare(offers, start, damage))));
      for (const [a, b] of [[one, two], [one, bearer], [bearer, two]] as const) {
        const first = draft(chooseCastTarget(offers, tap, a));
        const second = chooseCastTarget(offers, first, b);
        const miss = damage !== bearer && a !== bearer && b !== bearer;
        if (required && miss) {
          expect(second.kind).toBe("ignored");
          continue;
        }
        const paid = draft(second);
        const action = submit(payCast(offers, paid));
        expect(action).toMatchObject({ slotTargets: [[damage], [a, b]], targetDivision: [1] });
        expect(paymentOffer(view, action)).toBeDefined();
        if (miss) {
          expect(reconcileCast(blocked, paid)).toBeNull();
          expect(paymentOffer({ castOffers: [restricted] } as PlayerSnapshot, action)).toBeUndefined();
        }
      }
    }
  }
  const onlyDamage = mapCastOffers([offer(true, false)], false);
  const start = draft(beginCast(onlyDamage, source));
  expect(toggleShare(onlyDamage, start, one).kind).toBe("ignored");
  expect(confirmShares(onlyDamage, { ...start, shares: [{ target: one, amount: 1 }] }).kind).toBe("ignored");
  expect(draft(confirmShares(onlyDamage, draft(toggleShare(onlyDamage, start, bearer)))).stage).toBe("target");
});

function checkWideDivision(wire: PlayerCastOffer, damage: PlayerTarget, others: PlayerTarget[]) {
  const offers = mapCastOffers([wire], false);
  const start = draft(beginCast(offers, wire.source));
  const divided = draft(adjustShare(offers, draft(toggleShare(offers, start, damage)), damage, 1));
  let taps = draft(confirmShares(offers, divided));
  expect(chooseCastTarget(offers, taps, damage).kind).toBe("ignored");
  for (const [index, card] of others.entries()) {
    if (index === 4) {
      const changed = draft(chooseCastTarget(offers, taps, others.at(-1)!));
      taps = draft(backCast(changed));
    }
    if (index) expect(chooseCastTarget(offers, taps, others[0]!).kind).toBe("ignored");
    taps = draft(chooseCastTarget(offers, taps, card));
  }
  const paid = submit(payCast(offers, taps));
  expect(paid).toMatchObject({
    kind: "cast-with-resources", slotTargets: [[damage], others], targetDivision: [2],
  });
  if (paid.kind !== "cast-with-resources") throw Error("missing grouped cast");
  const view = { castOffers: [wire] } as PlayerSnapshot;
  expect(paymentOffer(view, paid)).toBeDefined();
  expect(paymentOffer(view, { ...paid, slotTargets: [[others[0]!], others] })).toBeUndefined();
}

test("a divided slot and eight fixed positions cover nine independent target obligations", () => {
  const targets = Array.from({ length: 9 }, (_, i) => ({ kind: "object" as const, handle: "unit-" + i }));
  const fixed = { group: 1, ask: "Tap", targets };
  const division = { group: 0, ask: "Divide", targets, division: { total: 2, maximum: 2 },
    requireEachOf: targets.map(t => [t]) };
  const wire = playerCastOfferSchema.parse({ source, useSlotTargets: true,
    slots: [division, ...Array(8).fill(fixed)] });
  checkWideDivision(wire, targets[8]!, targets.slice(0, 8).reverse());
});

const wideDivision = process.env.SPELLWAKE_WIDE_DIVISION_OUTPUT;
if (wideDivision) test("the native nine-requirement cast survives the client payment and undo path", () => {
  const row = JSON.parse(readFileSync(wideDivision, "utf8"));
  checkWideDivision(playerCastOfferSchema.parse(row.offer), row.damage, row.others);
});

test("all mandatory sets survive division, ordered fixed picks, revalidation and payment", () => {
  const creature = (handle: string) => ({ kind: "object", handle } as const);
  const needed = [creature("elf"), creature("flag"), creature("wizard"), creature("elemental")] as const;
  const [first, second, third, fourth] = needed;
  const extra = creature("other");
  const all = [...needed, extra];
  const wireFor = (rows: (typeof needed[number])[][]) => {
    const fixed = { group: 1, ask: "Tap", targets: all };
    const divide = { group: 0, ask: "Divide", targets: all,
      division: { total: 2, maximum: 2 }, requireEachOf: rows };
    return playerCastOfferSchema.parse({ source, slots: [divide, fixed, fixed], useSlotTargets: true });
  };
  expect(() => wireFor([[first, first], [second]])).toThrow();
  expect(() => wireFor([[first], []])).toThrow();
  expect(wireFor(Array.from({ length: 9 }, () => [first])).slots?.[0]?.requireEachOf).toHaveLength(9);
  expect(() => wireFor(Array.from({ length: PLAYER_ITEMS + 1 }, () => [first]))).toThrow();
  const wire = wireFor(needed.map(t => [t]));
  const offers = mapCastOffers([wire], false);
  const view = { castOffers: [wire] } as PlayerSnapshot;
  const start = draft(beginCast(offers, source));
  expect(toggleShare(offers, start, extra).kind).toBe("ignored");
  let count = 0;
  for (const a of needed) {
    const firstPick = draft(toggleShare(offers, start, a));
    expect(toggleShare(offers, firstPick, extra).kind).toBe("ignored");
    const assigned = draft(adjustShare(offers, firstPick, a, 1));
    expect(confirmShares(offers, assigned).kind).toBe("ignored");
    for (const b of needed.filter(t => t !== a)) {
      const tap = draft(confirmShares(offers, draft(toggleShare(offers, firstPick, b))));
      expect(chooseCastTarget(offers, tap, a).kind).toBe("ignored");
      for (const c of needed.filter(t => t !== a && t !== b)) {
        const step = draft(chooseCastTarget(offers, tap, c));
        expect(chooseCastTarget(offers, step, extra).kind).toBe("ignored");
        const d = needed.find(t => ![a, b, c].includes(t))!;
        const paid = draft(chooseCastTarget(offers, step, d));
        const action = submit(payCast(offers, paid));
        expect(paymentOffer(view, action)).toBeDefined();
        if (action.kind !== "cast-with-resources") throw new Error("expected grouped payment");
        expect(paymentOffer(view, { ...action, slotTargets: [[a, b], [c, extra]] })).toBeUndefined();
        const changed = wireFor([[a], [b], [c], [extra]]);
        expect(reconcileCast(mapCastOffers([changed], false), paid)).toBeNull();
        count++;
      }
    }
  }
  expect(count).toBe(24);
  const overlap = wireFor([[first, second], [first, third], [fourth]]);
  const both = mapCastOffers([overlap], false);
  const shared = draft(toggleShare(both, draft(beginCast(both, source)), first));
  const taps = draft(confirmShares(both, draft(adjustShare(both, shared, first, 1))));
  const paid = draft(chooseCastTarget(both, draft(chooseCastTarget(both, taps, extra)), fourth));
  expect(paymentOffer({ castOffers: [overlap] } as PlayerSnapshot, submit(payCast(both, paid)))).toBeDefined();
});

test("each repetition of a mode retains its own target on back and submit", () => {
  const offers = mapCastOffers([playerCastOfferSchema.parse({
    source, choose: 3, modes: [
      { mode: 0, allowRepeat: true, label: "Gain", targets: null },
      { mode: 1, allowRepeat: true, label: "Damage", targets: [one, two] },
    ],
  })], true);
  let d = draft(beginCast(offers, source));
  for (const id of [1, 0, 1]) d = draft(chooseCastMode(offers, d, id));
  expect(d.modes).toEqual([0, 1, 1]);
  expect(chooseCastMode(offers, d, 1).kind).toBe("ignored");
  d = draft(chooseCastMode(offers, d, 1, true));
  expect(d.modes).toEqual([0, 1]);
  d = draft(confirmCastModes(offers, draft(chooseCastMode(offers, d, 1))));
  d = draft(chooseCastTarget(offers, d, two));
  d = draft(backCast(d));
  d = draft(chooseCastTarget(offers, d, one));
  expect(submit(chooseCastTarget(offers, d, two))).toMatchObject({
    modes: [{ mode: 0, target: null }, { mode: 1, target: one }, { mode: 1, target: two }],
  });
});

test("a divided face keeps recipients and their amounts together through payment", () => {
  for (const useSlotTargets of [true, false]) {
    const slots = [{ ask: "Divide 3", targets: [one, two], division: { total: 3, maximum: 2 } }];
    const offer = playerCastOfferSchema.parse({ source, slots, useSlotTargets, costOptions: [
      { id: "left", label: "Left", face: "split-left", slots, useSlotTargets },
      { id: "right", label: "Right", face: "split-right", targets: [one] },
    ] });
    const offers = mapCastOffers([offer], false);
    const faces = draft(beginCast(offers, source));
    expect(draft(chooseCastCostOption(offers, faces, "right")).stage).toBe("target");
    const left = draft(chooseCastCostOption(offers, faces, "left"));
    expect(left.stage).toBe("divide");
    let allocation = draft(toggleShare(offers, left, two));
    allocation = draft(adjustShare(offers, allocation, two, 1));
    expect(confirmShares(offers, allocation).kind).toBe("ignored");
    allocation = draft(toggleShare(offers, allocation, one));
    const payment = draft(confirmShares(offers, allocation));
    expect(reconcileCast(offers, payment)).toEqual(payment);
    expect(submit(payCast(offers, payment))).toMatchObject({
      face: "split-left", targetDivision: [1, 2],
      ...(useSlotTargets ? { slotTargets: [[one, two]] } : { permanentTargets: [one, two] }),
    });
  }
});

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

test("the payment row retains the quoted hybrid side through targeting", () => {
  const wire = playerCastOfferSchema.parse({ source, costOptions: [
    { id: "red", label: "Pay", cost: "{R}", hybridChoices: ["first"], targets: [one] },
    { id: "life", label: "Pay", cost: "2 life", hybridChoices: ["second"], targets: [one] },
  ] });
  const offers = mapCastOffers([wire], true);
  expect(paymentSegments(offers[0]!.costOptions)?.length).toBe(2);
  const mixed = ["{1}{B}{B}", "{1}{B} + 2 life", "{1} + 4 life"].map((cost, i) => ({
    ...offers[0]!.costOptions![0]!, id: String(i), cost,
  }));
  expect(paymentSegments(mixed)).toHaveLength(3);
  expect(paymentSegments([...mixed, mixed[0]!])).toBeUndefined();
  const start = draft(beginCast(offers, source));
  for (const opt of wire.costOptions!) {
    const target = draft(chooseCastCostOption(offers, start, opt.id));
    expect(submit(chooseCastTarget(offers, target, one))).toMatchObject({ hybridChoices: opt.hybridChoices });
    const single = mapCastOffers([{ ...wire, costOptions: [opt] }], true);
    expect(draft(beginCast(single, source)).stage).toBe(opt.id === "life" ? "cost-option" : "target");
  }
});

test("a single split face starts targeting without a one-button picker", () => {
  const offer = playerCastOfferSchema.parse({ source, costOptions: [
    { id: "ice", label: "Ice", face: "split-right", targets: [one] },
  ] });
  const offers = mapCastOffers([offer], true);
  const d = draft(beginCast(offers, source));
  expect(d.stage).toBe("target");
  expect(submit(chooseCastTarget(offers, d, one))).toMatchObject({ face: "split-right", target: one });
});

test("Fuse restricts subsequent picks to verified target combinations", () => {
  const targets = [one, two];
  const offer = playerCastOfferSchema.parse({ source, costOptions: [
    { id: "both", label: "Fuse", face: "split-both", useSlotTargets: true,
      slots: [{ ask: "Left", targets, tuples: [[one, two], [two, one]] }, { ask: "Right", targets }] },
  ] });
  const offers = mapCastOffers([offer], true);
  const d = draft(beginCast(offers, source));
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

test("granted flashback remains distinct from a printed offer with the same resources", () => {
  const payment = { spend: [{ color: "blue", amount: "1" }] };
  const offer = playerCastOfferSchema.parse({ source, costOptions: [
    { id: "printed", label: "Printed flashback", payment, paySources: ["first"] },
    { id: "granted", label: "Granted flashback", payment: { ...payment, useGrantedFlashback: true },
      paySources: ["second"] },
  ] });
  const offers = mapCastOffers([offer], true);
  const before = draft(beginCast(offers, source));
  const action = submit(chooseCastCostOption(offers, before, "granted"));
  expect(action).toMatchObject({ payment: { useGrantedFlashback: true } });
  const view = { castOffers: [offer] } as PlayerSnapshot;
  expect(paymentOffer(view, action)?.paySources).toEqual(["second"]);
  expect(paymentOffer(view, submit(chooseCastCostOption(offers, before, "printed")))?.paySources)
    .toEqual(["first"]);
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


test("mana lot choices respect restricted payments and other units already picked", () => {
  const mana = { color: "red", amount: "1" } as const;
  const seat = {
    manaPool: [{ ...mana, amount: "3" }],
    manaLots: [
      { ...mana, id: 21, effect: "retain-until-cleanup" as const },
      { ...mana, id: 32, effect: "retain-until-end-of-combat" as const },
    ],
  };
  const payment = { spend: [{ ...mana, amount: "2" }],
    restrictedMana: [{ ...mana, restriction: "creature-spell" as const }] };
  expect(manaLotChoices(seat, payment).map(l => l.id)).toEqual([21, 32]);
  expect(manaLotChoices(seat, payment, { "21": "1" }).map(l => [l.less, l.more]))
    .toEqual([[true, false], [false, false]]);
  expect(manaLotChoices(seat, { spend: seat.manaPool })).toEqual([]);
  expect(manaLotChoices(seat, { ...payment, spend: [mana] })).toEqual([]);
});

test("an X draft cannot survive a refresh that removes the chosen value", () => {
  const xChoices = [{ x: 1, cost: "{1}" }, { x: 3, cost: "{3}" }];
  const offers = mapCastOffers([playerCastOfferSchema.parse({ source, xChoices })], true);
  const choice = draft(beginCast(offers, source));
  expect(choice.chosenX).toBe(3);
  expect(reconcileCast(offers, choice)).toEqual(choice);
  const less = mapCastOffers([playerCastOfferSchema.parse({ source, xChoices: xChoices.slice(0, 1) })], true);
  expect(reconcileCast(less, choice)).toBeNull();
});

test("a deep X offer can go from the highest legal value to zero and cannot pay a stale price", () => {
  const xChoices = Array.from({ length: 45 }, (_, x) => ({ x, cost: "{" + x + "}{R}" }));
  const wire = playerCastOfferSchema.parse({ source, xChoices });
  const offers = mapCastOffers([wire], false);
  const start = draft(beginCast(offers, source));
  expect(start.chosenX).toBe(44);
  const zero = draft(chooseCastX(offers, start, 0));
  expect(submit(payCast(offers, zero))).toMatchObject({ chosenX: "0" });
  const refreshed = mapCastOffers([{ ...wire, xChoices: xChoices.slice(1) }], false);
  expect(payCast(refreshed, zero).kind).toBe("ignored");
});

test("both kickers use one complete quote and cannot fall back to the first kicker", () => {
  const first = { index: 0, times: 1, label: "Kicked", cost: "{R}", targets: [one], paySources: ["red"] };
  const second = { index: 2, times: 1, label: "Kicked", cost: "{G}", paySources: ["green"] };
  const both = { ...first, secondIndex: 2, cost: "{R}{G}", targets: [two], hybridChoices: ["second"],
    paySources: ["red", "green"], taps: [{ source: "red", ability: "tap-r" }, { source: "green", ability: "tap-g" }] };
  const wire = playerCastOfferSchema.parse({ source, kickerOptions: [first, second, both] });
  const offers = mapCastOffers([wire], true);
  const options = kickerChoices(offers[0]!)!;
  expect(options.map(row => row.label)).toEqual(["Without kicker", "Kicker 1", "Kicker 3", "Both kickers"]);
  expect(new Set(options.map(row => row.id)).size).toBe(4);
  const choice = options[3]!.selection;
  const started = draft(beginCast(offers, source));
  const aimed = draft(chooseCastKicker(offers, started, choice));
  expect(effectiveCastVariant(offers[0]!, aimed)).toEqual({ cost: both.cost, paySources: both.paySources });
  expect(chooseCastTarget(offers, aimed, one).kind).toBe("ignored");
  const action = submit(chooseCastTarget(offers, aimed, two));
  expect(action).toMatchObject({ target: two, hybridChoices: ["second"], additional: [
    { index: 0, times: "1" }, { index: 2, times: "1" },
  ] });
  const view = { castOffers: [wire] } as PlayerSnapshot;
  expect(paymentOffer(view, action)).toMatchObject({
    cost: both.cost, paySources: both.paySources, taps: both.taps, targets: [two],
  });
  const stale = playerCastOfferSchema.parse({ source, kickerOptions: [first, second] });
  const remaining = mapCastOffers([stale], true);
  expect(reconcileCast(remaining, aimed)).toBeNull();
  expect(chooseCastKicker(remaining, started, choice).kind).toBe("ignored");
  expect(paymentOffer({ castOffers: [stale] } as PlayerSnapshot, action)).toBeUndefined();
  if (action.kind !== "cast-with-resources") throw new Error("expected additional costs");
  for (const additional of [
    [{ index: 2, times: "1" }, { index: 0, times: "1" }],
    [{ index: 0, times: "1" }, { index: 2, times: "2" }],
    [...action.additional!, { index: 4, times: "1" }],
  ]) expect(paymentOffer(view, { ...action, additional })).toBeUndefined();
  for (const invalid of [[first, first], [{ ...both, secondIndex: 0 }], [{ ...both, times: 2 }]])
    expect(playerCastOfferSchema.safeParse({ source, kickerOptions: invalid }).success).toBe(false);
});

test("two independent kickers with the same quantity keep distinct targets and prices", () => {
  const wire = playerCastOfferSchema.parse({ source, targets: [one],
    kickerOptions: [
      { index: 0, times: 1, label: "Kicked", cost: "{1}{R}", targets: [one] },
      { index: 1, times: 1, label: "Kicked", cost: "{2}{R}", paySources: ["red"] },
    ],
  });
  const offers = mapCastOffers([wire], true);
  const options = kickerChoices(offers[0]!)!;
  expect(options.map(option => option.label)).toEqual(["Without kicker", "Kicker 1", "Kicker 2"]);
  const start = draft(beginCast(offers, source));
  expect(chooseCastKicker(offers, start, options[1]!.selection).kind).toBe("draft");
  const chosen = submit(chooseCastKicker(offers, start, options[2]!.selection));
  expect(chosen).toMatchObject({ additional: [{ index: 1, times: "1" }], target: null });
  const view = { castOffers: [wire] } as PlayerSnapshot;
  const plan = paymentOffer(view, chosen);
  expect(plan?.paySources).toEqual(["red"]);
  expect(plan?.targets).toBeUndefined();
  const multi = { ...offers[0]!, kickerOptions: offers[0]!.kickerOptions!.map((k, i) =>
    ({ ...k, index: 0, times: i + 1 })) };
  expect(kickerChoices(multi)).toBeNull();
  if (chosen.kind !== "cast-with-resources") throw Error("expected an additional cost");
  expect(paymentOffer(view, { ...chosen, additional: [
    { index: 1, times: "1" }, { index: 0, times: "1" },
  ] })).toBeUndefined();
});

test("plain X binds the quoted payment while choosing targets and awaiting Pay", () => {
  const price = { x: 1, cost: "{1}{U}", hybridChoices: ["first"], targets: [one],
    paySources: ["land"], taps: [{ source: "land", ability: "blue" }],
    payment: { spend: [{ color: "blue", amount: "2" }] } };
  const routes = (edit = {}) => mapCastOffers([playerCastOfferSchema.parse({
    source, xChoices: [{ ...price, ...edit }],
  })], false);
  const offers = routes();
  const start = draft(beginCast(offers, source));
  const aim = draft(chooseCastX(offers, start, 1));
  const payment = draft(chooseCastTarget(offers, aim, one));
  expect(submit(payCast(routes({ targets: [one, two] }), payment))).toMatchObject({
    chosenX: "1", hybridChoices: ["first"], target: one,
  });
  for (const edit of [{ cost: "{1}{R}" }, { hybridChoices: ["second"] },
    { paySources: ["other"] }, { taps: [{ source: "land", ability: "red" }] },
    { payment: { spend: [{ color: "blue", amount: "1" }, { color: "red", amount: "1" }] } }]) {
    const changed = routes(edit);
    expect(reconcileCast(changed, aim)).toBeNull();
    expect(chooseCastTarget(changed, aim, one).kind).toBe("ignored");
    expect(payCast(changed, payment).kind).toBe("ignored");
  }
});

test("an X refresh cannot silently substitute a different hybrid choice", () => {
  const wire = playerCastOfferSchema.parse({ source, xChoices: [
    { x: 0, cost: "{U}", hybridChoices: ["first"] },
  ] });
  const offers = mapCastOffers([wire], true);
  const action = submit(chooseCastX(offers, draft(beginCast(offers, source)), 0));
  const view = { castOffers: [wire] } as PlayerSnapshot;
  expect(paymentOffer(view, action)?.hybridChoices).toEqual(["first"]);
  wire.xChoices![0]!.hybridChoices = ["second"];
  expect(paymentOffer(view, action)).toBeUndefined();
});

test("slot targets keep X and additional costs on the final command", () => {
  const slots = [{ ask: "Target", targets: [one] }];
  const base = { source, slots, useSlotTargets: true };
  const offers = mapCastOffers([playerCastOfferSchema.parse({
    ...base, xChoices: [{ x: 3, cost: "{3}" }],
  })], true);
  const priced = draft(chooseCastX(offers, draft(beginCast(offers, source)), 3));
  expect(submit(chooseCastTarget(offers, priced, one))).toMatchObject({
    chosenX: "3", slotTargets: [[one]],
  });
  const kicker = mapCastOffers([playerCastOfferSchema.parse({
    ...base, kickerOptions: [{ index: 0, times: 1, cost: "{2}", label: "Kicker" }],
  })], true);
  const kicked = draft(chooseCastKicker(kicker, draft(beginCast(kicker, source)), { index: 0, times: 1 }));
  expect(submit(chooseCastTarget(kicker, kicked, one))).toMatchObject({
    additional: [{ index: 0, times: "1" }], slotTargets: [[one]],
  });
});

test("different mode prices keep the complete announcement and legal recipients", () => {
  const both = { id: "both", label: "Both", cost: "{4}", modeSlots: [[0, false], [1, true]],
    slots: [{ ask: "Recipient", targets: [two] }] };
  const offer = playerCastOfferSchema.parse({ source, costOptions: [
    { id: "first", label: "First", cost: "{2}", modeSlots: [[0, false]] }, both,
  ] });
  const view = { castOffers: [offer] } as PlayerSnapshot;
  const offers = mapCastOffers([offer], true);
  const start = draft(beginCast(offers, source));
  const first = submit(chooseCastCostOption(offers, start, "first"));
  expect(paymentOffer(view, first)?.cost).toBe("{2}");
  const targeted = draft(chooseCastCostOption(offers, start, "both"));
  const action = submit(chooseCastTarget(offers, targeted, two));
  expect(action).toMatchObject({ modes: [{ mode: 0, target: null }, { mode: 1, target: two }] });
  expect(paymentOffer(view, action)?.cost).toBe("{4}");
  if (action.kind !== "cast-with-resources") throw new Error("missing payment");
  expect(paymentOffer(view, { ...action, modes: [{ mode: 0, target: null }, { mode: 1, target: one }] })).toBeUndefined();
  expect(playerCastOfferSchema.safeParse({ source, costOptions: [{ ...both, slots: undefined }] }).success).toBe(false);
});

test("combined mode labels refer only to choices present in the picker", () => {
  const options = mapCastOffers([playerCastOfferSchema.parse({ source, costOptions: [
    { id: "first", label: "Search", modeSlots: [[0, false]] },
    { id: "second", label: "Return", modeSlots: [[1, false]] },
    { id: "both", label: "Search + Return", modeSlots: [[0, false], [1, false]] },
  ] })], true)[0]!.costOptions!;
  expect(quotedModeLabel(options, options[2]!)).toBe("Both modes");
  expect(quotedModeLabel(options.slice(1), options[2]!)).toBe("Search + Return");
});

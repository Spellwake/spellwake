import { expect, test } from "bun:test";
import {
  playerActionSchema, playerCastOfferSchema, type PlayerSnapshot,
} from "@spellwake/application-contracts";
import { manaLotChoices, paymentOffer } from "./automatic-payment";
import {
  backCast, chooseCastMode, confirmCastModes, adjustShare, confirmShares, toggleShare, beginCast, chooseCastCostOption, chooseCastResource, chooseCastTarget,
  chooseCastKicker, chooseCastX, confirmCastResources, effectiveCastVariant, kickerChoices, mapCastOffers, payCast,
  reconcileCast, paymentSegments, quotedModeLabel, type CastStep,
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

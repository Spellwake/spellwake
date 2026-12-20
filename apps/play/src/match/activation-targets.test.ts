import { expect, test } from "bun:test";
import { playerCastOfferSchema, type PlayerSnapshot } from "@spellwake/application-contracts";
import { activationTargets, undoActivationTarget } from "./activation-targets";
import { backCast, castDivision, toggleShare, confirmShares, chooseCastTarget, finishCastGroup, modifierChoices, beginCast, chooseCastCostOption, chooseCastResource, chooseCastX, confirmCastResources, mapCastOffers, reconcileCast } from "./cast-draft";
import { paymentOffer } from "./automatic-payment";

const a = { kind: "object" as const, handle: "first" };
const b = { kind: "object" as const, handle: "second" };

test("a compound quote binds X, the additional cost, and the type on the same command", () => {
  const offer = playerCastOfferSchema.parse({
    source: "spell", cost: "{X}{G}", xChoices: [{ x: 2, cost: "{2}{G}" }],
    costOptions: [{ id: "typed", label: "Behold", cost: "{2}{G}", x: 2,
      intent: { creatureType: "Goblin" }, additional: [{ index: 0, times: "1" }],
      resources: [{ kind: "extra-cost", source: "one" }], candidates: ["one", "two"] }],
  });
  const view = { castOffers: [offer] } as PlayerSnapshot;
  const action = { kind: "cast-with-resources" as const, source: "spell", target: null,
    chosenX: "2", additional: [{ index: 0, times: "1" }], intent: { creatureType: "Goblin" },
    resources: [{ kind: "extra-cost" as const, source: "two" }], payment: null };
  expect(paymentOffer(view, action)?.cost).toBe("{2}{G}");
  expect(paymentOffer(view, { ...action, chosenX: "1" })).toBeUndefined();
  expect(paymentOffer(view, { ...action, intent: { creatureType: "Elf" } })).toBeUndefined();
  expect(paymentOffer(view, { ...action, additional: [] })).toBeUndefined();
});

test("only the helper can supply an assist payment", () => {
  const assistantSeatId = "00000000-0000-4000-8000-000000000002";
  const offer = (intent: unknown) => playerCastOfferSchema.safeParse({
    source: "spell", cost: "{3}", costOptions: [{ id: "assist", label: "Help", cost: "{3}", intent }],
  }).success;
  expect(offer({ assistantSeatId, openManaWindow: true })).toBe(true);
  expect(offer({ assistantSeatId })).toBe(false);
  expect(offer({ assistantSeatId, openManaWindow: true, assistMana: { spend: [] } })).toBe(false);
  expect(offer({ counterSource: "object" })).toBe(false);
});

test("X prices the exact number of chosen resources, including zero", () => {
  const offer = playerCastOfferSchema.parse({
    source: "spell", cost: "{X}{B}",
    xChoices: [0, 1, 2].map(x => ({ x, cost: "{B}" })),
    xResources: ["one", "two", "three"].map(source => ({ kind: "exile-graveyard-card-for-spell", source })),
  });
  const view = { castOffers: [offer] } as PlayerSnapshot;
  const offers = mapCastOffers([offer], true);
  const start = beginCast(offers, "spell");
  if (start.kind !== "draft") throw Error("expected a number");
  const zero = chooseCastX(offers, start.draft, 0);
  expect(zero).toMatchObject({ kind: "submit", action: { chosenX: "0", resources: [] } });
  const pick = chooseCastX(offers, start.draft, 2);
  if (pick.kind !== "draft") throw Error("expected cost objects");
  const one = chooseCastResource(offers, pick.draft, "three");
  if (one.kind !== "draft") throw Error("expected one more");
  expect(confirmCastResources(offers, one.draft).kind).toBe("ignored");
  expect(reconcileCast([{ ...offers[0]!, xResources: offer.xResources!.slice(0, 2) }], one.draft)).toBeNull();
  const both = chooseCastResource(offers, one.draft, "two");
  if (both.kind !== "draft") throw Error("expected confirmation");
  const done = confirmCastResources(offers, both.draft);
  if (done.kind !== "submit" || done.action.kind !== "cast-with-resources") throw Error("missing submission");
  const action = done.action;
  expect(action.resources.map(r => r.source)).toEqual(["three", "two"]);
  expect(paymentOffer(view, action)).toBeDefined();
  expect(paymentOffer(view, { ...action, resources: [action.resources[0]!, action.resources[0]!] })).toBeUndefined();
  expect(paymentOffer(view, { ...action, chosenX: "1" })).toBeUndefined();
});

test("group boundaries, dependencies and repetition are preserved through undo", () => {
  const plans = [[[a], [b]], [[], [a, b]], [[b], [b]]];
  expect(activationTargets(plans, [[]])).toEqual({
    ready: true, targets: [a, b], width: 2, last: false,
  });
  expect(activationTargets(plans, [[a], []]).targets).toEqual([b]);
  expect(activationTargets(plans, [[a], [a]]).ready).toBe(false);
  expect(activationTargets(plans, [[b], [b]]).ready).toBe(true);
  expect(activationTargets(plans, [[], [a]]).ready).toBe(false);
  expect(activationTargets(plans, [[], [a, b]]).ready).toBe(true);
  expect(undoActivationTarget([[], [a, b]])).toEqual([[], [a]]);
  expect(undoActivationTarget([[b], []])).toEqual([[b]]);
  expect(undoActivationTarget([[]])).toBeUndefined();
  expect(playerCastOfferSchema.safeParse({ source: "source", cost: "", targetPlans: [[[a, a]]] }).success).toBe(false);
});

test("an explicitly promised gift survives drafting and selects the matching payment", () => {
  const recipient = "94bc5127-cf80-4923-a101-d0aac6cdf003";
  const offer = playerCastOfferSchema.parse({ source: "source", cost: "{U}", costOptions: [
    { id: "normal", label: "Cast normally", cost: "{U}", paySources: ["first"] },
    { id: "gift", label: "Promise gift", cost: "{U}", giftRecipientSeatId: recipient, paySources: ["second"] },
  ] });
  const offers = mapCastOffers([offer], true);
  const start = beginCast(offers, offer.source);
  if (start.kind !== "draft") throw Error("expected an explicit choice");
  const result = chooseCastCostOption(offers, start.draft, "gift");
  if (result.kind !== "submit" || result.action.kind !== "cast-with-resources") throw Error("missing cast");
  expect(result.action.giftRecipientSeatId).toBe(recipient);
  expect(paymentOffer({ castOffers: [offer] } as PlayerSnapshot, result.action)?.paySources).toEqual(["second"]);
});

test("variable target groups follow X and preserve zero, early finish, undo and maximum", () => {
  const offer = playerCastOfferSchema.parse({
    source: "spell", cost: "{X}", xChoices: [
      { x: 1, cost: "{1}", targetPlans: [[[a]]] },
      { x: 2, cost: "{2}", useSlotTargets: true, targetPlans: [[[]], [[a]], [[a, b]]] },
    ],
  });
  const offers = mapCastOffers([offer], true);
  const start = beginCast(offers, offer.source);
  if (start.kind !== "draft") throw Error("expected X");
  const single = chooseCastX(offers, start.draft, 1);
  const two = chooseCastX(offers, start.draft, 2);
  if (two.kind !== "draft" || single.kind !== "draft") throw Error("expected targets");
  expect(chooseCastTarget(offers, single.draft, b).kind).toBe("ignored");
  expect(finishCastGroup(offers[0]!, single.draft).kind).toBe("ignored");
  expect(finishCastGroup(offers[0]!, two.draft)).toMatchObject({kind: "submit", action: {slotTargets: [[]]}});
  const one = chooseCastTarget(offers, two.draft, a);
  if (one.kind !== "draft") throw Error("expected optional second target");
  expect(finishCastGroup(offers[0]!, one.draft)).toMatchObject({kind: "submit", action: {slotTargets: [[a]]}});
  expect(backCast(one.draft)).toMatchObject({kind: "draft", draft: {groups: [[]], chosenX: 2}});
  expect(chooseCastTarget(offers, one.draft, a).kind).toBe("ignored");
  expect(chooseCastTarget(offers, one.draft, b)).toMatchObject({kind: "submit", action: {slotTargets: [[a, b]]}});
});

test("counter adjustments keep independent sources and the selected life payments", () => {
  const life = {lifeSource: "red", extraLifeSources: ["green"]};
  const left = {counterSource: "left", counterMana: 1};
  const both = {...left, extraCounterPayments: [["right", 2]]};
  const costOptions = [undefined, left, both, life, {...life, ...left}, {...life, ...both}]
    .map((intent, i) => ({id: i ? String(i) : "normal", label: "Pay", cost: "{1}", intent}));
  const parse = (rows: unknown) => playerCastOfferSchema.safeParse({source: "card", cost: "{1}", costOptions: rows});
  const parsed = parse(costOptions);
  if (!parsed.success) throw parsed.error;
  const options = mapCastOffers([parsed.data], true)[0]!.costOptions!;
  const picker = modifierChoices(options, "5")!;
  expect(picker.amounts.map(a => a.value)).toEqual([1, 2]);
  expect(picker.amounts[1]?.less?.id).toBe("4");
  expect(picker.changeRoute("normal")?.id).toBe("2");
  expect(parse([{...costOptions[0], intent: {...life, extraLifeSources: ["red"]}}]).success).toBe(false);
  expect(parse([{...costOptions[0], intent: {...left, extraCounterPayments: [["left", 1]]}}]).success).toBe(false);
});

test("payment follows the chosen X and complete target groups through a refresh", () => {
  const quote = playerCastOfferSchema.parse({
    source: "spell", cost: "{X}",
    xChoices: [
      { x: 1, cost: "{1}", targetPlans: [[[a]]] },
      { x: 2, cost: "{2}", useSlotTargets: true, targetPlans: [[[a], [b]], [[], [a]]] },
    ],
    costOptions: [{ id: "kick", label: "Kicked", x: 2, cost: "{3}", additional: [{index: 0, times: "1"}],
      useSlotTargets: true, targetPlans: [[[b], [a]]] }],
  });
  const view = { castOffers: [quote] } as PlayerSnapshot;
  const spell = {kind: "cast-with-resources" as const, source: "spell", chosenX: "2", target: null, resources: [], payment: null};
  expect(paymentOffer(view, {...spell, slotTargets: [[], [a]]})?.cost).toBe("{2}");
  expect(paymentOffer(view, {...spell, slotTargets: [[a], [a]]})).toBeUndefined();
  expect(paymentOffer(view, {...spell, permanentTargets: [a, b]})).toBeUndefined();
  expect(paymentOffer(view, {...spell, chosenX: "1", permanentTargets: [a]})?.cost).toBe("{1}");
  expect(paymentOffer(view, {...spell, chosenX: "1", permanentTargets: [b]})).toBeUndefined();
  const kicked = {...spell, additional: [{index: 0, times: "1"}]};
  expect(paymentOffer(view, {...kicked, slotTargets: [[b], [a]]})?.cost).toBe("{3}");
  expect(paymentOffer(view, {...kicked, slotTargets: [[a], [b]]})).toBeUndefined();
});

test("the chosen X owns its division and the route for paying it", () => {
  const choice = (x: number) => ({
    x, cost: "{"+x+"}", useSlotTargets: x === 2,
    slots: [{ask: "Divide", targets: [a, b], division: {total: x, maximum: x}}],
  });
  const offer = playerCastOfferSchema.parse({
    source: "spell", cost: "{X}", xChoices: [{ x: 0, cost: "{0}" }, choice(1), choice(2)],
  });
  const view = {castOffers:[offer]} as PlayerSnapshot;
  const offers = mapCastOffers([offer], true);
  const start = beginCast(offers, "spell");
  if (start.kind !== "draft") throw Error("expected X");
  expect(chooseCastX(offers, start.draft, 0)).toMatchObject({kind: "submit", action: {chosenX:"0"}});
  const one = chooseCastX(offers, start.draft, 1);
  const two = chooseCastX(offers, start.draft, 2);
  if (one.kind !== "draft" || two.kind !== "draft") throw Error("expected division");
  expect(castDivision(offers[0], one.draft)?.total).toBe(1);
  const first = toggleShare(offers, two.draft, b);
  if (first.kind !== "draft") throw Error("expected first share");
  expect(confirmShares(offers, first.draft).kind).toBe("ignored");
  const next = toggleShare(offers, first.draft, a);
  if (next.kind !== "draft") throw Error("expected second share");
  const result = confirmShares(offers, next.draft);
  if (result.kind !== "submit") throw Error("expected submission");
  expect(result.action).toMatchObject({chosenX:"2", slotTargets:[[a,b]], targetDivision:[1,1]});
  if (result.action.kind !== "cast-with-resources") throw Error("expected payment");
  expect(paymentOffer(view, {...result.action, targetDivision: [1, 2]})).toBeUndefined();
  expect(paymentOffer(view, {...result.action, slotTargets: [[a,a]]})).toBeUndefined();
  expect(paymentOffer(view, {...result.action, chosenX: "1"})).toBeUndefined();
  expect(paymentOffer(view, result.action)?.slots?.[0]?.division?.total).toBe(2);
  expect(playerCastOfferSchema.safeParse({source:"spell", cost:"{X}",
    xChoices: [{...choice(2), targetPlans: [[[a]]]}]}).success).toBe(false);
});

test("one large target group accepts clicks in any order and submits the quoted set", () => {
  const c = {kind: "object" as const, handle: "third"};
  const d = {kind: "object" as const, handle: "fourth"};
  const offer = playerCastOfferSchema.parse({
    source: "spell", cost: "{4}", targetPlans: [[[a,b,c]], [[b,c,d]]],
  });
  const offers = mapCastOffers([offer], true);
  const start = beginCast(offers, "spell");
  if (start.kind !== "draft") throw Error("expected targets");
  const first = chooseCastTarget(offers, start.draft, c);
  if (first.kind !== "draft") throw Error("expected more");
  const second = chooseCastTarget(offers, first.draft, d);
  if (second.kind !== "draft") throw Error("expected third");
  expect(chooseCastTarget(offers, second.draft, a).kind).toBe("ignored");
  expect(chooseCastTarget(offers, second.draft, c).kind).toBe("ignored");
  expect(chooseCastTarget(offers, second.draft, b)).toMatchObject({
    kind: "submit", action: { permanentTargets: [b,c,d] },
  });
});

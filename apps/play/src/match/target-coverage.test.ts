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
  castTargets,
  chooseCastCostOption,
  chooseCastResource,
  chooseCastTarget,
  chooseCastX,
  confirmCastResources,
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

function checkRestricted(offer: PlayerCastOffer, accepted?: number[]) {
  const first = offer.slots![0]!;
  const required = first.requireEachOf![0]![0]!;
  const legal = expected.filter(mask =>
    picks(mask, first.targets).some(t => playerTargetKey(t) === playerTargetKey(required)));
  expect(legal).toHaveLength(462);
  if (accepted) expect(accepted).toEqual(legal);
  expect(missing(offer, first.targets, expected, true)).toEqual(
    expected.filter(mask => !legal.includes(mask)),
  );
  const snapshot = { castOffers: [offer] } as PlayerSnapshot;
  for (const mask of expected) {
    const action = { kind: "cast-with-resources" as const, source: offer.source,
      permanentTargets: picks(mask, first.targets), resources: [],
      target: null, payment: offer.payment ?? null };
    expect(Boolean(paymentOffer(snapshot, action))).toBe(legal.includes(mask));
  }
}

test("a mandatory late creature preserves all 462 paid completions", () => {
  checkRestricted(playerCastOfferSchema.parse({
    ...fixture,
    slots: fixture.slots!.map((slot, i) =>
      i === 0 ? { ...slot, requireEachOf: [[domain[11]]] } : slot),
  }));
});

const restrictedProof = process.env.SPELLWAKE_REQUIRED_COVERAGE_OUTPUT;
if (restrictedProof)
  test("the native mandatory target offer matches every restricted client submission", () => {
    const row = JSON.parse(readFileSync(restrictedProof, "utf8"));
    checkRestricted(playerCastOfferSchema.parse(row.offer), row.accepted);
  });

const proof = process.env.SPELLWAKE_TARGET_COVERAGE_OUTPUT;
if (proof)
  test("the actual service offer covers every accepted native action", () => {
    const row = JSON.parse(readFileSync(proof, "utf8"));
    const offer = playerCastOfferSchema.parse(row.offer);
    expect(row.accepted).toEqual(expected);
    expect(missing(offer, offer.slots![0]!.targets, row.accepted)).toEqual([]);
  });

const upToThree = Array.from({length: 1024}, (_, i) => i).filter(
  mask => mask.toString(2).split("1").length <= 4,
);

test("an independent variable group can stop at zero, one, two or three distinct picks", () => {
  const objects = domain.slice(0, 10);
  const offer = playerCastOfferSchema.parse({
    source: "variable", cost: "{0}",
    slots: Array.from({length: 3}, (_, i) => ({
      group: 0, ...(i === 0 ? {minimum: 0} : {}), targets: objects, ask: "Choose a creature",
    })),
  });
  expect(upToThree).toHaveLength(176);
  expect(missing(offer, objects, upToThree)).toEqual([]);
  const view = {castOffers: [offer]} as PlayerSnapshot;
  for(const group of [objects.slice(0,4), [objects[1]!, objects[1]!], [domain[11]!]])
    expect(paymentOffer(view, {kind:"cast-with-resources", source:offer.source, permanentTargets:group, target:null, payment:null, resources:[]})).toBeUndefined();
  const reduced = playerCastOfferSchema.parse({...offer, slots:offer.slots!.slice(0,2)});
  expect(missing(reduced, objects, [0,1,3,0x23])).toEqual([0x23]);
});

test("optional targets may be skipped but a nonempty group must hit each applicable set", () => {
  const objects = domain.slice(0, 10);
  const offer = playerCastOfferSchema.parse({
    source: "optional", cost: "{0}",
    slots: Array.from({ length: 3 }, (_, i) => ({
      group: 0, targets: objects, ask: "Choose a creature",
      ...(i === 0 ? { minimum: 0, requireEachOf: [[objects[0], objects[1]], [objects[1], objects[9]]] } : {}),
    })),
  });
  const invalid = upToThree.filter(mask => mask !== 0 && (!(mask & 3) || !(mask & 514)));
  for (const reverse of [false, true])
    expect(missing(offer, objects, upToThree, reverse)).toEqual(invalid);
});

const pairProof = process.env.SPELLWAKE_PAIR_COVERAGE_OUTPUT;
if (pairProof)
  test("all independent pairs can be paid for in either click order", () => {
    const row = JSON.parse(readFileSync(pairProof,"utf8"));
    const offer = playerCastOfferSchema.parse(row.offer);
    const pairs=Array.from({length:4096},(_,i)=>i).filter(mask=>mask.toString(2).split("1").length===3);
    expect(pairs).toHaveLength(66);
    expect(row.accepted).toEqual(pairs);
    for(const reverse of [false,true])
      expect(missing(offer,offer.slots![0]!.targets,pairs,reverse)).toEqual([]);
  });

function orderedMismatches(offer: PlayerCastOffer, accepted: number[][]) {
  const offers = mapCastOffers([offer], true);
  const view = { castOffers: [offer] } as PlayerSnapshot;
  const [first, second] = offer.slots!;
  const start = beginCast(offers, offer.source);
  if (start.kind !== "draft") throw Error("expected first slot");
  expect(castTargets(offers, start.draft)).toEqual(first!.targets);
  const pairs = new Set(accepted.map(([i, j]) => i + "/" + j));
  const mismatches: string[] = [];
  for (const [i, a] of first!.targets.entries()) {
    const next = chooseCastTarget(offers, start.draft, a);
    if (next.kind !== "draft") throw Error("expected second slot");
    const choices = new Set(castTargets(offers, next.draft).map(playerTargetKey));
    for (const [j, b] of second!.targets.entries()) {
      const key = i + "/" + j;
      const legal = pairs.has(key);
      const result = chooseCastTarget(offers, next.draft, b);
      const action = { kind: "cast-with-resources" as const, source: offer.source,
        resources: [], target: null, payment: null, slotTargets: [[a], [b]] };
      const submitted = result.kind === "submit" && result.action.kind === action.kind &&
        JSON.stringify(result.action.slotTargets) === JSON.stringify(action.slotTargets);
      if (legal !== choices.has(playerTargetKey(b)) || legal !== submitted ||
          (!legal && result.kind !== "ignored") || legal !== !!paymentOffer(view, action)) {
        mismatches.push(key);
      }
    }
  }
  return mismatches;
}

function checkOrders(offer: PlayerCastOffer, accepted: number[][], resource?: string, x?: number) {
  const offers = mapCastOffers([offer], true);
  const view = { castOffers: [offer] } as PlayerSnapshot;
  const paid = resource ? offer.costOptions?.find(row => row.candidates?.includes(resource)) : undefined;
  const slots = paid?.slots ?? offer.xChoices?.find(choice => choice.x === x)?.slots ?? offer.slots!;
  let start = beginCast(offers,offer.source);
  if (x !== undefined) {
    if (start.kind !== "draft") throw Error("missing X");
    start = chooseCastX(offers, start.draft, x);
  }
  if (resource) {
    if (!paid || !paid.resources?.length || start.kind !== "draft") throw Error("missing resource quote");
    const cost = chooseCastCostOption(offers,start.draft,paid.id);
    if (cost.kind !== "draft") throw Error("missing cost");
    expect(confirmCastResources(offers,cost.draft).kind).toBe("ignored");
    expect(chooseCastResource(offers,cost.draft,offer.source).kind).toBe("ignored");
    const pick = chooseCastResource(offers,cost.draft,resource);
    if (pick.kind !== "draft") throw Error("missing card");
    const undo = chooseCastResource(offers,pick.draft,resource);
    if (undo.kind !== "draft") throw Error("missing undo");
    expect(confirmCastResources(offers,undo.draft).kind).toBe("ignored");
    start = confirmCastResources(offers,pick.draft);
  }
  const prefixes = new Set(accepted.flatMap(row => row.map((_,i) => row.slice(0,i+1).join("/"))));
  const check = (step: CastStep, prefix: number[]) => {
    if (step.kind !== "draft") throw Error("missing prefix " + prefix.join("/"));
    const choices = new Set(castTargets(offers, step.draft).map(playerTargetKey));
    const targets = slots[prefix.length]!.targets;
    if (chooseCastTarget(offers,step.draft,{kind:"object",handle:"missing-object"}).kind !== "ignored")
      throw Error("stale or absent target accepted");
    for (const [i,t] of targets.entries()) {
      const next = [...prefix,i];
      const key = next.join("/");
      const valid = prefixes.has(key);
      const result = chooseCastTarget(offers, step.draft, t);
      if (valid !== choices.has(playerTargetKey(t)) || valid === (result.kind === "ignored"))
        throw Error("wrong continuation " + key);
      const slotTargets = next.map((j,k) => [slots[k]!.targets[j]!]);
      const action = { kind: "cast-with-resources" as const, source: offer.source,
        ...(x === undefined ? {} : {chosenX:String(x)}),
        ...(paid?.additional ? {additional:paid.additional} : {}),
        resources: paid?.resources?.map(r => ({...r,source:resource!})) ?? [],
        target: null, payment: null, slotTargets };
      if (!!paymentOffer(view, action) !== (valid && next.length === slots.length))
        throw Error("wrong payment " + key);
      if (!valid) continue;
      if (next.length < slots.length) check(result,next);
      else if (result.kind !== "submit" || result.action.kind !== action.kind ||
        result.action.chosenX !== action.chosenX ||
        JSON.stringify(result.action.slotTargets) !== JSON.stringify(slotTargets) ||
        JSON.stringify(result.action.resources) !== JSON.stringify(action.resources) ||
        !paymentOffer(view,result.action) || (resource && paymentOffer(view,{...result.action,resources:[]})))
        throw Error("wrong order " + key);
    }
  };
  check(start, []);
}

const resourceProof = process.env.SPELLWAKE_ORDERED_RESOURCE_OUTPUT;
function checkTargetPrices(offer: PlayerCastOffer, width: number, surcharge: boolean,
  required: PlayerTarget, rows: PlayerTarget[][]) {
  const offers = mapCastOffers([offer],true);
  const view = {castOffers:[offer]} as PlayerSnapshot;
  expect(offer.costOptions).toHaveLength(2);
  expect(rows).toHaveLength([0,4,17,30][width]!);
  const start = beginCast(offers,offer.source);
  if (start.kind !== "draft" || start.draft.stage !== "target") throw Error("price must follow targets");
  expect(start.draft.costOptionId).toBeUndefined();
  for (const picks of rows) {
    const eligible = picks.some(t => playerTargetKey(t) === playerTargetKey(required));
    const price = offer.costOptions![Number(eligible)]!;
    let step: CastStep = start;
    for (const t of picks) {
      if (step.kind !== "draft") throw Error("premature submission");
      step = chooseCastTarget(offers,step.draft,t);
    }
    if (step.kind === "draft") step = finishCastGroup(offers[0]!,step.draft);
    if (step.kind !== "submit" || step.action.kind !== "cast-with-resources")
      throw Error("lost completion " + JSON.stringify(picks));
    expect(step.draft.costOptionId).toBe(price.id);
    const actual = width === 1 ? [step.action.target] :
      width === 2 ? step.action.permanentTargets : step.action.slotTargets?.flat();
    expect(actual).toEqual(picks);
    const payment = paymentOffer(view,step.action);
    expect(payment?.payment?.spend.map(lot => Number(lot.amount))).toEqual([eligible ? surcharge ? 5 : 1 : 2]);
    expect(payment?.taps ?? []).toEqual(price.taps ?? []);
  }
}
const priceProof = process.env.SPELLWAKE_TARGET_PRICE_OUTPUT;
if (priceProof)
  test("mandatory target modifiers preserve every scalar, optional and ordered native selection", () => {
    const fixtures = JSON.parse(readFileSync(priceProof,"utf8"));
    expect(fixtures).toHaveLength(6);
    for (const row of fixtures)
      checkTargetPrices(playerCastOfferSchema.parse(row.offer),row.width,row.surcharge,row.required,row.picks);
  });
test("the price matcher cannot reuse a full-price quote on a discounted recipient", () => {
  const targets = domain.slice(0,4);
  const required = targets[3]!;
  const price = (discount: boolean) => ({
    id: discount ? "less" : "normal", label:"Pay",
    cost:discount ? "{R}" : "{1}{R}",
    payment:{spend:[{color:"red",amount:discount ? "1" : "2"}]},
  });
  for (const width of [1,2,3]) {
    const all = width === 3 ? domain.slice(0,6) : targets;
    const rows = all.flatMap(a => [
      ...(width !== 3 ? [[a]] : []),
      ...(width !== 1 ? all.filter(b => a !== b).map(b => [a,b]) : []),
    ]);
    if (width === 2) rows.push([]);
    const costOptions = [false,true].map(less => {
      const legal = rows.filter(picks => picks.includes(required) === less);
      if (width === 1) return {...price(less),targets:legal.flat()};
      const slots = [0,1].map(group => ({
        group: width === 2 ? 0 : group, ask:"Pick",
        targets: all.filter(t => legal.some(picks => picks.includes(t))),
        ...(group ? {} : width === 2
          ? {minimum:Number(less),...(less ? {requireEachOf:[[required]]} : {})}
          : {tuples:legal}),
      }));
      return {...price(less), slots, useSlotTargets:width===3};
    });
    const offer = playerCastOfferSchema.parse({source:"spell",costOptions});
    checkTargetPrices(offer,width,false,required,rows);
  }
});

test("undo reopens both target prices while overlapping payment options remain explicit", () => {
  const a = domain[0]!, b = domain[1]!, c = domain[2]!;
  const offer = (overlap: boolean) => mapCastOffers([playerCastOfferSchema.parse({
    source:"spell",
    costOptions: [false,true].map(reduced => ({
      id: reduced ? "discount" : "full", label: "Pay", cost: reduced ? "{U}" : "{4}{U}",
      useSlotTargets: true,
      slots: [0,1].map(group => ({
        group, targets: [a,b,c], ask:"Pick", ...(group ? {} : { tuples: [[reduced && !overlap ? b : a,c]] }),
      })),
    })),
  })],true);
  expect(beginCast(offer(true),"spell")).toMatchObject({kind:"draft",draft:{stage:"cost-option"}});
  const offers = offer(false);
  const start = beginCast(offers,"spell");
  if (start.kind !== "draft") throw Error("missing group");
  const first = chooseCastTarget(offers,start.draft,a);
  if (first.kind !== "draft") throw Error("missing first target");
  expect(castTargets(offers,first.draft)).toEqual([c]);
  const back = backCast(first.draft);
  if (back.kind !== "draft") throw Error("missing undo");
  expect(castTargets(offers,back.draft)).toEqual([a,b]);
  expect(castTargets(offer(true),back.draft)).toEqual([]);
  const alternative = chooseCastTarget(offers,back.draft,b);
  if (alternative.kind !== "draft") throw Error("missing alternative");
  expect(chooseCastTarget(offers,alternative.draft,c)).toMatchObject({
    kind:"submit", draft:{costOptionId:"discount"},
  });
});

test("a recipient discount can exceed the printed X ceiling without lending its price to another target", () => {
  const [blue,other] = domain;
  const price = (x:number,paid:number,targets:PlayerTarget[]) => ({x,targets,
    cost:paid===1 ? "{R}" : "{" + (paid-1) + "}{R}",
    payment:{spend:[{color:"red",amount:String(paid)}]}});
  const offer = playerCastOfferSchema.parse({source:"spell",
    xChoices:[price(0,1,[blue!,other!]),price(1,2,[other!]),price(2,3,[other!]),
      price(3,2,[blue!]),price(4,3,[blue!])],
    costOptions:[1,2].map(x => ({...price(x,1,[blue!]),id:"discount-" + x,label:"Reduced cost"})),
  });
  checkXRecipientPrices(offer,blue!,other!);
});
const xPriceProof = process.env.SPELLWAKE_TARGET_X_PRICE_OUTPUT;
if (xPriceProof)
  test("native X-dependent recipient prices survive selection and exact payment", () => {
    const row = JSON.parse(readFileSync(xPriceProof,"utf8"));
    checkXRecipientPrices(playerCastOfferSchema.parse(row.offer),row.blue,row.other);
  });
function checkXRecipientPrices(offer:PlayerCastOffer,blue:PlayerTarget,other:PlayerTarget) {
  const view = {castOffers:[offer]} as PlayerSnapshot;
  const offers = mapCastOffers([offer],true);
  for (const [index,target] of [blue,other].entries()) {
    for (let x = 0; x <= 5; x++) {
      const start = beginCast(offers,offer.source);
      if (start.kind !== "draft") throw Error("missing X");
      let step = chooseCastX(offers,start.draft,x);
      if (step.kind === "draft") expect(step.draft.stage).toBe("target");
      if (step.kind === "draft") step = chooseCastTarget(offers,step.draft,target);
      const action = {kind:"cast-with-resources" as const, source:offer.source,target,chosenX:String(x),
        resources:[],payment:null};
      const expected = 1 + Math.max(0,x - (index ? 0 : 2));
      expect(step.kind === "submit").toBe(expected <= 3);
      if (step.kind === "submit")
        expect(step.action).toMatchObject({kind:"cast-with-resources",chosenX:String(x),target});
      expect(paymentOffer(view,action)?.payment?.spend[0]?.amount)
        .toBe(expected <= 3 ? String(expected) : undefined);
    }
  }
}

const wideProof = process.env.SPELLWAKE_ORDERED_WIDE_OUTPUT;
if (wideProof)
  test("native third-target continuations cross word boundaries without aliasing", () => {
    const row = JSON.parse(readFileSync(wideProof,"utf8"));
    const offer = playerCastOfferSchema.parse(row.offer);
    for (const [x,count] of [6,546].entries()) {
      expect(row.accepted[x]).toHaveLength(count);
      checkOrders(offer,row.accepted[x],undefined,x);
    }
    const wide = offer.xChoices![1]!.slots!;
    expect(wide[2]!.targets).toHaveLength(33);
    expect(wide[0]!.thirdTargetMasks).toHaveLength(33 * 33 * 2);
    const [, , last] = row.accepted[1].find((order: number[]) => order[2] === 32);
    expect(last).toBe(32);
    const invalid = structuredClone(offer);
    const bits = invalid.xChoices![1]!.slots![0]!.thirdTargetMasks!;
    bits[1] = bits[1]! | 2;
    expect(playerCastOfferSchema.safeParse(invalid).success).toBe(false);
  });

const powerProof = process.env.SPELLWAKE_ORDERED_POWER_OUTPUT;
if (powerProof)
  test("each native X power limit preserves its own ordered continuations and payment", () => {
    const row = JSON.parse(readFileSync(powerProof,"utf8"));
    const offer = playerCastOfferSchema.parse(row.offer);
    for (const [x,count] of [210,840,1260].entries()) {
      expect(row.accepted[x]).toHaveLength(count);
      checkOrders(offer,row.accepted[x],undefined,x);
    }
  });

test("a third choice can depend on both earlier picks and the value of X", () => {
  const all = Array.from({length:12}, (_,i) => ({kind:"object" as const, handle:"bear-" + i}));
  const expected: number[][][] = [];
  const xChoices = [0,1,2].map(x => {
    const targets = all.slice(0, x ? 12 : 7);
    const secondTargetMasks = targets.map(() => [0]);
    const thirdTargetMasks = Array<number>(targets.length ** 2).fill(0);
    const legal: number[][] = [];
    for (const i of targets.keys()) for (const j of targets.keys()) for (const k of targets.keys()) {
      if (i === j || j === k || i === k || [i,j,k].filter(n => n >= 7).length > x) continue;
      secondTargetMasks[i]![0] = secondTargetMasks[i]![0]! | 1 << j;
      const pos = i * targets.length + j;
      thirdTargetMasks[pos] = thirdTargetMasks[pos]! | 1 << k;
      legal.push([i,j,k]);
    }
    expected.push(legal);
    return {x,useSlotTargets:true,slots:[
      {ask:"First",group:0,targets,secondTargetMasks,thirdTargetMasks},
      {ask:"Second",group:1,targets},
      {ask:"Third",group:2,targets},
    ]};
  });
  const offer = playerCastOfferSchema.parse({source:"spell",xChoices});
  expect(expected.map(rows => rows.length)).toEqual([210,840,1260]);
  for (const [x,rows] of expected.entries()) checkOrders(offer,rows,undefined,x);
  const broken = structuredClone(offer);
  const words = broken.xChoices![2]!.slots![0]!.thirdTargetMasks!;
  words[11 * 12 + 10] = words[11 * 12 + 10]! & ~(1 << 6);
  expect(() => checkOrders(playerCastOfferSchema.parse(broken),expected[2]!,undefined,2))
    .toThrow("wrong continuation 11/10/6");
  const offers = mapCastOffers([offer],true);
  const start = beginCast(offers,offer.source);
  if (start.kind !== "draft") throw Error("missing X");
  const pick = (step:CastStep,i:number) => {
    if (step.kind !== "draft") throw Error("expected next slot");
    return chooseCastTarget(offers, step.draft,all[i]!);
  };
  const pair = pick(pick(chooseCastX(offers,start.draft,2),11),10);
  if (pair.kind !== "draft") throw Error("missing third slot");
  expect(pick(pair,9).kind).toBe("ignored");
  const changed = pick(backCast(pair.draft),6);
  const done = pick(changed,9);
  if (done.kind !== "submit" || done.action.kind !== "cast-with-resources") throw Error("submit");
  const view = {castOffers:[offer]} as PlayerSnapshot;
  expect(paymentOffer(view,done.action)).toBeDefined();
  expect(paymentOffer(view,{...done.action,chosenX:"1"})).toBeUndefined();
});

const chainProof = process.env.SPELLWAKE_ORDERED_CHAIN_OUTPUT;
if (chainProof)
  test("every legal chain survives pruning, including repeats across nonadjacent slots", () => {
    const row = JSON.parse(readFileSync(chainProof, "utf8"));
    expect(row.accepted).toHaveLength(1056);
    checkOrders(playerCastOfferSchema.parse(row.offer), row.accepted);
  });

test("successive ordered links use the previous pick, not the first, including after undo", () => {
  const targets = Array.from({length:36}, (_,i) => ({kind:"object" as const,handle:"bear-" + i}));
  const middle = targets.slice(2);
  const last = targets.slice(0,3);
  const next = (i:number,j:number) => i !== j + 2;
  const finish = (j:number,k:number) => (j % 3) === k;
  const accepted = targets.flatMap((_,i) => middle.flatMap((_,j) => last.flatMap((_,k) =>
    next(i,j) && finish(j,k) ? [[i,j,k]] : [])));
  expect(accepted).toHaveLength(1190);
  const slots = [
    {ask:"First",group:0,targets,secondTargetMasks:targets.map((_,i) =>
      middle.reduce((words,_,j) => {
        if (next(i,j)) words[j >>> 5] = (words[j >>> 5]! | 1 << (j & 31)) >>> 0;
        return words;
      },[0,0]))},
    {ask:"Second",group:1,targets:middle,secondTargetMasks:middle.map((_,j)=>[1 << (j % 3)])},
    {ask:"Third",group:2,targets:last},
  ];
  const offer = playerCastOfferSchema.parse({source:"spell",useSlotTargets:true,slots});
  checkOrders(offer,accepted);
  const bad = structuredClone(offer);
  bad.slots![1]!.secondTargetMasks![33] = [2];
  expect(() => checkOrders(bad,accepted)).toThrow("wrong continuation 0/33/0");
  const offers = mapCastOffers([offer],true);
  const pick = (s:CastStep,i:number) => {
    if (s.kind !== "draft") throw Error("draft");
    return chooseCastTarget(offers,s.draft,targets[i]!);
  };
  const second = pick(beginCast(offers,offer.source),0);
  const third = pick(second,35);
  if (third.kind !== "draft") throw Error("third");
  expect(castTargets(offers,third.draft)).toEqual([targets[0]!]);
  const changed = pick(backCast(third.draft),34);
  expect(pick(changed,0).kind).toBe("ignored");
  expect(pick(changed,2).kind).toBe("submit");
});

if (resourceProof)
  test("a paid native triple retains the last legal discard and reserves the sole opponent", () => {
    const row = JSON.parse(readFileSync(resourceProof, "utf8"));
    expect(row.accepted).toHaveLength(1056);
    checkOrders(playerCastOfferSchema.parse(row.offer), row.accepted, row.resource);
  });

test("wide distinct clauses reserve all later positions and retain every mandatory set", () => {
  for (const width of [9, 65]) {
    const units = Array.from({ length: width }, (_, i) => ({ kind: "object" as const, handle: "wide-" + i }));
    const forced = units.map(t => [t]);
    for (const order of [units, [...units].reverse()]) {
      const first = [...order, { kind: "object" as const, handle: "irrelevant" }];
      const slots = order.map((t, group) => group
        ? { group, ask: "Choose", targets: [t] }
        : { group, ask: "Choose", targets: first, requireEachOf: forced, distinctSlots: true });
      const offer = playerCastOfferSchema.parse({ source: "spell", useSlotTargets: true, slots });
      checkOrders(offer, [Array<number>(width).fill(0)]);
    }
  }
});

test("heterogeneous slots reserve a tight pair and retain an otherwise late required object", () => {
  const targets = Array.from({length:36}, (_,i) => ({kind:"object" as const,handle:"bear-" + i}));
  for (const domains of [
    [targets,targets.slice(0,2),targets.slice(0,2)],
    [targets,targets,targets.slice(0,1)],
    [targets,targets.slice(1),targets.slice(0,1)],
  ]) {
    for (const required of [[],[[targets[0]!,targets[35]!],[targets[1]!,targets[34]!]]]) {
      const slots = domains.map((choices,group) => ({ask:"Choose",group,targets:choices,
        ...(group ? {} : {distinctSlots:true, ...(required.length ? {requireEachOf:required} : {})})}));
      const accepted = domains[0]!.flatMap((x,a) => domains[1]!.flatMap((y,b) =>
        domains[2]!.flatMap((z,c) => x !== y && x !== z && y !== z &&
          required.every(row => row.some(t => [x,y,z].includes(t))) ? [[a,b,c]] : [])));
      checkOrders(playerCastOfferSchema.parse({source:"spell",useSlotTargets:true,slots}),accepted);
      checkOrders(playerCastOfferSchema.parse({source:"spell",costOptions:[{
        id:"paid",label:"Kicker",additional:[{index:0,times:"1"}],
        resources:[{kind:"extra-cost",source:"hand-1"}],candidates:["hand-1","hand-2"],
        useSlotTargets:true,slots,
      }]}),accepted,"hand-2");
    }
  }
});

const tripleProof = process.env.SPELLWAKE_ORDERED_TRIPLE_OUTPUT;
if (tripleProof)
  test("three dependent slots and a mandatory target retain every native continuation", () => {
    const row = JSON.parse(readFileSync(tripleProof, "utf8"));
    expect(row.accepted).toHaveLength(330);
    checkOrders(playerCastOfferSchema.parse(row.offer), row.accepted);
  });

test("ordered triples expose every continuation, including the last required target", () => {
  const targets = Array.from({length:12}, (_,i) => ({kind:"object" as const,handle:"bear-" + i}));
  for (const required of [false,true]) {
    const slots = [0,1,2].map(group => ({ask:"Choose",group,targets,
      ...(group ? {} : {distinctSlots:true, ...(required ? {requireEachOf:[[targets[11]]]} : {})})}));
    const accepted = targets.flatMap((_,a) => targets.flatMap((_,b) => targets.flatMap((_,c) =>
      a !== b && a !== c && b !== c && (!required || [a,b,c].includes(11)) ? [[a,b,c]] : [])));
    expect(accepted).toHaveLength(required ? 330 : 1320);
    checkOrders(playerCastOfferSchema.parse({source:"spell",useSlotTargets:true,slots}),accepted);
  }
});

test("four to eight distinct slots agree with brute force on overlapping domains and obligations", () => {
  const target = (id:number) => ({kind:"object" as const,handle:"target-" + id});
  for (const domains of [
    [[0,1,2,3,4,5],[1,2,3],[1,2],[2,3]],
    [[0,1,2,3,4],[1,2,3],[2,3,5],[1,3],[0,4,5]],
    [[0,1,2,3,4,5,6,7,8],[0,1],[1,2],[2,3],[3,4],[4,5],[5,6],[0,6]],
  ]) for (const required of [[],[[0,3],[1,2]],[[1,3],[2,4],[0,7]]]) {
    const accepted: number[][] = [];
    const enumerate = (ids:number[], path:number[]) => {
      const next = domains[ids.length];
      if (!next) {
        if (required.every(row => row.some(id => ids.includes(id)))) accepted.push(path);
        return;
      }
      next.forEach((id,i) => {
        if (!ids.includes(id)) enumerate([...ids,id],[...path,i]);
      });
    };
    enumerate([],[]);
    expect(accepted.length).toBeGreaterThan(0);
    const slots = domains.map((ids,group) => ({ask:"Choose",group,targets:ids.map(target),
      ...(group ? {} : {distinctSlots:true, ...(required.length
        ? {requireEachOf:required.map(row => row.filter(id => domains.some(d => d.includes(id))).map(target))} : {})})}));
    checkOrders(playerCastOfferSchema.parse({source:"spell",useSlotTargets:true,slots}),accepted);
  }
});

const orderedProof = process.env.SPELLWAKE_ORDERED_COVERAGE_OUTPUT;
if (orderedProof)
  test("the native controller relation survives every ordered pair through payment", () => {
    const row = JSON.parse(readFileSync(orderedProof, "utf8"));
    expect(row.accepted).toHaveLength(1062);
    expect(orderedMismatches(playerCastOfferSchema.parse(row.offer), row.accepted)).toEqual([]);
  });

test("large ordered pairs survive undo, a change of price and a missing-bit control", () => {
  const targets = Array.from({ length: 36 }, (_, i) => ({ kind: "object" as const, handle: "bear-" + i }));
  const accepted = targets.flatMap((_, i) => targets.flatMap((_, j) => i === j ? [] : [[i, j]]));
  const masks = targets.map((_, i) => [0xffffffff, 15]
    .map((word, k) => k === i >>> 5 ? (word ^ (1 << (i & 31))) >>> 0 : word));
  const route = { useSlotTargets: true, slots: [
    { ask: "First", group: 0, targets, secondTargetMasks: masks },
    { ask: "Second", group: 1, targets },
  ] };
  const offer = playerCastOfferSchema.parse({ source: "spell", ...route });
  expect(orderedMismatches(offer, accepted)).toEqual([]);
  const broken = structuredClone(offer);
  broken.slots![0]!.secondTargetMasks![35]![1] = 3; // suppress only 35 -> 34
  expect(orderedMismatches(broken, accepted)).toEqual(["35/34"]);

  for (const paid of [
    { xChoices: [{ x: 3, ...route }] },
    { costOptions: [{ id: "paid", label: "Paid", ...route }] },
  ]) {
    const price = playerCastOfferSchema.parse({ source: "spell", ...paid });
    const view = { castOffers: [price] } as PlayerSnapshot;
    const offers = mapCastOffers([price], true);
    const start = beginCast(offers, price.source);
    if (start.kind !== "draft") throw Error("expected price");
    const first = price.xChoices ? chooseCastX(offers, start.draft, 3)
      : chooseCastCostOption(offers, start.draft, "paid");
    const pick = (s: CastStep, i: number) => {
      if (s.kind !== "draft") throw Error("expected target");
      return chooseCastTarget(offers, s.draft, targets[i]!);
    };
    const next = pick(first, 34);
    if (next.kind !== "draft") throw Error("expected second slot");
    const changed = pick(backCast(next.draft), 35);
    expect(pick(changed, 35).kind).toBe("ignored");
    const done = pick(changed, 34);
    if (done.kind !== "submit" || done.action.kind !== "cast-with-resources") throw Error("expected cast");
    expect(done.action.slotTargets).toEqual([[targets[35]!], [targets[34]!]]);
    expect(paymentOffer(view, done.action)).toBeDefined();
    for (const slotTargets of [[[targets[35]!]], [[targets[35]!], [targets[35]!]]])
      expect(paymentOffer(view, { ...done.action, slotTargets })).toBeUndefined();
  }
});

test("an optional price at X zero keeps the normal and paid continuations separate", () => {
  const targets = [0,1,2].map(i => ({kind:"object" as const,handle:"bear-" + i}));
  const route = (masks:number[]) => ({useSlotTargets:true, slots:[
    {ask:"First",group:0,targets,secondTargetMasks:masks.map(n => [n])},
    {ask:"Second",group:1,targets},
  ]});
  const offer = playerCastOfferSchema.parse({source:"spell",
    xChoices:[{x:0,cost:"{1}{R}",...route([6,5,3])},{x:1,cost:"{2}{R}",...route([2,4,1])}],
    costOptions:[{id:"k",label:"Kicker",x:0,cost:"{1}{R}{R}",
      additional:[{index:0,times:"1"}],...route([4,1,2])}],
  });
  const view = {castOffers:[offer]} as PlayerSnapshot;
  const offers = mapCastOffers([offer],true);
  for (const [x,id] of [[0,"normal-x"],[0,"k"],[1,null]] as const) {
    const start = beginCast(offers,offer.source);
    if (start.kind !== "draft") throw Error("X");
    let step = chooseCastX(offers,start.draft,x);
    if (step.kind !== "draft") throw Error("missing price");
    if (id) step = chooseCastCostOption(offers,step.draft,id);
    if (step.kind !== "draft") throw Error("missing first target");
    for (const [i,a] of targets.entries()) {
      const next = chooseCastTarget(offers,step.draft,a);
      if (next.kind !== "draft") throw Error("missing second target");
      for (const [j,b] of targets.entries()) {
        const legal = x ? j === (i+1)%3 : id === "k" ? j === (i+2)%3 : i !== j;
        const done = chooseCastTarget(offers,next.draft,b);
        expect(done.kind).toBe(legal ? "submit" : "ignored");
        if (done.kind !== "submit" || done.action.kind !== "cast-with-resources") continue;
        expect(done.action.chosenX).toBe(String(x));
        expect(done.action.additional?.length ?? 0).toBe(id === "k" ? 1 : 0);
        expect(paymentOffer(view,done.action)?.cost).toBe(x ? "{2}{R}" : id === "k" ? "{1}{R}{R}" : "{1}{R}");
        if (id === "k") expect(paymentOffer(view,{...done.action,chosenX:"1"})).toBeUndefined();
      }
    }
  }
});

const variableProof = process.env.SPELLWAKE_VARIABLE_COVERAGE_OUTPUT;
if (variableProof)
  test("the variable target service offer covers every native completion", () => {
    const row = JSON.parse(readFileSync(variableProof, "utf8"));
    const offer = playerCastOfferSchema.parse(row.offer);
    expect(row.accepted).toEqual(upToThree);
    expect(missing(offer, offer.slots![0]!.targets, row.accepted)).toEqual([]);
  });

const twelveMasks = Array.from({ length: 4096 }, (_, i) => i);
const lifeProof = process.env.SPELLWAKE_TARGET_LIFE_OUTPUT;
if (lifeProof)
  test("per-target life retains all 2,510 affordable subsets and refuses the next target", () => {
    const offer = playerCastOfferSchema.parse(JSON.parse(readFileSync(lifeProof, "utf8")));
    const targets = offer.slots![0]!.targets;
    expect(targets).toHaveLength(12);
    const affordable = twelveMasks.filter(mask => picks(mask,targets).length * 3 <= 20);
    expect(affordable).toHaveLength(2510);
    expect(missing(offer,targets,affordable,true)).toEqual([]);
    const view = {castOffers:[offer]} as PlayerSnapshot;
    for (const mask of twelveMasks) {
      const permanentTargets = picks(mask,targets);
      const paid = paymentOffer(view,{kind:"cast-with-resources",source:offer.source,resources:[],
        payment:null,target:null,permanentTargets});
      if (!!paid !== (permanentTargets.length * 3 <= 20)) throw Error("wrong life quote "+mask);
    }
  });
const nine = twelveMasks.filter(mask => picks(mask).length === 9);
const upToNine = twelveMasks.filter(mask => picks(mask).length <= 9);
const allEight = Array.from({ length: 256 }, (_, i) => i);

test("one independent range supports late picks, undo and strict payment matching", () => {
  const slot = { group: 0, minimum: 9, maximum: 9, ask: "Pick a creature", targets: domain };
  const offer = playerCastOfferSchema.parse({ source: "spell", slots: [slot] });
  expect(nine).toHaveLength(220);
  expect(upToNine).toHaveLength(4017);
  expect(missing(offer, domain, nine, true)).toEqual([]);
  const optional = playerCastOfferSchema.parse({ source: "spell", slots: [{ ...slot, minimum: 0 }] });
  expect(missing(optional, domain, [0, 1, 0xaaa, 0xff8, 0xfff])).toEqual([0xfff]);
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
  if (last.kind !== "submit" || last.action.kind !== "cast-with-resources") throw Error("expected cast");
  const selected = [12, 11, 10, 9, 8, 7, 6, 4, 5].map(i => domain[i - 1]!);
  expect(last.action.permanentTargets).toEqual(selected);
  for (const invalid of [selected.slice(1), [...selected, domain[0]!], [...selected.slice(1), domain[4]!]]) {
    expect(paymentOffer({ castOffers: [offer] } as PlayerSnapshot,
      { ...last.action, permanentTargets: invalid })).toBeUndefined();
  }
});

for (const [file, x, masks, optional] of [
  [process.env.SPELLWAKE_PAID_X_COVERAGE_OUTPUT, 6, expected, false],
  [process.env.SPELLWAKE_UP_TO_X_COVERAGE_OUTPUT, 3, upToThree, true],
  [process.env.SPELLWAKE_EXCESS_X_COVERAGE_OUTPUT, 9, allEight, true],
  [process.env.SPELLWAKE_NINE_X_COVERAGE_OUTPUT, 9, nine, false],
  [process.env.SPELLWAKE_UP_TO_NINE_X_COVERAGE_OUTPUT, 9, upToNine, true],
] as const) {
  if (file)
    test(`the native ${optional ? "up to " : ""}X domain covers ${masks.length} paid groups at X = ${x}`, () => {
      const row = JSON.parse(readFileSync(file, "utf8"));
      const offer = playerCastOfferSchema.parse(row.offer);
      const objects = offer.xChoices!.find(price => price.x === x)!.slots![0]!.targets;
      expect(row.accepted).toEqual(masks);
      for (const reverse of [false, true])
        expect(missing(offer, objects, masks, reverse, x)).toEqual([]);
      // A smaller quote on the same spell must use its own bound.
      expect(missing(offer, objects, [1, 3], false, 1)).toEqual([3]);
      expect(missing(offer, objects, [0, 1], false, 0)).toEqual([1]);
    }, 30000);
}

import { readFileSync } from "node:fs";
import { playerActionSchema, playerCommandSchema, playerSnapshotSchema } from "@spellwake/application-contracts";
import { expect, test } from "bun:test";
import { combatObjectSelection, matchesOfferedAction, objectCost, objectSelection, objectPaymentOffers, paymentActionOffer } from "./object-cost";
import { paidManaOffer } from "./mana-bundle";

test("mana and a selected permanent commit together after editing or undoing either choice", () => {
  const lot = { color: "green", amount: "1", restriction: "not-nonartifact-spell" } as const;
  const action = { kind: "activate-mana-with-cost-objects" as const, source: "converter",
    ability: "mana", objects: ["first"], payment: { spend: [{ color: "red" as const, amount: "1" }] } };
  const offer = {
    action, objectCandidates: ["first", "late"],
    manaInputs: [
      { color: "red" as const, minimum: "0", maximum: "1", unrestricted: "1", restricted: [] },
      { color: "green" as const, minimum: "0", maximum: "1", unrestricted: "0", restricted: [lot] },
    ],
  };
  expect(paidManaOffer(offer, ["2"])).toBeUndefined();
  expect(paidManaOffer(offer, [""])).toBeUndefined();
  for (const edit of ["1", "0", "1"]) {
    const picker = objectCost(paidManaOffer(offer, [edit]))!;
    expect(picker.complete([])).toBeNull();
    expect(picker.complete(["late", "late"])).toBeNull();
    expect(picker.toggle(["first"], "first")).toEqual([]);
    const selected = picker.complete(["late"])!;
    expect(playerActionSchema.safeParse(selected).success).toBe(true);
    expect(selected.payment).toEqual(edit === "0"
      ? { spend: [{ color: "green", amount: "1" }], restrictedMana: [lot] }
      : { ...action.payment, restrictedMana: [] });
    expect(paymentActionOffer([offer], selected)).toBe(offer);
    expect(matchesOfferedAction({ action, objectCandidates: offer.objectCandidates }, selected)).toBe(false);
  }
  const free = { kind: action.kind, ability: action.ability, source: action.source, objects: ["late"] };
  expect(matchesOfferedAction(offer, free)).toBe(false);
  expect(matchesOfferedAction(offer, { ...free, payment: { spend: [{ color: "green", amount: "1" }] } })).toBe(false);
  expect(playerActionSchema.safeParse(free).success).toBe(true);
  expect(playerActionSchema.safeParse({ ...free, objects: [] }).success).toBe(false);
  expect(playerActionSchema.safeParse({ ...free, payment: null }).success).toBe(false);
  expect(action.objects).toEqual(["first"]);
  expect(action.payment.spend[0]?.color).toBe("red");
});

test("ability payments use the complete quoted domain and undo the second sacrifice", () => {
  const candidates = Array.from({ length: 10 }, (_, i) => "permanent-" + i);
  const steps = [{ kind: "sacrifice" as const, count: 2, candidates }];
  const first = objectSelection(steps)!;
  expect(first.ready).toBe(false);
  expect(first.toggle([], "other")).toEqual([]);
  for (const a of candidates) {
    const picks = first.toggle([], a);
    const second = objectSelection(steps, picks)!;
    expect(second.ready).toBe(false);
    expect(objectSelection(steps, [a, a])).toBeNull();
    for (const b of candidates) {
      if (a === b) continue;
      const paid = second.toggle(picks, b);
      const ready = objectSelection(steps, paid)!;
      expect(ready.ready).toBe(true);
      expect(ready.toggle(paid, b)).toEqual([a]);
    }
  }
});

test("a paid reveal retains the offered tap on the second card", () => {
  const offers = ["first", "second"].map(handle => ({
    action: { kind: "turn-face-up" as const, source: "morph", ability: 0,
      payment: { spend: [{ color: "blue" as const, amount: "1" }] }, selectedObjects: [handle] },
    taps: [{ source: "island", ability: "blue" }],
  }));
  const grouped = objectPaymentOffers(offers);
  expect(grouped).toHaveLength(1);
  const action = objectCost(grouped[0])!.complete(["second"])!;
  expect(paymentActionOffer(offers, action)?.taps).toEqual(offers[1]!.taps);
  expect(paymentActionOffer(offers, { ...offers[0]!.action, selectedObjects: ["other"] })).toBeUndefined();
  expect(objectPaymentOffers([offers[0]!, { ...offers[1]!, taps: [] }])).toHaveLength(2);
});

test("one ability stays one choice even with one, two or nine legal objects", () => {
  const action = { kind: "activate-mana-with-cost-objects" as const, source: "altar", ability: "mana" };
  for (const count of [1, 2, 9]) {
    const cards = Array.from({ length: count }, (_, i) => "creature-" + i);
    const rows = cards.map(h => ({ action: { ...action, objects: [h] } }));
    const grouped = objectPaymentOffers(rows);
    expect(grouped).toHaveLength(1);
    expect(grouped[0]?.objectCandidates).toEqual(cards);
    const picker = objectCost(grouped[0])!;
    expect(picker.complete([])).toBeNull();
    expect(picker.complete(["not-offered"])).toBeNull();
    for (const h of cards) {
      const result = picker.complete([h])!;
      expect(rows.filter(row => matchesOfferedAction(row, result))).toHaveLength(1);
    }
  }
  expect(objectPaymentOffers([
    {action: {...action, objects: ["a","b"]}},
    {action: {...action, objects: ["c","d"]}},
  ])).toHaveLength(2);
});

for (const [size, count, expected] of [
  [11, 3, 165],
  [17, 2, 136],
  [129, 1, 129],
] as const) {
  test(`select every ${count} of ${size} cost objects in either order`, () => {
    const candidates = Array.from({ length: size }, (_, i) => "card-" + i);
    const sample = candidates.slice(0, count);
    const cost = objectCost({
      objectCandidates: candidates,
      action:
        count === 2
          ? {
              kind: "turn-face-up",
              source: "source",
              ability: 0,
              payment: null,
              selectedObjects: sample,
            }
          : {
              kind: "activate-mana-with-cost-objects",
              source: "source",
              ability: "ability",
              objects: sample,
            },
    })!;
    expect(cost.complete([])).toBeNull();
    expect(cost.complete([...sample.slice(1), "unavailable"])).toBeNull();
    if (count > 1)
      expect(cost.complete(Array(count).fill("card-0"))).toBeNull();
    let total = 0;
    function walk(group: string[], start: number) {
      if (group.length !== count) {
        for (let i = start; i < size; i++)
          walk([...group, candidates[i]!], i + 1);
        return;
      }
      total++;
      for (const order of [group, [...group].reverse()]) {
        const picks = order.reduce<string[]>((p, h) => cost.toggle(p, h), []);
        const result = cost.complete(picks);
        expect(
          result?.kind === "turn-face-up"
            ? result.selectedObjects
            : result?.objects,
        ).toEqual(order);
        expect(cost.complete(cost.toggle(picks, order[0]!))).toBeNull();
      }
    }
    walk([], 0);
    expect(total).toBe(expected);
  });
}

test("a compound price progresses on the board and undo crosses the cost boundary", () => {
  const hand = Array.from({length: 17}, (_, i) => "hand-" + i);
  const creatures = Array.from({length: 13}, (_, i) => "body-" + i);
  const offer = {
    action: {kind: "turn-face-up" as const, source: "hidden", ability: 0,
      payment: { spend: [{color: "red" as const, amount: "1"}] },
      selectedObjects: [hand[0]!, creatures[0]!]},
    objectCostSteps: [
      {kind: "reveal" as const, count: 1, candidates: hand},
      {kind: "sacrifice" as const, count: 1, candidates: creatures},
    ],
  };
  const cost = objectCost(offer)!;
  expect(cost.summary).toBe("Reveal 1 · Sacrifice 1");
  expect(cost.toggle([], creatures[0]!)).toEqual([]);
  for (const reveal of hand) {
    const first = cost.toggle([], reveal);
    expect(cost.complete(first)).toBeNull();
    const next = objectCost(offer, first)!;
    expect(next.allowed).toEqual(new Set(creatures));
    expect(next.label).toBe("Sacrifice");
    expect(next.toggle(first, reveal)).toEqual(first);
    for (const creature of creatures) {
      const both = next.toggle(first, creature);
      const paid = cost.complete(both);
      expect(paid).toEqual({...offer.action, selectedObjects:[reveal, creature]});
      expect(matchesOfferedAction(offer, paid!)).toBe(true);
      expect(cost.complete([creature, reveal])).toBeNull();
      expect(cost.complete(both.slice(0,-1))).toBeNull();
      expect(objectCost(offer, both.slice(0,-2))!.label).toBe("Reveal");
    }
  }
  expect(offer.action.selectedObjects).toEqual(["hand-0","body-0"]);
  expect(matchesOfferedAction(offer, {...offer.action, payment: null})).toBe(false);
});

test("overlapping later payments reserve their union, even with no singleton", () => {
  const offer = {
    action: { kind: "turn-face-up" as const, source: "hidden", ability: 0,
      payment: null, selectedObjects: ["c", "a", "b"] },
    objectCostSteps: [
      { kind: "sacrifice" as const, count: 1, candidates: ["a","b","c"] },
      { kind: "return" as const, count: 1, candidates: ["a","b"] },
      { kind: "exile" as const, count: 1, candidates: ["a","b"] },
    ],
  };
  const cost = objectCost(offer)!;
  expect(cost.allowed).toEqual(new Set(["c"]));
  expect(cost.toggle([], "a")).toEqual([]);
  expect(cost.complete(["c","b","a"])).not.toBeNull();
  expect(cost.complete(["c","a","b"])).not.toBeNull();
  expect(objectCost(offer, ["c"])?.allowed).toEqual(new Set(["a","b"]));
  // A fourth possible payment frees a through b, even if a greedy match used both.
  offer.objectCostSteps[2]!.candidates.push("d");
  expect(objectCost(offer)?.allowed).toEqual(new Set(["a","b","c"]));
});

test("a later reveal and payment must have a common completion", () => {
  const offer = {
    action: { kind: "turn-face-up" as const, source: "hidden", ability: 0,
      payment: null, selectedObjects: ["d","a","c","b"] },
    objectCostSteps: [
      {kind: "discard" as const, count: 1, candidates: ["c","d"]},
      {kind: "discard" as const, count: 1, candidates: ["a","b"]},
      {kind: "reveal" as const, count: 1, candidates: ["a","c"]},
      {kind: "exile" as const, count: 1, candidates: ["b"]},
    ],
  };
  const price = objectCost(offer)!;
  expect(price.allowed).toEqual(new Set(["d"]));
  expect(price.toggle([], "c")).toEqual([]);
  expect(price.complete(["d","a","c","b"])).toEqual(offer.action);
});

test("a large interchangeable payment cannot mask an impossible later reveal", () => {
  const pool = Array.from({ length: 40 }, (_, index) => "available-" + index);
  const offer = {
    action: {kind: "turn-face-up" as const, source: "hidden", ability: 0,
      payment: null, selectedObjects: ["d", ...pool.slice(0, 20), "a", "c", "b"]},
    objectCostSteps: [
      {kind: "discard" as const, count: 1, candidates: ["c", "d"]},
      {kind: "discard" as const, count: 20, candidates: pool},
      {kind: "discard" as const, count: 1, candidates: ["a", "b"]},
      {kind: "reveal" as const, count: 1, candidates: ["a", "c"]},
      {kind: "exile" as const, count: 1, candidates: ["b"]},
    ],
  };
  for (const order of [["c", "d"], ["d", "c"]]) {
    offer.objectCostSteps[0]!.candidates = order;
    const price = objectCost(offer)!;
    expect(price.allowed).toEqual(new Set(["d"]));
    expect(price.toggle([], "c")).toEqual([]);
    expect(price.complete(offer.action.selectedObjects)).toEqual(offer.action);
    expect(objectCost(offer, ["d"])!.allowed).toEqual(new Set(pool));
  }
});

test("a revealed card can subsequently pay another cost, a moved card cannot", () => {
  const candidates = ["a", "b"];
  const offer = {
    action: {kind: "turn-face-up" as const, source: "hidden", ability: 0,
      payment: null, selectedObjects: ["a","a","b"]},
    objectCostSteps: [
      {kind: "reveal" as const, count: 1, candidates},
      {kind: "discard" as const, count: 1, candidates},
      {kind: "exile" as const, count: 1, candidates},
    ],
  };
  const cost = objectCost(offer)!;
  const first = cost.toggle([], "a");
  const second = cost.toggle(first, "a");
  expect(second).toEqual(["a","a"]);
  expect(objectCost(offer, second)!.allowed).toEqual(new Set(["b"]));
  expect(cost.complete(["a","a","a"])).toBeNull();
  expect(cost.complete(cost.toggle(second,"b"))).toEqual(offer.action);
  expect(cost.toggle(["a","a","b"],"b")).toEqual(second);
});

test("single compact reveal keeps the nine-card offer, cancellation and late picks", () => {
  const objectCandidates = Array.from({length: 9}, (_, i) => "white-" + i);
  const offer = { objectCandidates, action: {
    kind: "turn-face-up" as const, source: "morph", ability: 0, payment: null,
    selectedObjects: ["white-0"],
  }};
  const cost = objectCost(offer)!;
  expect(cost.summary).toBe("Reveal 1");
  expect(cost.allowed.size).toBe(9);
  for (const card of objectCandidates) {
    const chosen = cost.toggle([], card);
    const paid = cost.complete(chosen);
    expect(paid).toEqual({...offer.action, selectedObjects: [card]});
    expect(matchesOfferedAction(offer, paid!)).toBe(true);
    expect(cost.complete(chosen.slice(0,-1))).toBeNull();
  }
  expect(cost.complete(["white-8", "white-8"])).toBeNull();
  expect(offer.action.selectedObjects).toEqual(["white-0"]);
});

test("a repeated handle can be deselected without removing its prior reveal", () => {
  const offer = {
    action: {kind: "turn-face-up" as const, source: "hidden", ability: 0, payment: null,
      selectedObjects: ["a","b","a","b"]},
    objectCostSteps: [
      {kind: "reveal" as const, count: 2, candidates: ["a","b"]},
      {kind: "discard" as const, count: 2, candidates: ["a","b","c"]},
    ],
  };
  const cost = objectCost(offer)!;
  expect(cost.toggle(["b","a","a"], "a")).toEqual(["b","a"]);
  expect(cost.complete(["b","a","a","a"])).toBeNull();
  expect(cost.complete(["b","a","a","c"])).toEqual({
    ...offer.action, selectedObjects: ["b","a","a","c"],
  });
});

test("an earlier sacrifice cannot strand the only later return", () => {
  const offer = {
    action: {kind: "turn-face-up" as const, source: "hidden", ability: 0, payment: null,
      selectedObjects: ["soldier", "elf"]},
    objectCostSteps: [
      {kind: "sacrifice" as const, count: 1, candidates: ["elf", "soldier"]},
      {kind: "return" as const, count: 1, candidates: ["elf"]},
    ],
  };
  const cost = objectCost(offer)!;
  expect(cost.allowed).toEqual(new Set(["soldier"]));
  expect(cost.toggle([], "elf")).toEqual([]);
  expect(cost.complete(["elf","elf"])).toBeNull();
  expect(cost.complete(cost.toggle(["soldier"], "elf"))).toEqual(offer.action);
});

const proof = process.env.SPELLWAKE_OBJECT_COVERAGE_OUTPUT;
if (proof) {
  test("the actual service snapshot reaches exactly the accepted ordered payments", () => {
    const row = JSON.parse(readFileSync(proof, "utf8"));
    const snapshot = playerSnapshotSchema.parse(row.snapshot);
    const accepted = playerActionSchema.array().parse(row.accepted);
    const rejected = playerActionSchema.array().parse(row.rejected);
    expect(accepted).toHaveLength(4);
    expect(rejected).toHaveLength(7);
    const offer = snapshot.actionOffers!.find(o => o.objectCostSteps?.length === 2)!;
    expect(offer.objectCostSteps!.map(s => [s.kind, s.count])).toEqual([
      ["reveal", 1], ["sacrifice", 1],
    ]);
    const reachable = (entry: typeof offer) => {
      const actions = [];
      const first = objectCost(entry)!;
      for (const hand of first.allowed) {
        const reveal = first.toggle([], hand);
        expect(first.complete(reveal)).toBeNull();
        const next = objectCost(entry, reveal)!;
        for (const body of next.allowed) {
          const picks = next.toggle(reveal, body);
          const action = next.complete(picks)!;
          expect(matchesOfferedAction(entry, action)).toBe(true);
          const command = playerCommandSchema.parse({
            basis: snapshot.basis, requestId: crypto.randomUUID(), action,
          });
          actions.push(command.action);
        }
      }
      return actions;
    };
    const built = reachable(offer);
    expect(built).toHaveLength(accepted.length);
    for (const legal of accepted) expect(built).toContainEqual(legal);
    for (const illegal of rejected) {
      expect(built).not.toContainEqual(illegal);
      if (illegal.kind !== "turn-face-up") throw Error("unexpected test action");
      expect(objectCost(offer)!.complete(illegal.selectedObjects ?? [])).toBeNull();
    }
    // Remove the non-example sacrifice. The sample still works but half the
    // legal payments must disappear, even with both reveals still available.
    const cut = structuredClone(offer);
    if (cut.action.kind !== "turn-face-up") throw Error("unexpected test offer");
    cut.objectCostSteps![1]!.candidates = [cut.action.selectedObjects![1]!];
    const reduced = reachable(cut);
    expect(reduced).toContainEqual(cut.action);
    expect(reduced).toHaveLength(2);
  });
}

test("combat costs reserve scarce permanents, distinguish taps and keep earlier picks reversible", () => {
  const tap = {kind: "tap" as const, count: 1, candidates: ["only", "other"]};
  const sac = {kind: "sacrifice" as const, count: 1, candidates: ["only"]};
  const costs = [tap, { ...tap, candidates: ["only"] }, sac];
  expect([...combatObjectSelection(costs, [])!.allowed]).toEqual(["other"]);
  const first = combatObjectSelection(costs, [])!.toggle("other");
  expect(first).toEqual(["other"]);
  expect(combatObjectSelection(costs, first)!.toggle("other")).toEqual(first);
  const second = combatObjectSelection(costs, first)!.toggle("only");
  const finish = combatObjectSelection(costs, second)!;
  expect(finish.label).toBe("Sacrifice");
  const paid = finish.toggle("only");
  expect(paid).toEqual(["other", "only", "only"]);
  expect(combatObjectSelection(costs, paid)!.ready).toBeTrue();
  expect(combatObjectSelection(costs, paid.slice(0, -1))!.ready).toBeFalse();
  expect(combatObjectSelection([sac, tap], ["only", "only"])).toBeNull();
});

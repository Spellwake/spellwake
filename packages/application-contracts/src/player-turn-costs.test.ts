import { expect, test } from "bun:test";
import { playerCommandSchema } from "./player-actions";
import {
  playerDecisionSchema,
  untapSelectionIssue,
  validPlayerChoice,
  validPlayerDecision,
} from "./player-decisions";

const viewer = "00000000-0000-4000-8000-000000000001";
const opponent = "00000000-0000-4000-8000-000000000002";
const roster = [viewer, opponent];
const basis = { gameId: viewer, contextId: opponent, epoch: "0", revision: "1" };
const offer = (kind: string, domain: unknown) => ({
  basis, decision: "turn", respondingSeatIds: [viewer],
  visibility: "responding-seat", kind, deadlineAt: null, domain,
});
function permitted(kind: string, domain: unknown, response: unknown) {
  const decision = playerDecisionSchema.parse(offer(kind, domain));
  const command = playerCommandSchema.parse({
    basis, requestId: viewer, action: { kind: "choose", decision: decision.decision, response },
  });
  return validPlayerChoice(decision, command, viewer, roster);
}

test("both combat declarations admit mana, fixed life and additional taxes", () => {
  const empty = { kind: "attack-cost", generic: "0", whitePhyrexian: "0" };
  const pay = { kind: "pay-attack-cost", payment: { spend: [] }, lifeSymbols: "0" };
  for (const kind of ["declare-attackers", "declare-blockers"]) {
    expect(permitted(kind, { ...empty, life: "3" }, pay)).toBeTrue();
    expect(permitted(kind, { ...empty, life: "3", lifeBudget: "0" }, pay)).toBeFalse();
    const mixed = { ...empty, life: "1", whitePhyrexian: "1" };
    const lifePay = { ...pay, lifeSymbols: "1" };
    expect(permitted(kind, { ...mixed, lifeBudget: "3" }, lifePay)).toBeTrue();
    expect(permitted(kind, { ...mixed, lifeBudget: "2" }, lifePay)).toBeFalse();
    expect(permitted(kind, { ...mixed, lifeBudget: "1" }, {
      ...pay, payment: { spend: [{ color: "white", amount: "1" }] },
    })).toBeTrue();
    expect(permitted(kind, { ...empty, extraCosts: [{ kind: "tap", count: 1 }] }, pay)).toBeTrue();
    expect(permitted(kind, { ...empty, generic: "1" }, pay)).toBeFalse();
    expect(permitted(kind, { ...empty, generic: "1" }, {
      ...pay, payment: { spend: [{ color: "blue", amount: "1" }] },
    })).toBeTrue();
    expect(playerDecisionSchema.safeParse(offer(kind, empty)).success).toBeFalse();
  }
  const wrong = playerDecisionSchema.parse(offer("discard", { ...empty, life: "1" }));
  expect(validPlayerDecision(wrong, basis, viewer, roster)).toBeFalse();
});

test("mandatory entry selection permits exactly one offered object", () => {
  const domain = { kind: "objects", objects: ["a", "b"], minimum: "1", maximum: "1" };
  const choose = (objects: string[]) => permitted("entry-reveal", domain, { kind: "objects", objects });
  expect(choose([])).toBeFalse();
  expect(choose(["a"])).toBeTrue();
  expect(choose(["a", "b"])).toBeFalse();
  expect(choose(["c"])).toBeFalse();
  expect(permitted("entry-reveal", { ...domain, minimum: "0" }, { kind: "objects", objects: [] })).toBeTrue();
});

test("untap limits, voluntary taps and type groups are enforced together", () => {
  const constraints = {
    optionalObjects: ["d"],
    defaultKeepTapped: ["b", "c"],
    untapCaps: [{ candidates: ["a", "b"], maxUntap: "1" }],
    untapTypeChoices: [{ governed: ["a", "b", "c"], typeGroups: [["a", "b"], ["c"]] }],
  };
  const domain = {
    kind: "objects", objects: ["a", "b", "c", "d"], minimum: "1", maximum: "4",
    untapConstraints: constraints,
  };
  const choose = (objects: string[]) => permitted("select-resolution", domain, { kind: "objects", objects });
  expect(choose(constraints.defaultKeepTapped)).toBeTrue();
  expect(choose(["a", "b", "d"])).toBeTrue();
  expect(choose(["a", "b", "c"])).toBeFalse();
  expect(choose(["a"])).toBeFalse();
  expect(choose(["c"])).toBeFalse();
  expect(untapSelectionIssue(constraints, ["a"])).toBe("type");
  expect(untapSelectionIssue(constraints, ["c"])).toBe("cap");
  expect(untapSelectionIssue(constraints, ["a", "b", "c"])).toBe("required");
  expect(playerDecisionSchema.safeParse(offer("select-resolution", {
    ...domain, untapConstraints: { ...constraints, optionalObjects: ["absent"] },
  })).success).toBeFalse();
});

test("multiple restrictions can independently force different permanents to stay tapped", () => {
  const rule = { governed: ["a", "b"], typeGroups: [["a"], ["b"]] };
  expect(untapSelectionIssue({ untapTypeChoices: [rule] }, ["a", "b"])).toBe("required");
  expect(untapSelectionIssue({ untapTypeChoices: [rule, rule] }, ["a", "b"])).toBeNull();
});

test("special casts and triggers validate every expanded slot and the shared total", () => {
  const a = { kind: "object", handle: "first" };
  const b = { kind: "object", handle: "second" };
  const targetSlots = [
    { slotIndex: 0, minimum: 1, maximum: 1, targets: [a], divisionTotal: 3 },
    { slotIndex: 0, minimum: 1, maximum: 1, targets: [b], divisionTotal: 3 },
    { slotIndex: 1, minimum: 0, maximum: 1, targets: [a] },
  ];
  for (const kind of ["madness-cast", "suspended-cast", "rebound-cast", "cascade-cast", "impulse-cast", "target-list"]) {
    const trigger = kind === "target-list";
    const domain = trigger ? { kind, targetSlots, minimum: "2", maximum: "3", targets: [a, b] } : {
      kind, spell: "spell", targetRequired: false, targets: [], targetSlots,
      ...(["madness-cast", "impulse-cast"].includes(kind) && { generic: "0", required: [] }),
    };
    const choose = (slotTargets: unknown[], targetDivision: number[]) =>
      permitted(trigger ? "trigger-target" : "optional-effect", domain, {
        kind: kind === "suspended-cast" ? "suspend-cast" : kind,
        ...(trigger ? { targets: [] } : { target: null, payment: null }),
        slotTargets, targetDivision,
      });
    expect(choose([[a], [b], []], [1, 2])).toBeTrue();
    expect(choose([[a], [b]], [1, 2])).toBeFalse();
    expect(choose([[a], [b], []], [3, 0])).toBeFalse();
    expect(choose([[b], [a], []], [1, 2])).toBeFalse();
  }
});

test("requiring one attacker does not require every eligible creature", () => {
  const defender = { kind: "object", handle: "battle" };
  const choices = ["one", "two"].map(attacker => ({ attacker, defenders: [defender] }));
  const allowed = (requiresAttack: boolean, selected: string[]) =>
    permitted("declare-attackers", { kind: "attackers", required: [], requiresAttack, choices },
      { kind: "attackers", assignments: selected.map(attacker => ({ attacker, defender })) });
  expect(allowed(false, [])).toBeTrue();
  expect(allowed(true, [])).toBeFalse();
  for (const { attacker } of choices) expect(allowed(true, [attacker])).toBeTrue();
});

test("attacker counts enforce remaining team places, local parity and the separate restart", () => {
  const defender = { kind: "object", handle: "battle" };
  const choices = ["one", "two", "three"].map(attacker => ({ attacker, defenders: [defender] }));
  const domain = { kind: "attackers", required: [], choices };
  const counts = (rules: object) => [0, 1, 2, 3].map(count =>
    permitted("declare-attackers", { ...domain, ...rules }, {
      kind: "attackers", assignments: choices.slice(0, count).map(({ attacker }) => ({ attacker, defender })),
    }));
  expect(counts({})).toEqual([true, true, true, true]);
  expect(counts({ maxAttackers: 0 })).toEqual([true, false, false, false]);
  expect(counts({ maxAttackers: 2 })).toEqual([true, true, true, false]);
  expect(counts({ maxAttackers: 65535, forbidOddAttackCount: true })).toEqual([true, false, true, false]);
  expect(counts({ forbidOddAttackCount: false })).toEqual([true, true, false, true]);
  expect(counts({ maxAttackers: 2, forbidOddAttackCount: false, requiresAttack: true }))
    .toEqual([false, true, false, false]);
  expect(counts({ maxAttackers: 3, singleAttacker: true, required: ["one", "two"] }))
    .toEqual([false, true, false, false]);
  expect(counts({ forbidOddAttackCount: false, required: ["two"] }))
    .toEqual([false, false, false, true]);
  for (const allowRestart of [true, false]) {
    expect(permitted("declare-attackers", { ...domain, maxAttackers: 0, allowRestart },
      { kind: "decline" })).toBe(allowRestart);
  }
  for (const invalid of [{ maxAttackers: -1 }, { maxAttackers: 1.5 }, { maxAttackers: 65536 },
    { maxAttackers: "2" }, { forbidOddAttackCount: 0 }]) {
    expect(playerDecisionSchema.safeParse(offer("declare-attackers", { ...domain, ...invalid })).success).toBeFalse();
  }
});

test("seat and object attack limits are independent even with matching IDs", () => {
  const seat = { kind: "seat", seatId: opponent };
  const walker = { kind: "object", handle: opponent };
  const choices = ["one", "two", "three"].map(attacker => ({ attacker, defenders: [seat, walker] }));
  const domain = { kind: "attackers", required: [], choices };
  const limits = [{ defender: seat, maximum: 2 }, { defender: walker, maximum: 1 }];
  const choose = (defenders: (typeof seat | typeof walker)[], rules: object = {}) =>
    permitted("declare-attackers", { ...domain, attackLimits: limits, ...rules }, {
      kind: "attackers", assignments: defenders.map((defender, i) => ({ attacker: choices[i]!.attacker, defender })),
    });
  expect(choose([seat, walker, seat])).toBeTrue();
  expect(choose([seat, seat, seat])).toBeFalse();
  expect(choose([walker, walker])).toBeFalse();
  expect(choose([seat, seat], { cappedDefenders: [opponent] })).toBeFalse();
  const full = { attackLimits: [{ defender: seat, maximum: 0 }], cappedDefenders: [opponent] };
  expect(choose([seat], { ...full, singleAttacker: true })).toBeFalse();
  expect(choose([walker, walker, walker], full)).toBeTrue();
  expect(choose([], full)).toBeTrue();
  const accepts = (attackLimits: unknown[]) =>
    playerDecisionSchema.safeParse(offer("declare-attackers", { ...domain, attackLimits })).success;
  expect(accepts([{ defender: walker, maximum: 65535 }])).toBeTrue();
  expect(accepts([...limits, { defender: { ...seat }, maximum: 1 }])).toBeFalse();
  expect(accepts([{ defender: { ...walker, handle: "absent" }, maximum: 0 }])).toBeFalse();
  expect(accepts([{ defender: { kind: "stack", handle: opponent }, maximum: 1 }])).toBeFalse();
  for (const maximum of [-1, 1.5, 65536, "1", null])
    expect(accepts([{ defender: seat, maximum }])).toBeFalse();
});

test("subtype bands require a qualifying leader and matching members", () => {
  const defender = { kind: "object", handle: "battle" };
  const quality = { "creature-subtype": "Elf" };
  const member = { attacker: "one", defenders: [defender], bandQualities: [quality] };
  const response = { kind: "attackers", assignments: ["one", "two"].map(attacker => ({ attacker, defender, band: 1 })) };
  const prices = [{ defender, generic: "0", whitePhyrexian: "0", life: "2" }];
  const choice = (leader: boolean, subtype: string) => permitted("declare-attackers", {
    kind: "attackers", required: [], prices, choices: [
      { ...member, bandsWithOther: leader ? [quality] : [] },
      { ...member, attacker: "two", bandQualities: [{ "creature-subtype": subtype }] },
    ],
  }, response);
  expect(choice(true, "Elf")).toBeTrue();
  expect(choice(true, "Cat")).toBeFalse();
  expect(choice(false, "Elf")).toBeFalse();
});

test("an attacker can only quote prices for its own offered defenders", () => {
  const defender = { kind: "object", handle: "walker" };
  const other = { kind: "object", handle: "battle" };
  const price = { defender, generic: "0", whitePhyrexian: "0", extraCosts: [{ kind: "tap", count: 1 }] };
  const accepts = (prices: unknown[]) => playerDecisionSchema.safeParse(offer("declare-attackers", {
    kind: "attackers", required: [], choices: [
      { attacker: "one", defenders: [defender], prices },
      { attacker: "two", defenders: [other] },
    ],
  })).success;
  expect(accepts([price])).toBeTrue();
  expect(accepts([price, price])).toBeFalse();
  expect(accepts([{ ...price, defender: other }])).toBeFalse();
  expect(accepts([{ ...price, extraCosts: [] }])).toBeFalse();
  expect(accepts([{ ...price, extraCosts: [{ kind: "tap", count: 1, candidates: ["private"] }] }])).toBeFalse();
});

test("per-attacker limits allow the last blocker on a different attacker", () => {
  const choices = ["one", "two", "three"].map(blocker => ({
    blocker, minimum: "0", maximum: "1", attackers: ["limited", "other"],
  }));
  const bound = { attacker: "limited", maximum: 2 };
  const domain = { kind: "blockers", required: [], choices, blockLimits: [bound] };
  const accepts = (last: string) => permitted("declare-blockers", domain, {
    kind: "blockers", assignments: choices.map(({ blocker }, i) => ({
      blocker, attackers: [i < 2 ? "limited" : last],
    })),
  });
  expect(accepts("limited")).toBeFalse();
  expect(accepts("other")).toBeTrue();
  for (const invalid of [
    { atMostOneBlocker: ["limited"] }, { blockLimits: [bound, bound] },
    { blockLimits: [{ ...bound, maximum: 1 }] }, { blockLimits: [{ ...bound, attacker: "foreign" }] },
  ]) {
    expect(playerDecisionSchema.safeParse(offer("declare-blockers", { ...domain, ...invalid })).success).toBeFalse();
  }
});

test("a staged attacker and the remaining team cap constrain replies and suggested blocks", () => {
  const row = (blocker: string, ...attackers: string[]) => ({ blocker, attackers });
  const domain = {
    kind: "blockers", maxBlockers: 1, requiresBlock: true, allowRestart: true,
    stagedAttackers: ["menace"], required: [],
    choices: ["one", "two"].map(blocker => ({
      blocker, minimum: "0", maximum: "2", attackers: ["ordinary", "menace"],
    })),
    stagedPlan: [row("one", "menace")],
  };
  const accepts = (...assignments: ReturnType<typeof row>[]) =>
    permitted("declare-blockers", domain, { kind: "blockers", assignments });
  expect(accepts(row("one", "ordinary"))).toBeFalse();
  expect(accepts(row("one", "menace"), row("two", "ordinary"))).toBeFalse();
  expect(accepts(row("two", "ordinary", "menace"))).toBeTrue();
  expect(permitted("declare-blockers", domain, { kind: "decline" })).toBeTrue();
  for (const invalid of [
    { stagedAttackers: ["foreign"] }, { requiresBlock: false }, { maxBlockers: -1 },
    { stagedPlan: [row("two", "ordinary")] }, { stagedPlan: [row("hidden", "menace")] },
    { stagedPlan: [row("one", "menace"), row("two", "menace")] },
  ]) {
    expect(playerDecisionSchema.safeParse(offer("declare-blockers", { ...domain, ...invalid })).success).toBeFalse();
  }
});

test("a collective obligation can suggest a complete plan without prior teammate links", () => {
  const row = (blocker: string, target: string) => ({ blocker, attackers: [target] });
  const domain = {
    kind: "blockers", requiresBlock: true, required: [],
    choices: ["first", "second", "third"].map(blocker => ({
      blocker, minimum: "0", maximum: "1", attackers: ["one", "two"],
    })),
    stagedPlan: [row("first", "one"), row("second", "two")],
  };
  expect(permitted("declare-blockers", domain, { kind: "blockers", assignments: domain.stagedPlan })).toBeTrue();
  expect(permitted("declare-blockers", domain, {
    kind: "blockers", assignments: [row("third", "two"), row("second", "one")],
  })).toBeTrue();
  for (const invalid of [
    { requiresBlock: false }, { maxBlockers: 1 }, { stagedPlan: [row("third", "hidden")] },
    { stagedPlan: [row("foreign", "one")] },
  ]) {
    expect(playerDecisionSchema.safeParse(offer("declare-blockers", { ...domain, ...invalid })).success).toBeFalse();
  }
});

test("a free solo block must belong to the offered blocker", () => {
  const accepts = (freeSingleBlock: string, maximum = "1") => playerDecisionSchema.safeParse(
    offer("declare-blockers", {
      kind: "blockers", required: [], requiresBlock: true, minimumIfBlocked: [],
      choices: [{blocker: "one", attackers: ["goblin"], minimum: "0", maximum, freeSingleBlock}],
    }),
  ).success;
  expect(accepts("goblin")).toBeTrue();
  expect(accepts("hidden")).toBeFalse();
  expect(accepts("goblin", "0")).toBeFalse();
});

test("universal prompts preserve their purpose", () => {
  for (const category of ["life-redistribution", "source-chosen-permanent", "guess"]) {
    const domain = {
      kind: "prompt-choice", category,
      prompt: { kind: "players", seats: roster, minimum: 2, maximum: 2 },
    };
    expect(playerDecisionSchema.parse(offer("prompt-choice", domain)).domain).toEqual(domain);
  }
});

test("combat prices bind the selected handles to their ordered payment steps", () => {
  const tap = { kind: "tap", count: 1, candidates: ["a", "b"] };
  const domain = {
    kind: "attack-cost", generic: "0", whitePhyrexian: "0",
    extraCosts: [tap, { ...tap, candidates: ["b"] }, { ...tap, kind: "sacrifice" }],
  };
  for (const kind of ["declare-attackers", "declare-blockers"]) {
    const pay = (selectedObjects: string[]) => permitted(kind, domain, {
      kind: "pay-attack-cost", payment: { spend: [] }, lifeSymbols: "0", selectedObjects,
    });
    expect(pay(["a", "b", "a"])).toBeTrue();
    expect(pay(["b", "b", "a"])).toBeFalse();
    expect(pay(["b", "a", "b"])).toBeFalse();
    expect(pay(["a", "b"])).toBeFalse();
    expect(pay(["a", "b", "foreign"])).toBeFalse();
    expect(pay(["a", "b", "a", "b"])).toBeFalse();
  }
});

test("a planeswalker's loyalty gates only damage to the defending seat", () => {
  const source = {
    source: "attacker", total: "7", defendingObject: "walker",
    targets: [{ kind: "object", handle: "blocker" }, { kind: "object", handle: "walker" },
      { kind: "seat", seatId: opponent }],
    trampleLethal: [{ blocker: "blocker", amount: "2" }, { blocker: "walker", amount: "3" }],
  };
  const domain = { kind: "combat-damage", sources: [source] };
  for (let blocker = 0; blocker <= 7; blocker++) {
    for (let loyalty = 0; loyalty <= 7 - blocker; loyalty++) {
      const seat = 7 - blocker - loyalty;
      const assignments = [blocker, loyalty, seat].flatMap((amount, i) => amount === 0 ? [] : [
        { source: source.source, target: source.targets[i], amount: String(amount) },
      ]);
      expect(permitted("assign-combat-damage", domain, { kind: domain.kind, assignments }))
        .toBe(blocker >= 2 && (seat === 0 || loyalty >= 3));
    }
  }
  expect(permitted("assign-combat-damage", domain, {
    kind: domain.kind,
    assignments: [
      { source: source.source, target: source.targets[0], amount: "7" },
      { source: source.source, target: source.targets[1], amount: "0" },
    ],
  })).toBe(false);
  source.targets.pop();
  expect(playerDecisionSchema.safeParse(offer("assign-combat-damage", domain)).success).toBe(false);
});

test("the engine's attack plan shares reply checks and permits alternate legal assignments", () => {
  const seat = { kind: "seat", seatId: opponent };
  const object = { kind: "object", handle: opponent };
  const choices = ["one", "two", "three"].map(attacker => ({ attacker, defenders: [seat, object] }));
  const stagedPlan = [
    { attacker: "one", defender: seat },
    { attacker: "three", defender: object },
  ];
  const domain = {
    kind: "attackers", choices, required: [], requiresAttack: true, stagedPlan,
    forbidOddAttackCount: true, maxAttackers: 2, attackLimits: [{ defender: seat, maximum: 1 }],
  };
  expect(permitted("declare-attackers", domain, { kind: "attackers", assignments: stagedPlan })).toBeTrue();
  expect(permitted("declare-attackers", domain, {
    kind: "attackers", assignments: [
      { attacker: "two", defender: object },
      { attacker: "three", defender: seat },
    ],
  })).toBeTrue();
  for (const invalid of [
    { requiresAttack: false }, { maxAttackers: 1 }, { required: ["two"] },
    { stagedPlan: stagedPlan.slice(0, 1) },
    { stagedPlan: [stagedPlan[0], stagedPlan[0]] },
    { stagedPlan: [stagedPlan[0], { attacker: "two", defender: seat }] },
    { stagedPlan: [stagedPlan[0], { attacker: "missing", defender: object }] },
  ]) {
    expect(playerDecisionSchema.safeParse(offer("declare-attackers", { ...domain, ...invalid })).success).toBeFalse();
  }
});

test("alternative damage routes constrain membership and keep ordinary trample", () => {
  const a = { kind: "object", handle: "a" }, b = { kind: "object", handle: "b" };
  const seat = { kind: "seat", seatId: opponent };
  for (const trample of [false, true]) {
    const source = {
      source: "attacker", total: "5", targets: [a, b, seat],
      alternative: { ordinary: trample ? [a, b, seat] : [a, b], unblocked: [seat] },
      ...(trample ? { trampleLethal: [{ blocker: "a", amount: "1" }, { blocker: "b", amount: "2" }] } : {}),
    };
    const domain = { kind: "combat-damage", sources: [source] };
    for (let one = 0; one <= 5; one++) {
      for (let two = 0; two <= 5 - one; two++) {
        const player = 5 - one - two;
        const assignments = [one, two, player].flatMap((n, i) => n === 0 ? [] : [
          { source: source.source, target: source.targets[i], amount: String(n) },
        ]);
        expect(permitted("assign-combat-damage", domain, { kind: domain.kind, assignments }))
          .toBe(player === 0 || player === 5 || (trample && one >= 1 && two >= 2));
      }
    }
    source.alternative.unblocked.push(seat);
    expect(playerDecisionSchema.safeParse(offer("assign-combat-damage", domain)).success).toBeFalse();
  }
});

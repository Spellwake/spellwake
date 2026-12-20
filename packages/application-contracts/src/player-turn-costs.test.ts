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

test("universal prompts preserve their purpose", () => {
  for (const category of ["life-redistribution", "source-chosen-permanent", "guess"]) {
    const domain = {
      kind: "prompt-choice", category,
      prompt: { kind: "players", seats: roster, minimum: 2, maximum: 2 },
    };
    expect(playerDecisionSchema.parse(offer("prompt-choice", domain)).domain).toEqual(domain);
  }
});

import { expect, test } from "bun:test";
import { playerCommandSchema } from "./player-actions";
import {
  playerDecisionSchema,
  validPlayerChoice,
  validPlayerDecision,
} from "./player-decisions";

const viewer = "00000000-0000-4000-8000-000000000001";
const opponent = "00000000-0000-4000-8000-000000000002";
const roster = [viewer, opponent];
const basis = { gameId: viewer, contextId: opponent, epoch: "0", revision: "1" };
const offer = (kind: string, domain: unknown) => ({
  basis,
  decision: "turn",
  respondingSeatIds: [viewer],
  visibility: "responding-seat",
  kind,
  deadlineAt: null,
  domain,
});
function permitted(kind: string, domain: unknown, response: unknown) {
  const decision = playerDecisionSchema.parse(offer(kind, domain));
  const command = playerCommandSchema.parse({
    basis,
    requestId: viewer,
    action: { kind: "choose", decision: decision.decision, response },
  });
  return validPlayerChoice(decision, command, viewer, roster);
}

test("both combat declarations admit attack-cost domain and pay-attack-cost wire structure", () => {
  const empty = { kind: "attack-cost", generic: "0", whitePhyrexian: "0" };
  const pay = { kind: "pay-attack-cost", payment: { spend: [] }, lifeSymbols: "0" };
  for (const kind of ["declare-attackers", "declare-blockers"]) {
    expect(permitted(kind, { ...empty, life: "3" }, pay)).toBeTrue();
    expect(permitted(kind, { ...empty, extraCosts: [{ kind: "tap", count: 1 }] }, pay)).toBeTrue();
    expect(
      permitted(kind, { ...empty, generic: "1" }, {
        ...pay,
        payment: { spend: [{ color: "blue", amount: "1" }] },
      }),
    ).toBeTrue();
    expect(playerDecisionSchema.safeParse(offer(kind, empty)).success).toBeFalse();
  }
  const wrong = playerDecisionSchema.parse(offer("discard", { ...empty, life: "1" }));
  expect(validPlayerDecision(wrong, basis, viewer, roster)).toBeFalse();
});

test("entry-reveal objects domain preserves structural schema and unique handle replies", () => {
  const domain = { kind: "objects", objects: ["a", "b"], minimum: "1", maximum: "1" };
  const choose = (objects: string[]) =>
    permitted("entry-reveal", domain, { kind: "objects", objects });
  expect(choose(["a"])).toBeTrue();
  expect(permitted("entry-reveal", { ...domain, minimum: "0" }, { kind: "objects", objects: [] })).toBeTrue();
  // Duplicate handles are rejected at schema/wire level.
  expect(
    playerCommandSchema.safeParse({
      basis,
      requestId: viewer,
      action: { kind: "choose", decision: "turn", response: { kind: "objects", objects: ["a", "a"] } },
    }).success,
  ).toBeFalse();
});

test("untapConstraints structural invariants validate handle membership within offered objects", () => {
  const constraints = {
    optionalObjects: ["d"],
    defaultKeepTapped: ["b", "c"],
    untapCaps: [{ candidates: ["a", "b"], maxUntap: "1" }],
    untapTypeChoices: [{ governed: ["a", "b", "c"], typeGroups: [["a", "b"], ["c"]] }],
  };
  const domain = {
    kind: "objects",
    objects: ["a", "b", "c", "d"],
    minimum: "1",
    maximum: "4",
    untapConstraints: constraints,
  };
  expect(permitted("select-resolution", domain, { kind: "objects", objects: constraints.defaultKeepTapped })).toBeTrue();
  expect(
    playerDecisionSchema.safeParse(
      offer("select-resolution", {
        ...domain,
        untapConstraints: { ...constraints, optionalObjects: ["absent"] },
      }),
    ).success,
  ).toBeFalse();
});

test("special casts and triggers accept structurally valid slot targets and reject wrong response kinds", () => {
  const a = { kind: "object", handle: "first" };
  const b = { kind: "object", handle: "second" };
  const targetSlots = [
    { slotIndex: 0, minimum: 1, maximum: 1, targets: [a], divisionTotal: 3 },
    { slotIndex: 0, minimum: 1, maximum: 1, targets: [b], divisionTotal: 3 },
    { slotIndex: 1, minimum: 0, maximum: 1, targets: [a] },
  ];
  for (const kind of ["madness-cast", "suspended-cast", "rebound-cast", "cascade-cast", "impulse-cast", "target-list"]) {
    const trigger = kind === "target-list";
    const domain = trigger
      ? { kind, targetSlots, minimum: "2", maximum: "3", targets: [a, b] }
      : {
          kind,
          spell: "spell",
          targetRequired: false,
          targets: [],
          targetSlots,
          ...(["madness-cast", "impulse-cast"].includes(kind) && { generic: "0", required: [] }),
        };
    const choose = (slotTargets: unknown[], targetDivision: number[]) =>
      permitted(trigger ? "trigger-target" : "optional-effect", domain, {
        kind: kind === "suspended-cast" ? "suspend-cast" : kind,
        ...(trigger ? { targets: [] } : { target: null, payment: null }),
        slotTargets,
        targetDivision,
      });
    expect(choose([[a], [b], []], [1, 2])).toBeTrue();
    // Mismatched response kind is rejected structurally.
    expect(permitted(trigger ? "trigger-target" : "optional-effect", domain, { kind: "number", value: "1" })).toBeFalse();
  }
});

test("attacker domain enforces schema bounds on maxAttackers, forbidOddAttackCount, and attackLimits", () => {
  const seat = { kind: "seat", seatId: opponent };
  const walker = { kind: "object", handle: opponent };
  const choices = ["one", "two", "three"].map((attacker) => ({
    attacker,
    defenders: [seat, walker],
  }));
  const domain = { kind: "attackers", required: [], choices };
  const limits = [
    { defender: seat, maximum: 2 },
    { defender: walker, maximum: 1 },
  ];
  expect(
    permitted("declare-attackers", { ...domain, attackLimits: limits }, {
      kind: "attackers",
      assignments: [{ attacker: "one", defender: seat }],
    }),
  ).toBeTrue();
  for (const invalid of [
    { maxAttackers: -1 },
    { maxAttackers: 1.5 },
    { maxAttackers: 65536 },
    { maxAttackers: "2" },
    { forbidOddAttackCount: 0 },
  ]) {
    expect(
      playerDecisionSchema.safeParse(offer("declare-attackers", { ...domain, ...invalid })).success,
    ).toBeFalse();
  }
  const accepts = (attackLimits: unknown[]) =>
    playerDecisionSchema.safeParse(offer("declare-attackers", { ...domain, attackLimits })).success;
  expect(accepts([{ defender: walker, maximum: 65535 }])).toBeTrue();
  expect(accepts([...limits, { defender: { ...seat }, maximum: 1 }])).toBeFalse();
  for (const maximum of [-1, 1.5, 65536, "1", null])
    expect(accepts([{ defender: seat, maximum }])).toBeFalse();
});

test("attacker prices enforce structural non-empty cost and uniqueness invariants", () => {
  const defender = { kind: "object", handle: "walker" };
  const other = { kind: "object", handle: "battle" };
  const price = { defender, generic: "0", whitePhyrexian: "0", extraCosts: [{ kind: "tap", count: 1 }] };
  const accepts = (prices: unknown[]) =>
    playerDecisionSchema.safeParse(
      offer("declare-attackers", {
        kind: "attackers",
        required: [],
        choices: [
          { attacker: "one", defenders: [defender], prices },
          { attacker: "two", defenders: [other] },
        ],
      }),
    ).success;
  expect(accepts([price])).toBeTrue();
  expect(accepts([price, price])).toBeFalse();
  expect(accepts([{ ...price, extraCosts: [] }])).toBeFalse();
  expect(
    accepts([{ ...price, extraCosts: [{ kind: "tap", count: 1, candidates: ["private"] }] }]),
  ).toBeFalse();
});

test("blocker domain enforces structural uniqueness and bounds on blockLimits and stagedPlan", () => {
  const row = (blocker: string, ...attackers: string[]) => ({ blocker, attackers });
  const choices = ["one", "two"].map((blocker) => ({
    blocker,
    minimum: "0",
    maximum: "2",
    attackers: ["ordinary", "menace"],
  }));
  const bound = { attacker: "ordinary", maximum: 2 };
  const domain = { kind: "blockers", required: [], choices, blockLimits: [bound] };
  expect(
    permitted("declare-blockers", domain, {
      kind: "blockers",
      assignments: [row("one", "ordinary")],
    }),
  ).toBeTrue();
  for (const invalid of [
    { blockLimits: [bound, bound] },
    { maxBlockers: -1 },
    { stagedPlan: [row("one", "ordinary"), row("one", "menace")] },
  ]) {
    expect(
      playerDecisionSchema.safeParse(offer("declare-blockers", { ...domain, ...invalid })).success,
    ).toBeFalse();
  }
});

test("universal prompts preserve their purpose", () => {
  for (const category of ["life-redistribution", "source-chosen-permanent", "guess"]) {
    const domain = {
      kind: "prompt-choice",
      category,
      prompt: { kind: "players", seats: roster, minimum: 2, maximum: 2 },
    };
    expect(playerDecisionSchema.parse(offer("prompt-choice", domain)).domain).toEqual(domain);
  }
});

test("combat-damage domain validates unique sources/targets and accepts combat-damage replies", () => {
  const a = { kind: "object", handle: "a" };
  const b = { kind: "object", handle: "b" };
  const seat = { kind: "seat", seatId: opponent };
  const source = {
    source: "attacker",
    total: "5",
    targets: [a, b, seat],
    trampleLethal: [{ blocker: "a", amount: "1" }, { blocker: "b", amount: "2" }],
  };
  const domain = { kind: "combat-damage", sources: [source] };
  expect(
    permitted("assign-combat-damage", domain, {
      kind: "combat-damage",
      assignments: [
        { source: "attacker", target: a, amount: "1" },
        { source: "attacker", target: b, amount: "2" },
        { source: "attacker", target: seat, amount: "2" },
      ],
    }),
  ).toBeTrue();
  // Duplicate trampleLethal blocker is structurally invalid.
  expect(
    playerDecisionSchema.safeParse(
      offer("assign-combat-damage", {
        kind: "combat-damage",
        sources: [{ ...source, trampleLethal: [{ blocker: "a", amount: "1" }, { blocker: "a", amount: "2" }] }],
      }),
    ).success,
  ).toBeFalse();
});

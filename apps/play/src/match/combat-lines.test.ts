import { expect, test } from "bun:test";
import {
  canAttack, canBlock, defenderTax, EMPTY_BLOCK, missingBlockers,
  type AttackDomain, type BlockDomain,
} from "./combat-draft";
import { blockPreview, combatStrikes, confirmedLines } from "./combat-lines";
import { combatActions, railActions } from "./combat-actions";

const seat = { kind: "seat" as const, seatId: "ally" };
const walker = { kind: "object" as const, handle: "walker" };
const battle = { kind: "object" as const, handle: "battle" };
const block: BlockDomain = {
  kind: "blockers", defendingSeatId: "ally", required: [],
  choices: [{ blocker: "bear", attackers: ["ground"], maximum: "1", minimum: "0" }],
};

test("an active blocker sees split attacks, an unblockable attacker and a teammate's committed block", () => {
  const combat = confirmedLines({
    attackers: [
      { attacker: "ground", defender: walker },
      { attacker: "flyer", defender: seat },
      { attacker: "dragon", defender: battle },
      { attacker: "elf", defender: { kind: "seat", seatId: "other" } },
    ],
    blockers: [{ blocker: "ally-guard", attackers: ["dragon"] }],
  });
  const preview = blockPreview(combat, block, {
    pending: null, assigned: new Map([["bear", ["ground"]]]),
  }, "viewer");
  expect(preview.lines.map(link => link.to)).toEqual([
    "card:walker", "seat:ally", "card:battle", "seat:other", "card:dragon", "card:ground",
  ]);
  expect([...preview.defenders]).toEqual(["ally", "other"]);
  expect(preview.attackers.has("flyer")).toBe(true);
  expect(preview.lines.some(link => link.directional)).toBe(false);
  expect(combat[1]?.directional).toBe(true);
});

test("old projections fall back to the actual defending seat and never double draw links", () => {
  const old = blockPreview([], block, EMPTY_BLOCK, "viewer");
  expect(old.lines[0]?.to).toBe("seat:ally");
  const draft = { pending: null, assigned: new Map([["bear", ["ground"]]]) };
  const once = blockPreview(old.lines, block, draft, "viewer");
  expect(blockPreview(once.lines, block, draft, "viewer").lines).toEqual(once.lines);
});

test("menace counts distinct blockers and no longer offered links cannot submit", () => {
  const domain = { ...block, minimumIfBlocked: [{ attacker: "ground", minimum: "2" }] };
  expect(missingBlockers(EMPTY_BLOCK, domain)).toBeNull();
  const linked = { pending: null, assigned: new Map([["bear", ["ground"]]]) };
  expect(missingBlockers(linked, domain)).toEqual({ attacker: "ground", missing: 1 });
  expect(canBlock(linked, domain)).toBe(false);
  expect(canBlock({ ...linked, assigned: new Map([["bear", ["flyer"]]]) }, block)).toBe(false);
});

test("the tax follows the chosen defenders, including several attackers against one player", () => {
  const domain: AttackDomain = {
    kind: "attackers", required: [],
    choices: ["a", "b", "c"].map(attacker => ({ attacker, defenders: [seat, walker] })),
    prices: [
      { defender: seat, generic: "2", whitePhyrexian: "1" },
      { defender: walker, generic: "0", whitePhyrexian: "0", life: "1", extraCosts: [{ kind: "tap", count: 1 }] },
    ],
  };
  const draft = { pending: null, assigned: new Map([["a", seat], ["b", seat]]) };
  expect(defenderTax(draft, domain)).toBe("Attack cost · 4 mana · 2 Phyrexian white");
  expect(defenderTax({ pending: null, assigned: new Map([["c", walker]]) }, domain))
    .toBe("Attack cost · 1 life · tap 1");
  expect(canAttack({ pending: null, assigned: new Map([["a", battle]]) }, domain)).toBe(false);
});

test("only the assigned creature adds its own tax to the defender price", () => {
  const domain: AttackDomain = {
    kind: "attackers", required: [],
    choices: [
      { attacker: "dragon", defenders: [seat, walker], prices: [
        { defender: seat, generic: "1", whitePhyrexian: "0", extraCosts: [{ kind: "sacrifice", count: 1 }] },
        { defender: walker, generic: "0", whitePhyrexian: "0", extraCosts: [{ kind: "tap", count: 1 }] },
      ] },
      { attacker: "bear", defenders: [seat, walker] },
    ],
  };
  const draft = { pending: null, assigned: new Map<string, typeof seat | typeof walker>([["dragon", seat], ["bear", seat]]) };
  expect(defenderTax(draft, domain)).toBe("Attack cost · 1 mana · sacrifice 1");
  domain.prices = [{ defender: seat, generic: "2", whitePhyrexian: "0" }];
  expect(defenderTax(draft, domain)).toBe("Attack cost · 5 mana · sacrifice 1");
  draft.assigned.set("dragon", walker);
  expect(defenderTax(draft, domain)).toBe("Attack cost · 2 mana · tap 1");
  draft.assigned.delete("dragon");
  expect(defenderTax(draft, domain)).toBe("Attack cost · 2 mana");
});

test("Ctrl+Z and Back never submit an empty team declaration", () => {
  for (const kind of ["attackers", "blockers"] as const) {
    const calls: string[] = [];
    const rail = railActions(combatActions({
      kind, count: 1, choosing: false, busy: false, canDeclare: true,
      onDeclare: () => calls.push("submit"), onUndo: () => calls.push("undo"),
      onSkip: () => calls.push("skip"),
    }));
    rail.side?.onActivate();
    rail.undo?.();
    expect(calls).toEqual(["undo", "undo"]);
  }
});

test("combat motion uses defenders and actual blocks, never tentative links", () => {
  const lines = confirmedLines({
    attackers: [
      { attacker: "blocked", defender: seat },
      { attacker: "flying", defender: seat },
      { attacker: "wolf", defender: walker },
    ],
    blockers: [
      { blocker: "first", attackers: ["blocked"] },
      { blocker: "second", attackers: ["blocked"] },
    ],
  });
  expect(combatStrikes([...lines, { from: "card:other", to: "cursor", tone: "preview" }])).toEqual([
    { attacker: "blocked", target: { card: "first" } },
    { attacker: "flying", target: { seat: "ally" } },
    { attacker: "wolf", target: { card: "walker" } },
  ]);
});

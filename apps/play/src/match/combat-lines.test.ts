import { expect, test } from "bun:test";
import type { PlayerCombatProbe } from "@spellwake/application-contracts";
import {
  canAttack,
  canBlock,
  EMPTY_BLOCK,
  type AttackDomain,
  type BlockDomain,
} from "./combat-draft";
import { combatProbeStatus } from "./combat-probe";
import { blockPreview, combatStrikes, confirmedLines } from "./combat-lines";
import { combatActions, railActions } from "./combat-actions";

const seat = { kind: "seat" as const, seatId: "ally" };
const walker = { kind: "object" as const, handle: "walker" };
const battle = { kind: "object" as const, handle: "battle" };
const block: BlockDomain = {
  kind: "blockers",
  defendingSeatId: "ally",
  required: [],
  choices: [
    { blocker: "bear", attackers: ["ground"], maximum: "1", minimum: "0" },
  ],
};
const makeProbe = (extra: Partial<PlayerCombatProbe>): PlayerCombatProbe => ({
  viewerSeatId: "00000000-0000-4000-8000-000000000001",
  basis: {
    gameId: "00000000-0000-4000-8000-000000000001",
    contextId: "00000000-0000-4000-8000-000000000002",
    epoch: "0",
    revision: "1",
  },
  decision: "d",
  requestId: "00000000-0000-4000-8000-000000000003",
  canSubmit: true,
  ...extra,
});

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
  const preview = blockPreview(
    combat,
    block,
    {
      pending: null,
      assigned: new Map([["bear", ["ground"]]]),
    },
    "viewer",
  );
  expect(preview.lines.map((link) => link.to)).toEqual([
    "card:walker",
    "seat:ally",
    "card:battle",
    "seat:other",
    "card:dragon",
    "card:ground",
  ]);
  expect([...preview.defenders]).toEqual(["ally", "other"]);
  expect(preview.attackers.has("flyer")).toBe(true);
  expect(preview.lines.some((link) => link.directional)).toBe(false);
  expect(combat[1]?.directional).toBe(true);
});

test("old projections fall back to the actual defending seat and never double draw links", () => {
  const old = blockPreview([], block, EMPTY_BLOCK, "viewer");
  expect(old.lines[0]?.to).toBe("seat:ally");
  const draft = { pending: null, assigned: new Map([["bear", ["ground"]]]) };
  const once = blockPreview(old.lines, block, draft, "viewer");
  expect(blockPreview(once.lines, block, draft, "viewer").lines).toEqual(
    once.lines,
  );
});

test("menace feedback and block gating come directly from engine /combat-probe", () => {
  const linked = { pending: null, assigned: new Map([["bear", ["ground"]]]) };
  const menaceProbe = makeProbe({
    canSubmit: false,
    menaceDeficits: [{ attacker: "ground", required: 2, assigned: 1, missing: 1 }],
  });
  expect(combatProbeStatus(menaceProbe, "blockers")).toBe(
    "Choose 1 more blocker",
  );
  expect(canBlock(linked, block, menaceProbe)).toBe(false);
  expect(canBlock(linked, block, makeProbe({ canSubmit: true }))).toBe(true);
});

test("combat tax status comes directly from engine /combat-probe", () => {
  const domain: AttackDomain = {
    kind: "attackers",
    required: [],
    choices: [{ attacker: "a", defenders: [seat, walker] }],
  };
  const taxProbe = makeProbe({
    canSubmit: true,
    taxes: { generic: "4", whitePhyrexian: "2", life: "0", extraCostCount: 0, payable: true },
  });
  expect(combatProbeStatus(taxProbe, "attackers")).toBe(
    "Attack cost · 4 mana · 2 Phyrexian white",
  );
  expect(
    canAttack(
      { pending: null, assigned: new Map([["a", seat]]) },
      domain,
      makeProbe({ canSubmit: false }),
    ),
  ).toBe(false);
});

test("Ctrl+Z and Back never submit an empty team declaration", () => {
  for (const kind of ["attackers", "blockers"] as const) {
    const calls: string[] = [];
    const rail = railActions(
      combatActions({
        kind,
        count: 1,
        choosing: false,
        busy: false,
        canDeclare: true,
        onDeclare: () => calls.push("submit"),
        onUndo: () => calls.push("undo"),
        onSkip: () => calls.push("skip"),
      }),
    );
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
  expect(
    combatStrikes([
      ...lines,
      { from: "card:other", to: "cursor", tone: "preview" },
    ]),
  ).toEqual([
    { attacker: "blocked", target: { card: "first" } },
    { attacker: "flying", target: { seat: "ally" } },
    { attacker: "wolf", target: { card: "walker" } },
  ]);
});

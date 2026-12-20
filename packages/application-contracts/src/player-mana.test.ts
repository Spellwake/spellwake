import { expect, test } from "bun:test";
import { playerPaymentSchema, playerRestrictedManaSpendSchema } from "./player-actions.ts";
import { playerSeatViewSchema } from "./player-views.ts";

const spend = [{ color: "red", amount: "2" }];
const restricted = (predicate: unknown) => ({
  color: "red", restriction: "predicate", amount: "1", predicate,
});
const rider = (kind: unknown) => restricted({ spendRider: { kind } });
const grant = (keyword: unknown) => rider({ kind: "grant-keyword", keyword, untilEndOfTurn: true });

test("payment round-trips selected lots and granted flashback with exact decimal keys", () => {
  const payment = {
    spend,
    fromLots: { "1": "1", "18446744073709551615": "1" },
    useGrantedFlashback: true,
  };
  expect(playerPaymentSchema.parse(payment)).toEqual(payment);
  expect(playerPaymentSchema.safeParse({ ...payment, spend: [] }).success).toBe(false);
  for (const fromLots of [
    { "0": "1" }, { "01": "1" }, { "18446744073709551616": "1" }, { "3": "0" },
    { "1": 2 }, { "1": "-1" }, { ["__proto__"]: "1" }, [], null,
  ]) expect(playerPaymentSchema.safeParse({ spend, fromLots }).success).toBe(false);
  expect(playerPaymentSchema.safeParse({ spend, useGrantedFlashback: "yes" }).success).toBe(false);
});

test("restriction clauses and riders survive payment and projected seat parsing", () => {
  const restrictedMana = [
    restricted({ spellClauses: [{ minManaValue: 1, maxManaValue: 2 }],
      spendRider: { spellClauses: [{ maxManaValue: 0 }], kind: { kind: "grant-riot" } } }),
    grant({ kind: "protection-from", quality: { kind: "clause", clause: {
      requiredTypes: ["creature"], subtype: { kind: "creature", subtype: "Elf" },
      color: { kind: "mask", anyOf: ["green", "blue"] }, flags: ["modified"],
    } } }),
  ];
  expect(playerPaymentSchema.parse({ spend, restrictedMana })).toEqual({ spend, restrictedMana });
  const player = {
    seatId: "11111111-1111-4111-8111-111111111111",
    life: "20", poison: "0", counters: [], handCount: "7", libraryCount: "53", eliminated: false,
    manaPool: spend, restrictedMana, manaLots: [
      { id: 1, amount: "1", effect: "grant-riot", color: "red" },
      { id: 2, amount: "1", effect: "grant-keyword", color: "red" },
    ],
  };
  expect(playerSeatViewSchema.parse(player)).toEqual(player);
});

test("static keywords, rider counts and predicate limits follow the native command", () => {
  for (const row of [
    grant({ kind: "simple", keyword: "haste" }),
    grant({ kind: "hexproof-from", quality: { kind: "color", color: "blue" } }),
    rider({ kind: "cast-draw", amount: 255 }),
    rider({ kind: "commander-cast-count-scry" }),
    restricted({ specialActions: ["turn-face-up"] }),
  ]) expect(playerRestrictedManaSpendSchema.parse(row)).toEqual(row);
  for (const row of [
    restricted({}), restricted({ makesSpellUncounterable: true }),
    restricted({ specialActions: ["foretell", "foretell"] }),
    restricted({ spellClauses: [{ maxManaValue: 256 }] }),
    restricted({ spellClauses: Array.from({ length: 33 }, () => ({})) }),
    restricted({ spendRider: { kind: { kind: "commander-entry-counters" }, spellClauses: [{}] } }),
    rider({ kind: "grant-riot", amount: 1 }), rider({ kind: "cast-scry", amount: 0 }),
    grant({ kind: "simple", keyword: "toxic" }),
    grant({ kind: "hexproof-from", quality: { kind: "color", color: "colourless" } }),
    ...[
      { flags: ["modified", "modified"] }, { manaValueMin: 0 },
      { color: { kind: "mask", anyOf: ["red", "red"] } },
      { color: { kind: "mask", noneOf: ["colourless"] } },
      { subtype: { kind: "aura", subtype: "extra" } },
    ].map(clause => grant({ kind: "protection-from", quality: { kind: "clause", clause } })),
  ]) expect(playerRestrictedManaSpendSchema.safeParse(row).success).toBe(false);
  expect(playerPaymentSchema.safeParse({ spend, restrictedMana: [
    restricted({ allowAnySpell: true }),
    restricted({ allowAnySpell: true, allowAnyAbility: false, spellClauses: [] }),
  ] }).success).toBe(false);
});

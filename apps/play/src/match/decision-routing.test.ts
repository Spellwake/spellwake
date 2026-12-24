import {
  playerStackEntrySchema, playerCastOfferSchema, playerCastKickerOfferSchema,
  playerCastSlotOfferSchema, playerCastModeOfferSchema, playerCastXOfferSchema, playerCastCostOptionSchema,
} from "@spellwake/application-contracts";
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { playerActionSchema, playerChoiceSchema, playerDomainSchema, playerPromptDomainSchema, playerPromptReplySchema } from "@spellwake/application-contracts";
import { decisionOwners } from "./decision-routing";

// Source-level tripwire only. Naming a variant proves neither reachability
// nor that all of its fields survive a round trip.
const read = (file: string) =>
  readFileSync(new URL("../../../../" + file, import.meta.url), "utf8")
    .replace(/\/\/[^\n]*/g, "");
const service = (file: string) => read("services/application/src/" + file);
const project = service("native_game/projection/decisions.rs");
const translate = service("native_game/translate.rs");
const decisions = service("player_wire/decisions.rs");
const actions = service("player_wire/actions.rs");
const engine = read("crates/engine/src/game.rs");

function variants(source: string, name: string) {
  const body = source.split("pub enum " + name + " {")[1]?.split("\n}")[0];
  if (!body) throw Error("Missing enum " + name);
  const names = Array.from(body.matchAll(/^    ([A-Z]\w*)\b/gm), match => match[1]!);
  if (!names.length) throw Error("No variants read for " + name);
  return names.sort();
}

function missing(source: string, name: string, consumer: string) {
  const referenced = new Set(Array.from(
    consumer.matchAll(new RegExp("\\b" + name + "::(\\w+)", "g")), m => m[1]!,
  ));
  return variants(source, name).filter(v => !referenced.has(v));
}

test("each native decision and nested prompt is projected and has a reply path", () => {
  expect(missing(engine, "RuleFrame", project)).toEqual([]);
  expect(missing(engine, "RuleFrame", translate)).toEqual([]);
  expect(missing(decisions, "PlayerPromptDomain", project)).toEqual([]);
  expect(missing(actions, "PlayerPromptReply", translate)).toEqual([]);
  expect(missing(actions, "PlayerAction", translate)).toEqual([]);
});

test("every engine command has a translator and every priority action has a producer", () => {
  expect(missing(engine, "GameCommand", translate)).toEqual([]);
  // Priority action production is owned by `crates/engine/src/decision_session` and
  // projected onto wire actions by `translate.rs` (`command_to_action` / `project_cast_*`).
  const engineSession = [
    read("crates/engine/src/decision_session.rs"),
    read("crates/engine/src/decision_session/priority.rs"),
    read("crates/engine/src/decision_session/priority/spells.rs"),
    read("crates/engine/src/decision_session/cast_variants.rs"),
    read("crates/engine/src/decision_session/prices.rs"),
    read("crates/engine/src/decision_session/mana_choices.rs"),
  ].join("\n");
  expect(missing(read("crates/engine/src/mana.rs"), "CastResource", engineSession)).toEqual([]);
  const reverseProject = translate.split("pub(super) fn project_hybrid_side")[1] ?? "";
  const producers = [service("native_game/legal_surface.rs"), reverseProject].join("\n");
  expect(missing(actions, "PlayerAction", producers)).toEqual(["Choose", "Concede", "Developer", "Pass"]);
  expect(missing(actions, "PlayerCastFace", producers)).toEqual([]);
  expect(missing(actions, "PlayerCastResource", producers)).toEqual([]);
  expect(missing(read("crates/engine/src/mana.rs"), "CastResource", translate)).toEqual([]);
});

test("audit new casting inputs separately from command dispatch", () => {
  const payment = read("crates/engine/src/mana.rs").split("pub struct CastingPayment {")[1]!.split("\n}")[0]!;
  const fields = Array.from(payment.matchAll(/^    pub (\w+):/gm), m => m[1]!);
  const inputs = [
    "splice", "hybrid_choices", "fixed_targets", "chosen_x", "modes", "permanent_targets",
    "slot_targets", "target_division", "graveyard_permission", "exile_cast_type",
    "alternative_cost_source", "use_alternative", "use_granted_flashback", "adventure",
    "split_half", "fused", "disturb", "modal_back", "prototype", "prepare", "additional",
    "sticker_kicker", "mana", "restricted_mana", "objects", "gift_recipient",
  ];
  const announced = [
    "chosen_creature_type", "static_optional_mana", "static_optional_life",
    "assist_player", "open_mana_window",
  ];
  expect(fields.sort()).toEqual([...inputs, ...announced, "assist_mana"].sort());
  for (const field of announced) {
    expect(translate.replace(/\s+/g, "")).toMatch(new RegExp("payment\\." + field + "\\s*(=|\\.insert)"));
  }
  expect(translate).not.toContain("payment.assist_mana =");
  expect(read("crates/engine/src/effects/rule_resume.rs")).toContain("payment.assist_mana =");
});

test("every Rust decision domain has a typed match owner", () => {
  const names = variants(decisions, "PlayerDomain").map(name =>
    name.replace(/([a-z])([A-Z])/g, "$1-$2").toLowerCase());
  expect(Object.keys(decisionOwners).sort()).toEqual(names.sort());
});

test("report any change to the currently dormant native decision paths", () => {
  // These legacy wire forms have UI support but no direct native producer.
  // Compare exact sets so newly live paths also require a round-trip review.
  expect(missing(decisions, "PlayerDomain", project)).toEqual(["CounterRemoval", "Distribution"]);
  expect(missing(actions, "PlayerChoice", translate)).toEqual(["CounterRemoval", "Distribution"]);
  expect(missing(service("player_wire/vocabulary.rs"), "DecisionKind", project)).toEqual([
    "AttackDirection", "CounterRemoval", "DamageRecipient", "Distribution", "PlaneswalkerType",
  ]);
});

// Compare field names, not only discriminants. A newly projected constraint
// must survive the strict client parser even if its decision kind is old.
type SchemaNode = {
  options?: SchemaNode[];
  shape?: Record<string, unknown> & { kind?: { value?: string; options?: string[] } };
};

function wireFields(source: string, name: string) {
  const rust = source.split("pub enum " + name + " {")[1]!.split("\n}")[0]!;
  const byName = new Map<string, string[]>();
  for (const match of rust.matchAll(/^    (\w+)(?: \{([^}]*)\}|,)/gm)) {
    const key = match[1]!.replace(/([a-z])([A-Z])/g, "$1-$2").toLowerCase();
    const fields = Array.from((match[2] ?? "").matchAll(/^        (\w+):/gm),
      m => m[1]!.replace(/_(\w)/g, (_, c: string) => c.toUpperCase()));
    byName.set(key, fields.sort());
  }
  expect(byName.size).toBe(variants(source, name).length);
  return byName;
}

function parsedFields(schema: unknown) {
  const byName = new Map<string, string[]>();
  function visit(node: SchemaNode) {
    if (node.options) return node.options.forEach(visit);
    if (!node.shape?.kind) throw Error("Expected a tagged schema");
    const fields = Object.keys(node.shape).filter(k => k !== "kind").sort();
    for (const key of node.shape.kind.options ?? [node.shape.kind.value!]) byName.set(key, fields);
  }
  visit(schema as SchemaNode);
  return byName;
}

for (const [source, name, schema] of [
  [decisions, "PlayerDomain", playerDomainSchema],
  [actions, "PlayerChoice", playerChoiceSchema],
  [actions, "PlayerAction", playerActionSchema],
  [decisions, "PlayerPromptDomain", playerPromptDomainSchema],
  [actions, "PlayerPromptReply", playerPromptReplySchema],
] as const) {
  test(name + " carries the same fields across the native and client boundary", () => {
    const expected = wireFields(source, name);
    const actual = parsedFields(schema);
    expect([...actual.keys()].sort()).toEqual([...expected.keys()].sort());
    const differences = [...expected].filter(([kind, fields]) =>
      fields.join(",") !== actual.get(kind)?.join(","));
    expect(differences.map(([kind, fields]) => ({
      kind, missing: fields.filter(f => !actual.get(kind)?.includes(f)),
      extra: actual.get(kind)?.filter(f => !fields.includes(f)),
    }))).toEqual([]);
  });
}

test("activation replies keep ordered slots and deduplicate only within each slot", () => {
  const target = { kind: "object" as const, handle: "permanent" };
  const action = {
    kind: "activate-permanent-targets" as const, ability: "ability", source: "source",
    targets: [], slotTargets: [[target], [], [target]], payment: null,
  };
  expect(playerActionSchema.parse(action)).toEqual(action);
  expect(playerActionSchema.safeParse({ ...action, slotTargets: [[target, target]] }).success).toBe(false);
});

const views = service("player_wire/views.rs");
for (const [name, schema] of [
  ["PlayerStackEntry", playerStackEntrySchema],
  ["PlayerCastOffer", playerCastOfferSchema],
  ["PlayerCastKickerOffer", playerCastKickerOfferSchema],
  ["PlayerCastSlotOffer", playerCastSlotOfferSchema],
  ["PlayerCastModeOffer", playerCastModeOfferSchema],
  ["PlayerCastXOffer", playerCastXOfferSchema],
  ["PlayerCastCostOption", playerCastCostOptionSchema],
] as const) {
  test(name + " fields match the strict client parser", () => {
    const body = views.split("pub struct " + name + " {")[1]!.split("\n}")[0]!;
    const fields = Array.from(body.matchAll(/^    pub (\w+):/gm),
      m => m[1]!.replace(/_(\w)/g, (_, c: string) => c.toUpperCase()));
    expect(Object.keys(schema.shape).sort()).toEqual(fields.sort());
  });
}

test("native batch preparation and database commit accept the same final actions", () => {
  const terminal = service("native_game/cast_batch.rs")
    .split("let valid = if step + 1 == originals.len() {")[1]!.split("} else {")[0]!;
  const kinds = Array.from(terminal.matchAll(/PlayerAction::(\w+)/g),
    m => m[1]!.replace(/([a-z])([A-Z])/g, "$1-$2").toLowerCase()).sort();
  const migration = read("services/application/supabase/migrations/20261220030000_native_batch_terminal_actions.sql");
  const list = migration.split("$actions$")[1]!;
  expect(Array.from(list.matchAll(/'([a-z-]+)'/g), m => m[1]!).sort()).toEqual(kinds);
  expect(migration).toContain("app.native_player_prepared_is_valid(");
  expect(migration).toContain("app.submit_native_player_cast_batch(");
});

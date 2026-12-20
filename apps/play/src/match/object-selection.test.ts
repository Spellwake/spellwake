import { expect, test } from "bun:test";
import { playerPromptDomainSchema, type PlayerObject } from "@spellwake/application-contracts";
import type { PromptSubDomain } from "./decision-drafts";
import { canSelectObject, selectionRules } from "./object-selection";
import { previewSnapshot } from "./preview-table";

type Prompt = PromptSubDomain<"objects">;
type Rule = NonNullable<Prompt["rules"]>[number];
const base = previewSnapshot(2).visibleObjects.find(o => o.identity.kind === "known" && o.publicProperties)!;
function card(handle: string, power: string, cardTypes: ("artifact" | "creature" | "land")[], currentNames: string[]): PlayerObject {
  if (base.identity.kind !== "known") throw new Error("Expected a visible card");
  return {
    ...base, handle, publicProperties: { ...base.publicProperties!, power, cardTypes },
    identity: { ...base.identity, currentNames },
  };
}
const cards = new Map([
  ["a", card("a", "3", ["creature", "artifact"], ["Bear", "Copy"])],
  ["b", card("b", "3", ["creature"], ["Copy"])],
  ["c", card("c", "-2", ["artifact"], ["Coin"])],
  ["d", card("d", "2", ["land"], [])],
]);
const prompt: Prompt = { kind: "objects", candidates: [...cards.keys()], minimum: "0", maximum: "4", hidden: false };
const check = (rule: Rule, selected: string) =>
  selectionRules({ ...prompt, rules: [rule] }, [...selected], cards).valid;

test("object choices check current overlapping names, type unions and full type assignment", () => {
  expect(check({ kind: "distinct-names" }, "ab")).toBe(false);
  expect(check({ kind: "distinct-names" }, "ad")).toBe(true);
  expect(check({ kind: "shared-card-type" }, "ab")).toBe(true);
  expect(check({ kind: "shared-card-type" }, "abc")).toBe(false);
  expect(check({ kind: "distinct-card-types" }, "ab")).toBe(true);
  expect(check({ kind: "distinct-card-types" }, "abc")).toBe(false);
  expect(check({ kind: "min-distinct-card-types", minimum: 2 }, "a")).toBe(true);
  expect(check({ kind: "min-distinct-card-types", minimum: 2 }, "b")).toBe(false);
});

test("signed power totals keep negative selections available", () => {
  expect(check({ kind: "distinct-powers" }, "ab")).toBe(false);
  expect(check({ kind: "max-total-power", maximum: "4" }, "ab")).toBe(false);
  expect(check({ kind: "max-total-power", maximum: "4" }, "abc")).toBe(true);
  expect(check({ kind: "min-total-power", minimum: "1" }, "")).toBe(false);
  expect(check({ kind: "min-total-power", minimum: "1" }, "ac")).toBe(true);
});

test("the picker blocks conflicting additions but allows removal and a single-choice replacement", () => {
  const names = { ...prompt, rules: [{ kind: "distinct-names" } as const] };
  expect(canSelectObject(names, ["a"], "b", cards)).toBe(false);
  expect(canSelectObject(names, ["a"], "a", cards)).toBe(true);
  expect(canSelectObject({ ...names, maximum: "1" }, ["a"], "b", cards)).toBe(true);
  expect(canSelectObject({ ...names, maximum: "0" }, [], "b", cards)).toBe(false);
  expect(canSelectObject({ ...names, hidden: true }, ["a"], "b", cards)).toBe(true);
  const mana = { ...prompt, rules: [{ kind: "distinct-mana-values" as const, values: ["1", "1", "3", "2"] }] };
  expect(canSelectObject(mana, ["b"], "a", cards)).toBe(false);
  expect(canSelectObject(mana, ["b"], "c", cards)).toBe(true);
});

test("partial selections can still satisfy type and signed power totals", () => {
  const types = { ...prompt, maximum: "2", rules: [{ kind: "min-distinct-card-types" as const, minimum: 2 }] };
  expect(canSelectObject(types, [], "b", cards)).toBe(true);
  expect(canSelectObject(types, ["b"], "a", cards)).toBe(true);
  const power = { ...prompt, maximum: "3", rules: [{ kind: "max-total-power" as const, maximum: "4" }] };
  expect(canSelectObject(power, ["a"], "b", cards)).toBe(true);
  expect(canSelectObject(power, ["a", "b"], "d", cards)).toBe(false);
  expect(canSelectObject(power, ["a", "b"], "c", cards)).toBe(true);
  expect(canSelectObject({ ...power, candidates: ["a", "b", "d"] }, ["a"], "b", cards)).toBe(false);
});

test("mana values follow candidate order and stay off private prompts", () => {
  const values = ["2", "3", "2", "9999999999999999999999"];
  expect(check({ kind: "distinct-mana-values", values }, "ca")).toBe(false);
  expect(check({ kind: "max-total-mana-value", values, maximum: 5 }, "ba")).toBe(true);
  expect(check({ kind: "max-total-mana-value", values, maximum: 5 }, "d")).toBe(false);
  const rules = [{ kind: "distinct-mana-values", values }];
  expect(playerPromptDomainSchema.safeParse({ ...prompt, rules }).success).toBe(true);
  expect(playerPromptDomainSchema.safeParse({ ...prompt, rules, hidden: true }).success).toBe(false);
  expect(playerPromptDomainSchema.safeParse({ ...prompt, rules, candidates: ["a"] }).success).toBe(false);
  expect(selectionRules({ ...prompt, hidden: true, rules: [{ kind: "distinct-names" }] },
    ["a", "b"], cards).valid).toBe(true);
});

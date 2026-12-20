import { expect, test } from "bun:test";
import { targetListView } from "./target-list";
import { copyTargets, tableOptions, permanentChoices } from "../routes/match/use-table-choice";

test("choosing a permanent by handle distinguishes identical names and never defaults", () => {
  const options = [
    { handle: "left", label: "Goblin", optionObject: "one" },
    { handle: "right", label: "Goblin", optionObject: "two" },
  ];
  const decision = { kind: "modes" as const, domain: { kind: "options" as const, query: null, options } };
  const binding = tableOptions(decision);
  expect(binding?.reply()).toBeNull();
  expect(binding?.reply({ kind: "object", handle: "two" })).toEqual({ kind: "option", option: "right" });
  options[0]!.optionObject = "two";
  expect(tableOptions(decision)).toBeNull();
  expect(tableOptions({ ...decision, domain: { ...decision.domain, options: [
    { handle: "mode", label: "Goblin" },
  ] } })).toBeNull();
});

test("a copied spell uses offered handles for retain and retarget, even with duplicate labels", () => {
  const first = { kind: "object", handle: "one" } as const;
  const second = { kind: "object", handle: "two" } as const;
  const options = [
    { handle: "b", label: "Elf", copyChoice: { kind: "change" as const, target: second } },
    { handle: "keep", label: "Original", copyChoice: { kind: "retain" as const } },
    { handle: "a", label: "Elf", copyChoice: { kind: "change" as const, target: first } },
  ];
  const decision = {
    kind: "copy-targets" as const, domain: { kind: "options" as const, query: null, options },
  };
  const copy = tableOptions(decision);
  expect(copy?.reply()).toEqual({ kind: "option", option: "keep" });
  expect(copy?.reply(first)).toEqual({ kind: "option", option: "a" });
  expect(copy?.reply(second)).toEqual({ kind: "option", option: "b" });
  expect(copy?.reply({ kind: "object", handle: "gone" })).toBeNull();
  options.splice(1, 1);
  expect(tableOptions(decision)?.reply()).toBeNull();
  expect(tableOptions({ ...decision, domain: { ...decision.domain, options: [
    ...options, { handle: "unmapped", label: "Elf" },
  ] } })).toBeNull();
});

test("a permanent-only trigger keeps its optional minimum and object reply on the table", () => {
  const domain = {kind: "objects" as const, objects: ["a", "b"], minimum: "0", maximum: "2"};
  expect(permanentChoices({kind: "modes", domain})).toBeNull();
  const trigger = permanentChoices({kind: "trigger-target", domain})!;
  expect(targetListView(trigger.domain, {chosen: [[]]}).reply).not.toBeNull();
  expect(trigger.reply([])).toEqual({kind: "objects", objects: []});
  expect(trigger.reply(["b", "a"])).toEqual({kind: "objects", objects: ["b", "a"]});
  const required = permanentChoices({kind: "trigger-target", domain: {...domain, minimum: "1"}})!;
  expect(targetListView(required.domain, {chosen: [[]]}).reply).toBeNull();
});

test("a copy replaces one occurrence and undo restores the engine's pending targets", () => {
  const retained = { kind: "seat" as const, seatId: "one" };
  const changed = { kind: "object" as const, handle: "creature" };
  const next = { kind: "stack" as const, handle: "spell" };
  const preview = { source: "original", index: 1, targets: [changed, retained, retained] };
  expect(copyTargets(preview, next)).toEqual([changed, next, retained]);
  expect(copyTargets(preview)).toEqual([changed, retained, retained]);
});

test("keeping a legend binds a single on-table object to its own conflict", () => {
  const choice = permanentChoices({ kind: "keep-legend", domain: {
    kind: "legend", conflicts: [{ conflict: "first", objects: ["a", "b"] }, { conflict: "other", objects: ["c", "d"] }],
  } })!;
  expect(choice.reply([])).toBeNull();
  expect(choice.reply(["c"])).toBeNull();
  expect(choice.reply(["a", "b"])).toBeNull();
  expect(choice.reply(["b"])).toEqual({ kind: "legend", conflict: "first", keep: "b" });
});

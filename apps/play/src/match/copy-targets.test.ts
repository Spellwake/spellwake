import { expect, test } from "bun:test";
import { tableOptions } from "../routes/match/use-table-choice";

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

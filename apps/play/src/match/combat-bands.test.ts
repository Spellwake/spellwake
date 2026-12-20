import { expect, test } from "bun:test";
import { attackBands, type AttackDomain, type AttackDraft } from "./combat-draft";

const battle = { kind: "object" as const, handle: "battle" };
const other = { kind: "object" as const, handle: "other" };
const elf = { "creature-subtype": "Elf" };
const domain: AttackDomain = {
  kind: "attackers",
  required: [],
  choices: [
    { attacker: "leader", banding: true, defenders: [battle] },
    { attacker: "companion", defenders: [battle] },
    { attacker: "loner", defenders: [other] },
    { attacker: "elf leader", bandQualities: [elf], bandsWithOther: [elf], defenders: [battle] },
    { attacker: "elf", bandQualities: [elf], defenders: [battle] },
  ],
};
const draft: AttackDraft = {
  pending: null,
  assigned: new Map(domain.choices.map(row => [row.attacker, row.defenders[0]!])),
};

test("only leaders can start a band and all members must attack the same defender", () => {
  const groups = (chosen: string[]) => attackBands(draft, domain, [], chosen);
  expect([...groups([]).offered]).toEqual(["leader", "elf leader"]);
  expect(groups(["leader"]).offered.has("companion")).toBeTrue();
  expect(groups(["leader"]).offered.has("loner")).toBeFalse();
  expect(groups(["leader", "companion"]).canForm).toBeTrue();
  expect(groups(["leader", "companion", "elf"]).canForm).toBeFalse();
  expect(groups(["elf leader"]).offered.has("elf")).toBeTrue();
  expect(groups(["elf leader"]).offered.has("companion")).toBeFalse();
});

test("several disjoint bands survive submission and invalidated groups are dropped", () => {
  const groups = [["leader", "companion"], ["elf leader", "elf"]];
  const ready = attackBands(draft, domain, groups, []);
  expect(ready.offered.size).toBe(0);
  expect(ready.assignments.map(row => "band" in row ? row.band : null)).toEqual([0, 0, null, 1, 1]);
  const assigned = new Map(draft.assigned);
  assigned.delete("companion");
  const changed = attackBands({ ...draft, assigned }, domain, groups, []);
  expect(changed.saved).toEqual([groups[1]!]);
  expect(changed.membership.has("leader")).toBeFalse();
});

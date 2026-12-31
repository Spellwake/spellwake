import { expect, test } from "bun:test";
import { decisionOrder, timestampNames, orderedSearchChoices, disclosedPrints, nameChoices, namePromptTitle, offeredNameChoices, orderTitle, secretCandidate } from "./decision-display";
import { matchPrint } from "./match-prints";

test("timestamp identities survive moves without reversing the submitted order", () => {
  const names = timestampNames(["a", "b", "c"], h => h === "b" ? "Elf" : "Goblin");
  expect(decisionOrder("timestamp-order", ["c", "b", "a"]).map(h => names.get(h)))
    .toEqual(["Goblin #2", "Elf", "Goblin #1"]);
});

test("library search keeps all ordered slots draggable when the filter changes", () => {
  const options = ["Island", "Mountain", "Forest", "Swamp"].map(label => ({ handle: label, label }));
  const sorted = orderedSearchChoices(options, ["Forest", "Island"], "swa");
  expect(sorted.map(o => o.label)).toEqual(["Forest", "Island", "Swamp"]);
  expect(orderedSearchChoices(options, [], "swa")).toEqual([options[3]!]);
});

test("a nonland name prompt checks the type of each face independently", () => {
  expect(nameChoices("Mountain", "Basic Land — Mountain", true)[0]?.excluded).toBe(true);
  expect(nameChoices("Mountain", "Basic Land — Mountain", false)[0]?.excluded).toBe(false);
  expect(nameChoices("Dryad // Sea", "Land Creature — Forest // Land", false, true)).toEqual([
    { label: "Dryad", excluded: false }, { label: "Sea", excluded: true },
  ]);
  expect(nameChoices("Unknown", undefined, false, true)[0]?.excluded).toBe(false);
  expect(nameChoices("Spell // Coast", "Instant // Land", true)).toEqual([
    { label: "Spell", excluded: false },
    { label: "Coast", excluded: true },
  ]);
});

test("same-cost prompts browse only public eligible faces and prioritize late exact hits", () => {
  const filter = { required: [], alternatives: ["Creature"], excluded: [], sameCostAsHost: true };
  expect(namePromptTitle(filter)).toBe("Name a creature card with the same mana cost");
  const allowed = [...Array.from({ length: 60 }, (_, i) => "Outsider " + i), "Outsider"];
  expect(offeredNameChoices(allowed, "").map((choice) => choice.label)).toEqual(allowed);
  expect(offeredNameChoices(allowed, " OUTSIDER ")[0]?.label).toBe("Outsider");
  expect(offeredNameChoices(allowed, "Wrong Color")).toEqual([]);
  expect(allowed.at(-1)).toBe("Outsider");
});

test("filtered names require every qualifier on the same face", () => {
  const filter = { required: ["Legendary", "Creature"], excluded: [], alternatives: [], manaValue: "2" };
  expect(namePromptTitle(filter)).toBe("Name a legendary creature card with mana value 2");
  const excluded = (line: string, value: number) =>
    nameChoices("Example", line, false, false, filter, value)[0]?.excluded;
  expect(excluded("Legendary Creature", 2)).toBe(false);
  expect(excluded("Legendary Creature", 1)).toBe(true);
  expect(excluded("Legendary Sorcery", 2)).toBe(true);
  expect(excluded("Creature", 2)).toBe(true);
  expect(nameChoices("A // B", "Legendary Artifact // Creature", false, false, filter, 2)
    .every(face => face.excluded)).toBe(true);
  const spells = { required: [], alternatives: ["Instant", "Sorcery"], excluded: ["Artifact"] };
  expect(nameChoices("A // B", "Instant // Artifact Sorcery", false, false, spells)).toEqual([
    { label: "A", excluded: false }, { label: "B", excluded: true },
  ]);
});

test("secret replies show a responder's own known hand without identifying blind picks", () => {
  const aura = { name: "Aura", src: "known-face", inHand: true };
  expect(secretCandidate(aura, 0)).toBe(aura);
  const top = { name: "Visible top", src: "looked-at", inHand: false, inspectedLibraryCard: true };
  expect(secretCandidate(top, 1)).toBe(top);
  expect(secretCandidate({ ...top, inspectedLibraryCard: false }, 1)).toEqual({
    name: "Hidden card 2",
    faceDown: true,
  });
  expect(secretCandidate(null, 2)).toEqual({
    name: "Hidden card 3",
    faceDown: true,
  });
  expect(secretCandidate({ ...aura, inHand: false }, 0)).toEqual({
    name: "Hidden card 1",
    faceDown: true,
  });
  expect(secretCandidate({ name: "Unconfirmed", src: "unknown" }, 1)).toEqual({
    name: "Hidden card 2",
    faceDown: true,
  });
});

test("library pictures are limited to offered labels and never match by position", () => {
  const printing = matchPrint({
    name: "Shown",
    externalPrintingRef: "12345678-1234-1234-1234-123456789abc",
    finish: "nonfoil",
  });
  if (!printing.url) throw new Error("Fixture requires a known print.");
  const prints = new Map([
    ["unseen", { ...printing, cardName: "Hidden", url: "hidden" }],
    ["visible", printing],
  ]);
  expect(disclosedPrints(prints, ["Shown", "Shown", "Unknown"])).toEqual(
    new Map([["Shown", printing.url]]),
  );
  expect(disclosedPrints(prints, [])).toEqual(new Map());
});

test("resolution order inverts exactly once for trigger pushes and never for physical piles", () => {
  const original = ["a", "b", "c"];
  expect(decisionOrder("order-triggers", ["b","c","a"], true)).toEqual(["b","c","a"]);
  expect(decisionOrder("order-triggers", original)).toEqual(["c", "b", "a"]);
  expect(decisionOrder("order-triggers", ["b", "c", "a"])).toEqual(["a", "c", "b"]);
  expect(decisionOrder("linked-return-order", original)).toEqual(["a", "b", "c"]);
  expect(decisionOrder("order-resolution-graveyard", original)).toEqual(["a", "b", "c"]);
  expect(original).toEqual(["a", "b", "c"]);
});

test("a library instruction takes precedence over the generic graveyard wire kind", () => {
  const subject = "Order these cards from top to bottom beneath your library.";
  expect(orderTitle("order-resolution-graveyard", subject)).toBe(subject);
  expect(orderTitle("order-graveyard")).toContain("graveyard");
  expect(orderTitle("timestamp-order")).toContain("timestamp");
});

import { expect, test } from "bun:test";
import { decisionOrder, disclosedPrints, nameChoices, orderTitle, secretCandidate } from "./decision-display";
import { matchPrint } from "./match-prints";

test("a nonland name prompt checks the type of each face independently", () => {
  expect(nameChoices("Mountain", "Basic Land — Mountain", true)[0]?.excluded).toBe(true);
  expect(nameChoices("Mountain", "Basic Land — Mountain", false)[0]?.excluded).toBe(false);
  expect(nameChoices("Spell // Coast", "Instant // Land", true)).toEqual([
    { label: "Spell", excluded: false },
    { label: "Coast", excluded: true },
  ]);
});

test("secret replies show a responder's own known hand without identifying blind picks", () => {
  const aura = { name: "Aura", src: "known-face", inHand: true };
  expect(secretCandidate(aura, 0)).toBe(aura);
  expect(secretCandidate(null, 2)).toEqual({ name: "Hidden card 3" });
  expect(secretCandidate({ ...aura, inHand: false }, 0)).toEqual({ name: "Hidden card 1" });
  expect(secretCandidate({ name: "Unconfirmed", src: "unknown" }, 1)).toEqual({ name: "Hidden card 2" });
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

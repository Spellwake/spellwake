import { expect, test } from "bun:test";
import { printedModeLabels, promptModeLabels } from "./cast-mode-labels";

test("filtered prompts show the original printed effects, including skipped positions", () => {
  const rules = "Choose one —\n• Destroy target creature.\n• Add {U}.\n• Draw a card.";
  const options = [{ label: "Mode 3" }, { label: "Mode 2" }];
  expect(promptModeLabels(rules, options)).toEqual(["Draw a card.", "Add {U}."]);
  expect(promptModeLabels(rules, [{ label: "Mode 2" }])).toEqual(["Add {U}."]);
  for (const label of ["Mode 0", "Mode 4", "Pay", "Mode 3"]) {
    expect(promptModeLabels(rules, [{ label: "Mode 3" }, { label }])).toBeUndefined();
  }
  expect(promptModeLabels(rules + "\nAgain —\n• Scry 1.", options)).toBeUndefined();
  expect(promptModeLabels(undefined, options)).toBeUndefined();
});

test("printed effects follow their original mode index, not offer order", () => {
  const text = "Choose one —\n• First effect.\n• Add {U}.";
  const modes = [{ index: 1 }, { index: 0 }];
  expect(printedModeLabels(text, modes).get(1)).toBe("Add {U}.");
  expect(printedModeLabels(text, modes.slice(0, 1)).size).toBe(0);
  expect(printedModeLabels(text, [{ index: 2 }, { index: 0 }]).size).toBe(0);
  expect(printedModeLabels(undefined, modes).size).toBe(0);
});

import { expect, test } from "bun:test";
import { printedModeLabels } from "./cast-mode-labels";

test("printed effects follow their original mode index, not offer order", () => {
  const text = "Choose one —\n• First effect.\n• Add {U}.";
  const modes = [{ index: 1 }, { index: 0 }];
  expect(printedModeLabels(text, modes).get(1)).toBe("Add {U}.");
  expect(printedModeLabels(text, modes.slice(0, 1)).size).toBe(0);
  expect(printedModeLabels(text, [{ index: 2 }, { index: 0 }]).size).toBe(0);
  expect(printedModeLabels(undefined, modes).size).toBe(0);
});

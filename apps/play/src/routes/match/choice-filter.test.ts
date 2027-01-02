import { describe, expect, test } from "bun:test";
import { filterChoices } from "./choice-filter";

const labels = (query: string, ...names: string[]) =>
  filterChoices(names.map((label) => ({ label })), query).map(({ label }) => label);

describe("choice filter", () => {
  test("an empty query keeps the offered order", () => {
    expect(labels("  ", "Zombie", "Ape")).toEqual(["Zombie", "Ape"]);
  });
  test("names that start with the query lead, then later words, then the rest", () => {
    expect(labels("el", "Camel", "Time Lord Elder", "Elk", "Elf")).toEqual([
      "Elk", "Elf", "Time Lord Elder", "Camel",
    ]);
  });
  test("case and accents do not hide a match", () => {
    expect(labels("LHURG", "Lhurgoyf", "Goblin")).toEqual(["Lhurgoyf"]);
    expect(labels("dandan", "Dandân")).toEqual(["Dandân"]);
  });
  test("nothing matches", () => {
    expect(labels("xyz", "Elf")).toEqual([]);
  });
});
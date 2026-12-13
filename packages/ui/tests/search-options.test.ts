import { describe, expect, test } from "bun:test";
import {
  filterSelectOptions,
  isLongOptionList,
} from "../src/select-menu/search-options";

describe("single-select search", () => {
  test("switches at ten choices", () => {
    expect(isLongOptionList(9)).toBe(false);
    expect(isLongOptionList(10)).toBe(true);
  });

  test("ranks an exact alias ahead of partial label matches", () => {
    const commander = { value: "fmt1", label: "Commander", keywords: "edh" };
    const predh = { value: "fmt2", label: "PreDH" };
    expect(filterSelectOptions([predh, commander], "EDH")).toEqual([
      commander,
      predh,
    ]);
  });

  test("searches names and keywords across scripts without matching opaque values", () => {
    const set = { value: "hidden", label: "Café Prerelease", keywords: "ABC 012" };
    const tag = { value: "tag", label: "東京" };
    const rows = [set, tag];
    expect(filterSelectOptions(rows, "  ")).toBe(rows);
    expect(filterSelectOptions(rows, "hidden")).toEqual([]);
    expect(filterSelectOptions(rows, "abc cafe 012")).toEqual([set]);
    expect(filterSelectOptions(rows, "pre-release")).toEqual([set]);
    expect(filterSelectOptions(rows, "東京")).toEqual([tag]);
  });

  test("keeps commands in order after matches and in the empty state", () => {
    const edit = { value: "edit", label: "Edit", action: true };
    const create = { value: "create", label: "Create", action: true };
    const item = { value: "1", label: "Wilds" };
    const rows = [item, edit, create];
    expect(filterSelectOptions(rows, "wild")).toEqual(rows);
    expect(filterSelectOptions(rows, "no match")).toEqual([edit, create]);
  });
});

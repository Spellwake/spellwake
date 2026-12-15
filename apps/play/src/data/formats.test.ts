import { describe, expect, test } from "bun:test";
import {
  CONSTRUCTED_FORMAT_NAMES,
  filterFormatsByScope,
  formatOption,
  isConstructedFormat,
  isLimitedFormat,
} from "./formats";

describe("format classification", () => {
  test("format aliases preserve name and ID selections", () => {
    expect(formatOption("Commander", "fmt-1")).toEqual({
      value: "fmt-1",
      label: "Commander",
      keywords: "edh",
    });
    expect(formatOption("Canadian Highlander").keywords).toContain("canlander");
    expect(formatOption("Pauper Commander").value).toBe("Pauper Commander");
  });


  test("classifies Draft and Sealed as limited, never constructed", () => {
    expect(isLimitedFormat("Draft")).toBe(true);
    expect(isLimitedFormat("Sealed")).toBe(true);
    expect(isLimitedFormat({ name: "Draft", key: "draft" })).toBe(true);
    expect(isConstructedFormat("Draft")).toBe(false);
    expect(isConstructedFormat("Sealed")).toBe(false);
  });

  test("excludes Arena-only digital formats from constructed and all scopes", () => {
    for (const digital of ["Alchemy", "Historic", "Timeless", "Brawl"]) {
      expect(isConstructedFormat(digital)).toBe(false);
    }
  });

  test("filters formats by constructed, limited, and all scopes", () => {
    const sample = [
      { id: "1", name: "Standard" },
      { id: "2", name: "Commander" },
      { id: "3", name: "Draft" },
      { id: "4", name: "Sealed" },
      { id: "5", name: "Alchemy" },
    ];
    expect(
      filterFormatsByScope(sample, "constructed").map((f) => f.name),
    ).toEqual(["Standard", "Commander"]);
    expect(filterFormatsByScope(sample, "limited").map((f) => f.name)).toEqual([
      "Draft",
      "Sealed",
    ]);
    expect(filterFormatsByScope(sample, "all").map((f) => f.name)).toEqual([
      "Standard",
      "Commander",
      "Draft",
      "Sealed",
    ]);
  });

  test("canonical constructed catalog contains only constructed formats including Tiny Leaders Reborn", () => {
    expect(CONSTRUCTED_FORMAT_NAMES).toContain("Tiny Leaders Reborn");
    for (const name of CONSTRUCTED_FORMAT_NAMES) {
      expect(isConstructedFormat(name)).toBe(true);
      expect(isLimitedFormat(name)).toBe(false);
    }
  });
});

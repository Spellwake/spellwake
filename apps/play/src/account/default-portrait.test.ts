import { describe, expect, test } from "bun:test";
import {
  CURATED_DEFAULT_PORTRAIT_PRINTINGS,
  defaultPortraitForSeed,
} from "./default-portrait";

describe("default-portrait", () => {
  test("pool contains 48 unique valid UUIDs", () => {
    expect(CURATED_DEFAULT_PORTRAIT_PRINTINGS.length).toBe(48);
    const unique = new Set(CURATED_DEFAULT_PORTRAIT_PRINTINGS);
    expect(unique.size).toBe(48);
    for (const id of CURATED_DEFAULT_PORTRAIT_PRINTINGS) {
      expect(id).toMatch(
        /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/,
      );
    }
  });

  test("resolves deterministically across case/whitespace and distributes distinct accounts", () => {
    const a1 = defaultPortraitForSeed("550e8400-e29b-41d4-a716-446655440001");
    const a2 = defaultPortraitForSeed(" 550E8400-E29B-41D4-A716-446655440001 ");
    expect(a1).toEqual(a2);
    expect(a1.artUrl).toContain("https://cards.scryfall.io/art_crop/front/");

    const urls = new Set<string>();
    for (let i = 0; i < 30; i += 1) {
      urls.add(defaultPortraitForSeed(`account-${i}`).artUrl);
    }
    expect(urls.size).toBeGreaterThanOrEqual(15);
  });

  test("handles empty or null seeds safely", () => {
    const fallback = defaultPortraitForSeed(null);
    expect(fallback.artUrl).toBe(defaultPortraitForSeed("").artUrl);
    expect(fallback.crop).toEqual({ x: 0.5, y: 0.5, scale: 1 });
  });
});

import { describe, expect, test } from "bun:test";
import { resolveSleeveFinish } from "./card-backs";

describe("resolveSleeveFinish", () => {
  test("returns smooth for glossy, mirror, holo film, and rigid toploader sleeves", () => {
    expect(resolveSleeveFinish("store-sleeve-blood-red-orig-gloss")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-blood-ruby-mirror-gloss")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-prismatic-holo-film")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-clear-rigid-toploader")).toBe("smooth");
    expect(resolveSleeveFinish("custom-smooth-sleeve")).toBe("smooth");
  });

  test("returns matte for matte sleeves and default fallback", () => {
    expect(resolveSleeveFinish(null)).toBe("matte");
    expect(resolveSleeveFinish(undefined)).toBe("matte");
    expect(resolveSleeveFinish("preview-sleeve-classic")).toBe("matte");
    expect(resolveSleeveFinish("default-sleeve-midnight-solid-matte")).toBe("matte");
    expect(resolveSleeveFinish("store-sleeve-emerald-dual-matte")).toBe("matte");
    expect(resolveSleeveFinish("patreon-01-initiate-sleeve")).toBe("matte");
  });
});

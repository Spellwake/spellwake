import { describe, expect, test } from "bun:test";
import { MAGIC_CARD_BACK_ID, resolveSleeveFinish } from "./card-backs";
import {
  CLASSIC_SOLID_SLEEVE_COLORS,
  LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS,
  LOCKED_SLEEVE_AND_BACK_SPECS,
  resolveSleeve3DSpec,
} from "./sleeve-catalog";

describe("resolveSleeveFinish", () => {
  test("returns smooth for glossy, mirror, holo film, and rigid toploader sleeves", () => {
    expect(resolveSleeveFinish("default-sleeve-midnight-gloss")).toBe("smooth");
    expect(resolveSleeveFinish("default-sleeve-charcoal-gloss")).toBe("smooth");
    expect(resolveSleeveFinish("store-solid-blood-red-gloss")).toBe("smooth");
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
    expect(resolveSleeveFinish("store-solid-royal-sapphire-matte")).toBe("matte");
    expect(resolveSleeveFinish("store-sleeve-emerald-dual-matte")).toBe("matte");
    expect(resolveSleeveFinish("patreon-01-initiate-sleeve")).toBe("matte");
  });
});

describe("locked 37-item sleeve and card back catalog", () => {
  test("contains all 37 locked items with expected free defaults and pricing", () => {
    expect(CLASSIC_SOLID_SLEEVE_COLORS).toHaveLength(12);
    expect(LOCKED_SLEEVE_AND_BACK_SPECS).toHaveLength(37);
    expect(LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS).toHaveLength(37);

    const freeItems = LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS.filter((i) => i.isOwned);
    expect(freeItems).toHaveLength(6);
    expect(freeItems.filter((i) => i.kind === "sleeve")).toHaveLength(4);
    expect(freeItems.filter((i) => i.kind === "back")).toHaveLength(2);

    const solidItems = LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS.filter(
      (i) => i.badge === "Classic Colors",
    );
    expect(solidItems).toHaveLength(24);
    for (const item of solidItems) {
      expect(item.price).toBe("$0.49");
    }

    const gildedBack = LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS.find(
      (i) => i.id === "store-back-spellwake-gilded-obsidian",
    );
    expect(gildedBack?.kind).toBe("back");
    expect(gildedBack?.price).toBe("$1.99");
    expect(gildedBack?.isSold).toBe(true);
  });

  test("resolves canonical IDs and legacy aliases", () => {
    expect(resolveSleeve3DSpec("preview-sleeve-classic")?.finishKind).toBe(
      "midnight-default-matte",
    );
    expect(resolveSleeve3DSpec("store-sleeve-blood-red-orig-gloss")?.id).toBe(
      "store-solid-blood-red-gloss",
    );
    expect(resolveSleeve3DSpec(MAGIC_CARD_BACK_ID)?.id).toBe(
      "preview-back-magic",
    );
    expect(resolveSleeve3DSpec("store-sleeve-clear-rigid-toploader")?.finishKind).toBe(
      "clear-rigid-toploader",
    );
    expect(resolveSleeve3DSpec(null)).toBeNull();
  });
});

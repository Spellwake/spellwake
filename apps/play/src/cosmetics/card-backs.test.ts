import { describe, expect, test } from "bun:test";
import { MAGIC_CARD_BACK_ID, resolveSleeveFinish } from "./card-backs";
import {
  CLASSIC_SOLID_SLEEVE_COLORS,
  LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS,
  LOCKED_SLEEVE_AND_BACK_SPECS,
  PATREON_SLEEVE_AND_BACK_SPECS,
  resolveSleeve3DSpec,
} from "./sleeve-catalog";

describe("resolveSleeveFinish", () => {
  test("returns smooth for glossy, lacquer, stained glass, nacre, and rigid toploader sleeves", () => {
    expect(resolveSleeveFinish("default-sleeve-midnight-gloss")).toBe("smooth");
    expect(resolveSleeveFinish("default-sleeve-charcoal-gloss")).toBe("smooth");
    expect(resolveSleeveFinish("store-solid-blood-red-gloss")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-blood-red-orig-gloss")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-blood-ruby-lacquer")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-cathedral-stained")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-opaline-nacre")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-blood-ruby-mirror-gloss")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-prismatic-holo-film")).toBe("smooth");
    expect(resolveSleeveFinish("store-sleeve-clear-rigid-toploader")).toBe("smooth");
    expect(resolveSleeveFinish("patreon-03-mage-sleeve")).toBe("smooth");
    expect(resolveSleeveFinish("custom-smooth-sleeve")).toBe("smooth");
  });

  test("returns matte for matte sleeves and default fallback", () => {
    expect(resolveSleeveFinish(null)).toBe("matte");
    expect(resolveSleeveFinish(undefined)).toBe("matte");
    expect(resolveSleeveFinish("preview-sleeve-classic")).toBe("matte");
    expect(resolveSleeveFinish("default-sleeve-midnight-solid-matte")).toBe("matte");
    expect(resolveSleeveFinish("store-solid-royal-sapphire-matte")).toBe("matte");
    expect(resolveSleeveFinish("store-sleeve-celestial-astrolabe")).toBe("matte");
    expect(resolveSleeveFinish("store-sleeve-obsidian-kintsugi")).toBe("matte");
    expect(resolveSleeveFinish("store-sleeve-verdant-sanctuary")).toBe("matte");
    expect(resolveSleeveFinish("store-sleeve-emerald-dual-matte")).toBe("matte");
    expect(resolveSleeveFinish("patreon-01-initiate-sleeve")).toBe("matte");
    expect(resolveSleeveFinish("patreon-02-adept-sleeve")).toBe("matte");
    expect(resolveSleeveFinish("patreon-04-archmage-sleeve")).toBe("matte");
    expect(resolveSleeveFinish("patreon-05-benefactor-sleeve")).toBe("matte");
  });
});

describe("locked 43-item store catalog + 10 Patreon exclusives", () => {
  test("contains all 43 store/default items plus 10 Patreon exclusive specs", () => {
    expect(CLASSIC_SOLID_SLEEVE_COLORS).toHaveLength(12);
    expect(LOCKED_SLEEVE_AND_BACK_SPECS).toHaveLength(43);
    expect(LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS).toHaveLength(43);
    expect(PATREON_SLEEVE_AND_BACK_SPECS).toHaveLength(10);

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

    const premiumPbrSpecs = LOCKED_SLEEVE_AND_BACK_SPECS.filter(
      (s) => s.finishKind === "premium-pbr",
    );
    expect(premiumPbrSpecs).toHaveLength(11);
    expect(premiumPbrSpecs.map((s) => s.premiumSlug)).toEqual([
      "ruby_mirror_gloss",
      "emerald_dual_matte",
      "gunmetal_brass",
      "prismatic_holo",
      "gilded_foil_obsidian",
      "celestial_astrolabe",
      "blood_ruby_lacquer",
      "obsidian_kintsugi",
      "cathedral_stained",
      "verdant_sanctuary",
      "opaline_nacre",
    ]);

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
    expect(resolveSleeve3DSpec("store-sleeve-blood-ruby-mirror-gloss")?.premiumSlug).toBe(
      "ruby_mirror_gloss",
    );
    expect(resolveSleeve3DSpec("store-sleeve-emerald-dual-matte")?.premiumSlug).toBe(
      "emerald_dual_matte",
    );
    expect(resolveSleeve3DSpec("store-sleeve-brushed-gunmetal-brass")?.premiumSlug).toBe(
      "gunmetal_brass",
    );
    expect(resolveSleeve3DSpec("store-sleeve-prismatic-holo-film")?.premiumSlug).toBe(
      "prismatic_holo",
    );
    expect(resolveSleeve3DSpec("store-sleeve-gilded-foil-stamped")?.premiumSlug).toBe(
      "gilded_foil_obsidian",
    );
    expect(resolveSleeve3DSpec("store-sleeve-opaline-nacre")?.price).toBe("$4.99");
    expect(resolveSleeve3DSpec(MAGIC_CARD_BACK_ID)?.id).toBe(
      "preview-back-magic",
    );
    expect(resolveSleeve3DSpec("store-sleeve-clear-rigid-toploader")?.finishKind).toBe(
      "clear-rigid-toploader",
    );
    // All 10 Patreon exclusive sleeves & card backs resolve by DB UUID and asset_ref
    for (const [uuid, id] of [
      ["e0000006-0001-4000-8000-000000000001", "patreon-01-initiate-sleeve"],
      ["e0000006-0001-4000-8000-000000000002", "patreon-01-initiate-back"],
      ["e0000006-0001-4000-8000-000000000005", "patreon-02-adept-sleeve"],
      ["e0000006-0001-4000-8000-000000000006", "patreon-02-adept-back"],
      ["e0000006-0001-4000-8000-000000000009", "patreon-03-mage-sleeve"],
      ["e0000006-0001-4000-8000-000000000010", "patreon-03-mage-back"],
      ["e0000006-0001-4000-8000-000000000013", "patreon-04-archmage-sleeve"],
      ["e0000006-0001-4000-8000-000000000014", "patreon-04-archmage-back"],
      ["e0000006-0001-4000-8000-000000000017", "patreon-05-benefactor-sleeve"],
      ["e0000006-0001-4000-8000-000000000018", "patreon-05-benefactor-back"],
    ] as const) {
      expect(resolveSleeve3DSpec(uuid)?.id).toBe(id);
      expect(resolveSleeve3DSpec(id)?.id).toBe(id);
    }
    expect(resolveSleeve3DSpec(null)).toBeNull();
  });

  test("resolves all 5 Patreon tier sleeves and 5 Patreon tier card backs cleanly", () => {
    const patreonSleeves = [
      ["patreon-01-initiate-sleeve", "patreon-01-initiate", "Patreon Tier I"],
      ["patreon-02-adept-sleeve", "patreon-02-adept", "Patreon Tier II"],
      ["patreon-03-mage-sleeve", "patreon-03-mage", "Patreon Tier III"],
      ["patreon-04-archmage-sleeve", "patreon-04-archmage", "Patreon Tier IV"],
      ["patreon-05-benefactor-sleeve", "patreon-05-benefactor", "Patreon Tier V"],
    ] as const;

    for (const [id, tier, badge] of patreonSleeves) {
      const spec = resolveSleeve3DSpec(id);
      expect(spec).not.toBeNull();
      expect(spec?.finishKind).toBe("patreon-procedural");
      expect(spec?.patreonTier).toBe(tier);
      expect(spec?.category).toBe("Patreon Sleeve");
      expect(spec?.price).toBe(badge);
      expect(LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS.find((i) => i.id === id)).toBeUndefined();
    }

    const patreonBacks = [
      ["patreon-01-initiate-back", "patreon-01-initiate", "Patreon Tier I"],
      ["patreon-02-adept-back", "patreon-02-adept", "Patreon Tier II"],
      ["patreon-03-mage-back", "patreon-03-mage", "Patreon Tier III"],
      ["patreon-04-archmage-back", "patreon-04-archmage", "Patreon Tier IV"],
      ["patreon-05-benefactor-back", "patreon-05-benefactor", "Patreon Tier V"],
    ] as const;

    for (const [id, tier, badge] of patreonBacks) {
      const spec = resolveSleeve3DSpec(id);
      expect(spec).not.toBeNull();
      expect(spec?.finishKind).toBe("bare-card");
      expect(spec?.patreonTier).toBe(tier);
      expect(spec?.defaultBackStyle).toBe(tier);
      expect(spec?.category).toBe("Patreon Card Back");
      expect(spec?.price).toBe(badge);
      expect(LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS.find((i) => i.id === id)).toBeUndefined();
    }
  });
});

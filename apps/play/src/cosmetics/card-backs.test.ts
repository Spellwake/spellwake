import { describe, expect, test } from "bun:test";
import { cardBackPrintAssets, isCardBackPrint, printPaths } from "@spellwake/game-scene/card-back-prints";
import { MAGIC_CARD_BACK_ID, resolveSleeveFinish } from "./card-backs";
import {
  CLASSIC_SOLID_SLEEVE_COLORS,
  LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS,
  LOCKED_SLEEVE_AND_BACK_SPECS,
  PATREON_SLEEVE_AND_BACK_SPECS,
  resolveSleeve3DSpec,
  resolveDeckSleeve,
  STORE_SLEEVE_AND_BACK_CANONICAL_IDS,
} from "./sleeve-catalog";

describe("equipped reverses", () => {
  test("46 sleeves cover 18 backs except for the transparent holder", () => {
    const specs = [...LOCKED_SLEEVE_AND_BACK_SPECS, ...PATREON_SLEEVE_AND_BACK_SPECS];
    const sleeves = specs.filter((spec) => spec.finishKind !== "bare-card");
    const backs = specs.filter((spec) => spec.finishKind === "bare-card");
    expect(sleeves).toHaveLength(46);
    expect(backs).toHaveLength(18);
    for (const back of backs) {
      expect(resolveDeckSleeve({ sleeveId: null, backId: back.id })).toBe(back);
      for (const sleeve of sleeves) {
        const visible = resolveDeckSleeve({ sleeveId: sleeve.id, backId: back.id });
        expect(visible).toBe(sleeve.finishKind === "clear-rigid-toploader" ? back : sleeve);
      }
    }
  });

  test("rainbow glass retains its UUID and the rose window is a separate listing", async () => {
    const sql = await Bun.file(new URL(
      "../../../../services/application/supabase/migrations/20261215100000_premium_glass_sleeves.sql",
      import.meta.url,
    )).text();
    for (const [suffix, slug, name] of [
      ["035", "prism_mosaic", "Prism Mosaic"],
      ["051", "cathedral_stained", "Cathedral Stained Glass"],
    ] as const) {
      const uuid = "e0000005-0001-4000-8000-000000000" + suffix;
      const spec = resolveSleeve3DSpec(uuid)!;
      expect(spec).toMatchObject({ name, premiumSlug: slug, price: "$4.49" });
      expect(resolveSleeveFinish(spec.id)).toBe("smooth");
      expect(resolveDeckSleeve({ sleeveId: uuid, backId: null })).toBe(spec);
      for (const value of [uuid, spec.id, name, spec.notes!]) expect(sql).toContain(value);
    }
    expect(sql).toContain("449, 'mythic'");
    expect(resolveSleeve3DSpec("e0000005-0001-4000-8000-000000000038")).toBeNull();
  });

  test("the 37 paid UUIDs match the canonical store migration", async () => {
    const migration = new URL(
      "../../../../services/application/supabase/migrations/20261206000500_seed_store_cosmetics_and_clean_titles.sql",
      import.meta.url,
    );
    const seed = await Bun.file(migration).text();
    const rows = [...seed.matchAll(/'([a-f0-9-]{36})', '(?:sleeve|back)', '([^']+)'/g)];
    expect(rows).toHaveLength(37);
    for (const [, uuid, asset] of rows) {
      expect(resolveSleeve3DSpec(uuid)?.id).toBe(asset);
    }
  });

  test("printed store backs match their listings and every packaged paper map", async () => {
    const seed = await Bun.file(new URL(
      "../../../../services/application/supabase/migrations/20261213130000_printed_card_backs.sql",
      import.meta.url,
    )).text();
    const prints = LOCKED_SLEEVE_AND_BACK_SPECS.filter((spec) => isCardBackPrint(spec.defaultBackStyle));
    expect(prints).toHaveLength(10);
    const ids = Object.values(STORE_SLEEVE_AND_BACK_CANONICAL_IDS);
    expect(new Set(ids).size).toBe(48);
    const assets = new Set<string>();
    const tiers: Record<string, string> = { "$1.49": "uncommon", "$1.99": "rare", "$2.49": "mythic" };
    for (const spec of prints) {
      const slug = spec.defaultBackStyle;
      if (!isCardBackPrint(slug)) throw new Error(spec.id);
      const uuid = STORE_SLEEVE_AND_BACK_CANONICAL_IDS[spec.id];
      expect(resolveSleeve3DSpec(uuid)).toBe(spec);
      expect(spec.id).toBe(`store-back-${slug}`);
      const cents = Math.round(Number(spec.price.slice(1)) * 100);
      expect(seed.replace(/\s+/g, " ")).toContain(
        `('${uuid}', 'back', '${spec.id}', 'active', false, '${spec.name}', '${spec.name}', '${spec.notes}', ${cents}, '${tiers[spec.price]}')`,
      );
      const paths = printPaths(slug);
      assets.add(paths.color).add(paths.normal).add(paths.roughness);
    }
    expect(assets.size).toBe(16);
    expect(assets).toEqual(new Set(cardBackPrintAssets));
  });

  test("database IDs retain their own finish and invalid choices never borrow another back", () => {
    for (const [id, uuid] of Object.entries(STORE_SLEEVE_AND_BACK_CANONICAL_IDS)) {
      expect(resolveSleeve3DSpec(uuid)?.id).toBe(id);
    }
    expect(resolveSleeve3DSpec("00000000-0000-4000-8000-000000000001")?.id)
      .toBe("preview-back-classic");
    for (const backId of [null, "unregistered", "preview-sleeve-classic", "classic-magic-missing"]) {
      expect(resolveDeckSleeve({ sleeveId: null, backId })).toBeNull();
      expect(resolveDeckSleeve({ sleeveId: "store-sleeve-clear-rigid-toploader", backId })).toBeNull();
    }
    for (const sleeveId of ["missing", "preview-back-classic", "old-midnight-gloss"]) {
      expect(resolveDeckSleeve({ sleeveId, backId: MAGIC_CARD_BACK_ID })).toBeNull();
    }
  });
});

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

describe("locked 54-item store catalog + 10 Patreon exclusives", () => {
  test("contains all 54 store/default items plus 10 Patreon exclusive specs", () => {
    expect(CLASSIC_SOLID_SLEEVE_COLORS).toHaveLength(12);
    expect(LOCKED_SLEEVE_AND_BACK_SPECS).toHaveLength(54);
    expect(LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS).toHaveLength(54);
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
    expect(premiumPbrSpecs).toHaveLength(12);
    expect(premiumPbrSpecs.map((s) => s.premiumSlug)).toEqual([
      "ruby_mirror_gloss",
      "emerald_dual_matte",
      "gunmetal_brass",
      "prismatic_holo",
      "gilded_foil_obsidian",
      "celestial_astrolabe",
      "blood_ruby_lacquer",
      "obsidian_kintsugi",
      "prism_mosaic",
      "verdant_sanctuary",
      "opaline_nacre",
      "cathedral_stained",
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
      expect(spec?.finishKind).toBe("patreon-print");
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

import { describe, expect, test } from "bun:test";
import { hasCollectorPrint } from "./collector-playmats";
import {
  ALL_PLAYMATS,
  ART_PLAYMATS,
  BRAND_PLAYMATS,
  FEATURED_STORE_PLAYMATS,
  MATERIAL_PLAYMATS,
  PATREON_PLAYMATS,
  PLAYMAT_ART_ASSET_PATHS,
  buildBrandPlaymatSvg,
  resolvePlaymat,
  resolvePlaymatPbrProfile,
} from "./playmats";

describe("playmats catalogue", () => {
  test("contains all 60 approved playmats across brand, material, art, patreon, and featured store groups", () => {
    expect(BRAND_PLAYMATS).toHaveLength(18);
    expect(MATERIAL_PLAYMATS).toHaveLength(14);
    expect(ART_PLAYMATS).toHaveLength(21);
    expect(PATREON_PLAYMATS).toHaveLength(5);
    expect(FEATURED_STORE_PLAYMATS).toHaveLength(2);
    expect(ALL_PLAYMATS).toHaveLength(60);
    expect(PLAYMAT_ART_ASSET_PATHS).toHaveLength(21);
  });

  test("matches physical edges to surface maps across the whole catalogue", () => {
    const counts = { merrowed: 0, none: 0, saddle: 0 };
    for (const mat of ALL_PLAYMATS) {
      const edge = mat.edge.kind;
      counts[edge]++;
      expect(resolvePlaymatPbrProfile(mat).edge).toBe(edge === "none" ? null : `pm_edge_${edge}`);
    }
    expect(counts).toEqual({ merrowed: 45, none: 12, saddle: 3 });
  });

  test("has unique slugs, canonical UUIDs, preview IDs, and asset refs", () => {
    const slugs = new Set(ALL_PLAYMATS.map((m) => m.slug));
    const ids = new Set(ALL_PLAYMATS.map((m) => m.canonicalId));
    const previews = new Set(ALL_PLAYMATS.map((m) => m.previewId));
    const refs = new Set(ALL_PLAYMATS.map((m) => m.assetRef));
    expect(slugs.size).toBe(60);
    expect(ids.size).toBe(60);
    expect(previews.size).toBe(60);
    expect(refs.size).toBe(60);
  });

  test("prices every store playmat between $0.99 and $4.99 and marks Patreon playmats exclusive", () => {
    for (const mat of ALL_PLAYMATS) {
      if (mat.group === "patreon") {
        expect(mat.priceCents).toBeNull();
        expect(mat.priceLabel).toMatch(/^Patreon Tier (I|II|III|IV|V)$/);
      } else {
        expect(mat.priceCents).toBeGreaterThanOrEqual(99);
        expect(mat.priceCents).toBeLessThanOrEqual(499);
        expect(mat.priceLabel).toBe("$" + (mat.priceCents! / 100).toFixed(2));
      }
    }
  });

  test("only the five Patreon and two featured store mats have collector prints", () => {
    for (const mat of ALL_PLAYMATS) {
      expect(hasCollectorPrint(mat.slug)).toBe(mat.group === "store" || mat.group === "patreon");
    }
    expect(hasCollectorPrint("unknown")).toBe(false);
  });

  test("resolves all 5 Patreon playmats and 2 featured Store playmats with matching PBR families", () => {
    const expected = [
      ["patreon-01-initiate-playmat", "pm_neoprene_jersey"],
      ["patreon-02-adept-playmat", "pm_neoprene_jersey"],
      ["patreon-03-mage-playmat", "pm_neoprene_jersey"],
      ["patreon-04-archmage-playmat", "pm_neoprene_jersey"],
      ["patreon-05-benefactor-playmat", "pm_casino_felt"],
      ["store-playmat-moonlit-atelier-playmat", "pm_neoprene_jersey"],
      ["store-playmat-obsidian-gold-filigree-mat", "pm_casino_felt"],
    ] as const;

    for (const [id, surface] of expected) {
      const mat = resolvePlaymat(id);
      expect(mat).not.toBeNull();
      expect(mat?.edge.kind).toBe("merrowed");
      const pbr = resolvePlaymatPbrProfile(mat!);
      expect(pbr.surface).toBe(surface);
      expect(pbr.edge).toBe("pm_edge_merrowed");
      expect(pbr.hasFoilGlint).toBe(true);
    }
  });

  test("resolves playmats by canonical UUID, preview ID, asset ref, or slug", () => {
    const castle = resolvePlaymat("windswept-castle");
    expect(castle).not.toBeNull();
    expect(castle?.edge.kind).toBe("merrowed");
    expect(resolvePlaymat(castle!.canonicalId)).toBe(castle);
    expect(resolvePlaymat(castle!.previewId)).toBe(castle);
    expect(resolvePlaymat(castle!.assetRef)).toBe(castle);
    expect(resolvePlaymat(null)).toBeNull();
    expect(resolvePlaymat("nonexistent")).toBeNull();

    // All 5 Patreon exclusive playmats resolve cleanly by canonical UUID and asset_ref
    for (const [uuid, ref] of [
      ["e0000006-0001-4000-8000-000000000004", "patreon-01-initiate-playmat"],
      ["e0000006-0001-4000-8000-000000000008", "patreon-02-adept-playmat"],
      ["e0000006-0001-4000-8000-000000000012", "patreon-03-mage-playmat"],
      ["e0000006-0001-4000-8000-000000000016", "patreon-04-archmage-playmat"],
      ["e0000006-0001-4000-8000-000000000020", "patreon-05-benefactor-playmat"],
    ] as const) {
      const byUuid = resolvePlaymat(uuid);
      const byRef = resolvePlaymat(ref);
      expect(byUuid).not.toBeNull();
      expect(byUuid).toBe(byRef);
      expect(byUuid?.slug).toBe(ref);
    }
  });

  test("generates official Spellwake SVG markup without wordmarks for all 18 brand playmats", () => {
    const designs = new Set<string>();
    for (const brand of BRAND_PLAYMATS) {
      const svg = buildBrandPlaymatSvg(brand.slug);
      expect(svg).not.toBeNull();
      expect(svg).toContain("<svg");
      expect(svg).not.toMatch(/SPELLWAKE/i);
      if (svg) designs.add(svg);
    }
    expect(designs.size).toBe(18);
    for (const other of ALL_PLAYMATS.filter((mat) => mat.group !== "brand")) {
      expect(buildBrandPlaymatSvg(other.slug)).toBeNull();
    }
  });

  test("applies selective material edge treatments (stitchless stone/felt/paper, saddle leather, merrowed cloth)", () => {
    expect(resolvePlaymat("classic-casino-felt")?.edge.kind).toBe("none");
    expect(resolvePlaymat("obsidian-and-gold-marble")?.edge.kind).toBe("none");
    expect(resolvePlaymat("cartographers-vellum")?.edge.kind).toBe("none");
    expect(resolvePlaymat("obsidian-grain-leather")?.edge.kind).toBe("saddle");
    expect(resolvePlaymat("saddle-espresso-leather")?.edge.kind).toBe("saddle");
    expect(resolvePlaymat("oxblood-library-leather")?.edge.kind).toBe("saddle");
    expect(resolvePlaymat("woven-natural-linen")?.edge.kind).toBe("merrowed");
    expect(resolvePlaymat("raw-indigo-canvas")?.edge.kind).toBe("merrowed");
  });

  test("reserves $4.99 for Windswept Castle and caps museum prints at $3.49", () => {
    expect(ALL_PLAYMATS.filter((mat) => mat.priceCents === 499).map((mat) => mat.slug))
      .toEqual(["windswept-castle"]);
    expect(ART_PLAYMATS.filter((mat) => mat.priceCents === 349)).toHaveLength(8);
    expect(ART_PLAYMATS.filter((mat) => mat.priceCents === 299)).toHaveLength(12);
  });

  test("uses the approved art bindings and jersey finish", () => {
    for (const mat of ART_PLAYMATS) {
      expect(mat.edge).toMatchObject({ kind: "merrowed", key: mat.slug });
      expect(resolvePlaymatPbrProfile(mat)).toMatchObject({ normalScale: 1.32, sheen: 0.19 });
    }
    expect(resolvePlaymat("windswept-castle")?.edge.label).toBe("Sea blue merrowed stitch");
  });
});

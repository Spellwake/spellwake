import { expect, test } from "bun:test";
import { ALL_COSMETIC_DICE_3D_SPECS, STORE_DICE_CANONICAL_IDS, resolveDice3DSpec } from "@spellwake/game-scene/dice";
import { ALL_PLAYMATS, resolvePlaymatPbrProfile } from "spellwake-renderer-benchmark/playmats";
import {
  PLAYMAT_EFFECTS,
  PLAYMAT_EFFECT_SEED_MIN,
  PLAYMAT_EFFECT_SEED_MAX,
  playmatPattern,
} from "spellwake-renderer-benchmark/playmat-effects";
import runtimeHashes from "../runtime-hashes.json";
import { siteBackgrounds } from "../../site/chapter-art";
import { appAssets } from "./app-assets";
import { runtimeAssets } from "./runtime-assets";
import { checkRuntimeAsset } from "./check-runtime-asset";

test("every packaged runtime path has exactly one SHA-256 entry", () => {
  expect(Object.keys(runtimeHashes).sort()).toEqual([...appAssets, ...runtimeAssets, ...siteBackgrounds].sort());
  for (const hash of Object.values(runtimeHashes)) expect(hash).toMatch(/^[0-9a-f]{64}$/);
});

test("each Patreon tier ships separate sleeve and card back prints", () => {
  const expected = [];
  for (const tier of ["01-initiate", "02-adept", "03-mage", "04-archmage", "05-benefactor"]) {
    for (const surface of ["sleeve", "back"]) {
      for (const map of ["ink", "relief", "leaf"]) {
        expected.push(`cosmetics/patreon/${tier}/${surface}-${map}.webp`);
      }
    }
  }
  expect(appAssets.filter((path) => path.startsWith("cosmetics/patreon/")).sort()).toEqual(expected.sort());
});

test("missing and mismatched artwork stop preparation", () => {
  const path = "cosmetics/pets/bracken/model.bin";
  expect(() => checkRuntimeAsset(import.meta.path + ".missing", path)).toThrow("missing");
  expect(() => checkRuntimeAsset(import.meta.path, path)).toThrow("Stale runtime asset");
});

test("every playmat ships its complete surface maps with no unused finishes", () => {
  const expected = new Set<string>();
  for (const { id } of PLAYMAT_EFFECTS) {
    for (let seed = PLAYMAT_EFFECT_SEED_MIN; seed <= PLAYMAT_EFFECT_SEED_MAX; seed++) {
      for (const table of [false, true]) {
        const pattern = playmatPattern({ id, seed }, table);
        if (pattern) expected.add(pattern.path);
      }
    }
  }
  for (const mat of ALL_PLAYMATS) {
    if (mat.group === "art") {
      expect(mat.artAssetPath).toBe(`playmats/${mat.slug}.webp`);
      expect<string[]>([...runtimeAssets]).toContain(mat.artAssetPath!);
      expected.add("materials/playmats/fine-art/normal.webp");
      expected.add("materials/playmats/fine-art/orm.webp");
    } else if (mat.group === "material") {
      for (const channel of ["color", "normal", "orm"]) {
        expected.add(`materials/playmats/${mat.slug}/${channel}.webp`);
      }
    } else {
      const { surface, edge } = resolvePlaymatPbrProfile(mat);
      for (const family of [surface, edge]) {
        if (!family) continue;
        for (const channel of ["normal", "roughness", "ao"]) {
          expected.add(`materials/playmats/${family}_${channel}.png`);
        }
      }
    }
  }
  const files = appAssets.filter((path) => path.startsWith("materials/playmats/"));
  expect<string[]>(files.sort()).toEqual([...expected].sort());
});

test("currency uses the rendered Gold icon", () => {
  expect(appAssets).toContain("coin.webp");
});

test("all 18 sets ship matching surfaces, coins and volume fields", () => {
  const paths = new Set<string>(runtimeAssets);
  expect(ALL_COSMETIC_DICE_3D_SPECS).toHaveLength(18);
  for (const spec of ALL_COSMETIC_DICE_3D_SPECS) {
    expect(resolveDice3DSpec(STORE_DICE_CANONICAL_IDS[spec.id] ?? spec.id)).toBe(spec);
    const surfaces = spec.cage ? ["badges", "chasing"] : ["cube", "poly"];
    for (const label of [...surfaces, "coin/heads", "coin/tails"]) {
      for (const map of ["color", "normal", "orm"]) {
        expect(paths.has(`dice/${spec.id}/${label}-${map}.webp`)).toBe(true);
      }
    }
  }
  expect(paths.has("dice/crystal.bin")).toBe(true);
  expect(paths.has("dice/vapor.bin")).toBe(true);
});

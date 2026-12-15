import { expect, test } from "bun:test";
import * as THREE from "three";
import { loadSleeveFilm } from "spellwake-renderer-benchmark/sleeve-film";
import { isPatreonTierSlug, PATREON_SLEEVE_CONFIGS, patreonPrintPaths } from "./patreon-prints";
import { applyMidnightPrint, applyOpaqueSleeve, applyPatreonPrint, sleeveFilmKind, type CosmeticSleeve3DSpec } from "./cosmetic-sleeve-3d";
import { applyWear, createSleeveWearProfile, filmWear, sleeveWearTierSpec } from "spellwake-renderer-benchmark/wear-effects";

for (const kind of ["matte", "gloss"] as const) {
  test(`${kind} uses the same registered full sheet under sleeve wear`, () => {
    const material = new THREE.MeshPhysicalMaterial();
    const film = loadSleeveFilm(kind, (url) => {
      const texture = new THREE.Texture();
      texture.name = url;
      return texture;
    });
    const spec: CosmeticSleeve3DSpec = {
      id: "test", name: "Test", price: "", notes: "",
      category: "Classic Color Sleeve", solidHex: 0x16377a,
      finishKind: `solid-color-${kind}`,
    };
    applyOpaqueSleeve(material, spec, film, { uTime: { value: 0 } }, () => { throw new Error("Unexpected print"); });
    expect(material.color.getHex()).toBe(spec.solidHex!);
    expect(film.normal.name).toEndWith(`/materials/sleeves/film/${kind}-normal.webp`);
    expect(film.surface.name).toEndWith(`/materials/sleeves/film/${kind}-surface.webp`);
    for (const map of [film.normal, film.surface]) {
      expect(map.flipY).toBe(true);
      expect(map.colorSpace).toBe(THREE.NoColorSpace);
      expect(map.repeat.toArray()).toEqual([1, 1]);
    }
    const wear = new THREE.Texture();
    applyWear(material, filmWear(wear, createSleeveWearProfile(739), sleeveWearTierSpec("dmg")), true);
    expect(material.normalMap).toBe(film.normal);
    expect(material.normalScale.x).toBe(kind === "matte" ? 1.18 : 0.25);
    expect(material.roughnessMap).toBe(film.surface);
    expect(material.roughness).toBe(kind === "matte" ? 0.92 : 1.24);
    expect(material.aoMap).toBe(film.surface);
    expect(material.clearcoatNormalMap).toBe(kind === "gloss" ? film.normal : null);
    expect(material.clearcoatRoughnessMap).toBe(kind === "gloss" ? film.surface : null);
    material.dispose();
    film.normal.dispose();
    film.surface.dispose();
    wear.dispose();
  });
}

for (const tier of Object.keys(PATREON_SLEEVE_CONFIGS).filter(isPatreonTierSlug)) {
  test(`${tier} keeps its print relief and metal leaf on both surfaces`, () => {
    const textures: THREE.Texture[] = [];
    const load = (url: string) => {
      const texture = new THREE.Texture();
      texture.name = url;
      textures.push(texture);
      return texture;
    };
    const spec: CosmeticSleeve3DSpec = {
      id: tier + "-sleeve", name: tier, price: "", notes: "",
      category: "Patreon Sleeve", finishKind: "patreon-print", patreonTier: tier,
    };
    const kind = tier === "patreon-03-mage" ? "gloss" : "matte";
    expect(sleeveFilmKind(spec)).toBe(kind);
    const film = loadSleeveFilm(kind, load);
    const light = { uTime: { value: 0 } };
    for (const surface of ["sleeve", "back"] as const) {
      const material = new THREE.MeshPhysicalMaterial();
      if (surface === "sleeve") {
        applyOpaqueSleeve(material, spec, film, light, load);
        applyWear(material, filmWear(load("wear"), createSleeveWearProfile(523), sleeveWearTierSpec("hp")), true);
        expect(material.aoMap).toBe(film.surface);
      } else {
        applyPatreonPrint(material, tier, surface, load, light);
        expect(material.aoMap).toBeNull();
      }
      const paths = patreonPrintPaths(tier, surface);
      expect(material.map?.name).toEndWith(paths.ink);
      expect(material.map?.colorSpace).toBe(THREE.SRGBColorSpace);
      expect(material.normalMap?.name).toEndWith(paths.relief);
      expect(material.normalMap?.colorSpace).toBe(THREE.NoColorSpace);
      expect(material.metalnessMap?.name).toEndWith(paths.leaf);
      expect(material.metalnessMap?.colorSpace).toBe(THREE.NoColorSpace);
      expect(material.roughnessMap).toBe(material.metalnessMap);
      material.dispose();
    }
    for (const texture of textures) texture.dispose();
  });
}

test("Midnight shares sleeve ink and relief while preserving the film and separate card back", () => {
  const textures = new Map<string, THREE.Texture>();
  const load = (url: string) => {
    const existing = textures.get(url);
    if (existing) return existing;
    const texture = new THREE.Texture();
    texture.name = url;
    textures.set(url, texture);
    return texture;
  };
  function sleeve(kind: "matte" | "gloss") {
    const film = loadSleeveFilm(kind, load);
    const material = new THREE.MeshPhysicalMaterial();
    applyOpaqueSleeve(material, {
      id: kind, name: "Midnight", category: "Free Default", notes: "", price: "Free",
      finishKind: `midnight-default-${kind}`,
    }, film, { uTime: { value: 0 } }, load);
    applyWear(material, filmWear(load("wear"), createSleeveWearProfile(523), sleeveWearTierSpec("hp")), true);
    expect(material.aoMap).toBe(film.surface);
    expect(material.clearcoatNormalMap).toBe(kind === "gloss" ? film.normal : null);
    expect(material.map?.name).toEndWith("/midnight/sleeve-ink.webp");
    expect(material.map?.colorSpace).toBe(THREE.SRGBColorSpace);
    expect(material.normalMap?.name).toEndWith("/midnight/sleeve-relief.webp");
    expect(material.roughnessMap?.name).toEndWith(`/midnight/${kind}-leaf.webp`);
    expect(material.metalnessMap).toBe(material.roughnessMap);
    return material;
  }
  const matte = sleeve("matte");
  const gloss = sleeve("gloss");
  expect(matte.map).toBe(gloss.map);
  expect(matte.normalMap).toBe(gloss.normalMap);
  expect(gloss.clearcoat).toBeGreaterThan(matte.clearcoat);
  const card = new THREE.MeshPhysicalMaterial();
  applyMidnightPrint(card, "back", load);
  expect(card.map?.name).toEndWith("/midnight/back-ink.webp");
  expect(card.normalMap?.name).toEndWith("/midnight/back-relief.webp");
  expect(card.aoMap?.name).toEndWith("/midnight/back-leaf.webp");
  expect(card.roughnessMap).toBe(card.aoMap);
  expect(card.metalnessMap).toBe(card.aoMap);
  for (const material of [matte, gloss, card]) material.dispose();
  for (const texture of textures.values()) texture.dispose();
});

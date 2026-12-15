import { expect, test } from "bun:test";
import * as THREE from "three";
import { loadSleeveFilm } from "spellwake-renderer-benchmark/sleeve-film";
import { applyOpaqueSleeve, type CosmeticSleeve3DSpec } from "./cosmetic-sleeve-3d";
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
    applyOpaqueSleeve(material, spec, film, (texture) => texture, { uTime: { value: 0 } });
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

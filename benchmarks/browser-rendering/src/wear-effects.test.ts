import * as THREE from "three";
import { describe, expect, test } from "bun:test";
import {
  CARD_WEAR_TIERS,
  SLEEVE_WEAR_TIERS,
  cardWearTierSpec,
  createCardWearProfile,
  applyWear,
  configureWearMap,
  createWearCardGeometry,
  paperWear,
  createNestedSleeveStackPlate,
  createSleeveWearProfile,
  filmWear,
  createWornSleeveGeometries,
  normalizeWearSeed,
  sleeveWearTierSpec,
} from "./wear-effects";

describe("wear-effects canonical tiers, seeds, and 3D geometries", () => {
  test("locked-in card and sleeve tier ladders keep Near Mint bypassed and canonical seeds", () => {
    expect(CARD_WEAR_TIERS.map((t) => [t.id, t.defaultSeed])).toEqual([
      ["nm", 0],
      ["lp", 329],
      ["mp", 751],
      ["hp", 456],
      ["dmg", 895],
      ["unplayable", 985],
    ]);
    expect(cardWearTierSpec("nm")).toMatchObject({ wear: 0, bend: 0 });
    expect(sleeveWearTierSpec("nm")).toMatchObject({
      cornerBend: 0,
      grimeHaze: 0,
      lipWave: 0,
    });
    expect(SLEEVE_WEAR_TIERS.map((t) => [t.id, t.defaultSeed])).toEqual([
      ["nm", 0],
      ["lp", 141],
      ["mp", 317],
      ["hp", 523],
      ["dmg", 739],
      ["unplayable", 947],
    ]);
  });

  test("normalizeWearSeed clamps invalid values back to the tier default", () => {
    expect(normalizeWearSeed(undefined, 329)).toBe(329);
    expect(normalizeWearSeed(0, 329)).toBe(329);
    expect(normalizeWearSeed(1000, 329)).toBe(329);
    expect(normalizeWearSeed(Number.NaN, 329)).toBe(329);
    expect(normalizeWearSeed(412.4, 329)).toBe(412);
  });

  test("linear wear sheets are shared across seeds and use the baked UV origin", () => {
    const texture = configureWearMap(new THREE.Texture());
    expect(texture.flipY).toBe(false);
    expect(texture.colorSpace).toBe(THREE.NoColorSpace);
    expect(texture.wrapS).toBe(THREE.RepeatWrapping);
    expect(texture.wrapT).toBe(THREE.RepeatWrapping);
    const paper = (seed: number) =>
      paperWear(texture, createCardWearProfile(seed), cardWearTierSpec("dmg"));
    const first = paper(895).uniforms;
    expect(first.swAtlas!.value).toBe(texture);
    expect(first.offsetWear!.value).toEqual(
      paper(895).uniforms.offsetWear!.value,
    );
    expect(first.offsetWear!.value).not.toEqual(
      paper(896).uniforms.offsetWear!.value,
    );
    expect(first.bend!.value).toBe(cardWearTierSpec("dmg").bend);
    expect(first.fold!.value).toHaveLength(2);
    texture.dispose();
  });

  test("shader cache distinguishes paper, opaque sleeve and transparent film on both sides", () => {
    const texture = new THREE.Texture();
    const paper = paperWear(
      texture,
      createCardWearProfile(895),
      cardWearTierSpec("dmg"),
    );
    const film = filmWear(
      texture,
      createSleeveWearProfile(947),
      sleeveWearTierSpec("unplayable"),
    );
    expect(film.uniforms.fold!.value).toHaveLength(4);
    expect(film.uniforms.split!.value.w).toBe(947);
    function key(surface: typeof film, back: boolean, transparent = false) {
      const material = new THREE.MeshPhysicalMaterial({ transparent });
      material.customProgramCacheKey = () => "collector";
      applyWear(material, surface, back);
      const key = material.customProgramCacheKey();
      expect(key.startsWith("collector")).toBe(true);
      material.dispose();
      return key;
    }
    expect(
      new Set([
        key(paper, true),
        key(paper, false),
        key(film, true),
        key(film, false, true),
        key(film, true, true),
      ]).size,
    ).toBe(5);
    texture.dispose();
  });

  test("both modes close the edge between mirrored folded faces", () => {
    for (const table of [false, true]) {
      const { front, back, edge } = createWearCardGeometry(
        createCardWearProfile(985),
        1,
        0.0085,
        table,
      );
      expect(edge).not.toBeNull();
      for (const mesh of [front, back, edge!]) {
        for (const name of ["normal", "position"]) {
          expect(
            Array.from(mesh.getAttribute(name).array).every(Number.isFinite),
          ).toBe(true);
        }
      }
      const a = front.getAttribute("position");
      const b = back.getAttribute("position");
      const rim = edge!.getAttribute("position");
      for (let i = 0; i < rim.count; i += 2) {
        expect(rim.getX(i)).toBe(rim.getX(i + 1));
        expect(rim.getY(i)).toBe(rim.getY(i + 1));
        expect(rim.getZ(i) - rim.getZ(i + 1)).toBeCloseTo(0.017, 6);
      }
      for (let i = 0; i < a.count; i += 37) {
        expect(a.getZ(i) - b.getZ(i)).toBeCloseTo(0.017, 6);
        expect(
          front.getAttribute("uv").getX(i) + back.getAttribute("uv").getX(i),
        ).toBeCloseTo(1, 6);
      }
      front.dispose();
      back.dispose();
      edge!.dispose();
    }
  });

  test("worn sleeve and nested stack-plate geometries build finite vertices for all tiers", () => {
    const profile = createSleeveWearProfile(947);
    const boardSleeve = createWornSleeveGeometries(
      profile,
      1.0,
      1.0,
      false,
      16,
      20,
    );
    const deckSleeve = createWornSleeveGeometries(
      profile,
      1.0,
      1.0,
      true,
      16,
      20,
    );
    const stackPlate = createNestedSleeveStackPlate(
      profile,
      1.0,
      1.0,
      0.017,
      12,
      16,
    );

    for (const geo of [
      boardSleeve.frontFilm,
      boardSleeve.backFace,
      boardSleeve.seam,
      deckSleeve.frontFilm,
      deckSleeve.backFace,
      deckSleeve.seam,
      stackPlate,
    ]) {
      const pos = geo.getAttribute("position");
      expect(pos.count).toBeGreaterThan(0);
      for (let i = 0; i < pos.count; i++) {
        expect(Number.isFinite(pos.getX(i))).toBe(true);
        expect(Number.isFinite(pos.getY(i))).toBe(true);
        expect(Number.isFinite(pos.getZ(i))).toBe(true);
      }
    }
    boardSleeve.dispose();
    deckSleeve.dispose();
    stackPlate.dispose();
  });
});

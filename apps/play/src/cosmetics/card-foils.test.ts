import { describe, expect, test } from "bun:test";
import {
  FOIL_FINISH_SPECS,
  FOIL_ONLY_FINISHES,
  layoutRotationStep,
  parseCardTreatment,
} from "./card-foils";

/** All 39 foil/treatment promoTypes from live MTGJSON v5.3.0 EnumValues.json. */
const ALL_MTGJSON_FOIL_PROMO_TYPES = [
  "chocobotrackfoil",
  "confettifoil",
  "cosmicfoil",
  "dazzlefoil",
  "doublerainbow",
  "dragonscalefoil",
  "facetfoil",
  "firstplacefoil",
  "fracturefoil",
  "galaxyfoil",
  "gilded",
  "gleaminggold",
  "glossy",
  "halofoil",
  "headliner",
  "manafoil",
  "neonink",
  "neoninkblue",
  "neoninkgreen",
  "neoninkmulticolor",
  "neoninkpink",
  "neoninkpurple",
  "neoninkrainbow",
  "neoninkred",
  "neoninkthreecolor",
  "neoninkyellow",
  "oilslick",
  "rainbowfoil",
  "raisedfoil",
  "ripplefoil",
  "serialized",
  "silverfoil",
  "silverscroll",
  "singularityfoil",
  "stepandcompleat",
  "surgefoil",
  "textured",
  "vault",
] as const;

describe("11-shader card foil treatment mapper", () => {
  test("defines all 11 WebGL2 shader finishes with contiguous indices 0..10", () => {
    const entries = Object.values(FOIL_FINISH_SPECS);
    expect(entries).toHaveLength(11);
    expect(FOIL_ONLY_FINISHES).toHaveLength(10);
    expect(entries.map((entry) => entry.shaderIndex).sort((a, b) => a - b)).toEqual([
      0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10,
    ]);
  });

  test("maps every real MTGJSON foil promoType to a non-baseline foil shader", () => {
    for (const tag of ALL_MTGJSON_FOIL_PROMO_TYPES) {
      const parsed = parseCardTreatment("Foil", [tag]);
      expect(parsed.finish).not.toBe("nonfoil");
    }
  });

  test("maps canonical finish IDs including 'traditional' and respects explicit nonfoil", () => {
    expect(parseCardTreatment("traditional")).toEqual({ finish: "traditional" });
    expect(parseCardTreatment("nonfoil", ["vault"])).toEqual({
      finish: "pattern_foil",
      patternKind: "vault",
    });
    expect(parseCardTreatment("nonfoil", ["headliner"])).toEqual({ finish: "nonfoil" });
  });

  test("preserves exact neon ink colors, pattern foil kinds, and serial plaques", () => {
    expect(parseCardTreatment("Foil", ["neoninkpink"])).toEqual({
      finish: "neon_ink",
      neonColor: "pink",
    });
    expect(parseCardTreatment("Foil", ["neoninkrainbow"])).toEqual({
      finish: "neon_ink",
      neonColor: "rainbow",
    });
    expect(parseCardTreatment("Foil", ["stepandcompleat"])).toEqual({
      finish: "pattern_foil",
      patternKind: "step_and_compleat",
    });
    expect(parseCardTreatment("Foil", ["manafoil"])).toEqual({
      finish: "pattern_foil",
      patternKind: "mana_foil",
    });
    expect(parseCardTreatment("Foil", ["dragonscalefoil"])).toEqual({
      finish: "pattern_foil",
      patternKind: "dragonscale",
    });
    expect(parseCardTreatment("Foil", ["doublerainbow", "serialized"], "042 / 500")).toEqual({
      finish: "double_rainbow",
      serialNumber: "042 / 500",
    });
  });

  test("detects 90-degree and 180-degree card layout rotations", () => {
    expect(layoutRotationStep("flip")).toBe(180);
    expect(layoutRotationStep("split")).toBe(90);
    expect(layoutRotationStep("planar")).toBe(90);
    expect(layoutRotationStep("normal", "Battle - Siege")).toBe(90);
    expect(layoutRotationStep("normal", "Instant")).toBeNull();
  });
});

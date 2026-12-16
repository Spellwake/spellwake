import { describe, expect, test } from "bun:test";
import {
  FOIL_FINISH_SPECS,
  FOIL_ONLY_FINISHES,
  layoutRotationStep,
  originalFoilFrame,
  parseCardTreatment,
  visibleFinishLabel,
  zoomAutoRotation,
} from "./card-foils";

describe("original portrait foils", () => {
  test("only traditional foil of the original printing uses the silver frame", () => {
    for (const code of ["ulg", "ODY", "tor", "jud", "ons", "lgn", "scg"]) {
      expect(originalFoilFrame("traditional", code)).toBe("add-star");
    }
    for (const code of ["usg", "8ed", "mrd", "tsr", "mh2", null]) {
      expect(originalFoilFrame("traditional", code)).toBeNull();
    }
    expect(originalFoilFrame("nonfoil", "ons")).toBeNull();
    expect(originalFoilFrame("etched", "ons")).toBeNull();
  });

  test("preserves stars in dedicated foil scans and skips test prints", () => {
    expect(originalFoilFrame("traditional", "7ed")).toBe("printed-star");
    expect(originalFoilFrame("traditional", "pls", "normal", "74\u2605")).toBe("printed-star");
    expect(originalFoilFrame("traditional", "ody", "normal", "171\u2020")).toBeNull();
  });

  test("never projects portrait windows across a split printing", () => {
    for (const code of ["inv", "apc"]) {
      expect(originalFoilFrame("traditional", code, "normal")).toBe("add-star");
      expect(originalFoilFrame("traditional", code, "split")).toBeNull();
      expect(originalFoilFrame("traditional", code, null)).toBeNull();
    }
  });
});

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

describe("18-shader card foil treatment mapper", () => {
  test("defines all 18 WebGL2 shader finishes with contiguous indices 0..17", () => {
    const entries = Object.values(FOIL_FINISH_SPECS);
    expect(entries).toHaveLength(18);
    expect(FOIL_ONLY_FINISHES).toHaveLength(17);
    expect(entries.map((entry) => entry.shaderIndex).sort((a, b) => a - b)).toEqual([
      0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17,
    ]);
  });

  test("routes all 7 newly dedicated finishes directly to their own shaders", () => {
    expect(parseCardTreatment("Foil", ["confettifoil"])).toEqual({ finish: "confetti" });
    expect(parseCardTreatment("Foil", ["oilslick"])).toEqual({ finish: "oil_slick" });
    expect(parseCardTreatment("Oil Slick Raised Foil")).toEqual({ finish: "oil_slick" });
    expect(parseCardTreatment("Foil", ["textured"])).toEqual({ finish: "textured" });
    expect(parseCardTreatment("Foil", ["raisedfoil"])).toEqual({ finish: "raised_foil" });
    expect(parseCardTreatment("Foil", ["ripplefoil"])).toEqual({ finish: "ripple" });
    expect(parseCardTreatment("Foil", ["firstplacefoil"])).toEqual({ finish: "first_place" });
    expect(parseCardTreatment("Foil", ["gleaminggold"])).toEqual({ finish: "first_place" });
    expect(parseCardTreatment("Foil", ["silverscroll"])).toEqual({ finish: "silver_scroll" });
    expect(parseCardTreatment("Foil", ["silverfoil"])).toEqual({ finish: "silver_scroll" });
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

  test("zoomAutoRotation rotates sideways layouts 90 degrees and keeps upright faces at 0", () => {
    expect(zoomAutoRotation({ layout: "planar", typeLine: "Plane — Lorwyn" })).toBe(90);
    expect(zoomAutoRotation({ layout: "planar", typeLine: "Phenomenon" })).toBe(90);
    expect(zoomAutoRotation({ layout: "split", typeLine: "Instant // Instant" })).toBe(90);
    expect(zoomAutoRotation({ layout: "split", typeLine: "Enchantment — Room // Enchantment — Room" })).toBe(90);
    expect(zoomAutoRotation({ layout: "room" })).toBe(90);
    expect(
      zoomAutoRotation({
        layout: "transform",
        typeLine: "Battle — Siege // Legendary Creature — Dinosaur",
        flipped: false,
      }),
    ).toBe(90);
    expect(
      zoomAutoRotation({
        layout: "transform",
        typeLine: "Battle — Siege // Legendary Creature — Dinosaur",
        flipped: true,
      }),
    ).toBe(0);
    expect(zoomAutoRotation({ layout: "flip", typeLine: "Creature — Rat Rogue" })).toBe(0);
    expect(zoomAutoRotation({ layout: "aftermath", typeLine: "Sorcery // Sorcery" })).toBe(0);
    expect(zoomAutoRotation({ layout: "normal", typeLine: "Legendary Planeswalker — Jace" })).toBe(0);
    expect(zoomAutoRotation({ layout: "normal", typeLine: "Land" })).toBe(0);
  });

  test("visibleFinishLabel hides plain Nonfoil and preserves foils and treatments", () => {
    expect(visibleFinishLabel("Nonfoil")).toBeNull();
    expect(visibleFinishLabel("non-foil")).toBeNull();
    expect(visibleFinishLabel("")).toBeNull();
    expect(visibleFinishLabel(null)).toBeNull();
    expect(visibleFinishLabel("Foil")).toBe("Foil");
    expect(visibleFinishLabel("Traditional Foil")).toBe("Traditional Foil");
    expect(visibleFinishLabel("Extended Art · Nonfoil")).toBe("Extended Art");
    expect(visibleFinishLabel("Extended Art · Surge Foil")).toBe(
      "Extended Art · Surge Foil",
    );
  });
});

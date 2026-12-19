import { describe, expect, test } from "bun:test";
import {
  FOIL_FINISH_SPECS,
  FOIL_ONLY_FINISHES,
  inspectionLayout,
  layoutRotationStep,
  originalFoilFrame,
  parseCardTreatment,
  resolveBackFaceUrl,
  splitFaceNames,
  visibleFinishLabel,
  zoomAutoRotation,
  zoomRotationStep,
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
    expect(
      layoutRotationStep(
        "transform",
        "Battle — Siege // Legendary Creature — Dinosaur",
        false,
      ),
    ).toBe(90);
    expect(
      layoutRotationStep(
        "transform",
        "Battle — Siege // Legendary Creature — Dinosaur",
        true,
      ),
    ).toBeNull();
    expect(layoutRotationStep("normal", "Instant")).toBeNull();
  });

  test("resolveBackFaceUrl and splitFaceNames handle official DFCs, Battles, and custom backs", () => {
    expect(
      resolveBackFaceUrl({
        layout: "transform",
        externalPrintingRef: "scryfall:0f7585c8-9e21-4eef-afc1-2852de23db2f",
      }),
    ).toBe(
      "https://cards.scryfall.io/normal/back/0/f/0f7585c8-9e21-4eef-afc1-2852de23db2f.jpg",
    );
    expect(
      resolveBackFaceUrl({
        layout: "modal_dfc",
        imageUrl:
          "https://cards.scryfall.io/normal/front/a/b/ab7585c8-9e21-4eef-afc1-2852de23db2f.jpg?123",
      }),
    ).toBe(
      "https://cards.scryfall.io/normal/back/a/b/ab7585c8-9e21-4eef-afc1-2852de23db2f.jpg?123",
    );
    expect(
      resolveBackFaceUrl({
        backImageRef: "blob:custom-back",
        layout: "normal",
      }),
    ).toBe("blob:custom-back");
    expect(
      resolveBackFaceUrl({
        layout: "normal",
        externalPrintingRef: "scryfall:0f7585c8-9e21-4eef-afc1-2852de23db2f",
      }),
    ).toBeNull();
    expect(splitFaceNames("Invasion of Ikoria // Zilortha, Apex of Ikoria")).toEqual({
      front: "Invasion of Ikoria",
      back: "Zilortha, Apex of Ikoria",
    });
    expect(splitFaceNames("Rhystic Study")).toEqual({
      front: "Rhystic Study",
      back: null,
    });
  });

  test("planes and phenomena zoom in landscape without a manual rotation control", () => {
    for (const typeLine of ["Plane — Innistrad", "Phenomenon"]) {
      for (const layout of ["planar", undefined]) {
        expect(zoomAutoRotation({ layout, typeLine })).toBe(90);
        expect(zoomRotationStep(layout, typeLine)).toBeNull();
      }
    }
  });

  test("Battle previews follow the visible face without offering manual rotation", () => {
    const typeLine = "Battle — Siege // Creature — Elemental";
    for (const layout of ["battle", "transform"]) {
      expect(zoomAutoRotation({ layout, typeLine })).toBe(90);
      expect(zoomAutoRotation({ layout, typeLine, flipped: true })).toBe(0);
      expect(zoomRotationStep(layout, typeLine)).toBeNull();
      expect(zoomRotationStep(layout, typeLine, true)).toBeNull();
    }
  });

  test("mixed reading directions retain manual rotation in zoom", () => {
    expect(zoomAutoRotation({ layout: "aftermath", typeLine: "Sorcery // Sorcery" })).toBe(0);
    const layout = inspectionLayout("split", "First half.\n//\nAftermath (Cast from your graveyard.)");
    expect(layout).toBe("aftermath");
    expect(zoomAutoRotation({ layout })).toBe(0);
    expect(zoomRotationStep(layout, "Sorcery // Sorcery")).toBe(270);
    expect(inspectionLayout("split", "First half.\n//\nSecond half.")).toBe("split");
    expect(zoomRotationStep("split")).toBe(90);
    expect(zoomRotationStep("flip")).toBe(180);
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

test("sparse previews keep the same orientation as the full card", () => {
  expect(inspectionLayout("split", undefined, "Cut // Ribbons")).toBe("aftermath");
  const layout = inspectionLayout("transform", undefined, "Invasion of Alara // Awaken the Maelstrom");
  expect(layout).toBe("transform-battle");
  expect(zoomAutoRotation({ layout })).toBe(90);
  expect(zoomAutoRotation({ layout, flipped: true })).toBe(0);
  for (const kind of ["plane", "phenomenon"]) {
    expect(zoomAutoRotation({ layout: kind })).toBe(90);
    expect(zoomRotationStep(kind)).toBeNull();
  }
});

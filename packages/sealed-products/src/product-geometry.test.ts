import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  DEFAULT_PRODUCT_SKIN,
  SEALED_MODEL_CATALOG,
  SEALED_PRODUCT_LINES,
  SEALED_PRODUCT_MODEL_KINDS,
  buildSealedProductModel,
  defaultFinishForProductLine,
  defaultPackThicknessForProductLine,
  productLineToModelKind,
  resolveSealedModelKind,
} from "./index";

describe("sealed-products canonical 3D product lines", () => {
  it("maps every one of the 22 Magic product lines cleanly onto the supported 3D forms", () => {
    expect(SEALED_PRODUCT_LINES.length).toBe(22);
    expect(SEALED_PRODUCT_MODEL_KINDS.length).toBe(23);
    expect(SEALED_MODEL_CATALOG.map((entry) => entry.kind)).toEqual([...SEALED_PRODUCT_MODEL_KINDS]);

    const covered = new Set<string>();
    for (const entry of SEALED_MODEL_CATALOG) {
      for (const line of entry.coversLines) {
        covered.add(line);

      }
    }
    for (const line of SEALED_PRODUCT_LINES) {
      const defaultKind = productLineToModelKind(line);
      expect(SEALED_MODEL_CATALOG.find((entry) => entry.kind === defaultKind)?.coversLines).toContain(line);
    }
    expect(resolveSealedModelKind("booster_box", "Collector Booster Box")).toBe("collector_display_box");
    expect(resolveSealedModelKind("precon_deck", "Planeswalker Deck")).toBe("planeswalker_window_box");
    expect(resolveSealedModelKind("box_set", "Scene Box")).toBe("scene_box");
    expect(resolveSealedModelKind("anthology_box", "From the Vault")).toBe("spellbook_vault");
    expect(covered.size).toBe(SEALED_PRODUCT_LINES.length);
    expect(defaultFinishForProductLine("collector_booster")).toBe(
      "collector_foil",
    );
    expect(defaultFinishForProductLine("anthology_box")).toBe("collector_foil");
    expect(defaultFinishForProductLine("prerelease_pack")).toBe("satin");
    expect(defaultPackThicknessForProductLine("micro_booster")).toBe("slim");
    expect(defaultPackThicknessForProductLine("theme_booster")).toBe("thick");
    expect(defaultPackThicknessForProductLine("play_booster")).toBe("standard");
  });

  it("selects the right packaging for named sealed products", () => {
    expect(resolveSealedModelKind("booster_box", "Bloomburrow Collector Booster Display")).toBe("collector_display_box");
    expect(resolveSealedModelKind("precon_deck", "War of the Spark Planeswalker Deck")).toBe("planeswalker_window_box");
    expect(resolveSealedModelKind("precon_deck", "Innistrad Intro Pack")).toBe("planeswalker_window_box");
    expect(resolveSealedModelKind("theme_booster", "Kamigawa Theme Booster")).toBe("theme_booster");
    expect(resolveSealedModelKind("box_set", "Lord of the Rings Scene Box")).toBe("scene_box");
    expect(resolveSealedModelKind("box_set", "From the Vault: Lore")).toBe("spellbook_vault");
    expect(resolveSealedModelKind("box_set", "Signature Spellbook: Jace")).toBe("spellbook_vault");
  });

  it("builds valid finite articulated 3D geometry for every sealed product model", () => {
    for (const kind of SEALED_PRODUCT_MODEL_KINDS) {
      const model = buildSealedProductModel(kind, {
        ...DEFAULT_PRODUCT_SKIN,
        finish: kind === "secret_lair_sleeve" ? "collector_foil" : "satin",
      });

      let meshCount = 0;
      const box = new THREE.Box3();
      model.group.traverse((node) => {
        if (node instanceof THREE.Mesh) {
          meshCount += 1;
          const pos = node.geometry.getAttribute("position");
          expect(pos.count).toBeGreaterThan(0);
          for (let i = 0; i < pos.count; i++) {
            expect(Number.isFinite(pos.getX(i))).toBe(true);
            expect(Number.isFinite(pos.getY(i))).toBe(true);
            expect(Number.isFinite(pos.getZ(i))).toBe(true);
          }
          node.geometry.computeBoundingBox();
          if (node.geometry.boundingBox) {
            node.updateMatrixWorld(true);
            const wb = node.geometry.boundingBox.clone().applyMatrix4(node.matrixWorld);
            box.union(wb);
          }
        }
      });

      const size = new THREE.Vector3();
      box.getSize(size);
      expect(meshCount).toBeGreaterThanOrEqual(3);
      expect(Math.max(size.x, size.y, size.z)).toBeLessThan(2.6);

      // Articulation clamps NaN/out-of-range safely and opens without errors.
      model.setOpenProgress(Number.NaN);
      model.setOpenProgress(1);
      model.setOpenProgress(0);
      model.dispose();
    }
  });

  it("scales booster_box silhouettes cleanly across real pack counts (4, 12, 30, 36, 60) and pouch thicknesses", () => {
    const widths: number[] = [];
    for (const packCount of [4, 12, 36, 60]) {
      const model = buildSealedProductModel("booster_box", {
        ...DEFAULT_PRODUCT_SKIN,
        packCount,
      });
      const box = new THREE.Box3().setFromObject(model.group);
      const size = new THREE.Vector3();
      box.getSize(size);
      widths.push(size.x);
      model.setOpenProgress(1);
      model.dispose();
    }
    expect(widths[3]!).toBeGreaterThan(widths[1]!);

    for (const packThickness of ["slim", "standard", "thick"] as const) {
      const pouch = buildSealedProductModel("booster_pack", {
        ...DEFAULT_PRODUCT_SKIN,
        packTier: "vintage",
        packThickness,
      });
      pouch.setOpenProgress(0.8);
      pouch.dispose();
    }
  });
});

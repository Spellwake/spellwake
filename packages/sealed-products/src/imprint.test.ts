import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import { inferPackTier } from "@spellwake/booster-pack";
import { matchEdition } from "../../booster-pack/src/editions";
import { openingMotion, planOpening } from "./product-opening";
import {
  DEFAULT_PRODUCT_SKIN,
  SEALED_PRODUCT_MODEL_KINDS,
} from "./product-spec";
import {
  cleanDeckLabel,
  cleanSecretLairTitle,
  panelCopy,
  pouchPrint,
} from "./print-media";
import {
  layoutPanelText,
  secretLairPaperGeometry,
  splitAntiqueTitle,
  vaultPanelCopy,
} from "./panels";
import { classifyMtgjsonProductLine } from "./mtgjson-compiler";
import { layoutPouches } from "./product-geometry";
import { frameProduct } from "./product-studio";

describe("sealed print registration", () => {
  it("keeps the edition selection specific to the product and tier", () => {
    const base = {
      title: "Example",
      code: "aaa",
      form: 6,
      tier: "",
      variant: "Second",
      icon: "",
      art: "",
      alt: "",
      artist: "",
      credit: "",
      faces: [],
      names: [],
      sku: {
        label: "Deck Second",
        quantity: 1,
        packName: "",
        cardCount: 100,
        packCards: null,
        decks: ["Second"],
        setName: "Example",
        hasSampler: false,
      },
    };
    expect(matchEdition([base], 6, "AAA", "COMMANDER DECK SECOND")).toBe(base);
    expect(matchEdition([base], 6, "AAA", "Deck First")).toBeUndefined();
    expect(matchEdition([base], 6, "BBB", "Deck Second")).toBeUndefined();
    expect(
      panelCopy(
        15,
        { ...DEFAULT_PRODUCT_SKIN, packCount: 216 },
        {
          ...base,
          form: 15,
          sku: { ...base.sku, quantity: 6 },
        },
      ).contents,
    ).toBe("6 displays");
    const pack = { ...base, form: 0, variant: "", tier: "collector" };
    expect(
      matchEdition([pack], 0, "AAA", "Play Booster", "play"),
    ).toBeUndefined();
    expect(
      matchEdition([pack], 0, "AAA", "Collector Sample", "collector"),
    ).toBeUndefined();
    expect(inferPackTier("Sunset Play Booster")).toBe("play");
    expect(inferPackTier("Set Booster")).toBe("set");
  });
  it("keeps the cover title, counts and set code separate", () => {
    const skin = {
      ...DEFAULT_PRODUCT_SKIN,
      packTier: "set" as const,
      packCount: 30,
    };
    expect(panelCopy(3, skin).contents).toBe("30 Set Boosters");
    expect(panelCopy(6, skin).count).toBe("100 cards");
    expect(pouchPrint(skin).cardCountText).toBe("12 cards");
    expect(pouchPrint(skin).setCode).toBe(skin.setCode);
    expect(
      pouchPrint({ ...skin, contentsLineOverride: "7 cards" }).cardCountText,
    ).toBe("7 cards");
  });
  it("redistributes packs within the display without touching the template", () => {
    const root = new THREE.Group();
    for (let i = 0; i < 36; i++) {
      const unit = new THREE.Group(),
        m = new THREE.Mesh();
      unit.position.set(Math.floor(i / 12), i % 12, 0);
      m.userData.pouch = true;
      unit.add(m);
      root.add(unit);
    }
    for (const count of [4, 12, 24, 30, 36, 45, 60]) {
      const display = root.clone();
      layoutPouches(display, "booster_box", count);
      const slots = new Set<string>();
      display.traverseVisible((n) => {
        if (n instanceof THREE.Mesh) {
          const p = n.parent!.position;
          expect(p.y).toBeGreaterThanOrEqual(-0.001);
          expect(p.y).toBeLessThanOrEqual(11.001);
          slots.add(p.toArray().join());
        }
      });
      expect(slots.size).toBe(count);
    }
    expect(root.children).toHaveLength(36);
  });
  it("keeps every opening framed and allows deterministic replay and skip", () => {
    const kinds = SEALED_PRODUCT_MODEL_KINDS.filter(
      (kind) => kind !== "booster_pack",
    );
    expect(Object.keys(openingMotion).sort()).toEqual([...kinds].sort());
    const root = new THREE.Group();
    const shell = new THREE.Mesh(new THREE.BoxGeometry(1.6, 1, 1));
    const lid = shell.clone();
    root.add(shell, lid);
    const camera = new THREE.PerspectiveCamera(32, 1, 0.1, 28);
    for (const kind of kinds) {
      let progress = -1;
      const seek = planOpening(kind, root, camera, (p) => {
        progress = p;
        lid.position.set(-2 * p, 1.5 * Math.sin(p * Math.PI), 0.4 * p);
        lid.rotation.z = p * 0.45;
      });
      expect(progress).toBe(0);
      const initial = camera.position.clone();
      let maxExtent = 0;
      for (let frame = 0; frame <= 100; frame++) {
        const t = frame / 100;
        seek(t);
        expect(progress).toBe(t);
        root.updateMatrixWorld(true);
        camera.updateMatrixWorld();
        for (const part of [shell, lid]) {
          const vertices = part.geometry.getAttribute("position");
          for (let i = 0; i < vertices.count; i++) {
            const point = new THREE.Vector3()
              .fromBufferAttribute(vertices, i)
              .applyMatrix4(part.matrixWorld)
              .project(camera);
            maxExtent = Math.max(
              maxExtent,
              Math.abs(point.x),
              Math.abs(point.y),
            );
          }
        }
      }
      expect(maxExtent).toBeLessThan(0.91);
      const end = camera.position.clone();
      seek(0);
      expect(camera.position.equals(initial)).toBe(true);
      seek(1);
      expect(camera.position.distanceTo(end)).toBeLessThan(1e-8);
    }
    shell.geometry.dispose();
    shell.material.dispose();
  });
  it("frames raised lids and sideways sleeves, ignoring hidden inserts", () => {
    const root = new THREE.Group();
    const part = new THREE.Mesh(new THREE.BoxGeometry(1, 1.75, 0.4));
    const lid = part.clone(),
      hidden = part.clone();
    lid.position.set(-2, 1.5, 1);
    hidden.position.x = 200;
    hidden.visible = false;
    root.add(lid, part, hidden);
    root.rotation.set(0.35, -0.85, 0);
    const camera = new THREE.PerspectiveCamera(32, 1, 0.1, 28);
    frameProduct(root, camera);
    camera.updateMatrixWorld();
    expect(camera.position.z).toBeLessThan(14);
    for (const m of [lid, part]) {
      const attr = m.geometry.getAttribute("position");
      for (let k = 0; k < attr.count; k++) {
        const p = new THREE.Vector3()
          .fromBufferAttribute(attr, k)
          .applyMatrix4(m.matrixWorld)
          .project(camera);
        expect(Math.max(Math.abs(p.x), Math.abs(p.y))).toBeLessThan(0.9);
      }
    }
  });

  it("cleans plural deck prefixes, Secret Lair titles, and starter framing without awkward splits", () => {
    expect(
      cleanDeckLabel("COMMANDER DECKS COLLECTOR'S EDITION SET OF 4", "Final Fantasy"),
    ).toBe("COLLECTOR'S EDITION SET OF 4");
    expect(
      cleanDeckLabel("COMMANDER DECK WE ARE THE BORG COLLECTOR'S EDITION", "Star Trek"),
    ).toBe("WE ARE THE BORG COLLECTOR'S EDITION");
    expect(
      cleanDeckLabel("COMMANDER DECK DRACONIC DISSENT MINIMAL PACKAGING", "Baldur's Gate"),
    ).toBe("DRACONIC DISSENT");

    // Classic editions keep the Alpha two-tier split; modern sets stay unified.
    expect(splitAntiqueTitle("Limited Edition", "Starter Deck")).toEqual({
      primary: "Limited",
      secondary: "Edition",
    });
    expect(splitAntiqueTitle("Star Trek", "Welcome Deck")).toEqual({
      primary: "Star Trek",
      secondary: "Welcome Deck",
    });

    expect(cleanSecretLairTitle("Reality Fracture", "SECRET LAIR BUNDLE")).toEqual({
      title: "Reality Fracture",
      subtitle: "Secret Lair Bundle",
    });
    expect(
      cleanSecretLairTitle(
        "Secret Lair Drop",
        "SECRET LAIR DROP STAR TREK LOWER DECKS FOIL",
      ),
    ).toEqual({
      title: "STAR TREK LOWER DECKS",
      subtitle: "Drop Series",
    });

    // Welcome/Starter deck panel copy infers clean badge rather than raw deck label.
    const welcome = panelCopy(13, {
      ...DEFAULT_PRODUCT_SKIN,
      title: "Star Trek",
      retailBadgeOverride: "WELCOME DECK",
    });
    expect(welcome.kind).toBe("Welcome Deck");
    expect(welcome.name).toBe("Star Trek");

    // Non-anthology collector vaults display their actual title and badge rather than "Commander Anthology".
    expect(
      vaultPanelCopy("Commander Anthology", "Commander Anthology", "Commander Anthology Volume II"),
    ).toEqual({
      eyebrow: "Commander",
      heading: "Anthology",
      subtitle: "Volume II",
    });
    expect(
      vaultPanelCopy("Bloomburrow", "TIN MOUSE", "Bloomburrow"),
    ).toEqual({
      eyebrow: "TIN MOUSE",
      heading: "Bloomburrow",
      subtitle: "",
    });
    expect(
      vaultPanelCopy("Foundations", "STARTER COLLECTION", "Foundations"),
    ).toEqual({
      eyebrow: "STARTER COLLECTION",
      heading: "Foundations",
      subtitle: "",
    });

    // Dynamic badges for From the Vault, 3-Booster Draft Pack, and Deck Builder's Toolkit.
    expect(
      panelCopy(11, {
        ...DEFAULT_PRODUCT_SKIN,
        title: "From the Vault: Lore",
        retailBadgeOverride: "FROM THE VAULT: LORE",
      }).kind,
    ).toBe("From the Vault");
    expect(
      panelCopy(2, {
        ...DEFAULT_PRODUCT_SKIN,
        title: "Modern Horizons 2",
        retailBadgeOverride: "3-BOOSTER DRAFT PACK",
      }).kind,
    ).toBe("3-Booster Draft Pack");
    expect(
      panelCopy(5, {
        ...DEFAULT_PRODUCT_SKIN,
        title: "Theros Beyond Death",
        retailBadgeOverride: "DECK BUILDER'S TOOLKIT",
      }).kind,
    ).toBe("Deck Builder's Toolkit");

    // Compiler classification fixes for Play Packs, Compleat Booster, Deck Builder Box, Festival in a Box, and single Theme Decks.
    expect(classifyMtgjsonProductLine("box_set", "", "Marvel Super Heroes Play Pack")).toBe("play_booster");
    expect(classifyMtgjsonProductLine("bundle", "gift_bundle", "Phyrexia: All Will Be One Compleat Edition Booster Pack")).toBe("collector_booster");
    expect(classifyMtgjsonProductLine("deck_box", "", "Final Fantasy Deck Builder Box")).toBe("bundle");
    expect(classifyMtgjsonProductLine("box_set", "secret_lair", "Secret Lair Festival in a Box Barcelona 2023 Commander Fan Bundle")).toBe("box_set");
    expect(classifyMtgjsonProductLine("multiplayer", "archenemy", "Archenemy Theme Deck Assemble the Doomsday Machine")).toBe("precon_deck");
    expect(classifyMtgjsonProductLine("multiplayer", "archenemy", "Archenemy Theme Decks Set of 4")).toBe("multiplayer_box");
  });

  it("wraps and scales long sealed titles cleanly and keeps Secret Lair icon above title", () => {
    const fakeMeasure = (text: string, size: number) => text.length * size * 0.56;
    const borg = layoutPanelText(
      "WE ARE THE BORG COLLECTOR'S EDITION",
      420,
      72,
      fakeMeasure,
      { maxLines: 2, minScale: 0.46 },
    );
    expect(borg.lines.length).toBe(2);
    expect(borg.lines.join(" ")).toBe("WE ARE THE BORG COLLECTOR'S EDITION");
    expect(borg.size).toBeGreaterThanOrEqual(72 * 0.46);
    for (const line of borg.lines) {
      expect(fakeMeasure(line, borg.size)).toBeLessThanOrEqual(420 / 0.92 + 1);
    }

    const longSld = layoutPanelText(
      "Death is in the Eyes of the Beholder II Rainbow Foil",
      420,
      64,
      fakeMeasure,
      { maxLines: 3, minScale: 0.46 },
    );
    expect(longSld.lines.length).toBeGreaterThanOrEqual(2);
    expect(longSld.lines.length).toBeLessThanOrEqual(3);

    // Guarantee Secret Lair icon bottom never overlaps title top across panel aspect ratios.
    for (const aspect of [0.5, 0.65, 0.72, 0.85, 1.0]) {
      const geo = secretLairPaperGeometry(aspect);
      const titleTopEstimate = geo.titleY - 0.066 * 1.15;
      expect(geo.markBottomY).toBeLessThan(titleTopEstimate);
      expect(geo.subtitleY).toBeGreaterThan(geo.titleY + 0.066);
    }
  });
});

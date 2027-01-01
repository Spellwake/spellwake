import { describe, expect, it } from "bun:test";
import { join } from "node:path";
import * as T from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { layoutDisplayDecks } from "./product-geometry";
import { panelCopy } from "./print-media";
import {
  compileMtgjsonSetListToIndex,
  compileMtgjsonSetToSealedProducts,
} from "./mtgjson-compiler";
import {
  DEFAULT_PRODUCT_SKIN,
  resolveSealedModelKind,
  SEALED_PRODUCT_MODEL_KINDS,
} from "./product-spec";

const forms = [
  ["modern_deck_box", "modern", 0],
  ["draft_multipack", "blister", 3],
  ["collector_tin", "enamel", 2],
  ["toolkit_box", "panorama", 4],
  ["multi_deck_display", "retail", 0],
  ["secret_lair_bundle_box", "lairCover", 0],
  ["modern_tournament_pack", "tournament", 0],
] as const;

describe("retail packaging", () => {
  it("selects the outer package first and retains historic single decks", () => {
    const entries = compileMtgjsonSetListToIndex([
      {
        name: "Example",
        code: "X01",
        releaseDate: "2026-04-01",
        sealedProduct: [
          { name: "3-Booster Draft Pack", category: "limited_aid_tool" },
          { name: "Holiday Gift Box" },
          { name: "Starter Collection Case" },
          { name: "Retail Tin" },
          { name: "Challenger Deck 2019 Display" },
          { name: "Planeswalker Decks Set of 2" },
          { name: "Commander Decks Collector's Edition Set of 4" },
          { name: "Welcome Deck Green" },
          { name: "Theme Deck A", releaseDate: "2002-10-01" },
          { name: "Theme Deck B", releaseDate: "2003-01-01" },
          { name: "Prerelease Packs Set of 5" },
          { name: "Draft Booster Display" },
        ],
      },
    ]);
    const models = Object.fromEntries(
      entries.map((e) => [e.title, e.physicalModelKind]),
    );
    expect(models).toEqual({
      "3-Booster Draft Pack": "draft_multipack",
      "Holiday Gift Box": "toolkit_box",
      "Starter Collection Case": "master_carton",
      "Retail Tin": "collector_tin",
      "Challenger Deck 2019 Display": "multi_deck_display",
      "Planeswalker Decks Set of 2": "multi_deck_display",
      "Commander Decks Collector's Edition Set of 4": "multi_deck_display",
      "Welcome Deck Green": "modern_deck_box",
      "Theme Deck A": "vintage_deck_box",
      "Theme Deck B": "modern_deck_box",
      "Prerelease Packs Set of 5": "prerelease_pack",
      "Draft Booster Display": "booster_box",
    });
    expect(
      entries.find((e) => e.title === "3-Booster Draft Pack")?.packCount,
    ).toBe(3);
    expect(resolveSealedModelKind("precon_deck", "Tempest Theme Deck")).toBe(
      "vintage_deck_box",
    );
    expect(resolveSealedModelKind("box_set", "Starter Collection")).toBe(
      "toolkit_box",
    );
  });

  it("registers dynamic badges and pack quantities independently of display defaults", () => {
    for (const [kind] of forms) {
      const copy = panelCopy(SEALED_PRODUCT_MODEL_KINDS.indexOf(kind), {
        ...DEFAULT_PRODUCT_SKIN,
        retailBadgeOverride: "Sample edition",
      });
      const expected =
        kind === "secret_lair_bundle_box"
          ? "Secret Lair Bundle"
          : kind === "modern_tournament_pack"
            ? "Tournament Pack"
            : "Sample edition";
      expect(copy.kind).toBe(expected);
      if (kind === "draft_multipack") expect(copy.qty).toBe(3);
    }
    const copy = panelCopy(
      SEALED_PRODUCT_MODEL_KINDS.indexOf("modern_deck_box"),
      {
        ...DEFAULT_PRODUCT_SKIN,
        retailBadgeOverride: "Challenger Deck Arcane Tempo",
      },
    );
    expect(copy.kind).toBe("Challenger Deck");
    expect(copy.deckName).toBe("Arcane Tempo");
  });

  it("separates multi-drop mailers from sleeves, cases, and Festival boxes", () => {
    const entries = compileMtgjsonSetListToIndex([
      {
        code: "SLD",
        name: "Secret Lair Drop",
        sealedProduct: [
          { name: "Secret Lair Bundle April Superdrop Full of Foils" },
          { name: "Secret Lair Autumn Superdrop" },
          { name: "Reality Fracture Secret Lair Bundle", category: "bundle" },
          { name: "Secret Lair Multi-Drop Collection" },
          { name: "Limited Edition", subtype: "secret_lair_bundle" },
          { name: "Secret Lair Drop Artist Series" },
          { name: "Secret Lair Drop The Natural Collection" },
          {
            name: "Secret Lair Festival in a Box Barcelona 2023 Commander Fan Bundle",
            subtype: "secret_lair_bundle",
          },
          { name: "Secret Lair Bundle Case" },
          { name: "Secret Lair Commander Deck" },
          { name: "Ordinary Bundle" },
        ],
      },
    ]);
    const models = new Map(entries.map((e) => [e.title, e.physicalModelKind]));
    expect(
      entries.filter((e) => e.physicalModelKind === "secret_lair_bundle_box"),
    ).toHaveLength(5);
    expect(models.get("Secret Lair Drop Artist Series")).toBe(
      "secret_lair_sleeve",
    );
    expect(models.get("Secret Lair Drop The Natural Collection")).toBe(
      "secret_lair_sleeve",
    );
    expect(
      models.get(
        "Secret Lair Festival in a Box Barcelona 2023 Commander Fan Bundle",
      ),
    ).toBe("collector_vault_box");
    expect(models.get("Secret Lair Bundle Case")).toBe("master_carton");
    expect(models.get("Secret Lair Commander Deck")).toBe(
      "commander_precon_box",
    );
    expect(models.get("Ordinary Bundle")).toBe("bundle_box");
  });

  it("uses set codes without dates and the product year before the set year in both compilers", () => {
    const modern = ["MRD", "CHK", "RAV", "TSP", "LRW", "SHM", "ALA"];
    for (const code of [...modern, "USG", "6ED", "MMQ", "INV", "ODY", "ONS"]) {
      const set = {
        code: code.toLowerCase(),
        name: "Example",
        sealedProduct: [
          { name: "Tournament Pack", category: "limited_aid_tool" },
        ],
      };
      const expected = modern.includes(code)
        ? "modern_tournament_pack"
        : "vintage_deck_box";
      expect(compileMtgjsonSetListToIndex([set])[0]?.physicalModelKind).toBe(
        expected,
      );
      expect(compileMtgjsonSetToSealedProducts(set)[0]?.physicalModelKind).toBe(
        expected,
      );
    }
    const set = {
      code: "XYZ",
      name: "Example",
      releaseDate: "2030-01-01",
      sealedProduct: [
        { name: "Classic Tournament Pack", releaseDate: "2002-12-31" },
        { name: "Starter Deck", releaseDate: "1993-08-05" },
        { name: "New Tournament Pack", releaseDate: "2003-01-01" },
        { name: "Future edition", category: "tournament_pack" },
        { name: "Future Tournament Pack Display" },
      ],
    };
    for (const rows of [
      compileMtgjsonSetListToIndex([set]),
      compileMtgjsonSetToSealedProducts(set),
    ]) {
      expect(
        Object.fromEntries(rows.map((e) => [e.title, e.physicalModelKind])),
      ).toEqual({
        "Classic Tournament Pack": "vintage_deck_box",
        "Starter Deck": "vintage_deck_box",
        "New Tournament Pack": "modern_tournament_pack",
        "Future edition": "modern_tournament_pack",
        "Future Tournament Pack Display": "booster_box",
      });
    }
    expect(
      resolveSealedModelKind(
        "precon_deck",
        "Imported Tournament Pack",
        null,
        2008,
      ),
    ).toBe("modern_tournament_pack");
  });

  it("prints the bundle name separately from the badge and counts cards, not boosters", () => {
    const bundle = SEALED_PRODUCT_MODEL_KINDS.indexOf("secret_lair_bundle_box");
    const tournament = SEALED_PRODUCT_MODEL_KINDS.indexOf(
      "modern_tournament_pack",
    );
    expect([bundle, tournament]).toEqual([21, 22]);
    expect(
      panelCopy(bundle, {
        ...DEFAULT_PRODUCT_SKIN,
        title: "Secret Lair Drop",
        retailBadgeOverride: "Secret Lair Bundle Spring Superdrop",
      }),
    ).toMatchObject({ name: "Spring Superdrop", kind: "Secret Lair Bundle" });
    expect(
      panelCopy(bundle, {
        ...DEFAULT_PRODUCT_SKIN,
        title: "Reality Fracture",
        retailBadgeOverride: "SECRET LAIR BUNDLE",
      }),
    ).toMatchObject({ name: "Reality Fracture", kind: "Secret Lair Bundle" });
    expect(
      panelCopy(tournament, {
        ...DEFAULT_PRODUCT_SKIN,
        title: "Ravnica",
        retailBadgeOverride: "Ravnica Tournament Pack",
      }),
    ).toMatchObject({
      name: "Ravnica",
      kind: "Tournament Pack",
      count: "75 cards",
      contents: "75 cards",
    });
  });

  it("centres two through five deck sets in the two stepped rows", () => {
    const template = new T.Group();
    for (let i = 0; i < 6; i++) {
      const bay = new T.Group();
      bay.userData.deckSlot = i;
      bay.position.set(((i % 3) - 1) * 0.77, 0, Math.floor(i / 3));
      template.add(bay);
    }
    for (const count of [2, 3, 4, 5, 6]) {
      const root = template.clone();
      layoutDisplayDecks(root, count);
      const visible = root.children.filter((o) => o.visible);
      expect(visible).toHaveLength(count);
      expect(
        new Set(visible.map((o) => o.position.toArray().join())).size,
      ).toBe(count);
      expect(visible.reduce((sum, o) => sum + o.position.x, 0)).toBeCloseTo(0);
    }
  });
});

// Public CI has no runtime artwork. Point this at the sealed directory to
// verify the actual release files, independently of the headless bounds proxy.
const directory = process.env.SPELLWAKE_SEALED_MODELS_DIR;
for (const [kind, style, pouchCount] of forms) {
  it.skipIf(!directory)(
    `loads and seeks the shipped ${kind} geometry`,
    async () => {
      const bytes = await Bun.file(
        join(directory!, kind + ".glb"),
      ).arrayBuffer();
      const { scene, animations } = await new GLTFLoader().parseAsync(
        bytes,
        "",
      );
      const clip = animations[0]!;
      expect(clip.duration).toBe(1);
      expect(clip.tracks.every((track) => track.times[0] === 0)).toBe(true);
      const panels = new Set<string>();
      const drops = new Map<number, T.Mesh>();
      const parts = new Map<string, T.Object3D[]>();
      let pouches = 0,
        changingContact = false;
      scene.traverse((object) => {
        const label = object.userData.part;
        if (label) parts.set(label, [...(parts.get(label) ?? []), object]);
        if (!(object instanceof T.Mesh)) return;
        const { stock, panel, pouch } = object.userData;
        expect(["flock", "brass", "board", "linen", "foil"]).toContain(stock);
        const {
          position,
          normal,
          uv,
          _visibility: contact,
        } = object.geometry.attributes;
        expect(contact.itemSize).toBe(4);
        expect(contact.normalized).toBe(true);
        expect(contact.count).toBe(position.count);
        expect(uv.count).toBe(position.count);
        expect(normal.count).toBe(position.count);
        for (let i = 0; i < contact.count; i++) {
          changingContact ||=
            contact.getX(i) !== contact.getY(i) ||
            contact.getY(i) !== contact.getZ(i);
        }
        if (pouch) {
          expect(stock).toBe("foil");
          pouches++;
        }
        if (panel) {
          panels.add(panel.style);
          if (panel.style === "drop") drops.set(panel.index, object);
          expect(panel.aspect).toBeGreaterThan(0);
          expect(Number.isInteger(panel.index)).toBe(true);
        }
      });
      expect(panels.has(style)).toBe(true);
      expect(pouches).toBe(pouchCount);
      expect(changingContact).toBe(true);
      const mixer = new T.AnimationMixer(scene);
      const action = mixer.clipAction(clip).setLoop(T.LoopOnce, 1).play();
      action.clampWhenFinished = true;
      const pose = (time: number) => {
        action.paused = false;
        mixer.setTime(time);
        scene.updateMatrixWorld(true);
        const values: number[] = [];
        scene.traverse((n) => values.push(...n.matrixWorld.elements));
        expect(values.every(Number.isFinite)).toBe(true);
        return values;
      };
      const closed = pose(0);
      const halfway = pose(0.5);
      expect(halfway).not.toEqual(closed);
      expect(pose(1)).not.toEqual(halfway);
      if (kind === "secret_lair_bundle_box") {
        expect([...drops.keys()].sort()).toEqual([0, 1, 2, 3, 4]);
        expect(panels).toEqual(
          new Set(["lairCover", "lairSpine", "lairLining", "drop", "back"]),
        );
        const centres = Array.from({ length: 5 }, (_, i) =>
          drops.get(i)!.getWorldPosition(new T.Vector3()),
        );
        for (let i = 1; i < centres.length; i++) {
          expect(centres[i]!.x - centres[i - 1]!.x).toBeGreaterThan(0.45);
          expect(centres[i]!.y).toBeGreaterThan(0.7);
        }
        expect(parts.get("Book hinge")![0]!.rotation.x).toBeCloseTo(
          T.MathUtils.degToRad(-108),
        );
      }
      if (kind === "modern_tournament_pack") {
        for (const panel of [
          "card",
          "rules",
          "side",
          "back",
          "spine",
          "leaves",
        ])
          expect(panels.has(panel)).toBe(true);
        expect(parts.get("Flip hinge")![0]!.rotation.x).toBeCloseTo(
          T.MathUtils.degToRad(-115),
        );
        expect(parts.get("Gusset hinge")).toHaveLength(2);
        for (const wing of parts.get("Gusset hinge")!) {
          expect(Math.abs(wing.rotation.z)).toBeCloseTo(
            T.MathUtils.degToRad(145),
          );
        }
        expect(parts.get("Cellophane")).toHaveLength(1);
        const deck = parts.get("Sealed 75")![0]!;
        expect(deck.position.y).toBeGreaterThan(0.7);
        expect(parts.get("Rules insert")![0]!.position.y).toBeGreaterThan(
          deck.position.y,
        );
      }
      expect(pose(0)).toEqual(closed);
      mixer.stopAllAction();
      mixer.uncacheRoot(scene);
    },
  );
}

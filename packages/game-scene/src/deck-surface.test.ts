import { expect, test } from "bun:test";
import { createWornSleeveGeometries, SLEEVE_WEAR_TIERS } from "spellwake-renderer-benchmark/wear-effects";
import { CARD_HEIGHT, CARD_WIDTH } from "spellwake-renderer-benchmark/card-geometry";
import {
  createWornSleeveLining, tableSleeveWear, WORN_SLEEVE_HEIGHT, WORN_SLEEVE_WIDTH, type CosmeticSleeve3DSpec,
} from "./cosmetic-sleeve-3d";
import { deckOnTable } from "./deck-surface";

const sleeve = { id: "sleeve" } as CosmeticSleeve3DSpec;
const printedBack = { id: "back" } as CosmeticSleeve3DSpec;
const deck = { sleeve, back: sleeve, printedBack, finish: "matte" as const, viewer: true };

test("a deck's cards keep one sleeve on the table and its tokens lie bare", () => {
  for (const typeLine of ["Creature — Goblin", "Battle — Siege // Creature — Bear", undefined]) {
    expect(deckOnTable({ kind: "face", deck, fallback: { name: "Card", typeLine } })).toBe(deck);
  }
  const token = { deck, fallback: { name: "Goblin", typeLine: "Token Creature — Goblin" } };
  expect(deckOnTable({ kind: "face", ...token })).toMatchObject({ sleeve: null, back: printedBack });
  // A concealed card must not give itself away by losing its sleeve.
  expect(deckOnTable({ kind: "back", ...token })).toBe(deck);
  expect(deckOnTable({ kind: "face", faceDown: true, ...token })).toBe(deck);
});

test("a worn sleeve shows an opaque border around a face-up card at every grade", () => {
  for (const tier of SLEEVE_WEAR_TIERS.filter(({ cornerBend }) => cornerBend > 0)) {
    const { spec, profile } = tableSleeveWear(tier, tier.defaultSeed);
    const geos = createWornSleeveGeometries(profile, spec.cornerBend, spec.lipWave, false);
    const lining = createWornSleeveLining(geos.backFace);
    lining.computeBoundingBox();
    expect(lining.boundingBox!.max.x).toBeGreaterThan(CARD_WIDTH / 2);
    expect(lining.boundingBox!.min.y).toBeLessThan(-CARD_HEIGHT / 2);
    const position = lining.getAttribute("position");
    const normal = lining.getAttribute("normal");
    let facing = 0;
    for (let i = 0; i < position.count; i++) {
      facing += Math.sign(normal.getZ(i));
      // Nothing behind the card may poke through its face.
      if (Math.abs(position.getX(i)) < CARD_WIDTH / 2 && Math.abs(position.getY(i)) < CARD_HEIGHT / 2)
        expect(position.getZ(i)).toBeLessThan(0);
    }
    expect(facing / position.count).toBeGreaterThan(0.95);
    lining.dispose();
    geos.dispose();
  }
});

test("no worn sleeve loses a corner on the table, whatever its seed", () => {
  for (const tier of SLEEVE_WEAR_TIERS.filter(({ cornerBend }) => cornerBend > 0)) {
    for (const seed of [1, 141, 317, 523, 739, 947, 999]) {
      const { spec, profile } = tableSleeveWear(tier, seed);
      // The film shader starts tearing at 0.92, and the side seam peels from 0.78.
      expect(spec.cornerBend).toBeLessThanOrEqual(0.78);
      const geos = createWornSleeveGeometries(profile, spec.cornerBend, spec.lipWave, false);
      const position = geos.backFace.getAttribute("position");
      for (const sx of [-1, 1]) for (const sy of [-1, 1]) {
        let reach = -Infinity;
        for (let i = 0; i < position.count; i++)
          reach = Math.max(reach, sx * position.getX(i) + sy * position.getY(i));
        // The rounded tip of an unfolded sleeve, measured along its diagonal.
        const tip = (WORN_SLEEVE_WIDTH + WORN_SLEEVE_HEIGHT) / 2 - 0.085 * (2 - Math.SQRT2);
        expect(reach).toBeGreaterThan(tip - 0.02);
      }
      geos.dispose();
    }
  }
});

import { afterEach, describe, expect, test } from "bun:test";
import {
  bakeAndSaveCustomCardFaces,
  clearBakedCardCache,
  computePrintingVisualSignature,
  deleteBakedCardsForCard,
  getOrBakeCustomCardFaceUrl,
  makeBakedCardKey,
  peekBakedCustomCardUrl,
} from "./baked-card-cache";
import { createDefaultPrinting, DEFAULT_CUSTOM_SET } from "./card-printing";
import { createEmptyDraftFace } from "./studio-draft";

describe("baked custom card image cache", () => {
  afterEach(async () => {
    await clearBakedCardCache();
  });

  test("bakes once on save, serves cached image on repeat reads, and evicts stale revisions on re-edit", async () => {
    let renderCalls = 0;
    const mockRender = async () => {
      renderCalls += 1;
      return new Blob([`fake-png-${renderCalls}`], { type: "image/png" });
    };

    const printing = createDefaultPrinting({ frameStyle: "modern", watermark: "izzet" });
    const faces = [
      {
        ...createEmptyDraftFace("Storm Conduit"),
        manaCost: "{U}{R}",
        typeLine: "Creature \u2014 Weird",
        oracleText: "Whenever you cast an instant or sorcery spell, scry 1.",
        power: "2",
        toughness: "2",
      },
    ];

    const first = await bakeAndSaveCustomCardFaces({
      cardId: "card-1",
      revisionId: "rev-1",
      layout: "normal",
      rarity: "rare",
      faces,
      printing,
      customSet: DEFAULT_CUSTOM_SET,
      renderBlob: mockRender,
    });
    expect(first.frontUrl).toBeTruthy();
    expect(first.backUrl).toBeNull();
    expect(renderCalls).toBe(1);

    // Repeat lookup for the same revision + visual signature reuses cached blob without re-rendering.
    const sig = computePrintingVisualSignature(printing, DEFAULT_CUSTOM_SET);
    const key1 = makeBakedCardKey("rev-1", 0, sig);
    expect(peekBakedCustomCardUrl(key1)).toBe(first.frontUrl);

    const hitUrl = await getOrBakeCustomCardFaceUrl({
      cardId: "card-1",
      revisionId: "rev-1",
      faceIndex: 0,
      visualSignature: sig,
      input: {
        kind: "card_face",
        layout: "normal",
        rarity: "rare",
        face: { name: "Storm Conduit", typeLine: "Creature", oracleText: "" },
      },
      renderBlob: mockRender,
    });
    expect(hitUrl).toBe(first.frontUrl);
    expect(renderCalls).toBe(1);

    // Saving an edited revision automatically bakes the new revision and evicts the old one.
    const second = await bakeAndSaveCustomCardFaces({
      cardId: "card-1",
      revisionId: "rev-2",
      layout: "normal",
      rarity: "mythic",
      faces,
      printing,
      customSet: DEFAULT_CUSTOM_SET,
      renderBlob: mockRender,
    });
    expect(second.frontUrl).toBeTruthy();
    expect(second.frontUrl).not.toBe(first.frontUrl);
    expect(renderCalls).toBe(2);
    expect(peekBakedCustomCardUrl(key1)).toBeNull();

    // Deleting the card cleans up its baked image immediately.
    const key2 = makeBakedCardKey("rev-2", 0, sig);
    expect(peekBakedCustomCardUrl(key2)).toBe(second.frontUrl);
    await deleteBakedCardsForCard("card-1");
    expect(peekBakedCustomCardUrl(key2)).toBeNull();
  });

  test("bakes both faces for flippable DFC layouts and changes signature when visual printing changes", async () => {
    let renderCalls = 0;
    const mockRender = async () => {
      renderCalls += 1;
      return new Blob([`dfc-${renderCalls}`], { type: "image/png" });
    };

    const printingA = createDefaultPrinting({ frameStyle: "modern", securityStamp: "oval" });
    const printingB = createDefaultPrinting({ frameStyle: "showcase", securityStamp: "acorn" });
    expect(computePrintingVisualSignature(printingA, DEFAULT_CUSTOM_SET)).not.toBe(
      computePrintingVisualSignature(printingB, DEFAULT_CUSTOM_SET),
    );

    const baked = await bakeAndSaveCustomCardFaces({
      cardId: "card-dfc",
      revisionId: "rev-dfc-1",
      layout: "transform",
      rarity: "rare",
      faces: [createEmptyDraftFace("Front Face"), createEmptyDraftFace("Back Face")],
      printing: printingA,
      customSet: DEFAULT_CUSTOM_SET,
      renderBlob: mockRender,
    });
    expect(baked.frontUrl).toBeTruthy();
    expect(baked.backUrl).toBeTruthy();
    expect(renderCalls).toBe(2);
  });
});

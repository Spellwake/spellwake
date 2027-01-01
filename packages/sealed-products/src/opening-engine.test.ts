import { describe, expect, test } from "bun:test";
import {
  SEALED_MINT_POLICY,
  SEALED_PRODUCT_LINES,
  SEALED_PRODUCT_MODEL_KINDS,
  UNIVERSAL_SEALED_CATALOG,
  UNIVERSAL_SEALED_CATALOG_LIST,
  classifyMtgjsonProductLine,
  coinsFromMsrpUsdCents,
  compileMtgjsonSetListToIndex,
  compileMtgjsonSetToSealedProducts,
  computeSurgeWindowStarting,
  generateCatalogSqlSeed,
  openSealedProduct,
  resolveSealedModelKind,
  quoteSmoothV2SealedProduct,
  resolveMtgjsonCardFinish,
  windowUnitPriceCoins,
  type MtgjsonSetInput,
} from "./index.ts";

const TEST_SEED_A =
  "a1b2c3d4e5f60718293a4b5c6d7e8f90112233445566778899aabbccddeeff00";
const TEST_SEED_B =
  "ffeeddccbbaa99887766554433221100908f7e6d5c4b3a291807f6e5d4c3b2a1";

describe("universal MTG sealed product catalog & mint-on-open engine", () => {
  test("covers every single one of the 22 product lines and all registered 3D models across curated and imported products", () => {
    const linesPresent = new Set(
      UNIVERSAL_SEALED_CATALOG_LIST.map((item) => item.productLine),
    );
    const imported = compileMtgjsonSetToSealedProducts({
      code: "TST",
      name: "Test Expansion",
      sealedProduct: [
        { name: "Welcome Deck", category: "deck" },
        { name: "3-Booster Draft Pack", category: "limited_aid_tool" },
        { name: "Retail Tin", category: "box_set" },
        { name: "Starter Collection", category: "box_set" },
        { name: "Commander Deck Display", category: "deck_box" },
        { name: "Planeswalker Deck", category: "deck", subtype: "planeswalker" },
        { name: "Middle-earth Scene Box", category: "box_set" },
        { name: "Secret Lair Bundle Spring Superdrop", category: "box_set" },
        { name: "Tournament Pack", category: "limited_aid_tool", releaseDate: "2003-10-01" },
      ],
    });
    const modelsPresent = new Set(
      [...UNIVERSAL_SEALED_CATALOG_LIST, ...imported].map((item) => item.physicalModelKind),
    );
    for (const line of SEALED_PRODUCT_LINES) {
      expect(linesPresent.has(line)).toBe(true);
    }
    for (const model of SEALED_PRODUCT_MODEL_KINDS) {
      expect(modelsPresent.has(model)).toBe(true);
    }
    expect(SEALED_MINT_POLICY).toBe("mint_on_open");
  });

  test("opens every single catalog SKU cleanly on the fly with authentic slot order", () => {
    for (const item of UNIVERSAL_SEALED_CATALOG_LIST) {
      const opened = openSealedProduct(UNIVERSAL_SEALED_CATALOG, item.skuKey, {
        seedHex: TEST_SEED_A,
        mode: item.skuKey === "fdn_master_case_6box" ? "unpack_container" : "open_all",
      });
      expect(opened.skuKey).toBe(item.skuKey);
      expect(opened.mintPolicy).toBe("mint_on_open");
      if (item.skuKey === "fdn_master_case_6box") {
        expect(opened.unpackedProducts).toEqual([
          {
            skuKey: "fdn_play_booster_box_36",
            title: "Foundations Play Booster Display Box (36 Packs)",
            quantity: 6,
          },
        ]);
      } else {
        expect(opened.totalCards).toBeGreaterThan(0);
        expect(opened.flatContents.length).toBeGreaterThan(0);
        for (const pack of opened.packs) {
          pack.cards.forEach((card, idx) => {
            expect(card.position).toBe(idx + 1);
            expect(card.fromBack).toBe(pack.cards.length - idx);
          });
        }
      }
    }
  });

  test("preserves exact 1993 Alpha 15-card physical order (uncommons right before back rare)", () => {
    const result = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "lea_draft_booster", {
      seedHex: TEST_SEED_A,
    });
    expect(result.packs).toHaveLength(1);
    const cards = result.packs[0]!.cards;
    expect(cards).toHaveLength(15);
    // Positions 1..11 are commons, 12..14 are uncommons (fromBack 4, 3, 2), 15 is rare (fromBack 1).
    for (let i = 0; i < 11; i += 1) expect(cards[i]!.rarity).toBe("common");
    for (let i = 11; i < 14; i += 1) expect(cards[i]!.rarity).toBe("uncommon");
    expect(cards[12]!.fromBack).toBe(3);
    expect(cards[12]!.rarity).toBe("uncommon");
    expect(cards[14]!.rarity).toBe("rare");
    expect(cards[14]!.fromBack).toBe(1);
  });

  test("balances WUBRG colors and prevents duplicate nonfoil commons in Play Boosters", () => {
    const result = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "fdn_play_booster", {
      seedHex: TEST_SEED_A,
    });
    const commons = result.packs[0]!.cards.slice(0, 6);
    expect(commons).toHaveLength(6);
    const ids = new Set(commons.map((c) => c.printingId));
    expect(ids.size).toBe(6);
    const monoColors = new Set(
      commons.filter((c) => c.colors.length === 1).map((c) => c.colors[0]),
    );
    expect(monoColors.has("W")).toBe(true);
    expect(monoColors.has("U")).toBe(true);
    expect(monoColors.has("B")).toBe(true);
    expect(monoColors.has("R")).toBe(true);
    expect(monoColors.has("G")).toBe(true);
  });

  test("is deterministic per seedHex and unpacks nested 6-box Master Case to 216 Play Boosters (3,024 cards)", () => {
    const first = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "fdn_play_booster", {
      seedHex: TEST_SEED_A,
    });
    const replay = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "fdn_play_booster", {
      seedHex: TEST_SEED_A,
    });
    const other = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "fdn_play_booster", {
      seedHex: TEST_SEED_B,
    });
    expect(replay.packs[0]!.cards.map((c) => c.printingId)).toEqual(
      first.packs[0]!.cards.map((c) => c.printingId),
    );
    expect(other.packs[0]!.cards.map((c) => c.printingId)).not.toEqual(
      first.packs[0]!.cards.map((c) => c.printingId),
    );

    const fullCase = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "fdn_master_case_6box", {
      seedHex: TEST_SEED_A,
      mode: "open_all",
    });
    expect(fullCase.packs).toHaveLength(216);
    expect(fullCase.totalCards).toBe(3024);
    expect(fullCase.revealTree.containerSkuKey).toBe("fdn_master_case_6box");
    expect(fullCase.revealTree.packs).toHaveLength(216);
  });

  test("never mints duplicate serialized plaque numbers across concurrent/sequential claims", () => {
    const claimed = new Set<string>();
    const customClaim = (_poolKey: string, cap: number): string | null => {
      if (claimed.size >= 1) return null;
      const serial = `001 / ${cap}`;
      claimed.add(serial);
      return serial;
    };
    const seenSerials: string[] = [];
    for (let i = 0; i < 20; i += 1) {
      const hex = `${String(i + 10).padStart(2, "0")}${TEST_SEED_A.slice(2)}`;
      const res = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "mh3_collector_booster", {
        seedHex: hex,
        claimSerial: customClaim,
      });
      for (const card of res.packs[0]!.cards) {
        if (card.serialNumber) seenSerials.push(card.serialNumber);
      }
    }
    expect(new Set(seenSerials).size).toBe(seenSerials.length);
  });

  test("compiles arbitrary MTGJSON v5 set payloads into executable sealed products and SQL seed", () => {
    const mockMtgjsonSet: MtgjsonSetInput = {
      code: "TST",
      name: "Test Expansion",
      type: "expansion",
      releaseDate: "2025-06-01",
      cards: [
        { uuid: "11111111-1111-4111-8111-111111111111", name: "Test Common", number: "1", rarity: "common", colors: ["W"] },
        { uuid: "22222222-2222-4222-8222-222222222222", name: "Test Uncommon", number: "2", rarity: "uncommon", colors: ["U"] },
        { uuid: "33333333-3333-4333-8333-333333333333", name: "Test Mythic", number: "3", rarity: "mythic", colors: ["R"] },
      ],
      booster: {
        play: {
          boosters: [{ contents: { common: 2, uncommon: 1, rare: 1 }, weight: 1 }],
          sheets: {
            common: { cards: { "11111111-1111-4111-8111-111111111111": 1 }, allowDuplicates: true },
            uncommon: { cards: { "22222222-2222-4222-8222-222222222222": 1 } },
            rare: { cards: { "33333333-3333-4333-8333-333333333333": 1 }, foil: true },
          },
        },
      },
      sealedProduct: [
        {
          uuid: "44444444-4444-4444-8444-444444444444",
          name: "Test Expansion Play Booster Box",
          category: "booster_box",
          contents: { pack: [{ code: "play", set: "TST", count: 30 }] },
        },
      ],
    };

    const compiled = compileMtgjsonSetToSealedProducts(mockMtgjsonSet);
    expect(compiled).toHaveLength(2);
    expect(classifyMtgjsonProductLine("booster_case", undefined, "Master Case")).toBe("sealed_case");

    const catalog = new Map(compiled.map((p) => [p.skuKey, p]));
    const openedBox = openSealedProduct(catalog, "tst_test_expansion_play_booster_box", {
      seedHex: TEST_SEED_A,
      mode: "open_all",
    });
    expect(openedBox.packs).toHaveLength(30);
    expect(openedBox.totalCards).toBe(120);
    expect(openedBox.packs[0]!.cards[3]!.rarity).toBe("mythic");
    expect(openedBox.packs[0]!.cards[3]!.finishKind).toBe("traditional");

    const sql = generateCatalogSqlSeed(compiled);
    expect(sql).toContain("INSERT INTO app.sealed_product");
    expect(sql).toContain("INSERT INTO app.sealed_product_sheet");
    expect(sql).not.toContain("'[]'::jsonb");
  });

  test("enforces 256-bit CSPRNG sensitivity, rejects cyclic containers, and classifies Showcase / nonFoilCommon accurately", () => {
    // Flip a single bit in the last byte of a 256-bit seed -> must yield completely distinct stream & receipt.
    const seed1 = "0000000000000000000000000000000000000000000000000000000000000000";
    const seed2 = "0000000000000000000000000000000000000000000000000000000000000001";
    const r1 = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "fdn_play_booster", { seedHex: seed1 });
    const r2 = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "fdn_play_booster", { seedHex: seed2 });
    expect(r1.seedFingerprint).not.toBe(r2.seedFingerprint);
    expect(r1.receiptId).not.toBe(r2.receiptId);

    // Cyclic containers must fail closed immediately instead of exponentially amplifying.
    const cyclic = new Map(UNIVERSAL_SEALED_CATALOG);
    const loopA = {
      ...UNIVERSAL_SEALED_CATALOG.get("fdn_play_booster_box_36")!,
      skuKey: "loop_a",
      components: [{ kind: "sub_product" as const, skuKey: "loop_b", quantity: 10, label: "Loop B" }],
    };
    const loopB = {
      ...UNIVERSAL_SEALED_CATALOG.get("fdn_play_booster_box_36")!,
      skuKey: "loop_b",
      components: [{ kind: "sub_product" as const, skuKey: "loop_a", quantity: 10, label: "Loop A" }],
    };
    cyclic.set("loop_a", loopA);
    cyclic.set("loop_b", loopB);
    expect(() =>
      openSealedProduct(cyclic, "loop_a", { seedHex: seed1, mode: "open_all" }),
    ).toThrow(/Cyclic sealed container/);

    // "Showcase" / "Slipcase" must never misclassify as wholesale sealed_case.
    expect(classifyMtgjsonProductLine("box_set", undefined, "Foundations Showcase Slipcase")).toBe("box_set");
    expect(classifyMtgjsonProductLine(undefined, undefined, "Modern Horizons 3 Play Booster")).toBe("play_booster");
    expect(classifyMtgjsonProductLine(undefined, undefined, "Champions of Kamigawa Draft Booster")).toBe("draft_booster");
    expect(classifyMtgjsonProductLine(undefined, undefined, "Foundations Collector Booster")).toBe("collector_booster");
    expect(classifyMtgjsonProductLine(undefined, undefined, "Foundations Booster Box")).toBe("booster_box");

    // Collector boosters emit foil commons/uncommons (never nonfoil).
    const neo = openSealedProduct(UNIVERSAL_SEALED_CATALOG, "neo_collector_booster", { seedHex: seed1 });
    for (const card of neo.packs[0]!.cards) {
      expect(card.finishKind).not.toBe("nonfoil");
    }
  });

  test("matches Rust & Postgres Smooth V2 pricing coin-for-coin with 0.60x (600-coin) overstock floor", () => {
    expect(coinsFromMsrpUsdCents(500)).toBe(1000);
    expect(coinsFromMsrpUsdCents(3250)).toBe(6500);
    // Exact Rust test vectors from services/application/src/sealed_products.rs:
    expect(
      quoteSmoothV2SealedProduct({
        basePriceCoins: 6000,
        packEquivalentUnits: 6,
        quantity: 1,
        startingPackUnits: 1000,
        remainingPackUnits: 1000,
      }).totalCoins,
    ).toBe(6015);
    expect(
      quoteSmoothV2SealedProduct({
        basePriceCoins: 6000,
        packEquivalentUnits: 6,
        quantity: 1,
        startingPackUnits: 1000,
        remainingPackUnits: 500,
      }).totalCoins,
    ).toBe(9015);
    expect(
      quoteSmoothV2SealedProduct({
        basePriceCoins: 6000,
        packEquivalentUnits: 6,
        quantity: 1,
        startingPackUnits: 1000,
        remainingPackUnits: 100,
      }).totalCoins,
    ).toBe(15519);
    expect(
      quoteSmoothV2SealedProduct({
        basePriceCoins: 36000,
        packEquivalentUnits: 36,
        quantity: 1,
        startingPackUnits: 777,
        remainingPackUnits: 200,
      }).totalCoins,
    ).toBe(66211);

    // 2x overstock (W > N) smoothly discounts to the bounded 0.60x (600-coin) clearance floor.
    expect(
      windowUnitPriceCoins({
        basePriceCoins: 1000n,
        windowStarting: 20000n,
        remaining: 20000n,
        normalQuantity: 10000n,
      }),
    ).toBe(600n);

    // Surge drip preserves R/W when R/W >= 0.15 (with normal pinned >= W') so price never crashes.
    const wPrime = computeSurgeWindowStarting(2500n, 10000n, 2000n);
    const before = windowUnitPriceCoins({
      basePriceCoins: 1000n,
      windowStarting: 10000n,
      remaining: 2500n,
      normalQuantity: 10000n,
    });
    const after = windowUnitPriceCoins({
      basePriceCoins: 1000n,
      windowStarting: wPrime,
      remaining: 4500n,
      normalQuantity: wPrime,
    });
    expect(after).toBe(before);

    // MTGJSON promoType & setList index compilation
    expect(
      resolveMtgjsonCardFinish({ promoTypes: ["neoninkred"], sheetFoil: true }),
    ).toEqual({ finishKind: "neon_ink", neonColor: "red" });
    expect(
      resolveMtgjsonCardFinish({ promoTypes: ["manafoil"], sheetFoil: true }),
    ).toEqual({ finishKind: "pattern_foil", patternKind: "mana_foil" });
    expect(
      resolveMtgjsonCardFinish({ promoTypes: ["confettifoil"], sheetFoil: true }),
    ).toEqual({ finishKind: "confetti" });
    expect(
      resolveMtgjsonCardFinish({ promoTypes: ["oilslick"], sheetFoil: true }),
    ).toEqual({ finishKind: "oil_slick" });
    expect(
      resolveMtgjsonCardFinish({ promoTypes: ["textured"], sheetFoil: true }),
    ).toEqual({ finishKind: "textured" });
    expect(
      resolveMtgjsonCardFinish({ promoTypes: ["raisedfoil"], sheetFoil: true }),
    ).toEqual({ finishKind: "raised_foil" });
    expect(
      resolveMtgjsonCardFinish({ promoTypes: ["ripplefoil"], sheetFoil: true }),
    ).toEqual({ finishKind: "ripple" });
    expect(
      resolveMtgjsonCardFinish({ promoTypes: ["firstplacefoil"], sheetFoil: true }),
    ).toEqual({ finishKind: "first_place" });
    expect(
      resolveMtgjsonCardFinish({ promoTypes: ["silverscroll"], sheetFoil: true }),
    ).toEqual({ finishKind: "silver_scroll" });
    const idx = compileMtgjsonSetListToIndex([
      {
        code: "KLD",
        name: "Kaladesh",
        type: "expansion",
        releaseDate: "2016-09-30",
        sealedProduct: [
          {
            uuid: "92c69f84-459a-5dd4-9c4b-bf63a5a85368",
            name: "Kaladesh Prerelease Kit",
            category: "limited_aid_tool",
            subtype: "prerelease_kit",
          },
        ],
      },
    ]);
    expect(idx[0]?.productLine).toBe("prerelease_pack");
    expect(idx[0]?.physicalModelKind).toBe("prerelease_pack");
    expect(idx[0]?.basePriceCoins).toBe(6000);

    // Bulk discounts & Collector Box pack-equivalent parity
    const bulkIdx = compileMtgjsonSetListToIndex([
      {
        code: "FDN",
        name: "Foundations",
        type: "core",
        releaseDate: "2024-11-15",
        sealedProduct: [
          {
            uuid: "fdn-bundle-1",
            name: "Foundations Bundle",
            category: "bundle",
            subtype: "bundle",
          },
          {
            uuid: "fdn-gift-1",
            name: "Foundations Gift Bundle",
            category: "bundle",
            subtype: "gift_bundle",
          },
          {
            uuid: "fdn-box-1",
            name: "Foundations Play Booster Box",
            category: "booster_box",
            subtype: "play",
            contents: { sealed: [{ count: 36, name: "Foundations Play Booster", set: "fdn", uuid: "p" }] },
          },
          {
            uuid: "fdn-cbox-1",
            name: "Foundations Collector Booster Box",
            category: "booster_box",
            subtype: "collector",
            contents: { sealed: [{ count: 12, name: "Foundations Collector Booster", set: "fdn", uuid: "c" }] },
          },
        ],
      },
    ]);
    const byTitle = (t: string) => bulkIdx.find((e) => e.title === t);
    expect(byTitle("Foundations Bundle")?.basePriceCoins).toBe(8550); // 5% off 9,000
    expect(byTitle("Foundations Gift Bundle")?.basePriceCoins).toBe(13300); // 5% off 14,000
    expect(byTitle("Foundations Play Booster Box")?.basePriceCoins).toBe(32400); // 10% off 36,000
    expect(byTitle("Foundations Play Booster Box")?.packEquivalentUnits).toBe(36);
    expect(byTitle("Foundations Collector Booster Box")?.basePriceCoins).toBe(54000); // 10% off 60,000
    expect(byTitle("Foundations Collector Booster Box")?.packEquivalentUnits).toBe(60);
    expect(byTitle("Foundations Gift Bundle")?.physicalModelKind).toBe("bundle_box");
  });

  test("routes classic Starter Decks, Secret Lair Bundles, Commander/Precon Decks, Toolkits, and Draft Nights accurately with title-only input", () => {
    const cases: readonly [string, string, string][] = [
      ["Alpha Starter Deck", "tournament_pack", "vintage_deck_box"],
      ["Ravnica Tournament Pack", "tournament_pack", "modern_tournament_pack"],
      ["Secret Lair Bundle April Superdrop Full of Foils", "secret_lair", "secret_lair_bundle_box"],
      ["Secret Lair Drop Dandân Deck", "secret_lair", "secret_lair_sleeve"],
      ["Secret Lair Commander Deck Angels They're Just Like Us", "commander_deck", "commander_precon_box"],
      ["Warhammer 40,000 Commander Deck Forces of the Imperium", "commander_deck", "commander_precon_box"],
      ["Tenth Edition Theme Deck Arcanis's Guile", "precon_deck", "modern_deck_box"],
      ["Duel Decks: Elves vs. Goblins", "duel_deck", "starter_kit_box"],
      ["Amonkhet Deck Builder's Toolkit", "bundle", "toolkit_box"],
      ["Foundations Gift Bundle", "gift_bundle", "bundle_box"],
      ["Lorwyn Eclipsed Draft Night", "multiplayer_box", "multiplayer_board_box"],
      ["Planechase Anthology", "multiplayer_box", "multiplayer_board_box"],
      ["Ravnica: Clue Edition", "multiplayer_box", "multiplayer_board_box"],
      ["Amonkhet Booster Battle Pack", "starter_kit", "starter_kit_box"],
      ["Double Masters Box Topper Pack", "promo_pack", "booster_pack"],
      ["Tarkir: Dragonstorm Prerelease Booster Abzan", "play_booster", "booster_pack"],
      ["Ravnica Allegiance Mythic Edition", "booster_box", "booster_box"],
    ];
    for (const [title, expectedLine, expectedModel] of cases) {
      const line = classifyMtgjsonProductLine(undefined, undefined, title);
      expect(line, `productLine for "${title}"`).toBe(expectedLine);
      expect(resolveSealedModelKind(line, title), `modelKind for "${title}"`).toBe(expectedModel);
    }
  });
});

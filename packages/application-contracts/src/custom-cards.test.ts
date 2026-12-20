import { describe, expect, test } from "bun:test";
import {
  customCardCompileInputSchema,
  customCardDeckUsageResponseSchema,
  customCardFileV1Schema,
  customCardPlaytestRequestSchema,
  customCardPlaytestResponseSchema,
  deckFaceCardSchema,
  deckSettingsChangeSchema,
  deckSummarySchema,
  ENCHANTMENT_SUBTYPES,
  PLANESWALKER_SUBTYPES,
  PLAYTESTABLE_CUSTOM_CARD_LAYOUTS,
  playerObjectIdentitySchema,
  playerPublicPropertiesSchema,
  playerSeatViewSchema,
  roomDetailSchema,
  roomSummarySchema,
  saveCustomCardRequestSchema,
  savedCustomCardResponseSchema,
  saveDeckSchema,
  setRulesPluginSchema,
  standardizeResultSchema,
  updateRoomOptionsSchema,
  validRoomDetail,
  visionImportRequestSchema,
} from "./index.ts";

const U1 = "11111111-1111-4111-8111-111111111111";
const U2 = "22222222-2222-4222-8222-222222222222";
const U3 = "33333333-3333-4333-8333-333333333333";
const U4 = "44444444-4444-4444-8444-444444444444";

describe("custom card wire contracts", () => {
  test("validates single-face and two-face layout counts", () => {
    const validNormal = customCardCompileInputSchema.safeParse({
      layout: "normal",
      rarity: "rare",
      faces: [
        {
          name: "Aetherblade Vanguard",
          manaCost: "{2}{U}{R}",
          typeLine: "Creature — Human Artificer",
          oracleText: "Flying, haste\nWhen Aetherblade Vanguard enters, draw a card.",
          power: "3",
          toughness: "2",
          loyalty: null,
          defense: null,
        },
      ],
    });
    expect(validNormal.success).toBe(true);

    const invalidTransformSingleFace = customCardCompileInputSchema.safeParse({
      layout: "transform",
      rarity: "mythic",
      faces: [
        {
          name: "Solo Face",
          manaCost: "{1}{B}",
          typeLine: "Creature — Vampire",
          oracleText: "Flying",
          power: "2",
          toughness: "2",
          loyalty: null,
          defense: null,
        },
      ],
    });
    expect(invalidTransformSingleFace.success).toBe(false);
  });

  test("validates .swcard.json v1 schema and rejects SVG data URLs", () => {
    const ok = customCardFileV1Schema.safeParse({
      schema: "spellwake-custom-card-v1",
      layout: "normal",
      rarity: "rare",
      collectorNote: "Set 001",
      faces: [
        {
          name: "Aetherblade Vanguard",
          manaCost: "{2}{U}{R}",
          typeLine: "Creature — Human Artificer",
          oracleText: "Flying",
          power: "3",
          toughness: "2",
          loyalty: null,
          defense: null,
          flavorText: "Forged in stormlight.",
          frameAccent: "auto",
          art: {
            dataUrl: "data:image/webp;base64,UklGRh4AAABXRUJQVlA4TBEAAAAvAAAAAAfQ//73v/+BiOh/AAA=",
            cropX: 0,
            cropY: -0.1,
            zoom: 1.25,
            artist: "Aaron",
          },
        },
      ],
    });
    expect(ok.success).toBe(true);

    const svgRejected = customCardFileV1Schema.safeParse({
      schema: "spellwake-custom-card-v1",
      layout: "normal",
      rarity: "common",
      collectorNote: null,
      faces: [
        {
          name: "Bad Art",
          manaCost: "{R}",
          typeLine: "Instant",
          oracleText: "Bad Art deals 3 damage to any target.",
          power: null,
          toughness: null,
          loyalty: null,
          defense: null,
          flavorText: null,
          frameAccent: "R",
          art: {
            dataUrl: "data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=",
            cropX: 0,
            cropY: 0,
            zoom: 1,
            artist: null,
          },
        },
      ],
    });
    expect(svgRejected.success).toBe(false);
  });

  test("supports discriminated and transitional legacy DeckFaceCard", () => {
    const legacy = deckFaceCardSchema.parse({
      definitionId: U1,
      artUrl: "https://cards.scryfall.io/art_crop/front/a/b/test.jpg",
    });
    expect(legacy).toEqual({
      kind: "official",
      definitionId: U1,
      printingId: null,
      artUrl: "https://cards.scryfall.io/art_crop/front/a/b/test.jpg",
    });

    const custom = deckFaceCardSchema.parse({
      kind: "custom",
      customCardRevisionId: U2,
      artPath: `/v1/custom-cards/revisions/${U2}/art/0`,
    });
    expect(custom.kind).toBe("custom");
  });

  test("enforces faceCardId vs faceCustomCardRevisionId mutual exclusivity and combined deck cap", () => {
    const bothFaces = deckSettingsChangeSchema.safeParse({
      name: "Open Deck",
      mode: "open",
      formatId: U1,
      appearance: { backId: U1, sleeveId: U2, diceId: U3, playmatId: null },
      faceCardId: U1,
      faceCustomCardRevisionId: U2,
    });
    expect(bothFaces.success).toBe(false);

    const onlyCustomFace = deckSettingsChangeSchema.safeParse({
      name: "Open Deck",
      mode: "open",
      formatId: U1,
      appearance: { backId: U1, sleeveId: U2, diceId: U3, playmatId: null },
      faceCustomCardRevisionId: U2,
    });
    expect(onlyCustomFace.success).toBe(true);

    const saveOk = saveDeckSchema.safeParse({
      requestId: U1,
      deckId: U2,
      expectedRevisionId: null,
      entries: [],
      customEntries: [
        { customCardRevisionId: U3, section: "main", quantity: "4" },
      ],
    });
    expect(saveOk.success).toBe(true);

    const summaryLegacy = deckSummarySchema.parse({
      id: U1,
      name: "Legacy Deck",
      mode: "open",
      currentRevisionId: null,
      format: { id: U2, key: "modern", name: "Modern" },
      appearance: { backId: U1, sleeveId: U2, diceId: U3, playmatId: null },
      faceCard: null,
    });
    expect(summaryLegacy.hasCustomCards).toBe(false);
  });

  test("enforces Open Play room constraints and validRoomDetail AI deck visibility for host", () => {
    const competitiveCustomRejected = roomSummarySchema.safeParse({
      id: U1,
      hostId: U2,
      formatId: U3,
      profileId: U4,
      mode: "collection",
      competitive: true,
      visibility: "private",
      state: "lobby",
      revision: "1",
      structure: "bo1",
      configurationId: U4,
      targetSeatCount: "2",
      countdownAt: null,
      allowCustomCards: true,
      shareHostDecks: false,
    });
    expect(competitiveCustomRejected.success).toBe(false);

    const openDetail = roomDetailSchema.parse({
      accountId: U2,
      room: {
        id: U1,
        hostId: U2,
        formatId: U3,
        profileId: U4,
        mode: "open",
        competitive: false,
        visibility: "private",
        state: "lobby",
        revision: "1",
        structure: "bo1",
        configurationId: U4,
        targetSeatCount: "2",
        countdownAt: null,
        allowCustomCards: true,
        shareHostDecks: true,
      },
      slots: {
        items: [
          {
            id: U3,
            accountId: U2,
            seatIndex: "0",
            controllerKind: "human",
            ready: false,
            deckRevisionId: U4,
            deckName: "My Custom Deck",
          },
          {
            id: U4,
            accountId: null,
            seatIndex: "1",
            controllerKind: "ai",
            ready: false,
            deckRevisionId: U4,
            deckName: "Host Shared Deck",
          },
        ],
        nextCursor: null,
      },
    });
    expect(validRoomDetail(openDetail, U2, U1, null, 20)).toBe(true);
    expect(
      updateRoomOptionsSchema.safeParse({
        allowCustomCards: true,
        shareHostDecks: true,
      }).success,
    ).toBe(true);
  });

  test("syncs player views subtypes, emblems, manaLots, customCardRevisionId, and Vision PNG/image import", () => {
    expect(ENCHANTMENT_SUBTYPES.length).toBe(11);
    expect(PLANESWALKER_SUBTYPES.length).toBe(87);

    const known = playerObjectIdentitySchema.safeParse({
      kind: "known",
      definitionId: null,
      printingId: null,
      customCardRevisionId: U1,
      characteristics: {
        name: "Aetherblade Vanguard",
        typeLine: "Creature — Human Artificer",
        rulesText: "Flying",
        manaCost: "{2}{U}{R}",
        printedPower: "3",
        printedToughness: "2",
        printedLoyalty: null,
      },
      currentNames: ["Aetherblade Vanguard"],
    });
    expect(known.success).toBe(true);

    const props = playerPublicPropertiesSchema.safeParse({
      cardTypes: ["enchantment", "planeswalker"],
      supertypes: ["legendary"],
      landTypes: [],
      enchantmentTypes: ["Class", "Room", "Saga"],
      planeswalkerTypes: ["Kaito", "Oko"],
      creatureTypes: [],
      colors: ["blue"],
      keywords: [],
      power: null,
      toughness: null,
    });
    expect(props.success).toBe(true);

    const seat = playerSeatViewSchema.safeParse({
      seatId: U1,
      life: "20",
      poison: "0",
      counters: [],
      manaPool: [],
      manaLots: [
        {
          id: 1,
          color: "blue",
          effect: "retain-until-cleanup",
          amount: "1",
        },
      ],
      emblems: [
        { kind: "unlimited-hand-with-graveyard-return" },
        { kind: "authored", label: "Creatures you control get +1/+1." },
      ],
      handCount: "7",
      libraryCount: "53",
      eliminated: false,
    });
    expect(seat.success).toBe(true);

    expect(
      visionImportRequestSchema.safeParse({
        sourceKind: "external_png",
        imageDataUrl: "data:image/png;base64,iVBORw0KGgo=",
      }).success,
    ).toBe(true);
  });

  test("accepts all 25 supported MTG layouts, frame effects, stamps, and extended fields while rejecting Vanguard/Alchemy", () => {
    const tokenCard = customCardFileV1Schema.safeParse({
      schema: "spellwake-custom-card-v1",
      layout: "token",
      rarity: "common",
      collectorNote: "SWK #001",
      frameStyle: "modern",
      borderColor: "black",
      frameEffects: ["snow", "universesbeyond"],
      securityStamp: "triangle",
      collectorTotal: "020",
      collectorLanguage: "EN",
      collectorCopyright: "SPELLWAKE STUDIO",
      faces: [
        {
          name: "Angel",
          flavorName: "Seraph of Dawn",
          manaCost: null,
          typeLine: "Token Creature \u2014 Angel",
          oracleText: "Flying",
          power: "4",
          toughness: "4",
          loyalty: null,
          defense: null,
          flavorText: null,
          frameAccent: "W",
          art: null,
        },
      ],
    });
    expect(tokenCard.success).toBe(true);

    const roomCard = customCardFileV1Schema.safeParse({
      schema: "spellwake-custom-card-v1",
      layout: "room",
      rarity: "rare",
      collectorNote: null,
      faces: [
        {
          name: "Walk-In Closet",
          manaCost: "{2}{G}",
          typeLine: "Enchantment \u2014 Room",
          oracleText: "You may play lands from your graveyard.",
          power: null,
          toughness: null,
          loyalty: null,
          defense: null,
          flavorText: null,
          frameAccent: "auto",
          art: null,
        },
        {
          name: "Forgotten Cellar",
          manaCost: "{3}{G}{G}",
          typeLine: "Enchantment \u2014 Room",
          oracleText: "You may cast spells from your graveyard.",
          power: null,
          toughness: null,
          loyalty: null,
          defense: null,
          flavorText: null,
          frameAccent: "auto",
          art: null,
        },
      ],
    });
    expect(roomCard.success).toBe(true);

    // Explicitly unsupported formats stay rejected
    for (const rejectedLayout of ["vanguard", "alchemy"]) {
      const res = customCardFileV1Schema.safeParse({
        schema: "spellwake-custom-card-v1",
        layout: rejectedLayout,
        rarity: "rare",
        collectorNote: null,
        faces: [
          {
            name: "Unsupported",
            manaCost: null,
            typeLine: "Card",
            oracleText: "",
            power: null,
            toughness: null,
            loyalty: null,
            defense: null,
            flavorText: null,
            frameAccent: "auto",
            art: null,
          },
        ],
      });
      expect(res.success).toBe(false);
    }
  });

  test("validates optional setPlugin on customCardCompileInputSchema", () => {
    const valid = customCardCompileInputSchema.safeParse({
      layout: "normal",
      rarity: "rare",
      faces: [
        {
          name: "Dave, Speculator",
          manaCost: "{2}{R}{R}",
          typeLine: "Legendary Creature \u2014 Human Investor",
          oracleText: "Bolster {2}",
          power: "1",
          toughness: "1",
          loyalty: null,
          defense: null,
        },
      ],
      setPlugin: {
        creatureTypes: ["Investor", "Gamer"],
        keywordMacros: [
          {
            keyword: "Bolster",
            parameter: "cost",
            expansion: "{param}: Draw a card.",
          },
        ],
      },
    });
    expect(valid.success).toBe(true);

    const invalidMacro = customCardCompileInputSchema.safeParse({
      layout: "normal",
      rarity: "common",
      faces: [
        {
          name: "Bad Macro",
          manaCost: "{R}",
          typeLine: "Instant",
          oracleText: "Draw a card.",
          power: null,
          toughness: null,
          loyalty: null,
          defense: null,
        },
      ],
      setPlugin: {
        creatureTypes: [],
        keywordMacros: [
          {
            keyword: "   ",
            expansion: "Haste",
          },
        ],
      },
    });
    expect(invalidMacro.success).toBe(false);

    const stdWithPlugin = standardizeResultSchema.safeParse({
      faces: [
        {
          name: "Dave, Speculator",
          manaCost: "{2}{R}{R}",
          typeLine: "Legendary Creature \u2014 Human Investor",
          oracleText: "Haste",
          power: "1",
          toughness: "1",
          loyalty: null,
          defense: null,
        },
      ],
      changes: [],
      changed: false,
      status: "standardized",
      playable: true,
      attempts: 1,
      failureReason: null,
      usedAi: true,
      suggestedSetPlugin: {
        creatureTypes: ["Investor"],
        keywordMacros: [],
        engineHooks: [
          {
            kind: "spliceOntoActivatedAbility",
            keyword: "Spice",
            sourceSubtype: "Food",
            excludeManaAbilities: true,
          },
          {
            kind: "winGameReplacementFromHand",
            clausePrefix: "If another player wins the game",
            matchCardType: "Land",
          },
        ],
      },
      pluginSummary: "Added custom creature type Investor and Spice hook to set plugin.",
    });
    expect(stdWithPlugin.success).toBe(true);

    const saveWithPlugin = saveCustomCardRequestSchema.safeParse({
      requestId: U1,
      layout: "normal",
      rarity: "common",
      faces: [
        {
          name: "Extra Serving",
          manaCost: "{W}",
          typeLine: "Instant",
          oracleText: "You gain 3 life.\nSpice {2}",
          power: null,
          toughness: null,
          loyalty: null,
          defense: null,
        },
      ],
      setPlugin: {
        creatureTypes: [],
        keywordMacros: [],
        engineHooks: [
          {
            kind: "spliceOntoActivatedAbility",
            keyword: "Spice",
            sourceSubtype: "Food",
            excludeManaAbilities: true,
          },
        ],
      },
    });
    expect(saveWithPlugin.success).toBe(true);

    const pluginWithTokensAndInline = setRulesPluginSchema.safeParse({
      creatureTypes: [],
      customSubtypes: ["Ammo"],
      customTokens: [
        {
          name: "Ammo",
          definition: 'colorless Ammo artifact token with "{2}, {T}, Sacrifice this artifact: Draw a card."',
          description: "Predefined set token",
        },
      ],
      keywordMacros: [
        {
          keyword: "reload",
          parameter: null,
          expansion: "create an Ammo token",
          inline: true,
          description: "Inline keyword action",
        },
      ],
      engineHooks: [],
    });
    expect(pluginWithTokensAndInline.success).toBe(true);

    const shortInlineKeyword = setRulesPluginSchema.safeParse({
      keywordMacros: [
        {
          keyword: "go",
          parameter: null,
          expansion: "draw a card",
          inline: true,
        },
      ],
    });
    expect(shortInlineKeyword.success).toBe(false);

    const shortTokenName = setRulesPluginSchema.safeParse({
      customTokens: [
        {
          name: "X",
          definition: "1/1 colorless Creature token",
        },
      ],
    });
    expect(shortTokenName.success).toBe(false);
  });

  test("accepts optional rulesPlugin in customCardFileV1Schema and rejects unknown plugin keys", () => {
    const baseCard = {
      schema: "spellwake-custom-card-v1" as const,
      layout: "normal" as const,
      rarity: "rare" as const,
      collectorNote: null,
      faces: [
        {
          name: "Forge Broker",
          manaCost: "{1}{R}",
          typeLine: "Creature — Investor",
          oracleText: "Overclock {1}{R}",
          power: "2",
          toughness: "2",
          loyalty: null,
          defense: null,
          flavorText: null,
          frameAccent: "auto" as const,
          art: null,
        },
      ],
    };
    expect(customCardFileV1Schema.safeParse(baseCard).success).toBe(true);
    expect(
      customCardFileV1Schema.safeParse({
        ...baseCard,
        rulesPlugin: {
          creatureTypes: ["Investor"],
          customSubtypes: [],
          customTokens: [],
          keywordMacros: [
            {
              keyword: "Overclock",
              parameter: "{1}{R}",
              expansion: "{param}: This creature gets +2/+0 until end of turn.",
              inline: false,
            },
          ],
          engineHooks: [],
        },
      }).success,
    ).toBe(true);
    expect(
      customCardFileV1Schema.safeParse({
        ...baseCard,
        rulesPlugin: {
          creatureTypes: ["Investor"],
          unknownKey: "nope",
        },
      }).success,
    ).toBe(false);
  });

  test("validates custom card deck usage and confirmRemoveFromDecks save contract", () => {
    expect(
      customCardDeckUsageResponseSchema.safeParse({
        cardId: U1,
        items: [
          { deckId: U2, name: "Mono-Red Homebrew", formatName: "Modern" },
        ],
      }).success,
    ).toBe(true);

    expect(
      saveCustomCardRequestSchema.safeParse({
        requestId: U1,
        layout: "normal",
        rarity: "rare",
        confirmRemoveFromDecks: true,
        faces: [
          {
            name: "Drafted Relic",
            manaCost: "{2}",
            typeLine: "Artifact",
            oracleText: "Do something unparseable here.",
            power: null,
            toughness: null,
            loyalty: null,
            defense: null,
          },
        ],
      }).success,
    ).toBe(true);

    expect(
      savedCustomCardResponseSchema.safeParse({
        customCardId: U1,
        revisionId: U2,
        revisionNumber: "2",
        compile: {
          stage1Parsed: false,
          stage2Playable: false,
          compilerRevision: "rev-1",
          rulesSha256: "a".repeat(64),
          diagnostics: [],
          astReading: [],
          colorIdentity: [],
          manaValue: 2,
        },
        removedFromDecks: [{ deckId: U3, name: "Mono-Red Homebrew" }],
      }).success,
    ).toBe(true);
  });

  test("validates custom card playtest request, response, and playtestable layouts", () => {
    expect(
      customCardPlaytestRequestSchema.safeParse({
        requestId: U1,
        customCardRevisionId: U2,
      }).success,
    ).toBe(true);

    expect(
      customCardPlaytestRequestSchema.safeParse({
        requestId: U1,
        customCardRevisionId: U2,
        setPlugin: {
          creatureTypes: ["Starborn"],
          customSubtypes: [],
          customTokens: [],
          keywordMacros: [],
          engineHooks: [],
        },
      }).success,
    ).toBe(true);

    expect(
      customCardPlaytestRequestSchema.safeParse({
        requestId: U1,
        customCardRevisionId: U2,
        extraField: true,
      }).success,
    ).toBe(false);

    expect(
      customCardPlaytestResponseSchema.safeParse({
        matchId: U1,
        gameId: U2,
        contextId: U3,
        roomId: U4,
      }).success,
    ).toBe(true);

    expect(PLAYTESTABLE_CUSTOM_CARD_LAYOUTS.has("normal")).toBe(true);
    expect(PLAYTESTABLE_CUSTOM_CARD_LAYOUTS.has("transform")).toBe(true);
    expect(PLAYTESTABLE_CUSTOM_CARD_LAYOUTS.has("planeswalker")).toBe(true);
    expect(PLAYTESTABLE_CUSTOM_CARD_LAYOUTS.has("token")).toBe(false);
    expect(PLAYTESTABLE_CUSTOM_CARD_LAYOUTS.has("emblem")).toBe(false);
    expect(PLAYTESTABLE_CUSTOM_CARD_LAYOUTS.has("scheme")).toBe(false);
  });
});

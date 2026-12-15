import { describe, expect, it } from "bun:test";
import type { SetRulesPlugin } from "@spellwake/application-contracts";
import {
  DEFAULT_CUSTOM_SET,
  hydrateImportedPrintingAndSet,
  normalizeCustomSetCode,
  type CustomSet,
} from "./card-printing";
import {
  extractUsedPluginRulesForFaces,
  mergeSetRulesPlugins,
  pruneOrphanedPluginRules,
} from "./set-plugin-utils";

const FULL_PLUGIN: SetRulesPlugin = {
  creatureTypes: ["Investor", "Chef", "UnusedType"],
  customSubtypes: ["Relic"],
  customTokens: [
    {
      name: "Ammo",
      definition:
        'colorless Ammo artifact token with "{2}, {T}, Sacrifice this artifact: Draw a card."',
    },
    {
      name: "Spice",
      definition: "colorless Spice artifact token",
    },
  ],
  keywordMacros: [
    {
      keyword: "Overclock",
      parameter: "{1}{R}",
      expansion: "{param}: Target creature gets +2/+0 until end of turn.",
      inline: false,
    },
  ],
  engineHooks: [
    {
      kind: "spliceOntoActivatedAbility",
      keyword: "Spice",
      sourceSubtype: "Food",
      excludeManaAbilities: true,
      description: null,
    },
  ],
};

describe("set-plugin-utils", () => {
  it("extracts only the rules referenced by a card's faces", () => {
    const used = extractUsedPluginRulesForFaces(FULL_PLUGIN, [
      {
        typeLine: "Creature — Investor",
        oracleText: "Overclock {1}{R}\nCreate an Ammo token.",
      },
    ]);
    expect(used).toEqual({
      creatureTypes: ["Investor"],
      customSubtypes: [],
      customTokens: [FULL_PLUGIN.customTokens[0]!],
      keywordMacros: [FULL_PLUGIN.keywordMacros[0]!],
      engineHooks: [],
    });
  });

  it("merges incoming plugin rules without duplicating existing entries", () => {
    const merged = mergeSetRulesPlugins(
      {
        creatureTypes: ["Investor"],
        customSubtypes: [],
        customTokens: [],
        keywordMacros: [],
        engineHooks: [],
      },
      {
        creatureTypes: ["investor", "Chef"],
        customSubtypes: ["Relic"],
        customTokens: [FULL_PLUGIN.customTokens[0]!],
        keywordMacros: [FULL_PLUGIN.keywordMacros[0]!],
        engineHooks: [FULL_PLUGIN.engineHooks[0]!],
      },
    );
    expect(merged.creatureTypes).toEqual(["Investor", "Chef"]);
    expect(merged.customSubtypes).toEqual(["Relic"]);
    expect(merged.customTokens).toHaveLength(1);
    expect(merged.keywordMacros).toHaveLength(1);
    expect(merged.engineHooks).toHaveLength(1);
  });

  it("prunes orphaned rules used by a moved card while keeping shared and unrelated rules", () => {
    const movedFaces = [
      {
        typeLine: "Creature — Investor",
        oracleText: "Overclock {1}{R}\nCreate an Ammo token.",
      },
    ];
    // Another remaining card still uses Investor, but nothing else uses Ammo or Overclock.
    // UnusedType was never used by the moved card, so it must remain untouched.
    const next = pruneOrphanedPluginRules({
      sourcePlugin: FULL_PLUGIN,
      movedCardFaces: movedFaces,
      remainingCardsFaces: [
        [{ typeLine: "Creature — Investor Chef", oracleText: "Spice {1}" }],
      ],
    });
    expect(next).toEqual({
      creatureTypes: ["Investor", "Chef", "UnusedType"],
      customSubtypes: ["Relic"],
      customTokens: [FULL_PLUGIN.customTokens[1]!],
      keywordMacros: [],
      engineHooks: [FULL_PLUGIN.engineHooks[0]!],
    });
  });

  it("returns undefined when pruning removes the last rules from a set", () => {
    const singleRulePlugin: SetRulesPlugin = {
      creatureTypes: ["Investor"],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [],
      engineHooks: [],
    };
    const next = pruneOrphanedPluginRules({
      sourcePlugin: singleRulePlugin,
      movedCardFaces: [{ typeLine: "Creature — Investor", oracleText: "" }],
      remainingCardsFaces: [],
    });
    expect(next).toBeUndefined();
  });

  it("strips unnecessary rules on import while keeping partial needed rules so AI can fill the rest", () => {
    const importedCardFaces = [
      {
        typeLine: "Creature — Investor",
        oracleText: "Overclock {1}{R}\nMysteryKeyword {2}",
      },
    ];
    // Imported PNG has Investor + Overclock (needed) AND Chef + Ammo + Spice (unrelated junk).
    const filteredOnImport = extractUsedPluginRulesForFaces(
      FULL_PLUGIN,
      importedCardFaces,
    );
    expect(filteredOnImport).toEqual({
      creatureTypes: ["Investor"],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [FULL_PLUGIN.keywordMacros[0]!],
      engineHooks: [],
    });

    // Then AI auto-standardize synthesizes the missing MysteryKeyword rule and merges cleanly.
    const aiSynthesized: SetRulesPlugin = {
      creatureTypes: [],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [
        {
          keyword: "MysteryKeyword",
          parameter: "{2}",
          expansion: "{param}: Draw a card.",
          inline: false,
        },
      ],
      engineHooks: [],
    };
    const finalSetPlugin = mergeSetRulesPlugins(
      filteredOnImport ?? undefined,
      aiSynthesized,
    );
    expect(finalSetPlugin.creatureTypes).toEqual(["Investor"]);
    expect(finalSetPlugin.keywordMacros.map((m) => m.keyword)).toEqual([
      "Overclock",
      "MysteryKeyword",
    ]);
    expect(finalSetPlugin.customTokens).toEqual([]);
    expect(finalSetPlugin.engineHooks).toEqual([]);
  });

  it("returns null when a card references zero rules from a populated set (no bloat exported or imported)", () => {
    const vanillaFaces = [
      { typeLine: "Creature — Bear", oracleText: "Trample" },
    ];
    expect(extractUsedPluginRulesForFaces(FULL_PLUGIN, vanillaFaces)).toBeNull();
  });

  it("follows transitive chains: inline keyword -> token -> custom creature type / subtype", () => {
    const transitivePlugin: SetRulesPlugin = {
      creatureTypes: ["Golem", "UnusedCreature"],
      customSubtypes: ["Contraption", "UnusedSubtype"],
      customTokens: [
        {
          name: "Ammo",
          definition: "1/1 colorless Contraption Golem artifact creature token",
        },
      ],
      keywordMacros: [
        {
          keyword: "Reload",
          parameter: null,
          expansion: "Create an Ammo token.",
          inline: true,
        },
      ],
      engineHooks: [],
    };
    const used = extractUsedPluginRulesForFaces(transitivePlugin, [
      {
        typeLine: "Instant",
        oracleText: "Deal 2 damage to any target. Reload.",
      },
    ]);
    expect(used).toEqual({
      creatureTypes: ["Golem"],
      customSubtypes: ["Contraption"],
      customTokens: [transitivePlugin.customTokens[0]!],
      keywordMacros: [transitivePlugin.keywordMacros[0]!],
      engineHooks: [],
    });
  });

  it("enforces word boundaries for inline keywords and strips rich text markup", () => {
    const inlinePlugin: SetRulesPlugin = {
      creatureTypes: [],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [
        {
          keyword: "Zap",
          parameter: null,
          expansion: "Deal 1 damage to any target.",
          inline: true,
        },
      ],
      engineHooks: [],
    };
    // "Zapped" must NOT match inline keyword "Zap"
    expect(
      extractUsedPluginRulesForFaces(inlinePlugin, [
        { typeLine: "Sorcery", oracleText: "Target creature gets zapped." },
      ]),
    ).toBeNull();
    // Rich markup around "Zap" MUST match
    const matched = extractUsedPluginRulesForFaces(inlinePlugin, [
      { typeLine: "Sorcery", oracleText: "<b>Zap</b> target creature." },
    ]);
    expect(matched?.keywordMacros.map((m) => m.keyword)).toEqual(["Zap"]);
  });

  it("detects rules referenced only on the back face of a two-faced card", () => {
    const used = extractUsedPluginRulesForFaces(FULL_PLUGIN, [
      { typeLine: "Creature — Human", oracleText: "Transform at end step." },
      { typeLine: "Creature — Chef", oracleText: "Spice {1}" },
    ]);
    expect(used).toEqual({
      creatureTypes: ["Chef"],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [],
      engineHooks: [FULL_PLUGIN.engineHooks[0]!],
    });
  });

  it("handles all three engine hook kinds for extraction, merge dedup, and orphan pruning", () => {
    const multiHookPlugin: SetRulesPlugin = {
      creatureTypes: [],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [],
      engineHooks: [
        {
          kind: "spliceOntoActivatedAbility",
          keyword: "Spice",
          sourceSubtype: "Food",
          excludeManaAbilities: true,
          description: null,
        },
        {
          kind: "tableActionTrigger",
          clausePrefix: "When another player says sorry",
          effectOracle: "You draw a card.",
          description: null,
        },
        {
          kind: "winGameReplacementFromHand",
          clausePrefix: "If another player would win the game",
          matchCardType: "Land",
          description: null,
        },
      ],
    };

    const cardFaces = [
      {
        typeLine: "Creature — Human",
        oracleText:
          "When another player says sorry, you draw a card.\nIf another player would win the game, reveal this card from your hand.",
      },
    ];
    const used = extractUsedPluginRulesForFaces(multiHookPlugin, cardFaces);
    expect(used?.engineHooks.map((h) => h.kind)).toEqual([
      "tableActionTrigger",
      "winGameReplacementFromHand",
    ]);

    // tableActionTrigger is skipped on spell-only (Instant/Sorcery) cards (mirrors Rust)
    const spellFaces = [
      {
        typeLine: "Instant",
        oracleText: "When another player says sorry, you draw a card.",
      },
    ];
    expect(extractUsedPluginRulesForFaces(multiHookPlugin, spellFaces)).toBeNull();

    // spliceOntoActivatedAbility requires a `{...}` mana cost token (no false match on prose)
    const proseSpice = [
      {
        typeLine: "Sorcery",
        oracleText: "Spice is nice.",
      },
    ];
    expect(extractUsedPluginRulesForFaces(multiHookPlugin, proseSpice)).toBeNull();

    // Merge deduplicates case-insensitively across hook kinds
    const merged = mergeSetRulesPlugins(multiHookPlugin, {
      creatureTypes: [],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [],
      engineHooks: [
        {
          kind: "tableActionTrigger",
          clausePrefix: "WHEN ANOTHER PLAYER SAYS SORRY",
          effectOracle: "You draw a card.",
          description: null,
        },
      ],
    });
    expect(merged.engineHooks).toHaveLength(3);

    // Prune removes the two moved hooks while keeping the unrelated Spice hook
    const pruned = pruneOrphanedPluginRules({
      sourcePlugin: multiHookPlugin,
      movedCardFaces: cardFaces,
      remainingCardsFaces: [],
    });
    expect(pruned?.engineHooks.map((h) => h.kind)).toEqual([
      "spliceOntoActivatedAbility",
    ]);
  });

  it("keeps source set rules intact when another printing of the same card stays in the source set", () => {
    const movedFaces = [
      { typeLine: "Creature — Investor", oracleText: "Overclock {1}{R}" },
    ];
    const next = pruneOrphanedPluginRules({
      sourcePlugin: FULL_PLUGIN,
      movedCardFaces: movedFaces,
      remainingCardsFaces: [movedFaces],
    });
    expect(next).toEqual(FULL_PLUGIN);
  });

  it("enforces schema caps (64 creatureTypes, 32 engineHooks) during merge", () => {
    const existing: SetRulesPlugin = {
      creatureTypes: Array.from({ length: 63 }, (_, i) => `Type${i}`),
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [],
      engineHooks: Array.from({ length: 31 }, (_, i) => ({
        kind: "winGameReplacementFromHand" as const,
        clausePrefix: `Prefix ${i}`,
        matchCardType: null,
        description: null,
      })),
    };
    const merged = mergeSetRulesPlugins(existing, {
      creatureTypes: ["ExtraA", "ExtraB", "ExtraC"],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [],
      engineHooks: [
        {
          kind: "winGameReplacementFromHand",
          clausePrefix: "ExtraHookA",
          matchCardType: null,
          description: null,
        },
        {
          kind: "winGameReplacementFromHand",
          clausePrefix: "ExtraHookB",
          matchCardType: null,
          description: null,
        },
      ],
    });
    expect(merged.creatureTypes).toHaveLength(64);
    expect(merged.engineHooks).toHaveLength(32);
  });

  it("matches plural and hyphenated creature types/subtypes in oracle text", () => {
    const plugin: SetRulesPlugin = {
      creatureTypes: ["Investor", "Cyber-Mage", "Boss", "Ally"],
      customSubtypes: ["Star-Relic"],
      customTokens: [],
      keywordMacros: [],
      engineHooks: [],
    };
    const used = extractUsedPluginRulesForFaces(plugin, [
      {
        typeLine: "Sorcery",
        oracleText:
          "Investors, Bosses, Allies, and Cyber-Mages you control get +1/+1 for each Star-Relic you control.",
      },
    ]);
    expect(used?.creatureTypes).toEqual([
      "Investor",
      "Cyber-Mage",
      "Boss",
      "Ally",
    ]);
    expect(used?.customSubtypes).toEqual(["Star-Relic"]);
  });

  it("enforces word boundaries on custom tokens so short token names never false-match", () => {
    const plugin: SetRulesPlugin = {
      creatureTypes: [],
      customSubtypes: [],
      customTokens: [
        { name: "Mo", definition: "1/1 colorless Mo creature token" },
        { name: "Ion", definition: "colorless Ion artifact token" },
        { name: "Ammo", definition: "colorless Ammo artifact token" },
      ],
      keywordMacros: [],
      engineHooks: [],
    };
    const used = extractUsedPluginRulesForFaces(plugin, [
      {
        typeLine: "Sorcery",
        oracleText: "Create an Ammo token and a Champion token.",
      },
    ]);
    expect(used?.customTokens.map((t) => t.name)).toEqual(["Ammo"]);
  });

  it("follows line-macro -> inline-macro -> token transitive chains and normalizes dashes", () => {
    const plugin: SetRulesPlugin = {
      creatureTypes: ["Mech"],
      customSubtypes: [],
      customTokens: [
        { name: "Ammo", definition: "1/1 colorless Mech artifact creature token" },
      ],
      keywordMacros: [
        {
          keyword: "Armory",
          parameter: "{2}",
          expansion: "{param}: Reload.",
          inline: false,
        },
        {
          keyword: "Reload",
          parameter: null,
          expansion: "Create an Ammo token.",
          inline: true,
        },
      ],
      engineHooks: [],
    };
    // Uses en-dash between Armory and {2} — must normalize & match!
    const used = extractUsedPluginRulesForFaces(plugin, [
      { typeLine: "Artifact", oracleText: "Armory\u2013{2}" },
    ]);
    expect(used?.keywordMacros.map((m) => m.keyword)).toEqual([
      "Armory",
      "Reload",
    ]);
    expect(used?.customTokens.map((t) => t.name)).toEqual(["Ammo"]);
    expect(used?.creatureTypes).toEqual(["Mech"]);
  });

  it("carries custom subtypes/types referenced inside matched engine hooks", () => {
    const plugin: SetRulesPlugin = {
      creatureTypes: ["Chef"],
      customSubtypes: ["SpiceBox"],
      customTokens: [],
      keywordMacros: [],
      engineHooks: [
        {
          kind: "spliceOntoActivatedAbility",
          keyword: "Spice",
          sourceSubtype: "SpiceBox",
          excludeManaAbilities: true,
          description: null,
        },
        {
          kind: "tableActionTrigger",
          clausePrefix: "When another player sneezes",
          effectOracle: "Create a 1/1 white Chef creature token.",
          description: null,
        },
      ],
    };
    const used = extractUsedPluginRulesForFaces(plugin, [
      {
        typeLine: "Creature — Human",
        oracleText: "Spice {1}{R}\nWhen another player sneezes, draw a card.",
      },
    ]);
    expect(used?.engineHooks).toHaveLength(2);
    expect(used?.customSubtypes).toEqual(["SpiceBox"]);
    expect(used?.creatureTypes).toEqual(["Chef"]);
  });

  it("supports preferIncoming conflict resolution and trims untrimmed existing entries", () => {
    const existing: SetRulesPlugin = {
      creatureTypes: [" Investor "],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [
        {
          keyword: "Overclock",
          parameter: null,
          expansion: "Haste",
          inline: false,
        },
      ],
      engineHooks: [],
    };
    const incoming: SetRulesPlugin = {
      creatureTypes: ["Investor"],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [
        {
          keyword: "Overclock",
          parameter: "{1}{R}",
          expansion: "{param}: Draw a card.",
          inline: false,
        },
      ],
      engineHooks: [],
    };
    // Default merge keeps existing definition and deduplicates trimmed creatureTypes
    const defaultMerged = mergeSetRulesPlugins(existing, incoming);
    expect(defaultMerged.creatureTypes).toHaveLength(1);
    expect(defaultMerged.keywordMacros[0]?.expansion).toBe("Haste");

    // AI auto-standardize merge updates colliding rule cleanly
    const updatedMerged = mergeSetRulesPlugins(existing, incoming, {
      preferIncoming: true,
    });
    expect(updatedMerged.creatureTypes).toEqual(["Investor"]);
    expect(updatedMerged.keywordMacros[0]?.expansion).toBe(
      "{param}: Draw a card.",
    );
  });

  it("returns null for an all-empty rulesPlugin object", () => {
    const emptyPlugin: SetRulesPlugin = {
      creatureTypes: [],
      customSubtypes: [],
      customTokens: [],
      keywordMacros: [],
      engineHooks: [],
    };
    expect(
      extractUsedPluginRulesForFaces(emptyPlugin, [
        { typeLine: "Creature — Bear", oracleText: "" },
      ]),
    ).toBeNull();
  });

  it("normalizes imported set codes identically between lookup and hydrateImportedPrintingAndSet", () => {
    expect(normalizeCustomSetCode(" ab-1 ")).toBe("AB1");
    expect(normalizeCustomSetCode("---")).toBeNull();
    expect(normalizeCustomSetCode("LONGSET123")).toBe("LONGS");

    const existingSet: CustomSet = {
      id: "set-ab1",
      name: "Alpha Beta",
      code: "AB1",
      iconKind: "builtin",
      builtinIconId: "gem",
      uploadedIconDataUrl: null,
    };
    const matched = hydrateImportedPrintingAndSet({
      cardId: "card-1",
      imported: {
        setCode: "ab-1",
        faces: [{ frameAccent: "auto", artUrl: null }],
      },
      existingSets: [existingSet],
    });
    expect(matched.createdSet).toBeNull();
    expect(matched.printing.setId).toBe("set-ab1");

    const punctuationOnly = hydrateImportedPrintingAndSet({
      cardId: "card-2",
      imported: {
        setCode: "---",
        faces: [{ frameAccent: "auto", artUrl: null }],
      },
      existingSets: [existingSet],
    });
    expect(punctuationOnly.createdSet).toBeNull();
    expect(punctuationOnly.printing.setId).toBe(DEFAULT_CUSTOM_SET.id);
  });
});

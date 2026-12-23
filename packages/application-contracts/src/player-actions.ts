/** Typed user intent. Parsed handles still require a real trusted native resolver. */
import { z } from "zod";
import { identifierSchema } from "./primitives.ts";
import {
  nativeRevisionSchema,
  playerBasisSchema,
  playerCardTypeSchema,
  playerHandleSchema,
  playerEnglishLabelSchema,
  playerDisplayTextSchema,
  rulesCountSchema,
  divisionAmountSchema,
  rulesIntegerSchema,
} from "./player-primitives.ts";
export const PLAYER_ITEMS = 1000;
export const PLAYER_PROMPT_NAME_BYTES = 1024;
export const playerPromptNameSchema = playerDisplayTextSchema(PLAYER_PROMPT_NAME_BYTES)
  .refine((value) => value.trim().length > 0);
export const playerCounterKindSchema = z.union([
  z.enum([
    "defense", "plus-one", "minus-one", "page", "quest", "verse", "suspect", "charge",
    "storage", "lore", "loyalty", "time", "fade", "age", "indestructible", "corpse",
    "vow", "blessing", "despair", "hatchling", "study", "eyeball", "slime", "oil",
    "level", "spore", "ki", "soul", "fuse", "depletion", "bounty", "flood", "flame",
    "hour", "brick", "plague", "doom", "pressure", "feather", "fate", "infection",
    "ice", "tide", "growth", "divinity", "fungus", "hit", "gold", "blood", "cage",
    "coin", "credit", "death", "delay", "devotion", "egg", "eon", "fury", "incubation",
    "knowledge", "luck", "mine", "music", "muster", "net", "omen", "ore", "pain",
    "petal", "phylactery", "pin", "plot", "prey", "pupa", "shell", "silver", "sleep",
    "soot", "stash", "strife", "task", "tower", "training", "trap", "treasure",
    "valor", "velocity", "vitality", "void", "vortex", "wage", "winch", "wind",
    "wish", "flying", "first-strike", "double-strike", "deathtouch", "haste",
    "hexproof", "lifelink", "menace", "reach", "shadow", "trample", "vigilance",
    "stun", "shield", "finality",
  ]),
  z.strictObject({
    "pt-delta": z.strictObject({
      power: z.number().int().min(-128).max(127),
      toughness: z.number().int().min(-128).max(127),
    }),
  }),
  z.strictObject({
    custom: z.string().min(1).max(24).regex(/^[\x20-\x7e]+$/),
  }),
]);
export type PlayerCounterKind = z.infer<typeof playerCounterKindSchema>;
export function playerCounterKindKey(kind: PlayerCounterKind): string {
  if (typeof kind === "string") return kind;
  if ("pt-delta" in kind) return `pt-delta:${kind["pt-delta"].power}/${kind["pt-delta"].toughness}`;
  return `custom:${kind.custom}`;
}
const playerCounterQuantitySchema = z.strictObject({
  kind: playerCounterKindSchema,
  count: z.number().int().min(1).max(255),
});
export const playerCounterQuantitiesSchema = z.array(playerCounterQuantitySchema).max(PLAYER_ITEMS)
  .refine((counters) => uniquePlayerValues(counters, (counter) => playerCounterKindKey(counter.kind)));
export function uniquePlayerValues<T>(
  items: readonly T[],
  key: (value: T) => string,
): boolean {
  return new Set(items.map(key)).size === items.length;
}
export const playerManaColorSchema = z.enum([
  "white",
  "blue",
  "black",
  "red",
  "green",
  "colourless",
]);
export const playerManaSpendSchema = z.strictObject({
  color: playerManaColorSchema,
  amount: rulesCountSchema,
});
const playerSpellColorRuleSchema = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("colorless") }),
  z.strictObject({ kind: z.literal("colored") }),
  z.strictObject({ kind: z.literal("exact-color"), color: playerManaColorSchema.exclude(["colourless"]) }),
  z.strictObject({ kind: z.literal("monocolored-of"), color: playerManaColorSchema.exclude(["colourless"]) }),
  z.strictObject({ kind: z.literal("multicolored") }),
  z.strictObject({ kind: z.literal("exact-color-count"), count: z.number().int().min(0).max(255) }),
]);
const playerSpellManaClauseSchema = z.strictObject({
  cardType: playerCardTypeSchema.optional(),
  excludeCardType: playerCardTypeSchema.optional(),
  supertype: z.string().min(1).max(32).optional(),
  creatureType: playerEnglishLabelSchema.optional(),
  artifactSubtype: z.string().min(1).max(32).optional(),
  enchantmentSubtype: z.string().min(1).max(32).optional(),
  isAura: z.boolean().optional(),
  spellSubtype: z.string().min(1).max(32).optional(),
  planeswalkerSubtype: z.string().min(1).max(32).optional(),
  colorRule: playerSpellColorRuleSchema.optional(),
  keyword: z.enum(["devoid", "freerunning", "foretell", "flashback", "disturb"]).optional(),
  castMode: z.enum(["face-down", "kicked", "disturb", "from-graveyard", "from-exile", "not-from-hand", "not-owned", "second-spell-this-turn"]).optional(),
  noAbilities: z.boolean().optional(),
  minManaValue: z.number().int().min(0).max(255).optional(),
  maxManaValue: z.number().int().min(0).max(255).optional(),
});
const playerAbilityManaClauseSchema = z.strictObject({
  sourceCardType: playerCardTypeSchema.optional(),
  sourceCreatureType: playerEnglishLabelSchema.optional(),
  sourceColorless: z.boolean().optional(),
  kind: z.enum(["equip", "power-up", "gain-class-level"]).optional(),
});
const byte = z.number().int().min(0).max(255);
const coloredMana = playerManaColorSchema.exclude(["colourless"]);
const distinct = <T extends z.ZodType<string>>(schema: T, max: number) =>
  z.array(schema).max(max).refine((xs) => new Set(xs).size === xs.length);
const protectionClause = z.strictObject({
  anyTypes: distinct(playerCardTypeSchema, 10).optional(),
  requiredTypes: distinct(playerCardTypeSchema, 10).optional(),
  forbiddenTypes: distinct(playerCardTypeSchema, 10).optional(),
  requiredSupertypes: distinct(z.string().min(1), 5).optional(),
  forbiddenSupertypes: distinct(z.string().min(1), 5).optional(),
  color: z.discriminatedUnion("kind", [
    z.strictObject({ kind: z.enum(["any", "colorless", "colored", "multicolored", "monocolored"]) }),
    z.strictObject({
      kind: z.literal("mask"),
      anyOf: distinct(coloredMana, 5).optional(),
      noneOf: distinct(coloredMana, 5).optional(),
    }),
  ]).optional(),
  subtype: z.discriminatedUnion("kind", [
    z.strictObject({ kind: z.literal("creature"), subtype: playerEnglishLabelSchema }),
    z.strictObject({
      kind: z.enum(["land", "artifact", "enchantment", "planeswalker", "spell"]),
      subtype: z.string().min(1),
    }),
    z.strictObject({ kind: z.literal("aura") }),
  ]).optional(),
  manaValueMin: byte.min(1).optional(),
  manaValueMax: byte.optional(),
  flags: distinct(z.enum([
    "odd-mana-value", "even-mana-value", "tapped", "untapped", "token", "nontoken",
    "commander", "noncommander", "historic", "modified", "enchanted", "equipped",
    "controller-opponent", "controller-you", "controller-not-you", "is-ability",
    "is-spell", "is-permanent", "commander-color", "chosen-color", "chosen-card-type",
    "chosen-creature-type", "chosen-name", "chosen-player", "forbid-subtype",
  ]), 25).optional(),
});
const protectionQuality = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.enum([
    "colorless", "monocolored", "everything", "snow", "legendary-creatures",
    "opponents", "opponent-creatures",
  ]) }),
  z.strictObject({ kind: z.literal("card-type"), cardType: playerCardTypeSchema }),
  z.strictObject({ kind: z.literal("player"), seatId: identifierSchema }),
  z.strictObject({ kind: z.enum(["mana-value-at-most", "mana-value-at-least"]), manaValue: byte }),
  z.strictObject({ kind: z.literal("clause"), clause: protectionClause }),
]);
const hexproofQuality = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.enum([
    "monocolored", "multicolored", "activated-or-triggered-ability", "each-of-its-colors", "chosen-color",
  ]) }),
  z.strictObject({ kind: z.literal("color"), color: coloredMana }),
  z.strictObject({ kind: z.literal("card-type"), cardType: playerCardTypeSchema }),
  z.strictObject({ kind: z.literal("subtype"), subtype: playerEnglishLabelSchema }),
]);
// Only static keywords can be granted by spending mana without extra parameters.
export const playerStaticManaKeywordSchema = z.enum([
  "haste", "partner", "choose-a-background", "doctors-companion", "bargain", "banding",
  "bands-with-other-legendary-creatures", "bands-with-other-creatures-named-wolves-of-the-hunt",
  "vigilance", "flying", "reach", "decayed", "daybound", "nightbound", "phasing", "defender",
  "menace", "shadow", "horsemanship", "fear", "intimidate", "skulk", "plainswalk", "islandwalk",
  "swampwalk", "mountainwalk", "forestwalk", "desertwalk", "nonbasic-landwalk", "legendary-landwalk",
  "snow-landwalk", "snow-forestwalk", "snow-swampwalk", "artifact-landwalk", "trample", "deathtouch",
  "convoke", "improvise", "protection-from-white", "protection-from-blue", "protection-from-black",
  "protection-from-red", "protection-from-green", "protection-from-multicolored",
  "damage-cannot-be-prevented", "retrace", "jump-start", "flashback", "rebound", "delve", "lifelink",
  "indestructible", "first-strike", "double-strike", "shroud", "hexproof", "umbra-armor", "flash",
  "split-second", "changeling", "devoid", "start-your-engines", "wither", "infect",
]);
const manaKeyword = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("simple"), keyword: playerStaticManaKeywordSchema }),
  z.strictObject({
    kind: z.literal("protection-from-subtype"), subtype: playerEnglishLabelSchema,
    creaturesOnly: z.boolean().optional(), excludeSubtype: z.boolean().optional(),
  }),
  z.strictObject({ kind: z.literal("protection-from"), quality: protectionQuality }),
  z.strictObject({ kind: z.literal("hexproof-from"), quality: hexproofQuality }),
  z.strictObject({ kind: z.literal("escape-equal-to-mana-cost"), exile: byte }),
  z.strictObject({ kind: z.literal("foretell-reduced"), genericDiscount: byte }),
]);
const playerManaSpendEffectSchema = z.enum([
  "commander-entry-counters", "shared-commander-type-scry", "commander-cast-count-scry",
  "cant-be-countered", "grant-riot", "entry-plus-one-and-hexproof-until-next-turn",
  "cast-copy-spell", "exile-on-resolve-linked",
]);
const countedManaEffect = z.enum(["entry-plus-one-counters", "cast-draw", "cast-gain-life", "cast-scry"]);
export const playerManaLotEffectSchema = z.enum([
  ...playerManaSpendEffectSchema.options, ...countedManaEffect.options, "grant-keyword",
  "retain-until-cleanup", "retain-until-end-of-combat",
]);
const manaSpendRider = z.strictObject({
  spellClauses: z.array(playerSpellManaClauseSchema).max(32).optional(),
  kind: z.discriminatedUnion("kind", [
    z.strictObject({ kind: playerManaSpendEffectSchema }),
    z.strictObject({ kind: countedManaEffect, amount: byte.min(1) }),
    z.strictObject({
      kind: z.literal("grant-keyword"), keyword: manaKeyword, untilEndOfTurn: z.boolean().optional(),
    }),
  ]),
}).refine(({ spellClauses, kind }) => !spellClauses?.length ||
  !["commander-entry-counters", "shared-commander-type-scry", "commander-cast-count-scry"].includes(kind.kind));
const playerManaPredicateSchema = z.strictObject({
  allowAnySpell: z.boolean().optional(),
  spellClauses: z.array(playerSpellManaClauseSchema).max(32).optional(),
  allowAnyAbility: z.boolean().optional(),
  abilityClauses: z.array(playerAbilityManaClauseSchema).max(32).optional(),
  specialActions: distinct(z.enum([
    "foretell", "turn-face-up", "turn-creature-face-up", "unlock-door", "cumulative-upkeep",
    "temporary-instant-action", "pay-morph-cost", "turn-manifested-face-up",
  ]), 8).optional(),
  makesSpellUncounterable: z.boolean().optional(),
  disallowGeneric: z.boolean().optional(),
  allowCostContainingColorless: z.boolean().optional(),
  allowCostContainingX: z.boolean().optional(),
  spendRider: manaSpendRider.optional(),
}).refine((p) => Boolean(p.allowAnySpell || p.spellClauses?.length ||
  p.allowAnyAbility || p.abilityClauses?.length || p.specialActions?.length ||
  p.allowCostContainingColorless || p.allowCostContainingX || p.disallowGeneric || p.spendRider));
const playerManaLimitSchema = z.strictObject({
  restriction: z.enum([
    "planeswalker-spell",
    "colorless-spell",
    "commander-spell",
    "colorless-eldrazi-spell-or-ability",
    "noncreature-spell",
    "spell-with-flashback-from-graveyard",
    "artifact-spell-or-ability",
    "not-nonartifact-spell",
    "creature-spell",
    "creature-spell-of-type",
    "creature-spell-of-type-uncounterable",
    "creature-spell-or-ability-of-type",
    "instant-or-sorcery-spell",
    "artifact-spell",
    "artifact-ability",
    "artifact-spell-or-any-ability",
    "activated-ability",
    "cast-spell",
    "not-spell-from-hand",
    "cost-containing-x",
    "legendary-spell",
    "multicolored-spell",
    "enchantment-spell",
    "creature-spell-or-ability",
    "colored-spell-without-x",
    "instant-or-sorcery-or-foretell",
    "spell-with-min-mana-value",
    "creature-spell-with-min-mana-value",
    "historic-spell",
    "creature-or-planeswalker-spell",
    "creature-ability",
    "permanent-spell",
    "spell-from-graveyard-or-exile",
    "equipment-or-equip-ability",
    "spell-with-min-mana-value-or-x",
    "creature-spell-with-min-mana-value-or-x",
    "creature-or-enchantment-spell",
    "nth-spell-in-turn",
    "un-costs",
    "spell-with-watermark",
    "spell-sharing-watermark-with-source",
    "predicate",
  ]),
  spellNumber: z.number().int().positive().max(4294967295).optional(),
  sourceWatermark: z.string().min(1).max(128).refine((mark) =>
    mark === mark.trim() && new TextEncoder().encode(mark).length <= 128 && !/\p{Cc}/u.test(mark)).optional(),
  creatureType: playerEnglishLabelSchema.optional(),
  minManaValue: z.number().int().min(0).max(255).optional(),
  predicate: playerManaPredicateSchema.optional(),
}).refine((entry) =>
  (entry.creatureType === undefined || entry.restriction === "creature-spell-of-type" || entry.restriction === "creature-spell-of-type-uncounterable" || entry.restriction === "creature-spell-or-ability-of-type")
  && (entry.minManaValue === undefined || entry.restriction === "spell-with-min-mana-value" || entry.restriction === "creature-spell-with-min-mana-value" || entry.restriction === "spell-with-min-mana-value-or-x" || entry.restriction === "creature-spell-with-min-mana-value-or-x")
  && ((entry.spellNumber !== undefined) === (entry.restriction === "nth-spell-in-turn"))
  && (entry.sourceWatermark === undefined || entry.restriction === "spell-sharing-watermark-with-source")
  && ((entry.predicate !== undefined) === (entry.restriction === "predicate")),
);
export const playerRestrictedManaSpendSchema = playerManaLimitSchema.safeExtend({
  color: playerManaColorSchema,
  amount: rulesCountSchema.refine((v) => v !== "0"),
  additionalRestriction: playerManaLimitSchema.optional(),
});
// A record parser can discard a special key before validating its type.
const manaLotAllocation = z.preprocess((value) =>
  value && typeof value === "object" && Object.hasOwn(value, "__proto__") ? null : value,
  z.record(nativeRevisionSchema.refine((id) => id !== "0"),
    rulesCountSchema.refine((amount) => amount !== "0")));

/** Omitted false flags and empty lists are identical to their native defaults. */
export function restrictedManaKey(item: z.infer<typeof playerRestrictedManaSpendSchema>): string {
  return JSON.stringify([item.color, item.restriction, item.spellNumber, item.sourceWatermark,
    item.creatureType, item.minManaValue, item.predicate, item.additionalRestriction],
    (key, value: unknown) => value === false || (Array.isArray(value) && !value.length) ||
      (key === "color" && value && typeof value === "object" && "kind" in value && value.kind === "any")
      ? undefined : value);
}
export const playerPaymentSchema = z
  .strictObject({
    spend: z.array(playerManaSpendSchema).max(6),
    fromLots: manaLotAllocation.optional(),
    graveyardPermission: playerHandleSchema.optional(),
    useGrantedFlashback: z.boolean().optional(),
    exileCastType: playerCardTypeSchema.exclude(["land"]).optional(),
    alternativeCostSource: playerHandleSchema.optional(),
    restrictedMana: z.array(playerRestrictedManaSpendSchema).max(PLAYER_ITEMS).optional(),
  })
  .refine((p) => p.spend.length > 0 || !Object.keys(p.fromLots ?? {}).length)
  .refine((p) => uniquePlayerValues(p.spend, (x) => x.color) && uniquePlayerValues(p.restrictedMana ?? [], restrictedManaKey)
    && (p.restrictedMana ?? []).every((item) => BigInt(item.amount) <= BigInt(p.spend.find((entry) => entry.color === item.color)?.amount ?? "0"))
    && p.spend.every((entry) => (p.restrictedMana ?? []).filter((item) => item.color === entry.color).reduce((sum, item) => sum + BigInt(item.amount), 0n) <= BigInt(entry.amount)));
export const playerObjectTargetSchema = z.strictObject({
  kind: z.literal("object"),
  handle: playerHandleSchema,
});
export const playerStackTargetSchema = z.strictObject({
  kind: z.literal("stack"),
  handle: playerHandleSchema,
});
export const playerSeatTargetSchema = z.strictObject({
  kind: z.literal("seat"),
  seatId: identifierSchema,
});
export const playerTargetSchema = z.discriminatedUnion("kind", [
  playerObjectTargetSchema,
  playerStackTargetSchema,
  playerSeatTargetSchema,
]);
export type PlayerTarget = z.infer<typeof playerTargetSchema>;
export function playerTargetKey(target: PlayerTarget): string {
  return JSON.stringify(
    target.kind === "seat"
      ? [target.kind, target.seatId]
      : [target.kind, target.handle],
  );
}
export const playerTargetAllocationSchema = z.strictObject({
  target: playerTargetSchema,
  amount: rulesCountSchema,
});
export const playerCombatAllocationSchema = z.strictObject({
  source: playerHandleSchema,
  target: playerTargetSchema,
  amount: rulesCountSchema,
});
export const playerAttackerAssignmentSchema = z.strictObject({
  band: z.number().int().min(0).max(4294967295).optional(),
  attacker: playerHandleSchema,
  defender: playerTargetSchema,
});
export const playerBlockerAssignmentSchema = z.strictObject({
  blocker: playerHandleSchema,
  attackers: z
    .array(playerHandleSchema)
    .min(1)
    .max(PLAYER_ITEMS)
    .refine((xs) => uniquePlayerValues(xs, (x) => x)),
});
export const playerPreventionAllocationSchema = z.strictObject({
  attempt: playerHandleSchema,
  amount: rulesCountSchema,
});
const handles = z
  .array(playerHandleSchema)
  .max(PLAYER_ITEMS)
  .refine((xs) => uniquePlayerValues(xs, (x) => x));
export const playerAdditionalCostsSchema = z
      .array(
        z.strictObject({
          index: z.number().int().min(0).max(65535),
          times: rulesCountSchema.refine((value) => value !== "0"),
        }),
      )
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => String(x.index)));
export const playerCastIntentSchema = z.strictObject({
  creatureType: z.string().trim().min(1).max(128).optional(),
  lifeSource: playerHandleSchema.optional(),
  extraLifeSources: z.array(playerHandleSchema).max(PLAYER_ITEMS).optional(),
  extraCounterPayments: z.array(z.tuple([playerHandleSchema, z.number().int().positive().max(0xffffffff)])).max(PLAYER_ITEMS).optional(),
  counterSource: playerHandleSchema.optional(),
  counterMana: z.number().int().positive().max(0xffffffff).optional(),
  assistantSeatId: identifierSchema.optional(),
  openManaWindow: z.boolean().optional(),
}).refine(i => Boolean(i.counterSource) === Boolean(i.counterMana) &&
  (!i.extraLifeSources?.length || (i.lifeSource !== undefined &&
    uniquePlayerValues([i.lifeSource, ...i.extraLifeSources], h => h))) &&
  (!i.extraCounterPayments?.length || (i.counterSource !== undefined &&
    uniquePlayerValues([i.counterSource, ...i.extraCounterPayments.map(([h]) => h)], h => h))) &&
  (!i.assistantSeatId || i.openManaWindow));

const playerCastResource = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("exile-graveyard-creature-for-spell"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("exile-graveyard-card-for-spell"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("exile-hand-for-alternative"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("tap-creature-for-spell"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("extra-cost"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("offering"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("casualty"), source: playerHandleSchema }),
  z.strictObject({
    kind: z.literal("remove-counter-for-reduction"),
    source: playerHandleSchema,
    count: z.number().int().positive().max(4294967295),
  }),
  z.strictObject({kind:z.literal("splice"), source:playerHandleSchema, target:playerTargetSchema.optional()}),
  z.strictObject({
    kind: z.literal("convoke"),
    source: playerHandleSchema,
    color: playerManaColorSchema.exclude(["colourless"]).nullable(),
  }),
  z.strictObject({ kind: z.literal("improvise"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("retrace"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("jump-start"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("web-slinging"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("emerge"), source: playerHandleSchema }),
  z.strictObject({kind:z.literal("sneak"),source:playerHandleSchema}),
  z.strictObject({ kind: z.literal("bargain"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("escape"), source: playerHandleSchema }),
  z.strictObject({kind:z.literal("reveal-colorless-creature"), source:playerHandleSchema}),
  z.strictObject({kind:z.literal("tap-for-flashback"), source:playerHandleSchema}),
  z.strictObject({kind:z.literal("tap-for-alternative"), source:playerHandleSchema}),
  z.strictObject({kind:z.literal("sacrifice-for-spell"), source:playerHandleSchema}),
  z.strictObject({kind:z.literal("discard-for-spell"), source:playerHandleSchema}),
  z.strictObject({ kind: z.literal("flashback-sacrifice"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("exile-creature-for-reduction"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("delve"), source: playerHandleSchema }),
]);
export const playerCastFaceSchema = z.union([
  z.enum([
    "split-left",
    "split-right",
    "split-both",
    "disturb",
    "modal-back",
    "prototype",
    "prepare",
  ]),
  z.strictObject({
    "split-extra": z.strictObject({
      index: z.number().int().min(0).max(255),
    }),
  }),
]);
const playerChoiceCastFaceSchema = z.union([
  z.enum(["split-left", "split-right", "modal-back", "prototype"]),
  z.strictObject({
    "split-extra": z.strictObject({
      index: z.number().int().min(0).max(255),
    }),
  }),
]);
export const playerPromptReplySchema = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("objects"), objects: handles }),
  z.strictObject({
    kind: z.literal("players"),
    seats: z.array(identifierSchema).max(6).refine((xs) => uniquePlayerValues(xs, (x) => x)),
  }),
  z.strictObject({
    kind: z.literal("options"),
    options: z.array(playerHandleSchema).max(PLAYER_ITEMS),
  }),
  z.strictObject({ kind: z.literal("number"), value: rulesIntegerSchema }),
  z.strictObject({ kind: z.literal("card-name"), name: playerPromptNameSchema }),
  z.strictObject({
    kind: z.literal("partition"),
    piles: z.array(handles).min(2).max(16),
  }),
  z.strictObject({
    kind: z.literal("distribution"),
    allocations: z
      .array(z.tuple([playerHandleSchema, z.number().int().min(0).max(65535)]))
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, ([handle]) => handle)),
  }),
  z.strictObject({
    kind: z.literal("text"),
    value: z
      .string()
      .min(1)
      .max(1024)
      .refine((v) => v.trim().length > 0 && !v.includes("\0")),
  }),
  z.strictObject({
    kind: z.literal("targets"),
    targets: z
      .array(playerTargetSchema)
      .max(256)
      .refine((xs) => uniquePlayerValues(xs, playerTargetKey)),
  }),
]);
const castSlotReply = {
  slotTargets: z.array(z.array(playerTargetSchema).max(PLAYER_ITEMS)
    .refine(xs => uniquePlayerValues(xs, playerTargetKey))).max(PLAYER_ITEMS).optional(),
  targetDivision: z.array(divisionAmountSchema).max(PLAYER_ITEMS).optional(),
};
const playerCastModeSchema = z.strictObject({
  mode: z.number().int().min(0).max(255),
  target: playerTargetSchema.nullable(),
  targets: z.array(playerTargetSchema).max(PLAYER_ITEMS).refine((values) => uniquePlayerValues(values, playerTargetKey)).optional(),
}).refine((mode) => mode.target === null || (mode.targets?.length ?? 0) === 0);
export const playerChoiceSchema = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.literal("trigger-modes"),
    modes: z.array(playerCastModeSchema).max(PLAYER_ITEMS),
  }),
  z.strictObject({kind:z.literal("madness-cast"),...castSlotReply,adventure:z.boolean().optional(),face:playerChoiceCastFaceSchema.optional(),chosenX:rulesCountSchema.optional(),manaAbilities:z.array(z.strictObject({source:playerHandleSchema,ability:playerHandleSchema,color:playerManaColorSchema.nullable().optional(),payment:playerPaymentSchema.nullable().optional(),bundle:playerPaymentSchema.nullable().optional(),costObjects:handles.optional(),recipientSeatId:identifierSchema.optional()})).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,x=>JSON.stringify([x.source,x.ability,x.costObjects ?? []]))).optional(),target:playerTargetSchema.nullable(),payment:playerPaymentSchema.nullable(),
    resources:z.array(playerCastResource).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,x=>JSON.stringify([x.kind === "splice", x.source]))).optional(),
    additional:z.array(z.strictObject({index:z.number().int().min(0).max(65535),times:rulesCountSchema.refine(v=>v!=="0")})).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,x=>String(x.index))).optional()}),
  z.strictObject({kind:z.literal("impulse-cast"),adventure:z.boolean().optional(),face:playerChoiceCastFaceSchema.optional(),hybridChoices:z.array(z.enum(["first","second","third"])).max(PLAYER_ITEMS).optional(),fixedTargets:z.array(playerTargetSchema).max(PLAYER_ITEMS).optional(),permanentTargets:z.array(playerTargetSchema).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,playerTargetKey)).optional(),...castSlotReply,chosenX:rulesCountSchema.optional(),modes:z.array(playerCastModeSchema).max(PLAYER_ITEMS).optional(),useAlternative:z.boolean().optional(),manaAbilities:z.array(z.strictObject({source:playerHandleSchema,ability:playerHandleSchema,color:playerManaColorSchema.nullable().optional(),payment:playerPaymentSchema.nullable().optional(),bundle:playerPaymentSchema.nullable().optional(),costObjects:handles.optional(),recipientSeatId:identifierSchema.optional()})).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,x=>JSON.stringify([x.source,x.ability,x.costObjects ?? []]))).optional(),target:playerTargetSchema.nullable(),payment:playerPaymentSchema.nullable(),
    resources:z.array(playerCastResource).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,x=>JSON.stringify([x.kind === "splice", x.source]))).optional(),
    additional:z.array(z.strictObject({index:z.number().int().min(0).max(65535),times:rulesCountSchema.refine(v=>v!=="0")})).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,x=>String(x.index))).optional()}),
  z.strictObject({kind:z.enum(["suspend-cast","rebound-cast","cascade-cast"]),...castSlotReply,adventure:z.boolean().optional(),face:playerChoiceCastFaceSchema.optional(),chosenX:rulesCountSchema.optional(),target:playerTargetSchema.nullable(),payment:playerPaymentSchema.nullable(),
    resources:z.array(playerCastResource).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,x=>JSON.stringify([x.kind === "splice", x.source]))).optional(),
    additional:z.array(z.strictObject({index:z.number().int().min(0).max(65535),times:rulesCountSchema.refine(v=>v!=="0")})).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,x=>String(x.index))).optional()}),
  z.strictObject({ kind: z.literal("option"), option: playerHandleSchema }),
  z.strictObject({ kind: z.literal("objects"), objects: handles }),
  z.strictObject({ kind: z.literal("ordering"), ordered: handles }),
  z.strictObject({ kind: z.literal("number"), value: rulesIntegerSchema }),
  z.strictObject({ kind: z.literal("counter-removal"), counters: playerCounterQuantitiesSchema }),
  z.strictObject({ kind: z.literal("prompt-choice"), reply: playerPromptReplySchema }),
  z.strictObject({ kind: z.literal("scry"), top: handles, bottom: handles }).refine((c) => uniquePlayerValues([...c.top, ...c.bottom], (x) => x)),
  z.strictObject({ kind: z.literal("surveil"), top: handles, graveyard: handles }).refine((c) => uniquePlayerValues([...c.top, ...c.graveyard], (x) => x)),
  z.strictObject({
    kind: z.literal("target-list"),
    targets: z.array(playerTargetSchema).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,playerTargetKey)).default([]),
    slotTargets: z.array(z.array(playerTargetSchema).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,playerTargetKey))).max(PLAYER_ITEMS).optional(),
    targetDivision: z.array(divisionAmountSchema).max(PLAYER_ITEMS).optional(),
  }),
  z.strictObject({ kind: z.literal("target"), target: playerTargetSchema }),
  z.strictObject({
    kind: z.literal("search-with-entry-colors"),
    objects: handles,
    colors: z.array(z.strictObject({ object: playerHandleSchema, color: playerManaColorSchema })).max(PLAYER_ITEMS).refine(xs => uniquePlayerValues(xs, x => x.object)),
  }),
  z.strictObject({ kind: z.literal("search-with-entry-choices"), objects: handles,
    colors: z.array(z.strictObject({ object: playerHandleSchema, color: playerManaColorSchema })).max(PLAYER_ITEMS).refine(xs => uniquePlayerValues(xs, x => x.object)),
    reveals: z.array(z.strictObject({ object: playerHandleSchema, card: playerHandleSchema.nullable() })).max(PLAYER_ITEMS).refine(xs => uniquePlayerValues(xs, x => x.object)),
  }),
  z.strictObject({ kind: z.literal("search-hand-graveyard"), hand: playerHandleSchema.nullable(), graveyard: playerHandleSchema.nullable() }).refine((choice) => choice.hand === null || choice.hand !== choice.graveyard),
  z.strictObject({ kind: z.literal("search-to-destination"), object: playerHandleSchema.nullable(), battlefield: z.boolean() }).refine((choice) => choice.object !== null || !choice.battlefield),
  z.strictObject({
    kind: z.literal("legend"),
    conflict: playerHandleSchema,
    keep: playerHandleSchema,
  }),
  z.strictObject({kind:z.literal("redeclare-keeping-mana")}),
  z.strictObject({
    kind: z.literal("redeclare-reversing-mana"),
    activations: z.array(z.number().int().nonnegative()).max(PLAYER_ITEMS),
  }),
  z.strictObject({
    kind: z.literal("pay-attack-cost"),
    lifeSymbols: rulesCountSchema,
    payment: playerPaymentSchema,
    selectedObjects: z.array(playerHandleSchema).max(PLAYER_ITEMS).optional(),
  })
    .refine(row=>!row.payment.restrictedMana?.length && row.payment.exileCastType === undefined && row.payment.graveyardPermission === undefined && row.payment.alternativeCostSource === undefined),
  z.strictObject({ kind: z.literal("pay"), payment: playerPaymentSchema }),
  z.strictObject({ kind: z.literal("decline") }),
  z.strictObject({
    kind: z.literal("prevention"),
    allocations: z
      .array(playerPreventionAllocationSchema)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.attempt)),
  }),
  z.strictObject({
    kind: z.literal("distribution"),
    allocations: z
      .array(playerTargetAllocationSchema)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => playerTargetKey(x.target))),
  }),
  z.strictObject({
    kind: z.literal("attackers"),
    assignments: z
      .array(playerAttackerAssignmentSchema)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.attacker)),
  }),
  z.strictObject({
    kind: z.literal("blockers"),
    assignments: z
      .array(playerBlockerAssignmentSchema)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => x.blocker)),
  }),
  z.strictObject({
    kind: z.literal("combat-damage"),
    assignments: z
      .array(playerCombatAllocationSchema)
      .max(PLAYER_ITEMS)
      .refine((xs) =>
        uniquePlayerValues(xs, (x) =>
          JSON.stringify([x.source, playerTargetKey(x.target)]),
        ),
      ),
  }),
]).refine(x=>!("face" in x && x.face && "adventure" in x && x.adventure));
export const developerCardSchema = z.strictObject({
  name: z.string().min(1).max(300).refine((name) => name.trim().length > 0),
  definitionId: identifierSchema,
  printingId: identifierSchema,
});
export type DeveloperCard = z.infer<typeof developerCardSchema>;
export const developerCardsSchema = z.strictObject({
  cards: z.array(developerCardSchema).max(8),
});

// Native command receipts preserve rules quantities as canonical decimal strings.
const manaAmount = rulesCountSchema.refine((value) => Number(value) <= 999);
export const developerChangeSchema = z.discriminatedUnion("kind", [
  developerCardSchema.extend({ kind: z.literal("give-card") }),
  z.strictObject({
    kind: z.literal("add-mana"),
    amounts: z.tuple([manaAmount, manaAmount, manaAmount, manaAmount, manaAmount, manaAmount])
      .refine((values) => values.some((value) => value !== "0")),
  }),
  z.strictObject({ kind: z.literal("set-life"), total: rulesIntegerSchema.refine((value) => Math.abs(Number(value)) <= 999) }),
  z.strictObject({
    kind: z.literal("add-counters"),
    counter: z.enum(["poison", "experience", "energy"]),
    amount: manaAmount.refine((value) => value !== "0"),
  }),
]);
export type DeveloperChange = z.infer<typeof developerChangeSchema>;

const offeredActions = [
  z.strictObject({
    kind: z.literal("activate-emblem"),
    emblemIndex: z.number().int().min(0).max(0xffffffff),
    creature: playerHandleSchema,
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({ kind: z.literal("activate-mana-with-payment"), source: playerHandleSchema, ability: playerHandleSchema, payment: playerPaymentSchema }),
  z.strictObject({
    kind: z.literal("activate-mana-with-cost-objects"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
    objects: handles.min(1),
    payment: playerPaymentSchema.optional(),
    bundle: playerPaymentSchema.optional(),
  }),
  z.strictObject({ kind: z.literal("activate-hybrid-mana"), source: playerHandleSchema, ability: playerHandleSchema, payment: playerPaymentSchema, bundle: playerPaymentSchema }),
  z.strictObject({ kind: z.literal("activate-mana-for-player"), source: playerHandleSchema, ability: playerHandleSchema, recipientSeatId: identifierSchema }),
  z.strictObject({ kind: z.literal("activate-mana-with-bundle"), source: playerHandleSchema, ability: playerHandleSchema, bundle: playerPaymentSchema }),
  z.strictObject({kind:z.literal("cast-face-down"),source:playerHandleSchema,appearance:z.enum(["morph","disguise"]),payment:playerPaymentSchema.nullable()}),
  z.strictObject({kind:z.literal("turn-face-up"),source:playerHandleSchema,ability:z.number().int().min(0).max(65535),payment:playerPaymentSchema.nullable(),selectedObjects:z.array(playerHandleSchema).max(PLAYER_ITEMS).optional()}),
  z.strictObject({kind:z.literal("plot"),source:playerHandleSchema,payment:playerPaymentSchema.nullable()}),
  z.strictObject({kind:z.literal("foretell"),source:playerHandleSchema,payment:playerPaymentSchema.nullable()}),
  z.strictObject({kind:z.literal("suspend"),source:playerHandleSchema,payment:playerPaymentSchema.nullable()}),
  z.strictObject({ kind: z.literal("discard-special-action"), source: playerHandleSchema }),
  z.strictObject({
    kind: z.literal("activate-modal-ability"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
    modes: z.array(playerCastModeSchema).min(1).max(PLAYER_ITEMS),
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("pay-to-ignore-static"),
    source: playerHandleSchema,
    ability: z.number().int().nonnegative().safe(),
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({ kind: z.literal("reveal-companion"), card: playerHandleSchema }),
  z.strictObject({
    kind: z.literal("companion-put-into-hand"),
    card: playerHandleSchema,
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("augment"),
    source: playerHandleSchema,
    host: playerHandleSchema,
    payment: playerPaymentSchema.nullable(),
  }),
] as const;
export const offeredActionSchema = z.discriminatedUnion("kind", offeredActions);
export const playerActionSchema = z.discriminatedUnion("kind", [
  ...offeredActions,
  z.strictObject({ kind: z.literal("developer"), change: developerChangeSchema }),
  z.strictObject({
    kind: z.literal("cast-with-resources"),
    adventure:z.boolean().optional(),face:playerCastFaceSchema.optional(),
    hybridChoices: z.array(z.enum(["first", "second", "third"])).max(PLAYER_ITEMS).optional(),
    fixedTargets: z.array(playerTargetSchema).max(PLAYER_ITEMS).optional(),
    permanentTargets: z.array(playerTargetSchema).max(PLAYER_ITEMS).optional(),
    slotTargets: z.array(z.array(playerTargetSchema).max(PLAYER_ITEMS).refine(xs=>uniquePlayerValues(xs,playerTargetKey))).max(PLAYER_ITEMS).optional(),
    targetDivision: z.array(divisionAmountSchema).max(PLAYER_ITEMS).optional(),
    chosenX: rulesCountSchema.optional(),
  modes: z.array(playerCastModeSchema).max(PLAYER_ITEMS).optional(),
    useAlternative: z.boolean().optional(),
    additional: playerAdditionalCostsSchema.optional(),
    intent: playerCastIntentSchema.optional(),
    giftRecipientSeatId: identifierSchema.optional(),
    stickerKicker: z.boolean().optional(),
    source: playerHandleSchema,
    target: playerTargetSchema.nullable(),
    payment: playerPaymentSchema.nullable(),
    resources: z
      .array(playerCastResource)
      .max(PLAYER_ITEMS)
      .refine((xs) => uniquePlayerValues(xs, (x) => JSON.stringify([x.kind === "splice", x.source]))),
  }),
  z.strictObject({
    kind: z.literal("cast-untargeted"),
    source: playerHandleSchema,
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("cast-targeted"),
    source: playerHandleSchema,
    target: playerTargetSchema,
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("cycle"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
    chosenX: rulesCountSchema.optional(),
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("activate-with-creatures"),
    useCounter: z.literal(true).optional(),
    source: playerHandleSchema, ability: playerHandleSchema, creatures: z.array(playerHandleSchema).max(PLAYER_ITEMS).refine((v) => new Set(v).size === v.length),
  }).refine(v => !v.useCounter || v.creatures.length === 1),
  z.strictObject({ kind: z.literal("activate-with-cost-objects"), source: playerHandleSchema, ability: playerHandleSchema, target: playerTargetSchema.nullable(), objects: handles, payment: playerPaymentSchema.nullable() }),
  z.strictObject({
    kind: z.literal("activate-untargeted-ability"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({kind:z.literal("ninjutsu"),source:playerHandleSchema,ability:playerHandleSchema,attacker:playerHandleSchema,payment:playerPaymentSchema.nullable()}),
  z.strictObject({
    kind: z.literal("transmute"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("activate-permanent-targets"),
    slotTargets: castSlotReply.slotTargets,
    source: playerHandleSchema, ability: playerHandleSchema,
    targets: z.array(playerTargetSchema).max(PLAYER_ITEMS), payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("activate-untargeted-x"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
    chosenX: rulesCountSchema,
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("activate-loyalty-x"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
    target: playerTargetSchema,
    chosenX: rulesCountSchema,
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("activate-ability"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
    target: playerTargetSchema,
    payment: playerPaymentSchema.nullable(),
  }),
  z.strictObject({
    kind: z.literal("activate-mana"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
  }),
  z.strictObject({ kind: z.literal("play-land"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("play-land-with-entry-color"), source: playerHandleSchema, color: playerManaColorSchema.exclude(["colourless"]) }),
  z.strictObject({ kind: z.literal("play-land-with-entry-reveal"), source: playerHandleSchema, reveal: playerHandleSchema.nullable() }),
  z.strictObject({ kind: z.literal("roll-planar-die") }),
  z.strictObject({ kind: z.literal("pass") }),
  z.strictObject({
    kind: z.literal("choose"),
    decision: playerHandleSchema,
    response: playerChoiceSchema,
  }),
  z.strictObject({ kind: z.literal("concede") }),
]).refine(x=>!(x.kind==="cast-with-resources" && x.face && x.adventure));
export const playerCommandSchema = z.strictObject({
  requestId: identifierSchema,
  basis: playerBasisSchema,
  action: playerActionSchema,
});
export const playerCastResourceSchema = playerCastResource;
export type PlayerCastResource = z.infer<typeof playerCastResource>;
export type PlayerCommand = z.infer<typeof playerCommandSchema>;
export type PlayerChoice = z.infer<typeof playerChoiceSchema>;
export type PlayerPayment = z.infer<typeof playerPaymentSchema>;

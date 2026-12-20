/** Shared Zod contracts for Spellwake Custom Card Studio, PNG/JSON import/export, and Vision OCR. */
import { z } from "zod";
import {
  amountSchema,
  identifierSchema,
  instantSchema,
  positiveAmountSchema,
} from "./primitives.ts";

export const CUSTOM_CARD_LAYOUTS = [
  "normal",
  "transform",
  "modal_dfc",
  "adventure",
  "omen",
  "split",
  "room",
  "aftermath",
  "flip",
  "planeswalker",
  "saga",
  "class",
  "case",
  "mutate",
  "prototype",
  "leveler",
  "station",
  "token",
  "emblem",
  "meld",
  "dungeon",
  "plane",
  "phenomenon",
  "scheme",
  "conspiracy",
] as const;
export const customCardLayoutSchema = z.enum(CUSTOM_CARD_LAYOUTS);
export type CustomCardLayout = z.infer<typeof customCardLayoutSchema>;

export const TWO_FACE_CUSTOM_CARD_LAYOUTS: ReadonlySet<CustomCardLayout> =
  new Set([
    "transform",
    "modal_dfc",
    "adventure",
    "omen",
    "split",
    "room",
    "aftermath",
    "flip",
  ]);

/** Main-deck custom card layouts that can be launched into mid-game playtest vs. Basic Bot. */
export const PLAYTESTABLE_CUSTOM_CARD_LAYOUTS: ReadonlySet<CustomCardLayout> =
  new Set([
    "normal",
    "transform",
    "modal_dfc",
    "adventure",
    "omen",
    "split",
    "room",
    "aftermath",
    "flip",
    "planeswalker",
    "saga",
    "class",
    "case",
    "mutate",
    "prototype",
    "leveler",
    "station",
    "meld",
  ]);

export const CUSTOM_CARD_RARITIES = [
  "common",
  "uncommon",
  "rare",
  "mythic",
] as const;
export const customCardRaritySchema = z.enum(CUSTOM_CARD_RARITIES);
export type CustomCardRarity = z.infer<typeof customCardRaritySchema>;

export const CUSTOM_CARD_FRAME_ACCENTS = [
  "auto",
  "W",
  "U",
  "B",
  "R",
  "G",
  "gold",
  "artifact",
  "colorless",
  "land",
] as const;
export const customCardFrameAccentSchema = z.enum(CUSTOM_CARD_FRAME_ACCENTS);
export type CustomCardFrameAccent = z.infer<typeof customCardFrameAccentSchema>;

export const CUSTOM_CARD_COLORS = ["W", "U", "B", "R", "G"] as const;
export const customCardColorSchema = z.enum(CUSTOM_CARD_COLORS);
export type CustomCardColor = z.infer<typeof customCardColorSchema>;

export const CUSTOM_CARD_FRAME_STYLES = [
  "modern",
  "modern_2003",
  "future_sight",
  "textless",
  "borderless",
  "extended",
  "retro",
  "showcase",
  "full_art",
] as const;
export const CUSTOM_CARD_SHOWCASE_FAMILIES = [
  "memory", "fable", "ring", "dragon", "stronghold", "elemental", "panel", "archive", "invocation",
] as const;
export type CustomCardShowcaseFamily = (typeof CUSTOM_CARD_SHOWCASE_FAMILIES)[number];

export const customCardFrameStyleSchema = z.enum(CUSTOM_CARD_FRAME_STYLES);
export type CustomCardFrameStyle = z.infer<typeof customCardFrameStyleSchema>;

export const CUSTOM_CARD_BORDER_COLORS = [
  "black",
  "white",
  "silver",
  "gold",
] as const;
export const customCardBorderColorSchema = z.enum(CUSTOM_CARD_BORDER_COLORS);
export type CustomCardBorderColor = z.infer<typeof customCardBorderColorSchema>;

export const CUSTOM_CARD_FRAME_EFFECTS = [
  "snow",
  "miracle",
  "devoid",
  "companion",
  "lesson",
  "tombstone",
  "universesbeyond",
  "nyxtouched",
] as const;
export const customCardFrameEffectSchema = z.enum(CUSTOM_CARD_FRAME_EFFECTS);
export type CustomCardFrameEffect = z.infer<typeof customCardFrameEffectSchema>;

export const CUSTOM_CARD_SECURITY_STAMPS = [
  "auto",
  "oval",
  "triangle",
  "acorn",
  "heart",
  "none",
] as const;
export const customCardSecurityStampSchema = z.enum(CUSTOM_CARD_SECURITY_STAMPS);
export type CustomCardSecurityStamp = z.infer<typeof customCardSecurityStampSchema>;

export const ENCHANTMENT_SUBTYPES = [
  "Background",
  "Cartouche",
  "Case",
  "Class",
  "Curse",
  "Role",
  "Room",
  "Rune",
  "Saga",
  "Shard",
  "Shrine",
] as const;

export const SPELL_SUBTYPES = [
  "Adventure",
  "Arcane",
  "Lesson",
  "Trap",
  "Omen",
] as const;

export const PLANESWALKER_SUBTYPES = [
  "Ajani",
  "Aminatou",
  "Angrath",
  "Arlinn",
  "Arzakon",
  "Ashiok",
  "Bahamut",
  "Basri",
  "Bolas",
  "Calix",
  "Chandra",
  "Comet",
  "Dack",
  "Dakkon",
  "Daretti",
  "Davriel",
  "Dellian",
  "Dihada",
  "Domri",
  "Dovin",
  "Dyfed",
  "Ellywick",
  "Elminster",
  "Elspeth",
  "Estrid",
  "Feroz",
  "Freyalise",
  "Garruk",
  "Gideon",
  "Greensleeves",
  "Grist",
  "Guff",
  "Huatli",
  "Jace",
  "Jared",
  "Jaya",
  "Jeska",
  "Kaito",
  "Karn",
  "Kasmina",
  "Kaya",
  "Kiora",
  "Koth",
  "Liliana",
  "Lolth",
  "Lukka",
  "Minsc",
  "Mordenkainen",
  "Nahiri",
  "Narset",
  "Niko",
  "Nissa",
  "Nixilis",
  "Oko",
  "Quintorius",
  "Ral",
  "Rowan",
  "Saheeli",
  "Samut",
  "Sarkhan",
  "Serra",
  "Sifa",
  "Sivitri",
  "Sorin",
  "Szat",
  "Tamiyo",
  "Tasha",
  "Teferi",
  "Teyo",
  "Tezzeret",
  "Thomil",
  "Tibalt",
  "Tyvar",
  "Ugin",
  "Urza",
  "Venser",
  "Vivien",
  "Vraska",
  "Vronos",
  "Will",
  "Windgrace",
  "Worzel",
  "Wrenn",
  "Xenagos",
  "Yanggu",
  "Yanling",
  "Zariel",
] as const;

const finiteRange = (min: number, max: number) =>
  z.number().refine((n) => Number.isFinite(n) && n >= min && n <= max);

const safeDisplayText = (maxLen: number) =>
  z
    .string()
    .max(maxLen)
    .refine((value) => !value.includes("\0") && !/[\uD800-\uDFFF]/u.test(value));

export const customCardFaceRulesSchema = z.strictObject({
  name: safeDisplayText(120).refine((v) => v.trim().length >= 1),
  manaCost: safeDisplayText(128).nullable(),
  typeLine: safeDisplayText(256).refine((v) => v.trim().length >= 1),
  oracleText: safeDisplayText(4096),
  power: safeDisplayText(16).nullable(),
  toughness: safeDisplayText(16).nullable(),
  loyalty: safeDisplayText(16).nullable(),
  defense: safeDisplayText(16).nullable(),
  colorIndicator: z
    .array(customCardColorSchema)
    .max(5)
    .refine((xs) => new Set(xs).size === xs.length)
    .nullable()
    .optional(),
});
export type CustomCardFaceRules = z.infer<typeof customCardFaceRulesSchema>;

function matchesLayoutFaceCount(
  layout: CustomCardLayout,
  faceCount: number,
): boolean {
  return TWO_FACE_CUSTOM_CARD_LAYOUTS.has(layout)
    ? faceCount === 2
    : faceCount === 1;
}

/** Layer 1 predefined custom token rule in a Custom Set's Rules Engine Plugin. */
export const customTokenRuleSchema = z.strictObject({
  name: safeDisplayText(48).refine(
    (s) => s.trim().length >= 2,
    "Token name must be at least 2 characters.",
  ),
  definition: safeDisplayText(512).refine(
    (s) => s.trim().length > 0,
    "Token definition required.",
  ),
  description: safeDisplayText(160).nullable().optional(),
});
export type CustomTokenRule = z.infer<typeof customTokenRuleSchema>;

/** Layer 2 keyword macro rule in a Custom Set's Rules Engine Plugin. */
export const keywordMacroRuleSchema = z
  .strictObject({
    keyword: safeDisplayText(48).refine((s) => s.trim().length > 0, "Keyword required."),
    parameter: safeDisplayText(32).nullable().optional(),
    expansion: safeDisplayText(512).refine((s) => s.trim().length > 0, "Expansion required."),
    inline: z.boolean().default(false),
    description: safeDisplayText(160).nullable().optional(),
  })
  .refine(
    (rule) => !rule.inline || rule.keyword.trim().length >= 3,
    "Inline keyword macro must be at least 3 characters.",
  );
export type KeywordMacroRule = z.infer<typeof keywordMacroRuleSchema>;

/** Layer 3 structured engine hook rule in a Custom Set's Rules Engine Plugin. */
export const engineHookRuleSchema = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.literal("spliceOntoActivatedAbility"),
    keyword: safeDisplayText(48).refine((s) => s.trim().length > 0, "Keyword required."),
    sourceSubtype: safeDisplayText(48).refine((s) => s.trim().length > 0, "Source subtype required."),
    excludeManaAbilities: z.boolean().default(false),
    description: safeDisplayText(160).nullable().optional(),
  }),
  z.strictObject({
    kind: z.literal("winGameReplacementFromHand"),
    clausePrefix: safeDisplayText(160).refine((s) => s.trim().length > 0, "Clause prefix required."),
    matchCardType: safeDisplayText(48).nullable().optional(),
    description: safeDisplayText(160).nullable().optional(),
  }),
  z.strictObject({
    kind: z.literal("tableActionTrigger"),
    clausePrefix: safeDisplayText(160)
      .refine((s) => !/[\r\n]/.test(s), "Clause prefix must be a single line.")
      .refine(
        (s) => s.trim().length >= 8 && s.trim().split(/\s+/).length >= 2,
        "Clause prefix must be at least 8 characters and 2 words.",
      ),
    effectOracle: safeDisplayText(256)
      .refine((s) => !/[\r\n]/.test(s), "Effect oracle text must be a single line.")
      .refine((s) => s.trim().length > 0, "Effect oracle text required."),
    description: safeDisplayText(160).nullable().optional(),
  }),
]);
export type EngineHookRule = z.infer<typeof engineHookRuleSchema>;

/** Set-level Rules Engine Plugin (Layer 1 custom types/tokens + Layer 2 keyword macros + Layer 3 engine hooks). */
export const setRulesPluginSchema = z.strictObject({
  creatureTypes: z.array(safeDisplayText(48)).max(64).default([]),
  customSubtypes: z.array(safeDisplayText(48)).max(64).default([]),
  customTokens: z.array(customTokenRuleSchema).max(64).default([]),
  keywordMacros: z.array(keywordMacroRuleSchema).max(64).default([]),
  engineHooks: z.array(engineHookRuleSchema).max(32).default([]),
});
export type SetRulesPlugin = z.infer<typeof setRulesPluginSchema>;

/** Slim rules-only payload sent to /v1/custom-cards/compile and /standardize (<= 16 KiB). */
export const customCardCompileInputSchema = z
  .strictObject({
    layout: customCardLayoutSchema,
    rarity: customCardRaritySchema,
    faces: z.array(customCardFaceRulesSchema).min(1).max(2),
    setPlugin: setRulesPluginSchema.optional(),
  })
  .refine(
    (card) => matchesLayoutFaceCount(card.layout, card.faces.length),
    "Face count must match layout.",
  );
export type CustomCardCompileInput = z.infer<
  typeof customCardCompileInputSchema
>;

export const customCardArtDataUrlSchema = z
  .string()
  .max(180_000)
  .regex(/^data:image\/(webp|png);base64,[A-Za-z0-9+/=]+$/);

export const customCardFileFaceArtSchema = z.strictObject({
  dataUrl: customCardArtDataUrlSchema,
  cropX: finiteRange(-1, 1),
  cropY: finiteRange(-1, 1),
  zoom: finiteRange(0.5, 4),
  artist: safeDisplayText(80).nullable(),
});
export type CustomCardFileFaceArt = z.infer<typeof customCardFileFaceArtSchema>;

export const customCardReverseFaceHintSchema = z.strictObject({
  typeLine: safeDisplayText(80),
  manaHint: safeDisplayText(80).nullable().optional(),
  color: safeDisplayText(16).nullable().optional(),
});
export type CustomCardReverseFaceHint = z.infer<
  typeof customCardReverseFaceHintSchema
>;

export const customCardFileFaceSchema = customCardFaceRulesSchema.extend({
  flavorName: safeDisplayText(120).nullable().optional(),
  flavorText: safeDisplayText(512).nullable(),
  frameAccent: customCardFrameAccentSchema.default("auto"),
  prototypeManaCost: safeDisplayText(64).nullable().optional(),
  prototypePower: safeDisplayText(16).nullable().optional(),
  prototypeToughness: safeDisplayText(16).nullable().optional(),
  backPowerToughness: safeDisplayText(16).nullable().optional(),
  reverseFaceHint: customCardReverseFaceHintSchema.nullable().optional(),
  art: customCardFileFaceArtSchema.nullable(),
});
export type CustomCardFileFace = z.infer<typeof customCardFileFaceSchema>;

/** Canonical `.swcard.json` and PNG `iTXt` (`spellwake-card-v1`) card export/import schema. */
export const customCardFileV1Schema = z
  .strictObject({
    schema: z.literal("spellwake-custom-card-v1"),
    layout: customCardLayoutSchema,
    rarity: customCardRaritySchema,
    collectorNote: safeDisplayText(120).nullable(),
    finish: safeDisplayText(48).optional(),
    frameStyle: customCardFrameStyleSchema.optional(),
    showcaseFamily: z.enum(CUSTOM_CARD_SHOWCASE_FAMILIES).nullable().optional(),
    borderColor: customCardBorderColorSchema.optional(),
    frameEffects: z
      .array(z.preprocess(
        (value) => value === "enchantment" ? "nyxtouched" : value,
        customCardFrameEffectSchema,
      ))
      .max(8)
      .refine((xs) => new Set(xs).size === xs.length)
      .optional(),
    securityStamp: customCardSecurityStampSchema.optional(),
    setCode: safeDisplayText(8).nullable().optional(),
    collectorNumber: safeDisplayText(16).nullable().optional(),
    collectorTotal: safeDisplayText(16).nullable().optional(),
    collectorLanguage: safeDisplayText(8).nullable().optional(),
    collectorCopyright: safeDisplayText(80).nullable().optional(),
    setSymbolIconId: safeDisplayText(32).nullable().optional(),
    rulesPlugin: setRulesPluginSchema.optional(),
    faces: z.array(customCardFileFaceSchema).min(1).max(2),
  })
  .refine(
    (card) => matchesLayoutFaceCount(card.layout, card.faces.length),
    "Face count must match layout.",
  );
export type CustomCardFileV1 = z.infer<typeof customCardFileV1Schema>;

export const phrasingChangeSchema = z.strictObject({
  faceIndex: z.number().int().min(0).max(1),
  before: z.string().max(4096),
  after: z.string().max(4096),
  reason: z.string().min(1).max(256),
});
export type PhrasingChange = z.infer<typeof phrasingChangeSchema>;

export const compileDiagnosticSchema = z.strictObject({
  severity: z.enum(["error", "warning", "info"]),
  stage: z.enum(["metadata", "stage1", "stage2", "validation"]),
  faceIndex: z.number().int().min(0).max(1).nullable(),
  code: z.string().min(1).max(128),
  message: z.string().min(1).max(512),
  clauseText: z.string().max(1024).nullable().optional(),
});
export type CompileDiagnostic = z.infer<typeof compileDiagnosticSchema>;

export const astReadingItemSchema = z.strictObject({
  faceIndex: z.number().int().min(0).max(1),
  kind: z.enum([
    "keyword",
    "triggered",
    "activated",
    "static",
    "replacement",
    "spell_effect",
    "loyalty",
    "saga_chapter",
    "class_level",
  ]),
  label: z.string().min(1).max(128),
  summary: z.string().min(1).max(512),
});
export type AstReadingItem = z.infer<typeof astReadingItemSchema>;

export const customCardCompileResultSchema = z.strictObject({
  rulesSha256: z.string().regex(/^[0-9a-f]{64}$/),
  compilerRevision: z.string().min(1).max(64),
  stage1Parsed: z.boolean(),
  stage2Playable: z.boolean(),
  diagnostics: z.array(compileDiagnosticSchema).max(128),
  astReading: z.array(astReadingItemSchema).max(128),
  colorIdentity: z.array(customCardColorSchema).max(5),
  manaValue: z.number().int().nonnegative(),
});
export type CustomCardCompileResult = z.infer<
  typeof customCardCompileResultSchema
>;

export const standardizeResultSchema = z.strictObject({
  faces: z.array(customCardFaceRulesSchema).min(1).max(2),
  changes: z.array(phrasingChangeSchema).max(64),
  changed: z.boolean(),
  status: z.enum(["standardized", "unchanged", "failed"]).optional(),
  playable: z.boolean().optional(),
  attempts: z.number().int().min(0).max(5).optional(),
  failureReason: z.string().max(512).nullable().optional(),
  usedAi: z.boolean().optional(),
  compileReport: customCardCompileResultSchema.optional(),
  suggestedSetPlugin: setRulesPluginSchema.nullable().optional(),
  pluginSummary: safeDisplayText(320).nullable().optional(),
});
export type StandardizeResult = z.infer<typeof standardizeResultSchema>;

export const customCardSaveArtItemSchema = z
  .strictObject({
    faceIndex: z.number().int().min(0).max(1),
    mimeType: z.enum(["image/webp", "image/png"]).optional(),
    artBase64: z
      .string()
      .max(175_000)
      .regex(/^[A-Za-z0-9+/=]+$/)
      .optional(),
    copyFromRevisionId: identifierSchema.optional(),
    cropX: finiteRange(-1, 1).default(0),
    cropY: finiteRange(-1, 1).default(0),
    zoom: finiteRange(0.5, 4).default(1),
    artist: safeDisplayText(80).nullable().optional(),
  })
  .refine(
    (item) =>
      (item.artBase64 !== undefined && item.mimeType !== undefined) ||
      item.copyFromRevisionId !== undefined,
    "Art upload requires artBase64+mimeType or copyFromRevisionId.",
  );
export type CustomCardSaveArtItem = z.infer<typeof customCardSaveArtItemSchema>;

const primaryPrintingSchema = z.strictObject({
  frameStyle: customCardFrameStyleSchema,
  finish: safeDisplayText(48),
});

export const saveCustomCardRequestSchema = z
  .strictObject({
    requestId: identifierSchema,
    expectedRevisionId: identifierSchema.nullable().optional(),
    layout: customCardLayoutSchema,
    rarity: customCardRaritySchema,
    faces: z.array(customCardFaceRulesSchema).min(1).max(2),
    primaryPrinting: primaryPrintingSchema.optional(),
    visualFrameAccents: z.array(customCardFrameAccentSchema).max(2).default([]),
    flavorTexts: z.array(safeDisplayText(512).nullable()).max(2).default([]),
    collectorNote: safeDisplayText(120).nullable().default(null),
    art: z.array(customCardSaveArtItemSchema).max(2).default([]),
    setPlugin: setRulesPluginSchema.optional(),
    confirmRemoveFromDecks: z.boolean().optional(),
  })
  .refine(
    (card) => matchesLayoutFaceCount(card.layout, card.faces.length),
    "Face count must match layout.",
  );
export type SaveCustomCardRequest = z.infer<typeof saveCustomCardRequestSchema>;

export const customCardArtMetaSchema = z.strictObject({
  faceIndex: z.number().int().min(0).max(1),
  mimeType: z.enum(["image/webp", "image/png"]),
  artSha256: z.string().regex(/^[0-9a-f]{64}$/),
  hasArt: z.boolean(),
  cropX: finiteRange(-1, 1),
  cropY: finiteRange(-1, 1),
  zoom: finiteRange(0.5, 4),
  artist: z.string().max(80).nullable(),
});
export type CustomCardArtMeta = z.infer<typeof customCardArtMetaSchema>;

export const customCardBakedFaceMetaSchema = z.strictObject({
  faceIndex: z.number().int().min(0).max(1),
  mimeType: z.enum(["image/webp", "image/png"]),
  imageSha256: z.string().regex(/^[0-9a-f]{64}$/),
  visualSignature: z.string().min(1).max(64),
});
export type CustomCardBakedFaceMeta = z.infer<
  typeof customCardBakedFaceMetaSchema
>;

export const customCardRevisionViewSchema = z.strictObject({
  revisionId: identifierSchema,
  customCardId: identifierSchema,
  revisionNumber: positiveAmountSchema,
  rulesSha256: z.string().regex(/^[0-9a-f]{64}$/),
  name: z.string().min(1).max(120),
  layout: customCardLayoutSchema,
  rarity: customCardRaritySchema,
  faces: z.array(customCardFaceRulesSchema).min(1).max(2),
  primaryPrinting: primaryPrintingSchema.nullish(),
  visualFrameAccents: z.array(customCardFrameAccentSchema).max(2),
  flavorTexts: z.array(z.string().max(512).nullable()).max(2),
  collectorNote: z.string().max(120).nullable(),
  stage1Parsed: z.boolean(),
  stage2Playable: z.boolean(),
  compilerRevision: z.string().min(1).max(64),
  art: z.array(customCardArtMetaSchema).max(2),
  bakedFaces: z.array(customCardBakedFaceMetaSchema).max(2).optional(),
  createdAt: instantSchema,
});
export type CustomCardRevisionView = z.infer<
  typeof customCardRevisionViewSchema
>;

export const customCardSummarySchema = z.strictObject({
  id: identifierSchema,
  archivedAt: instantSchema.nullable(),
  createdAt: instantSchema,
  updatedAt: instantSchema,
  currentRevision: customCardRevisionViewSchema,
});
export type CustomCardSummary = z.infer<typeof customCardSummarySchema>;

export const customCardPageSchema = z.strictObject({
  accountId: identifierSchema,
  activeCount: z.number().int().nonnegative(),
  activeLimit: z.number().int().positive(),
  items: z.array(customCardSummarySchema).max(100),
  nextCursor: identifierSchema.nullable(),
});
export type CustomCardPage = z.infer<typeof customCardPageSchema>;

export const customCardMutationAckSchema = z.strictObject({
  resourceId: identifierSchema,
  revisionId: identifierSchema.optional(),
  revisionNumber: positiveAmountSchema.optional(),
  archived: z.boolean().optional(),
  disposition: z.enum(["deleted", "archived"]).optional(),
});
export type CustomCardMutationAck = z.infer<typeof customCardMutationAckSchema>;

export const customCardDeckUsageItemSchema = z.strictObject({
  deckId: identifierSchema,
  name: z.string().min(1).max(200),
  formatName: z.string().min(1).max(120).optional(),
});
export type CustomCardDeckUsageItem = z.infer<
  typeof customCardDeckUsageItemSchema
>;

export const customCardDeckUsageResponseSchema = z.strictObject({
  cardId: identifierSchema,
  items: z.array(customCardDeckUsageItemSchema).max(500),
});
export type CustomCardDeckUsageResponse = z.infer<
  typeof customCardDeckUsageResponseSchema
>;

export const savedCustomCardResponseSchema = z.strictObject({
  customCardId: identifierSchema,
  revisionId: identifierSchema,
  revisionNumber: positiveAmountSchema,
  compile: customCardCompileResultSchema,
  removedFromDecks: z.array(customCardDeckUsageItemSchema).max(500).optional(),
});
export type SavedCustomCardResponse = z.infer<
  typeof savedCustomCardResponseSchema
>;

export const customCardArchiveRequestSchema = z.strictObject({
  requestId: identifierSchema,
  archived: z.boolean(),
});
export type CustomCardArchiveRequest = z.infer<
  typeof customCardArchiveRequestSchema
>;

export const customCardDeleteRequestSchema = z.strictObject({
  requestId: identifierSchema,
});
export type CustomCardDeleteRequest = z.infer<
  typeof customCardDeleteRequestSchema
>;

/** Vision OCR fallback request for external raster images (PNG/WebP/JPEG <= 512 KiB decoded). */
export const visionImportRequestSchema = z.strictObject({
  sourceKind: z.enum(["external_png", "external_image"]),
  imageDataUrl: z
    .string()
    .max(700_000)
    .regex(/^data:image\/(png|webp|jpeg);base64,[A-Za-z0-9+/=]+$/),
});
export type VisionImportRequest = z.infer<typeof visionImportRequestSchema>;

export const visionArtCropBoxSchema = z.strictObject({
  x: finiteRange(0, 1),
  y: finiteRange(0, 1),
  width: finiteRange(0.01, 1),
  height: finiteRange(0.01, 1),
});
export type VisionArtCropBox = z.infer<typeof visionArtCropBoxSchema>;

export const visionImportedCardSchema = z.strictObject({
  layout: customCardLayoutSchema,
  rarity: customCardRaritySchema,
  faces: z.array(customCardFaceRulesSchema).min(1).max(2),
  flavorTexts: z.array(z.string().max(512).nullable()).max(2),
  collectorNote: z.string().max(120).nullable(),
  artist: z.string().max(80).nullable(),
  artCropBox: visionArtCropBoxSchema.nullable(),
  standardized: standardizeResultSchema,
  compiled: customCardCompileResultSchema,
});
export type VisionImportedCard = z.infer<typeof visionImportedCardSchema>;

export const visionImportResultSchema = z.strictObject({
  cards: z.array(visionImportedCardSchema).min(1).max(1),
  warnings: z.array(z.string().max(512)).max(16),
});
export type VisionImportResult = z.infer<typeof visionImportResultSchema>;

export const customDeckEntrySchema = z.strictObject({
  customCardRevisionId: identifierSchema,
  section: z.string().regex(/^[a-z][a-z0-9_]{0,31}$/),
  quantity: positiveAmountSchema,
});
export type CustomDeckEntry = z.infer<typeof customDeckEntrySchema>;

export const customDeckEntriesSchema = z
  .array(customDeckEntrySchema)
  .max(1000)
  .refine((entries) => {
    const identities = new Set(
      entries.map(
        (entry) => `${entry.customCardRevisionId}/${entry.section}`,
      ),
    );
    return identities.size === entries.length;
  }, "Duplicate custom deck entries.");

export const quickTestCommandSchema = z.strictObject({
  requestId: identifierSchema,
  customCardRevisionId: identifierSchema,
  aiPlaysCustomCard: z.boolean().default(false),
});
export type QuickTestCommand = z.infer<typeof quickTestCommandSchema>;

export const quickTestAckSchema = z.strictObject({
  roomId: identifierSchema,
  deckId: identifierSchema,
  deckRevisionId: identifierSchema,
  aiSlotId: identifierSchema.nullable(),
});
export type QuickTestAck = z.infer<typeof quickTestAckSchema>;

export const customCardPlaytestRequestSchema = z.strictObject({
  requestId: identifierSchema,
  customCardRevisionId: identifierSchema,
  setPlugin: setRulesPluginSchema.optional(),
});
export type CustomCardPlaytestRequest = z.infer<
  typeof customCardPlaytestRequestSchema
>;

export const customCardPlaytestResponseSchema = z.strictObject({
  matchId: identifierSchema,
  gameId: identifierSchema,
  contextId: identifierSchema,
  roomId: identifierSchema,
});
export type CustomCardPlaytestResponse = z.infer<
  typeof customCardPlaytestResponseSchema
>;

export const customCardArtRelativePathSchema = z
  .string()
  .max(256)
  .regex(
    /^\/v1\/(custom-cards\/revisions\/[0-9a-f-]{36}\/art\/[01]|rooms\/[0-9a-f-]{36}\/lent-decks\/[0-9a-f-]{36}\/face-art\/[0-9a-f-]{36}|games\/[0-9a-f-]{36}\/custom-cards\/[0-9a-f-]{36}\/art\/[01]\?contextId=[0-9a-f-]{36})$/,
  );

/**
 * Discriminated deck face card supporting official Scryfall art and custom revision art,
 * with transitional acceptance of legacy untagged `{ definitionId, artUrl }` responses
 * during the Phase 2 -> Phase 3 zero-downtime rollout window.
 */
export const deckFaceCardSchema = z.union([
  z.strictObject({
    kind: z.literal("official"),
    definitionId: identifierSchema,
    printingId: identifierSchema.nullable().optional(),
    artUrl: z.string().max(2048).startsWith("https://").nullable(),
  }),
  z.strictObject({
    kind: z.literal("custom"),
    customCardRevisionId: identifierSchema,
    artPath: customCardArtRelativePathSchema.nullable(),
    artSha256: z
      .string()
      .regex(/^[0-9a-f]{64}$/)
      .nullable()
      .optional(),
  }),
  z
    .strictObject({
      definitionId: identifierSchema,
      artUrl: z.string().max(2048).startsWith("https://").nullable(),
    })
    .transform((legacy) => ({
      kind: "official" as const,
      definitionId: legacy.definitionId,
      printingId: null as string | null,
      artUrl: legacy.artUrl,
    })),
]);
export type DeckFaceCard = z.output<typeof deckFaceCardSchema>;
export type DeckFaceCardInput = z.input<typeof deckFaceCardSchema>;
export const customCardAmountSchema = amountSchema;

import type {
  CustomCardFrameAccent,
  CustomCardFrameEffect,
  CustomCardLayout,
  CustomCardRarity,
  CustomCardSecurityStamp,
  SetRulesPlugin,
} from "@spellwake/application-contracts";
import { DRAGONFIRE_PATH } from "@spellwake/card-renderer";
import type {
  CardFaceFrameInput,
  CardFrameBorder,
  CardFrameEffect,
  CardFrameStyle,
  CardShowcaseFamily,
  CardSecurityStamp,
  CardWatermarkId,
} from "@spellwake/card-renderer";
import { FOIL_FINISH_SPECS, ORIGINAL_FRAME_FOIL } from "../cosmetics/card-foils";
import type { StudioDraftFace } from "./studio-draft";
import { normalizeTypeLine } from "./type-line";

declare const __SPELLWAKE_PATHS__:
  | readonly [string, string, string, string]
  | null
  | undefined;

export type BuiltinSetIconId =
  | "spellwake"
  | "crown"
  | "flame"
  | "compass"
  | "sparkles"
  | "shield"
  | "swords"
  | "gem"
  | "moon"
  | "sun"
  | "star";

const SPELLWAKE_LOGO_VIEWBOX_CENTER_X = 30;
const SPELLWAKE_LOGO_VIEWBOX_CENTER_Y = 35;
const SPELLWAKE_LOGO_TO_24_SCALE = 24 / 70;

function formatSvgCoord(value: number): string {
  return String(Number(value.toFixed(2)));
}

function scaleSpellwakeLogoPathTo24(rawPath: string): string | null {
  const trimmed = rawPath.trim();
  if (!trimmed || !/^[MCLZz0-9.,\s-]+$/.test(trimmed)) return null;
  let replacedAny = false;
  const scaled = trimmed.replace(
    /(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?)/g,
    (_match, rawX: string, rawY: string) => {
      replacedAny = true;
      const x =
        (Number.parseFloat(rawX) - SPELLWAKE_LOGO_VIEWBOX_CENTER_X) *
          SPELLWAKE_LOGO_TO_24_SCALE +
        12;
      const y =
        (Number.parseFloat(rawY) - SPELLWAKE_LOGO_VIEWBOX_CENTER_Y) *
          SPELLWAKE_LOGO_TO_24_SCALE +
        12;
      return `${formatSvgCoord(x)},${formatSvgCoord(y)}`;
    },
  );
  return replacedAny ? scaled : null;
}

/**
 * Converts the packaged 60x70 Spellwake logo ribbon paths (`__SPELLWAKE_PATHS__`)
 * into a centered 24x24 SVG path for set symbols without embedding private
 * artwork vectors in public source files.
 */
export function buildSpellwakeSetSymbolPath(
  paths: readonly [string, string, string, string] | null | undefined =
    typeof __SPELLWAKE_PATHS__ !== "undefined" ? __SPELLWAKE_PATHS__ : null,
): string | null {
  if (!paths) return null;
  const upper = scaleSpellwakeLogoPathTo24(paths[0]);
  const lower = scaleSpellwakeLogoPathTo24(paths[2]);
  if (!upper || !lower) return null;
  return `${upper} ${lower}`;
}

const SPELLWAKE_SET_SYMBOL_PATH = buildSpellwakeSetSymbolPath();

export interface BuiltinSetIconOption {
  id: BuiltinSetIconId;
  label: string;
  svgPath: string;
}

export const BUILTIN_SET_ICONS: readonly BuiltinSetIconOption[] = [
  {
    id: "spellwake",
    label: "Spellwake",
    svgPath: SPELLWAKE_SET_SYMBOL_PATH ?? "",
  },
  {
    id: "sparkles",
    label: "Arcane Crest",
    svgPath:
      "M12 1.8L20.8 6.9V17.1L12 22.2L3.2 17.1V6.9L12 1.8ZM12 6.2L7.2 14.8H16.8L12 6.2Z",
  },
  {
    id: "gem",
    label: "Hedron",
    svgPath:
      "M12 1.5L20 12L12 22.5L4 12L12 1.5ZM12 5.4L8.2 12L12 18.6L15.8 12L12 5.4ZM12 8.8L13.6 12L12 15.2L10.4 12L12 8.8Z",
  },
  {
    id: "moon",
    label: "Eclipse",
    svgPath:
      "M14.2 2.2A9.8 9.8 0 1 0 21.8 14.6A7.6 7.6 0 1 1 14.2 2.2ZM16.8 6.2A2.6 2.6 0 1 0 16.8 11.4A2.6 2.6 0 1 0 16.8 6.2Z",
  },
  {
    id: "flame",
    label: "Dragonfire",
    svgPath: DRAGONFIRE_PATH,
  },
  {
    id: "crown",
    label: "Sovereign Crown",
    svgPath:
      "M2.5 19.5L4.5 7.5L9.2 12L12 4.5L14.8 12L19.5 7.5L21.5 19.5H2.5ZM6.4 16.8H17.6L16.9 13.1L14.2 15.1L12 10.1L9.8 15.1L7.1 13.1L6.4 16.8Z",
  },
  {
    id: "shield",
    label: "Guild Signet",
    svgPath:
      "M12 1.8L20.5 5.2V11.6C20.5 16.8 16.8 20.6 12 22.4C7.2 20.6 3.5 16.8 3.5 11.6V5.2L12 1.8ZM12 6.6L8.2 11.6L12 16.8L15.8 11.6L12 6.6Z",
  },
  {
    id: "swords",
    label: "Twin Blades",
    svgPath:
      "M4 3L9.8 3.6L12 9.4L14.2 3.6L20 3L14.8 12.6L18.2 16L16.4 17.8L14 15.4L12 19.8L10 15.4L7.6 17.8L5.8 16L9.2 12.6L4 3ZM12 12.2L10.6 14.6L12 16.6L13.4 14.6L12 12.2Z",
  },
  {
    id: "compass",
    label: "Grimoire",
    svgPath:
      "M2 5.2C5.2 4.4 8.8 5 11.2 7.2V19.6C8.6 17.6 5.2 17.2 2 18V5.2ZM22 5.2C18.8 4.4 15.2 5 12.8 7.2V19.6C15.4 17.6 18.8 17.2 22 18V5.2Z",
  },
  {
    id: "sun",
    label: "Hourglass",
    svgPath:
      "M5 2.5H19V5.2L14.2 11.8L19 18.8V21.5H5V18.8L9.8 11.8L5 5.2V2.5ZM8.2 5.2L12 10.4L15.8 5.2H8.2ZM12 13.6L8.2 18.8H15.8L12 13.6Z",
  },
  {
    id: "star",
    label: "Arcane Eye",
    svgPath:
      "M1.5 12C4.2 7.2 7.8 4.8 12 4.8C16.2 4.8 19.8 7.2 22.5 12C19.8 16.8 16.2 19.2 12 19.2C7.8 19.2 4.2 16.8 1.5 12ZM12 7.6A4.4 4.4 0 1 0 12 16.4A4.4 4.4 0 1 0 12 7.6ZM12 9.2L13.4 12L12 14.8L10.6 12L12 9.2Z",
  },
];

const PICKER_BUILTIN_SET_ICON_IDS: readonly BuiltinSetIconId[] =
  SPELLWAKE_SET_SYMBOL_PATH
    ? [
        "spellwake",
        "moon",
        "flame",
        "crown",
        "shield",
        "swords",
        "compass",
        "sun",
        "star",
      ]
    : [
        "gem",
        "moon",
        "flame",
        "crown",
        "shield",
        "swords",
        "compass",
        "sun",
        "star",
      ];

/** The 9 built-in example symbols shown beside the upload slot in the 5x2 set symbol picker. */
export const PICKER_BUILTIN_SET_ICONS: readonly BuiltinSetIconOption[] =
  PICKER_BUILTIN_SET_ICON_IDS.map(
    (id) => BUILTIN_SET_ICONS.find((entry) => entry.id === id)!,
  );

/** Default built-in example symbol selected when creating a new custom set. */
export const DEFAULT_PICKER_BUILTIN_ICON_ID: BuiltinSetIconId =
  PICKER_BUILTIN_SET_ICONS[0]!.id;

export const CUSTOM_FOIL_FINISHES = Object.values(FOIL_FINISH_SPECS).flatMap(({ id, label }) =>
  id === "traditional"
    ? [{ value: label, label }, { value: ORIGINAL_FRAME_FOIL, label: "Original Frame Foil · Shooting Star" }]
    : [{ value: label, label }],
);

export function supportsOriginalFoil(layout: CustomCardLayout): boolean {
  return layout === "normal" || layout === "token" || layout === "transform" || layout === "modal_dfc";
}

/** A shooting star needs the portrait retro plate. Keep other printings independent. */
export function updatePrintingStyle(
  printing: CustomCardPrinting,
  patch: Partial<CustomCardPrinting>,
  layout: CustomCardLayout,
): CustomCardPrinting {
  const next = { ...printing, ...patch };
  if (next.finish !== ORIGINAL_FRAME_FOIL) return next;
  if (!supportsOriginalFoil(layout) || (patch.frameStyle && patch.frameStyle !== "retro")) {
    return { ...next, finish: FOIL_FINISH_SPECS.traditional.label };
  }
  return { ...next, frameStyle: "retro" };
}

export interface CustomSet {
  id: string;
  name: string;
  code: string;
  iconKind: "builtin" | "upload";
  builtinIconId: BuiltinSetIconId;
  uploadedIconDataUrl: string | null;
  /** Optional Set-level Rules Engine Plugin (custom creature types + keyword macros). */
  rulesPlugin?: SetRulesPlugin;
}

export function hasActiveSetRulesPlugin(
  plugin: SetRulesPlugin | null | undefined,
): plugin is SetRulesPlugin {
  return Boolean(
    plugin &&
      (plugin.creatureTypes.length > 0 ||
        (plugin.customSubtypes?.length ?? 0) > 0 ||
        (plugin.customTokens?.length ?? 0) > 0 ||
        plugin.keywordMacros.length > 0 ||
        (plugin.engineHooks?.length ?? 0) > 0),
  );
}

export const CUSTOM_SHOWCASE_FAMILIES = [
  { value: "", label: "Enchanting Tales" },
  { value: "memory", label: "Memory Corridor" },
  { value: "fable", label: "Fable" },
  { value: "ring", label: "Ring" },
  { value: "dragon", label: "Dragon Hoard" },
  { value: "stronghold", label: "Stronghold" },
  { value: "elemental", label: "Elemental" },
  { value: "panel", label: "Comic panel" },
  { value: "archive", label: "Mystical Archive" },
  { value: "invocation", label: "Invocation" },
] satisfies { value: CardShowcaseFamily | ""; label: string }[];

export const CUSTOM_FRAME_STYLES: readonly {
  value: CardFrameStyle;
  label: string;
}[] = [
  { value: "modern", label: "Modern (M15)" },
  { value: "modern_2003", label: "2003 Modern" },
  { value: "future_sight", label: "Future Sight" },
  { value: "textless", label: "Textless Promo" },
  { value: "borderless", label: "Borderless" },
  { value: "extended", label: "Extended Art" },
  { value: "retro", label: "Retro (Old Border)" },
  { value: "showcase", label: "Showcase" },
  { value: "full_art", label: "Full Art" },
];

export const CUSTOM_BORDER_COLORS: readonly {
  value: CardFrameBorder;
  label: string;
}[] = [
  { value: "black", label: "Black" },
  { value: "white", label: "White" },
  { value: "silver", label: "Silver" },
  { value: "gold", label: "Gold" },
];

export const CUSTOM_WATERMARKS: readonly {
  value: "" | CardWatermarkId;
  label: string;
}[] = [
  { value: "", label: "None" },
  { value: "planeswalker", label: "Planeswalker" },
  { value: "phyrexian", label: "Phyrexian" },
  { value: "izzet", label: "Izzet" },
  { value: "azorius", label: "Azorius" },
  { value: "dimir", label: "Dimir" },
  { value: "rakdos", label: "Rakdos" },
  { value: "gruul", label: "Gruul" },
  { value: "selesnya", label: "Selesnya" },
  { value: "orzhov", label: "Orzhov" },
  { value: "golgari", label: "Golgari" },
  { value: "boros", label: "Boros" },
  { value: "simic", label: "Simic" },
  { value: "firenation", label: "Fire Nation" },
  { value: "kolaghan", label: "Kolaghan" },
  { value: "mirran", label: "Mirran" },
  { value: "colorpie", label: "Color Pie" },
  { value: "dungeons", label: "Dungeons" },
  { value: "dragon", label: "Dragon" },
  { value: "bolt", label: "Lightning Bolt" },
  { value: "flame", label: "Flame" },
  { value: "snowflake", label: "Snowflake" },
  { value: "crest", label: "Guild Crest" },
  { value: "sphere", label: "Arcane Sphere" },
  { value: "palm", label: "Sun Palm" },
];

export const CUSTOM_FRAME_EFFECTS: readonly {
  value: CustomCardFrameEffect;
  label: string;
}[] = [
  { value: "snow", label: "Snow" },
  { value: "miracle", label: "Miracle" },
  { value: "devoid", label: "Devoid" },
  { value: "companion", label: "Companion" },
  { value: "lesson", label: "Lesson" },
  { value: "tombstone", label: "Tombstone" },
  { value: "universesbeyond", label: "Universes Beyond" },
  { value: "nyxtouched", label: "Nyx" },
];

export const CUSTOM_SECURITY_STAMPS: readonly {
  value: CustomCardSecurityStamp;
  label: string;
}[] = [
  { value: "auto", label: "Auto" },
  { value: "oval", label: "Oval Holo" },
  { value: "triangle", label: "Triangle (UB)" },
  { value: "acorn", label: "Acorn" },
  { value: "heart", label: "Heart" },
  { value: "none", label: "None" },
];

export function isSingleSidedTwoFaceLayout(layout: CustomCardLayout): boolean {
  return (
    layout === "adventure" ||
    layout === "omen" ||
    layout === "split" ||
    layout === "room" ||
    layout === "aftermath" ||
    layout === "flip"
  );
}

export function isFlippableTwoFaceLayout(layout: CustomCardLayout): boolean {
  return layout === "transform" || layout === "modal_dfc";
}

export interface CustomCardPrinting {
  id: string;
  label: string;
  setId: string | null;
  collectorNumber: string;
  collectorTotal?: string;
  collectorLanguage?: string;
  collectorCopyright?: string;
  finish: string;
  frameAccent: CustomCardFrameAccent;
  /** Optional per-face frame accent overrides for two-face layouts (Front/Back or Left/Right). */
  frameAccents?: [CustomCardFrameAccent, CustomCardFrameAccent];
  frameStyle?: CardFrameStyle;
  showcaseFamily?: CardShowcaseFamily | null;
  borderColor?: CardFrameBorder;
  frameEffects?: CardFrameEffect[];
  securityStamp?: CardSecurityStamp;
  watermark?: CardWatermarkId | null;
  flavorTexts: [string, string];
  artist: string;
  artDataUrls: [string | null, string | null];
}

export const DEFAULT_CUSTOM_SET: CustomSet = {
  id: "default-custom-set",
  name: "Custom Set",
  code: "CST",
  iconKind: "builtin",
  builtinIconId: SPELLWAKE_SET_SYMBOL_PATH ? "spellwake" : "sparkles",
  uploadedIconDataUrl: null,
};

/**
 * Computes the collector set total for a custom set from the number of active cards
 * currently assigned to that set (including the active card being edited if new or moved).
 */
export function countCardsInCustomSet(
  setId: string | null | undefined,
  cards: readonly { id: string; archivedAt?: string | null }[],
  printingsMap: Readonly<Record<string, readonly CustomCardPrinting[]>>,
  currentCardId?: string | null,
): number {
  const targetSetId = setId || DEFAULT_CUSTOM_SET.id;
  const memberIds = new Set<string>();
  for (const card of cards) {
    if (card.archivedAt) continue;
    const cardPrintings = printingsMap[card.id];
    const assignedSetId = cardPrintings?.[0]?.setId ?? DEFAULT_CUSTOM_SET.id;
    if (assignedSetId === targetSetId) {
      memberIds.add(card.id);
    }
  }
  if (currentCardId) {
    memberIds.add(currentCardId);
  } else {
    memberIds.add("__unsaved_draft__");
  }
  return Math.max(1, memberIds.size);
}

export function createDefaultPrinting(
  overrides: Partial<CustomCardPrinting> = {},
): CustomCardPrinting {
  const defaultAccent = overrides.frameAccent ?? "auto";
  return {
    id: overrides.id ?? crypto.randomUUID(),
    label: overrides.label ?? "Original",
    setId: overrides.setId !== undefined ? overrides.setId : DEFAULT_CUSTOM_SET.id,
    collectorNumber: overrides.collectorNumber ?? "001",
    ...(overrides.collectorTotal !== undefined
      ? { collectorTotal: overrides.collectorTotal }
      : {}),
    ...(overrides.collectorLanguage !== undefined
      ? { collectorLanguage: overrides.collectorLanguage }
      : {}),
    ...(overrides.collectorCopyright !== undefined
      ? { collectorCopyright: overrides.collectorCopyright }
      : {}),
    finish: overrides.finish ?? "Nonfoil",
    frameAccent: defaultAccent,
    frameAccents: overrides.frameAccents ?? [defaultAccent, "auto"],
    frameStyle: overrides.frameStyle ?? "modern",
    borderColor: overrides.borderColor ?? "black",
    ...(overrides.frameEffects !== undefined
      ? { frameEffects: overrides.frameEffects }
      : {}),
    ...(overrides.securityStamp !== undefined
      ? { securityStamp: overrides.securityStamp }
      : {}),
    showcaseFamily: overrides.showcaseFamily ?? null,
    watermark: overrides.watermark ?? null,
    flavorTexts: overrides.flavorTexts ?? ["", ""],
    artist: overrides.artist ?? "",
    artDataUrls: overrides.artDataUrls ?? [null, null],
  };
}

/** Resolve the active frame accent for a specific face index on a printing. */
export function resolvePrintingFaceAccent(
  printing: CustomCardPrinting | null | undefined,
  faceIndex: 0 | 1,
  fallback: CustomCardFrameAccent = "auto",
): CustomCardFrameAccent {
  if (!printing) return fallback;
  const perFace = printing.frameAccents?.[faceIndex];
  if (perFace) return perFace;
  return faceIndex === 0 ? printing.frameAccent : fallback;
}

export interface ImportedPrintingSeed {
  finish?: string;
  layout?: CustomCardLayout;
  frameStyle?: CardFrameStyle;
  showcaseFamily?: CardShowcaseFamily | null;
  borderColor?: CardFrameBorder;
  frameEffects?: (CardFrameEffect | "enchantment")[];
  securityStamp?: CardSecurityStamp;
  watermark?: CardWatermarkId | null;
  setCode?: string | null;
  collectorNumber?: string | null;
  collectorTotal?: string | null;
  collectorLanguage?: string | null;
  collectorCopyright?: string | null;
  setSymbolIconId?: string | null;
  faces: readonly {
    frameAccent?: CustomCardFrameAccent;
    flavorText?: string | null;
    artist?: string | null;
    artUrl?: string | null;
  }[];
}

export function resolveBuiltinSetIconId(
  iconId: string | null | undefined,
): BuiltinSetIconId {
  const fallback: BuiltinSetIconId = SPELLWAKE_SET_SYMBOL_PATH
    ? "spellwake"
    : "sparkles";
  if (!iconId) return fallback;
  const matched = BUILTIN_SET_ICONS.find((entry) => entry.id === iconId);
  return matched ? matched.id : fallback;
}

/**
 * Hydrate a primary printing and (when needed) a matching CustomSet from an
 * imported CustomCardFileV1 / Vision OCR payload. Preserves frameStyle,
 * borderColor, frameEffects, securityStamp, watermark, collector metadata,
 * per-face frameAccents, and setCode + setSymbolIconId without mutating existing user sets.
 */
export function normalizeCustomSetCode(
  raw: string | null | undefined,
): string | null {
  const normalized =
    raw
      ?.trim()
      .toUpperCase()
      .replace(/[^A-Z0-9]/g, "")
      .slice(0, 5) ?? "";
  return normalized.length > 0 ? normalized : null;
}

export function hydrateImportedPrintingAndSet(params: {
  cardId: string;
  imported: ImportedPrintingSeed;
  existingSets: readonly CustomSet[];
}): {
  printing: CustomCardPrinting;
  createdSet: CustomSet | null;
} {
  const normalizedCode = normalizeCustomSetCode(params.imported.setCode);
  let matchedSet = normalizedCode
    ? (params.existingSets.find(
        (entry) => normalizeCustomSetCode(entry.code) === normalizedCode,
      ) ?? null)
    : null;
  let createdSet: CustomSet | null = null;

  if (normalizedCode && !matchedSet) {
    createdSet = {
      id: crypto.randomUUID(),
      name: normalizedCode,
      code: normalizedCode,
      iconKind: "builtin",
      builtinIconId: resolveBuiltinSetIconId(params.imported.setSymbolIconId),
      uploadedIconDataUrl: null,
    };
    matchedSet = createdSet;
  }

  const a0 = params.imported.faces[0]?.frameAccent ?? "auto";
  const a1 = params.imported.faces[1]?.frameAccent ?? "auto";
  // Store the catalogue's enchantment marker as the creator's existing Nyx toggle.
  const frameEffects = new Set(
    params.imported.frameEffects?.map((effect) => effect === "enchantment" ? "nyxtouched" : effect),
  );
  const rawArt0 = params.imported.faces[0]?.artUrl ?? null;
  const rawArt1 = params.imported.faces[1]?.artUrl ?? null;

  const printing = createDefaultPrinting({
    id: `${params.cardId}-default`,
    label: "Original",
    ...(matchedSet ? { setId: matchedSet.id } : {}),
    ...(params.imported.collectorNumber
      ? { collectorNumber: params.imported.collectorNumber }
      : {}),
    ...(params.imported.collectorTotal
      ? { collectorTotal: params.imported.collectorTotal }
      : {}),
    ...(params.imported.collectorLanguage
      ? { collectorLanguage: params.imported.collectorLanguage }
      : {}),
    ...(params.imported.collectorCopyright
      ? { collectorCopyright: params.imported.collectorCopyright }
      : {}),
    ...(params.imported.finish && CUSTOM_FOIL_FINISHES.some((f) => f.value === params.imported.finish)
      ? { finish: params.imported.finish }
      : {}),
    showcaseFamily: params.imported.showcaseFamily ?? null,
    ...(params.imported.frameStyle
      ? { frameStyle: params.imported.frameStyle }
      : {}),
    ...(params.imported.borderColor
      ? { borderColor: params.imported.borderColor }
      : {}),
    ...(frameEffects.size ? { frameEffects: [...frameEffects] } : {}),
    ...(params.imported.securityStamp
      ? { securityStamp: params.imported.securityStamp }
      : {}),
    ...(params.imported.watermark !== undefined
      ? { watermark: params.imported.watermark }
      : {}),
    frameAccent: a0,
    frameAccents: [a0, a1],
    flavorTexts: [
      params.imported.faces[0]?.flavorText ?? "",
      params.imported.faces[1]?.flavorText ?? "",
    ],
    artist: params.imported.faces[0]?.artist ?? "",
    artDataUrls: [
      rawArt0 && !rawArt0.startsWith("blob:") ? rawArt0 : null,
      rawArt1 && !rawArt1.startsWith("blob:") ? rawArt1 : null,
    ],
  });

  return { printing: updatePrintingStyle(printing, {}, params.imported.layout ?? "normal"), createdSet };
}

/**
 * Create a fallback default printing from a persisted card revision, preserving
 * both front and back face frame accents.
 */
export function createDefaultPrintingFromRevision(params: {
  cardId: string;
  primaryPrinting?: { finish: string; frameStyle: CardFrameStyle } | null | undefined;
  visualFrameAccents: readonly CustomCardFrameAccent[];
  flavorTexts: readonly (string | null | undefined)[];
  artist?: string | null;
}): CustomCardPrinting {
  const a0 = params.visualFrameAccents[0] ?? "auto";
  const a1 = params.visualFrameAccents[1] ?? "auto";
  return createDefaultPrinting({
    ...params.primaryPrinting,
    id: `${params.cardId}-default`,
    label: "Original",
    frameAccent: a0,
    frameAccents: [a0, a1],
    flavorTexts: [params.flavorTexts[0] ?? "", params.flavorTexts[1] ?? ""],
    artist: params.artist ?? "",
  });
}

/**
 * Clone a card's printings for duplication, issuing fresh printing IDs and
 * stripping transient blob: URLs while preserving all visual metadata.
 */
export function clonePrintingsForDuplication(
  sourcePrintings: readonly CustomCardPrinting[],
): CustomCardPrinting[] {
  return sourcePrintings.map((printing) => ({
    ...printing,
    id: crypto.randomUUID(),
    ...(printing.frameEffects
      ? { frameEffects: [...printing.frameEffects] }
      : {}),
    frameAccents: printing.frameAccents
      ? [printing.frameAccents[0], printing.frameAccents[1]]
      : [printing.frameAccent, "auto"],
    flavorTexts: [printing.flavorTexts[0], printing.flavorTexts[1]],
    artDataUrls: [
      printing.artDataUrls[0] && !printing.artDataUrls[0].startsWith("blob:")
        ? printing.artDataUrls[0]
        : null,
      printing.artDataUrls[1] && !printing.artDataUrls[1].startsWith("blob:")
        ? printing.artDataUrls[1]
        : null,
    ],
  }));
}

/**
 * Safely read the user's locally stored primary printing and custom set for a card ID.
 * Used by the live 3D Match Table so owned custom cards match Studio printings 1:1.
 */
export function readStoredPrintingAndSet(customCardId: string): {
  printing: CustomCardPrinting | null;
  customSet: CustomSet | null;
} {
  if (typeof window === "undefined" || !window.localStorage) {
    return { printing: null, customSet: null };
  }
  try {
    const rawPrintings = window.localStorage.getItem(
      "spellwake:custom-card-printings:v1",
    );
    if (!rawPrintings) return { printing: null, customSet: null };
    const printingsMap = JSON.parse(rawPrintings) as Record<
      string,
      CustomCardPrinting[]
    >;
    const printing = printingsMap[customCardId]?.[0] ?? null;
    if (!printing) return { printing: null, customSet: null };

    const rawSets = window.localStorage.getItem("spellwake:custom-card-sets:v1");
    const sets = rawSets ? (JSON.parse(rawSets) as CustomSet[]) : [DEFAULT_CUSTOM_SET];
    const customSet =
      sets.find((entry) => entry.id === printing.setId) ??
      (printing.setId === DEFAULT_CUSTOM_SET.id ? DEFAULT_CUSTOM_SET : null);
    return { printing, customSet };
  } catch {
    return { printing: null, customSet: null };
  }
}

export function buildCustomCardFrameInput(params: {
  layout: CustomCardLayout;
  rarity: CustomCardRarity;
  faces: readonly StudioDraftFace[];
  faceIndex: 0 | 1;
  printing?: CustomCardPrinting | null;
  setCode?: string | null;
  customSet?: CustomSet | null;
}): CardFaceFrameInput {
  // Adventure and Split render BOTH faces simultaneously on one card front.
  // Never swap primary/secondary when the user selects the Adventure or Right edit tab.
  const isSingleSidedTwoFace = isSingleSidedTwoFaceLayout(params.layout);
  const effectiveFaceIndex: 0 | 1 = isSingleSidedTwoFace ? 0 : params.faceIndex;
  const secondaryFaceIndex: 0 | 1 = effectiveFaceIndex === 0 ? 1 : 0;

  const primary = params.faces[effectiveFaceIndex] ?? params.faces[0]!;
  const secondary =
    params.faces.length > 1
      ? (params.faces[secondaryFaceIndex] ?? null)
      : null;
  const printing = params.printing;
  const rawPrintingArt = printing?.artDataUrls[effectiveFaceIndex] ?? null;
  const safePrintingArt =
    rawPrintingArt && !rawPrintingArt.startsWith("blob:")
      ? rawPrintingArt
      : null;
  const artUrl = safePrintingArt ?? primary.artUrl ?? null;

  const rawSecondaryArt = printing?.artDataUrls[secondaryFaceIndex] ?? null;
  const safeSecondaryArt =
    rawSecondaryArt && !rawSecondaryArt.startsWith("blob:")
      ? rawSecondaryArt
      : null;
  const secondaryArtUrl = safeSecondaryArt ?? secondary?.artUrl ?? null;

  const flavorText =
    (printing?.flavorTexts[effectiveFaceIndex] || primary.flavorText) || null;
  const secondaryFlavorText =
    (printing?.flavorTexts[secondaryFaceIndex] || secondary?.flavorText) || null;
  const artist = printing?.artist || primary.artist || null;
  const effectiveSetCode = params.customSet?.code ?? params.setCode ?? null;
  const collectorNumber = printing?.collectorNumber?.trim() || null;
  const collectorTotal = printing?.collectorTotal?.trim() || null;
  const collectorLanguage = printing?.collectorLanguage?.trim() || "EN";
  const collectorCopyright = printing?.collectorCopyright?.trim() || null;
  const collectorParts = [
    effectiveSetCode ? effectiveSetCode.toUpperCase() : null,
    collectorNumber ? `#${collectorNumber}` : null,
  ].filter(Boolean);
  const builtinIcon =
    params.customSet && params.customSet.iconKind === "builtin"
      ? (BUILTIN_SET_ICONS.find(
          (i) => i.id === params.customSet?.builtinIconId,
        ) ?? null)
      : null;
  const setSymbolPath = builtinIcon?.svgPath || null;
  const setSymbolUrl =
    params.customSet && params.customSet.iconKind === "upload"
      ? params.customSet.uploadedIconDataUrl
      : null;

  return {
    kind: "card_face",
    layout: params.layout,
    rarity: params.rarity,
    frameAccent: resolvePrintingFaceAccent(
      printing,
      effectiveFaceIndex,
      primary.frameAccent,
    ),
    ...(secondary && isSingleSidedTwoFace
      ? { secondaryFrameAccent: resolvePrintingFaceAccent(printing, secondaryFaceIndex, secondary.frameAccent) }
      : {}),
    frameStyle: printing?.frameStyle ?? "modern",
    borderColor: printing?.borderColor ?? "black",
    ...(printing?.frameEffects && printing.frameEffects.length > 0
      ? { frameEffects: printing.frameEffects }
      : {}),
    ...(printing?.securityStamp
      ? { securityStamp: printing.securityStamp }
      : {}),
    showcaseFamily: printing?.showcaseFamily ?? null,
    watermark: printing?.watermark ?? null,
    faceIndex: effectiveFaceIndex,
    collectorNote: collectorParts.length > 0 ? collectorParts.join(" · ") : null,
    collector:
      effectiveSetCode || collectorNumber || collectorTotal || collectorCopyright
        ? {
            setCode: effectiveSetCode ? effectiveSetCode.toUpperCase() : null,
            number: collectorNumber,
            ...(collectorTotal ? { total: collectorTotal } : {}),
            language: collectorLanguage,
            copyright: collectorCopyright || "Spellwake",
            copyrightIconUrl: "/logo.svg",
          }
        : {
            setCode: null,
            number: null,
            language: collectorLanguage,
            copyright: "Spellwake",
            copyrightIconUrl: "/logo.svg",
          },
    setSymbolPath,
    setSymbolUrl,
    face: {
      name: primary.name || "Untitled Card",
      ...(primary.flavorName ? { flavorName: primary.flavorName } : {}),
      manaCost: primary.manaCost,
      typeLine: normalizeTypeLine(primary.typeLine) || "Card",
      oracleText: primary.oracleText,
      flavorText,
      power: primary.power,
      toughness: primary.toughness,
      loyalty: primary.loyalty,
      defense: primary.defense,
      ...(primary.prototypeManaCost
        ? { prototypeManaCost: primary.prototypeManaCost }
        : {}),
      ...(primary.prototypePower
        ? { prototypePower: primary.prototypePower }
        : {}),
      ...(primary.prototypeToughness
        ? { prototypeToughness: primary.prototypeToughness }
        : {}),
      ...(primary.backPowerToughness
        ? { backPowerToughness: primary.backPowerToughness }
        : {}),
      ...(primary.reverseFaceHint
        ? { reverseFaceHint: primary.reverseFaceHint }
        : {}),
      colorIndicator: primary.colorIndicator,
      artist,
      artUrl,
      cropX: primary.cropX,
      cropY: primary.cropY,
      zoom: primary.zoom,
    },
    ...(secondary
      ? {
          secondaryFace: {
            name: secondary.name || "Back Face",
            ...(secondary.flavorName ? { flavorName: secondary.flavorName } : {}),
            manaCost: secondary.manaCost,
            typeLine: normalizeTypeLine(secondary.typeLine) || "Card",
            oracleText: secondary.oracleText,
            flavorText: secondaryFlavorText,
            power: secondary.power,
            toughness: secondary.toughness,
            loyalty: secondary.loyalty,
            defense: secondary.defense,
            ...(secondary.prototypeManaCost
              ? { prototypeManaCost: secondary.prototypeManaCost }
              : {}),
            ...(secondary.prototypePower
              ? { prototypePower: secondary.prototypePower }
              : {}),
            ...(secondary.prototypeToughness
              ? { prototypeToughness: secondary.prototypeToughness }
              : {}),
            ...(secondary.backPowerToughness
              ? { backPowerToughness: secondary.backPowerToughness }
              : {}),
            ...(secondary.reverseFaceHint
              ? { reverseFaceHint: secondary.reverseFaceHint }
              : {}),
            colorIndicator: secondary.colorIndicator,
            artist: secondary.artist || artist || null,
            artUrl: secondaryArtUrl,
            cropX: secondary.cropX,
            cropY: secondary.cropY,
            zoom: secondary.zoom,
          },
        }
      : {}),
  };
}

/**
 * Compute the next available collector number for a custom set by finding the
 * smallest positive integer (`>= 1`) not currently occupied by any printing in
 * that set (filling gaps like `[1, 2, 5, 6] -> "003"`, or appending `"006"`
 * after `[1..5]`). Handles letter prefixes/suffixes (e.g. `"002a"`, `"P04"`)
 * by extracting the leading numeric value and zero-padding to at least 3 digits.
 */
export function nextAvailableCollectorNumber(options: {
  setId: string | null | undefined;
  printingsMap: Readonly<Record<string, readonly CustomCardPrinting[]>>;
  currentCardId: string | null;
  currentPrintings: readonly CustomCardPrinting[];
  excludePrintingId?: string | null;
  defaultSetId?: string | null;
}): string {
  const {
    setId,
    printingsMap,
    currentCardId,
    currentPrintings,
    excludePrintingId,
    defaultSetId = DEFAULT_CUSTOM_SET.id,
  } = options;
  const targetSetId = setId ?? defaultSetId;
  const used = new Set<number>();
  let padWidth = 3;

  const record = (printing: CustomCardPrinting) => {
    const printingSetId = printing.setId ?? defaultSetId;
    if (printingSetId !== targetSetId) return;
    const raw = printing.collectorNumber.trim();
    if (!raw) return;
    const match = /^[^0-9]*([0-9]+)/.exec(raw);
    if (!match?.[1]) return;
    const num = Number.parseInt(match[1], 10);
    if (!Number.isFinite(num) || num <= 0) return;
    used.add(num);
    if (match[1].startsWith("0") && match[1].length > padWidth) {
      padWidth = match[1].length;
    }
  };

  for (const [cardKey, list] of Object.entries(printingsMap)) {
    if (currentCardId && cardKey === currentCardId) continue;
    for (const printing of list) {
      record(printing);
    }
  }
  for (const printing of currentPrintings) {
    if (excludePrintingId && printing.id === excludePrintingId) continue;
    record(printing);
  }

  let candidate = 1;
  while (used.has(candidate)) {
    candidate += 1;
  }
  return String(candidate).padStart(padWidth, "0");
}

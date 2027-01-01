import type {
  CardBorderColor,
  FoilFinishId,
  NeonInkColor,
  PatternFoilKind,
} from "@spellwake/booster-pack";
import {
  defaultPackThicknessForProductLine,
  productLineToModelKind,
  resolveSealedModelKind,
  type SealedLegalityScope,
  type SealedProductLine,
  type SealedProductModelKind,
} from "./product-spec.ts";
import {
  coinsFromMsrpUsdCents,
  defaultPackEquivalentUnits,
  estimateMsrpUsdCents,
} from "./pricing-curve.ts";
import type {
  CardRarity,
  CollationSheet,
  CollationSlot,
  ContainerComponent,
  ManaColor,
  SealedCardEntry,
  SealedProductDefinition,
  WeightedBoosterVariant,
} from "./opening-engine.ts";

/** Subset of MTGJSON v5 Set.json structure needed to compile every sealed product & booster sheet. */
export type MtgjsonCardInput = {
  uuid: string;
  name: string;
  number?: string;
  rarity?: string;
  colors?: readonly string[];
  borderColor?: string;
  layout?: string;
  type?: string;
  types?: readonly string[];
  finishes?: readonly string[];
  promoTypes?: readonly string[];
  identifiers?: {
    scryfallId?: string;
  };
};

export type MtgjsonDeckCardInput = {
  uuid: string;
  count?: number;
  isFoil?: boolean;
};

export type MtgjsonDeckInput = {
  code?: string;
  name: string;
  type?: string;
  commander?: readonly MtgjsonDeckCardInput[];
  mainBoard?: readonly MtgjsonDeckCardInput[];
  sideBoard?: readonly MtgjsonDeckCardInput[];
};

export type MtgjsonBoosterSheetInput = {
  cards: Readonly<Record<string, number>>;
  totalWeight?: number;
  foil?: boolean;
  fixed?: boolean;
  balanceColors?: boolean;
  allowDuplicates?: boolean;
};

export type MtgjsonBoosterConfigInput = {
  boosters: readonly {
    contents: Readonly<Record<string, number>>;
    weight: number;
  }[];
  boostersTotalWeight?: number;
  sheets: Readonly<Record<string, MtgjsonBoosterSheetInput>>;
  sourceSetCodes?: readonly string[];
};

export type MtgjsonSealedContentsInput = {
  pack?: readonly { code: string; set: string; count?: number }[];
  sealed?: readonly { name: string; set: string; uuid?: string; count?: number }[];
  deck?: readonly { name: string; set: string }[];
  card?: readonly { uuid: string; name: string; foil?: boolean; number?: string; set?: string }[];
  variable?: readonly {
    configs?: readonly (MtgjsonSealedContentsInput & {
      variable_config?: { chance?: number; weight?: number };
    })[];
  }[];
  other?: readonly { name: string }[];
};

export type MtgjsonSealedProductInput = {
  uuid?: string;
  name: string;
  category?: string;
  subtype?: string;
  cardCount?: number;
  releaseDate?: string;
  contents?: MtgjsonSealedContentsInput;
};

export type MtgjsonSetInput = {
  code: string;
  name: string;
  type?: string;
  releaseDate?: string;
  cards?: readonly MtgjsonCardInput[];
  tokens?: readonly MtgjsonCardInput[];
  decks?: readonly MtgjsonDeckInput[];
  booster?: Readonly<Record<string, MtgjsonBoosterConfigInput>>;
  sealedProduct?: readonly MtgjsonSealedProductInput[];
};

/** Compact catalog entry for every single real MTG sealed product across all 884 sets. */
export type SealedCatalogIndexEntry = {
  skuKey: string;
  uuid: string | null;
  setCode: string;
  setName: string;
  setType: string;
  title: string;
  releaseDate: string;
  releaseYear: number;
  productLine: SealedProductLine;
  physicalModelKind: SealedProductModelKind;
  legalityScope: SealedLegalityScope;
  packCount: number | null;
  cardCount: number | null;
  isContainer: boolean;
  msrpUsdCents: number;
  basePriceCoins: number;
  packEquivalentUnits: number;
  category: string;
  subtype: string | null;
};

const VALID_COLORS = new Set<ManaColor>(["W", "U", "B", "R", "G"]);

export function slugifySkuSegment(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replaceAll(/[^a-z0-9]+/g, "_")
    .replaceAll(/^_+|_+$/g, "")
    .slice(0, 72);
}

function normalizeRarity(raw?: string): CardRarity {
  const v = raw?.toLowerCase() ?? "common";
  if (v === "mythic" || v === "rare" || v === "uncommon" || v === "common") {
    return v;
  }
  if (v === "special" || v === "bonus") return "rare";
  return "common";
}

function scryfallFaceUrl(scryfallId?: string): string | null {
  if (!scryfallId || scryfallId.length < 2) return null;
  return `https://cards.scryfall.io/normal/front/${scryfallId[0]}/${scryfallId[1]}/${scryfallId}.jpg`;
}

const NONFOIL_LABELS = new Set([
  "nonfoil",
  "non-foil",
  "non_foil",
  "non foil",
  "normal",
  "regular",
  "matte",
]);

function isExplicitNonfoilSheet(sheetLower: string): boolean {
  return (
    sheetLower.includes("nonfoil") ||
    sheetLower.includes("non_foil") ||
    sheetLower.includes("non-foil") ||
    sheetLower.includes("non foil")
  );
}

function isFoilTreatmentToken(token: string): boolean {
  if (!token || NONFOIL_LABELS.has(token) || isExplicitNonfoilSheet(token)) {
    return false;
  }
  return (
    token.includes("foil") ||
    token.includes("etched") ||
    token.includes("neonink") ||
    token.includes("neon ink") ||
    token.includes("neon_ink") ||
    token.includes("neon") ||
    token.includes("galaxy") ||
    token.includes("cosmic") ||
    token.includes("surge") ||
    token.includes("ripple") ||
    token.includes("fracture") ||
    token.includes("confetti") ||
    token.includes("facet") ||
    token.includes("dazzle") ||
    token.includes("halo") ||
    token.includes("oilslick") ||
    token.includes("oil slick") ||
    token.includes("oil_slick") ||
    token.includes("gilded") ||
    token.includes("textured") ||
    token.includes("raised") ||
    token.includes("first-place") ||
    token.includes("firstplace") ||
    token.includes("first_place") ||
    token.includes("first place") ||
    token.includes("gleaminggold") ||
    token.includes("silverscroll") ||
    token.includes("silver_scroll") ||
    token.includes("silver scroll") ||
    token.includes("silverfoil") ||
    token.includes("silver foil") ||
    token.includes("stepandcompleat") ||
    token.includes("step-and-compleat") ||
    token.includes("step_and_compleat") ||
    token.includes("compleat") ||
    token.includes("manafoil") ||
    token.includes("mana foil") ||
    token.includes("mana_foil") ||
    token.includes("dragonscale") ||
    token.includes("chocobo") ||
    token.includes("singularity") ||
    token.includes("vault") ||
    token.includes("pattern") ||
    token.includes("serialized") ||
    token.includes("doublerainbow") ||
    token.includes("double rainbow") ||
    token.includes("double_rainbow") ||
    token.includes("glossy") ||
    token.includes("rainbow") ||
    token.includes("traditional")
  );
}

/**
 * Resolve exact WebGL2 foil shader, Neon Ink color, Pattern Foil kind, and serialized cap
 * from MTGJSON v5 sheet + card metadata (`promoTypes`, `finishes`, sheet key, `foil` flag).
 */
export function resolveMtgjsonCardFinish(params: {
  sheetKey?: string;
  sheetFoil?: boolean;
  promoTypes?: readonly string[];
  finishes?: readonly string[];
  setCode?: string;
}): {
  finishKind: FoilFinishId;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  serialCap?: number;
} {
  const sheetLower = (params.sheetKey ?? "").trim().toLowerCase();
  const promoTokens = (params.promoTypes ?? [])
    .map((t) => t.trim().toLowerCase())
    .filter(Boolean);
  const finishTokens = (params.finishes ?? [])
    .map((f) => f.trim().toLowerCase())
    .filter(Boolean);

  const nonfoilSheet = isExplicitNonfoilSheet(sheetLower);
  const explicitNonfoil =
    nonfoilSheet ||
    (finishTokens.length > 0 && finishTokens.every((f) => NONFOIL_LABELS.has(f)));
  const cardIsFoilOnly =
    finishTokens.length > 0 &&
    !finishTokens.some((f) => NONFOIL_LABELS.has(f)) &&
    finishTokens.some((f) => isFoilTreatmentToken(f));

  const combined = [nonfoilSheet ? "" : sheetLower, ...promoTokens, ...finishTokens.filter((f) => !NONFOIL_LABELS.has(f))]
    .filter(Boolean)
    .join(" ");

  const hasInherentlyFoilPromo = promoTokens.some((t) => isFoilTreatmentToken(t));
  const isFoilContext =
    Boolean(params.sheetFoil) ||
    (!nonfoilSheet && isFoilTreatmentToken(sheetLower)) ||
    hasInherentlyFoilPromo ||
    (!explicitNonfoil && cardIsFoilOnly);

  if (
    combined.includes("serialized") ||
    combined.includes("doublerainbow") ||
    combined.includes("double rainbow") ||
    combined.includes("double_rainbow") ||
    (!explicitNonfoil && combined.includes("headliner"))
  ) {
    // Prefer denominator pattern (`1_of_500`, `/100`, `of_1`) before bare `serialized250`.
    const denomMatch =
      combined.match(/(?:of|\/)[_\s-]*(1000|900|700|500|300|250|100|77|50|10|1)(?:\b|_)/) ??
      combined.match(/serialized[_\s-]*(1000|900|700|500|300|250|100|77|50|10|1)(?:\b|_)/);
    const serialCap = denomMatch ? Number(denomMatch[1]) : 500;
    return { finishKind: "double_rainbow", serialCap };
  }

  if (!isFoilContext) {
    return { finishKind: "nonfoil" };
  }

  if (
    combined.includes("neonink") ||
    combined.includes("neon ink") ||
    combined.includes("neon_ink") ||
    combined.includes("neon")
  ) {
    let neonColor: NeonInkColor = "pink";
    if (combined.includes("rainbow")) neonColor = "rainbow";
    else if (combined.includes("multicolor") || combined.includes("threecolor")) {
      neonColor = "multicolor";
    } else if (combined.includes("blue")) neonColor = "blue";
    else if (combined.includes("green")) neonColor = "green";
    else if (combined.includes("purple")) neonColor = "purple";
    else if (combined.includes("red")) neonColor = "red";
    else if (combined.includes("yellow")) neonColor = "yellow";
    return { finishKind: "neon_ink", neonColor };
  }

  if (
    combined.includes("stepandcompleat") ||
    combined.includes("step-and-compleat") ||
    combined.includes("step_and_compleat") ||
    combined.includes("compleat")
  ) {
    return { finishKind: "pattern_foil", patternKind: "step_and_compleat" };
  }
  if (
    combined.includes("manafoil") ||
    combined.includes("mana foil") ||
    combined.includes("mana_foil")
  ) {
    return { finishKind: "pattern_foil", patternKind: "mana_foil" };
  }
  if (combined.includes("dragonscale")) {
    return { finishKind: "pattern_foil", patternKind: "dragonscale" };
  }
  if (combined.includes("chocobo")) {
    return { finishKind: "pattern_foil", patternKind: "chocobo_track" };
  }
  if (combined.includes("singularity")) {
    return { finishKind: "pattern_foil", patternKind: "singularity" };
  }
  if (
    combined.includes("vault") ||
    combined.includes("pattern_foil") ||
    combined.includes("pattern foil")
  ) {
    return { finishKind: "pattern_foil", patternKind: "vault" };
  }
  if (
    combined.includes("silverscroll") ||
    combined.includes("silver_scroll") ||
    combined.includes("silver scroll") ||
    combined.includes("silverfoil") ||
    combined.includes("silver foil")
  ) {
    return { finishKind: "silver_scroll" };
  }
  if (combined.includes("etched")) {
    return { finishKind: "etched" };
  }
  if (combined.includes("galaxy") || combined.includes("cosmic")) {
    return { finishKind: "galaxy" };
  }
  if (combined.includes("ripple")) {
    return { finishKind: "ripple" };
  }
  if (combined.includes("surge")) {
    return { finishKind: "surge" };
  }
  if (combined.includes("confetti")) {
    return { finishKind: "confetti" };
  }
  if (
    combined.includes("fracture") ||
    combined.includes("facet") ||
    combined.includes("dazzle")
  ) {
    return { finishKind: "fractured" };
  }
  if (
    combined.includes("oilslick") ||
    combined.includes("oil slick") ||
    combined.includes("oil_slick")
  ) {
    return { finishKind: "oil_slick" };
  }
  if (combined.includes("halo")) {
    return { finishKind: "halo" };
  }
  if (
    combined.includes("first-place") ||
    combined.includes("firstplace") ||
    combined.includes("first_place") ||
    combined.includes("first place") ||
    combined.includes("gleaminggold")
  ) {
    return { finishKind: "first_place" };
  }
  if (combined.includes("textured")) {
    return { finishKind: "textured" };
  }
  if (
    combined.includes("raised") ||
    combined.includes("raisedfoil") ||
    combined.includes("raised_foil")
  ) {
    return { finishKind: "raised_foil" };
  }
  if (combined.includes("gilded")) {
    return { finishKind: "gilded" };
  }
  return { finishKind: "traditional" };
}

/** Infer Spellwake's 3-tier legality scope from MTGJSON set type/code. */
export function inferLegalityScope(
  setCode: string,
  setType?: string,
): SealedLegalityScope {
  const code = setCode.toUpperCase();
  const kind = setType?.toLowerCase() ?? "";
  if (code === "CED" || code === "CEI" || code === "30A" || kind === "memorabilia") {
    return "memorabilia_gold_border";
  }
  if (
    kind === "funny" ||
    code === "UGL" ||
    code === "UNH" ||
    code === "UST" ||
    code === "UND" ||
    code === "UNF"
  ) {
    return "casual_un_set";
  }
  return "tournament_legal";
}

/** Map any MTGJSON sealedProduct category + subtype + name onto all 22 Spellwake product lines. */
export function classifyMtgjsonProductLine(
  category?: string,
  subtype?: string,
  name = "",
): SealedProductLine {
  const cat = category?.toLowerCase() ?? "";
  const sub = subtype?.toLowerCase() ?? "";
  const title = name.toLowerCase();

  // 1. Wholesale master cases / cartons
  if (cat === "booster_case" || /\bcase\b|\bcarton\b/.test(title)) {
    return "sealed_case";
  }

  // 2. Secret Lair Commander Decks are full 100-card Commander precons; Festival in a Box
  //    is a collector box set; all other Secret Lairs stay on secret_lair.
  if (sub.includes("secret_lair") || title.includes("secret lair")) {
    if (title.includes("festival in a box")) {
      return "box_set";
    }
    if (sub.includes("commander") || title.includes("commander deck")) {
      return "commander_deck";
    }
    return "secret_lair";
  }

  // 3. Individual packs that happen to contain "box", "bundle", or "prerelease" in their name
  if (title.includes("booster battle pack")) {
    return "starter_kit";
  }
  if (title.includes("compleat edition booster")) {
    return "collector_booster";
  }
  if (
    title.includes("3-booster") ||
    title.includes("3 booster") ||
    title.includes("draft pack") ||
    title.includes("blister pack") ||
    title.includes("multipack")
  ) {
    return "prerelease_pack";
  }
  if (
    title.includes("box topper") ||
    title.includes("promo pack") ||
    title.includes("showdown") ||
    title.includes("buy a box") ||
    title.includes("apac lands") ||
    title.includes("euro lands")
  ) {
    return "promo_pack";
  }
  if (
    title.includes("land pack") ||
    title.includes("play pack") ||
    title.includes("prerelease booster") ||
    title.includes("bundle booster") ||
    title.includes("booster kit")
  ) {
    return "play_booster";
  }

  // 4. Booster display boxes (and Mythic Edition 24-pack collector displays), excluding deck displays
  const isDeckDisplay =
    title.includes("deck display") ||
    title.includes("duel deck") ||
    title.includes("challenger deck") ||
    title.includes("event deck") ||
    title.includes("intro pack") ||
    title.includes("planeswalker deck") ||
    title.includes("theme deck") ||
    title.includes("starter deck");
  if (
    cat === "booster_box" ||
    title.includes("booster box") ||
    title.includes("booster display") ||
    title.includes("mythic edition") ||
    (title.includes("display") && !isDeckDisplay)
  ) {
    return "booster_box";
  }

  if (cat === "tournament_pack" || title.includes("tournament pack")) {
    return "tournament_pack";
  }

  // 5. Individual booster packs
  if (
    cat === "booster_pack" ||
    (cat === "" &&
      !title.includes("prerelease") &&
      !title.includes("bundle") &&
      !title.includes("fat pack") &&
      !title.includes("box") &&
      title.includes("booster"))
  ) {
    if (title.includes("sample pack") || sub.includes("collector") || title.includes("collector")) {
      return "collector_booster";
    }
    if (sub.includes("jumpstart") || title.includes("jumpstart")) return "jumpstart_booster";
    if (
      sub.includes("set") ||
      (title.includes("set booster") && !title.includes("core set booster"))
    ) {
      return "set_booster";
    }
    if (sub.includes("play") || title.includes("play booster")) return "play_booster";
    if (sub.includes("theme") || title.includes("theme booster")) return "theme_booster";
    if (
      sub.includes("epilogue") ||
      sub.includes("beyond") ||
      title.includes("epilogue") ||
      title.includes("beyond booster")
    ) {
      return "micro_booster";
    }
    if (sub.includes("promo") || sub.includes("buyabox") || title.includes("promo")) {
      return "promo_pack";
    }
    if (sub.includes("tournament")) {
      return "tournament_pack";
    }
    return "draft_booster";
  }

  // 6. Multiplayer / board-game / Draft Night boxes (must precede deck & anthology)
  const isSingleThemeDeck =
    title.includes("theme deck") &&
    !title.includes("set of") &&
    !title.includes("box set");
  if (
    !isSingleThemeDeck &&
    (cat === "multiplayer" ||
      sub.includes("planechase") ||
      sub.includes("archenemy") ||
      sub.includes("explorers") ||
      sub.includes("game_night") ||
      title.includes("beginner box") ||
      title.includes("game night") ||
      title.includes("planechase") ||
      title.includes("archenemy") ||
      title.includes("draft night") ||
      title.includes("clue edition") ||
      title.includes("explorers of ixalan") ||
      title.includes("battle royale"))
  ) {
    return "multiplayer_box";
  }

  // 7. Duel Decks & Two-Player Starter Kits (must precede single Starter Deck / Tournament Pack)
  if (
    sub.includes("duel") ||
    title.includes("duel deck") ||
    title.includes(" vs. ") ||
    title.includes(" vs ")
  ) {
    return "duel_deck";
  }
  if (
    sub.includes("battle_pack") ||
    title.includes("starter kit") ||
    title.includes("two-player") ||
    title.includes("two player") ||
    title.includes("clash pack")
  ) {
    return "starter_kit";
  }

  // 8. Classic 1993-2008 Starter Decks & Tournament Packs (must precede limited_aid_tool!)
  if (
    sub.includes("tournament") ||
    (title.includes("starter deck") && !title.includes("commander"))
  ) {
    return "tournament_pack";
  }

  // 9. Prerelease Packs
  if (cat === "limited_aid_tool" || sub.includes("prerelease") || title.includes("prerelease")) {
    return "prerelease_pack";
  }

  // 10. Deck Builder's Toolkits & Bundles / Fat Packs / Gift Bundles
  if (
    title.includes("deck builder's toolkit") ||
    title.includes("deck builders toolkit") ||
    title.includes("deck builder box") ||
    title.includes("toolkit")
  ) {
    return "bundle";
  }
  if (cat === "bundle" || title.includes("bundle") || title.includes("fat pack") || title.includes("gift box")) {
    return sub.includes("gift") ||
      title.includes("gift") ||
      title.includes("compleat") ||
      title.includes("chocobo") ||
      title.includes("codex") ||
      title.includes("arcanum") ||
      title.includes("beam me up")
      ? "gift_bundle"
      : "bundle";
  }

  // 11. Commander / Brawl Decks (works with or without MTGJSON category)
  if (
    sub.includes("commander") ||
    sub.includes("brawl") ||
    title.includes("commander deck") ||
    title.includes("commander kit") ||
    title.includes("commander pack") ||
    title.includes("brawl deck") ||
    (cat === "deck" && title.includes("commander"))
  ) {
    return "commander_deck";
  }

  // 12. Precon / Theme / Intro / Planeswalker / Event / Challenger / Sample / World Champ Decks
  if (
    cat === "deck" ||
    cat === "decks" ||
    cat === "deck_box" ||
    cat === "multiple_decks" ||
    cat === "kit" ||
    cat === "subset" ||
    title.includes("theme deck") ||
    title.includes("intro pack") ||
    title.includes("planeswalker deck") ||
    title.includes("event deck") ||
    title.includes("challenger deck") ||
    title.includes("sample deck") ||
    title.includes("welcome deck") ||
    title.includes("world championship deck") ||
    title.includes("pro tour deck") ||
    /\bdecks?\b/.test(title)
  ) {
    if (sub.includes("starter") || title.includes("starter kit")) {
      return "starter_kit";
    }
    return "precon_deck";
  }

  // 13. Anthologies / From the Vault / Signature Spellbook
  if (
    sub.includes("from_the_vault") ||
    sub.includes("spellbook") ||
    title.includes("anthology") ||
    title.includes("from the vault") ||
    title.includes("signature spellbook")
  ) {
    return "anthology_box";
  }

  if (cat === "box_set") return "box_set";
  return "box_set";
}

function inferPackCountFromContents(
  contents?: MtgjsonSealedContentsInput,
  productLine?: SealedProductLine,
  title = "",
): number | null {
  let count = 0;
  for (const p of contents?.pack ?? []) count += Math.max(1, p.count ?? 1);
  for (const s of contents?.sealed ?? []) count += Math.max(1, s.count ?? 1);
  if (count > 0) return count;

  const lower = title.toLowerCase();
  const setOfMatch = title.match(/\bset of (\d+)\b/i);
  if (
    setOfMatch &&
    (productLine === "commander_deck" ||
      productLine === "precon_deck" ||
      productLine === "duel_deck" ||
      productLine === "starter_kit" ||
      productLine === "theme_booster" ||
      productLine === "secret_lair")
  ) {
    const parsed = Number.parseInt(setOfMatch[1] ?? "0", 10);
    if (Number.isFinite(parsed) && parsed >= 2) {
      return Math.min(12, parsed);
    }
  }
  if (productLine === "booster_box") {
    if (lower.includes("collector")) return 12;
    if (lower.includes("epilogue") || lower.includes("beyond") || lower.includes("jumpstart")) return 24;
    if (lower.includes("masters") || lower.includes("horizons")) return 24;
    if (lower.includes("set booster") || lower.includes("play booster")) return 30;
    return 36;
  }
  if (productLine === "sealed_case") return 6;
  if (productLine === "prerelease_pack") {
    if (/\b(?:3[- ]booster|draft pack|blister pack)\b/.test(lower)) return 3;
    if (lower.includes("multipack")) return Number(lower.match(/(\d+) pack/)?.[1]) || 3;
    return 6;
  }
  if (productLine === "bundle") return 9;
  if (productLine === "gift_bundle") return 10;
  return null;
}

/**
 * Physical front-to-back priority order for MTGJSON booster sheet keys so compiled
 * boosters preserve authentic pack sequencing (commons -> uncommons -> wildcards ->
 * rares/mythics -> foils -> serialized/special guests -> lands -> tokens/art).
 */
function sheetFrontToBackOrder(sheetKey: string): { order: number; chapter: number } {
  const k = sheetKey.toLowerCase();
  const isExplicitNonfoil =
    k.includes("nonfoil") || k.includes("non_foil") || k.includes("non-foil");
  const isFoilSlot = !isExplicitNonfoil && k.includes("foil");

  if (
    k.includes("specialguest") ||
    k.includes("thelist") ||
    k.includes("serialized") ||
    k.includes("headliner") ||
    k.includes("neon") ||
    k.includes("masterpiece") ||
    k.includes("invention")
  ) {
    return { order: 50, chapter: 3 };
  }
  if (k.includes("token") || k.includes("art")) {
    return { order: 70, chapter: 0 };
  }
  if (k.includes("land") || k.includes("basic")) {
    return { order: 60, chapter: 0 };
  }
  if (isFoilSlot && (k.includes("rare") || k.includes("mythic"))) {
    return { order: 46, chapter: 2 };
  }
  if (isFoilSlot) {
    return { order: 45, chapter: 2 };
  }
  if (k.includes("common") && !k.includes("uncommon")) {
    return { order: 10, chapter: 0 };
  }
  if (k.includes("uncommon")) {
    return { order: 20, chapter: 1 };
  }
  if (
    k.includes("wildcard") ||
    k.includes("showcase") ||
    k.includes("headturner") ||
    k.includes("connected")
  ) {
    return { order: 30, chapter: 1 };
  }
  if (k.includes("rare") || k.includes("mythic") || k.includes("legend") || k.includes("prerelease")) {
    return { order: 40, chapter: 2 };
  }
  return { order: 35, chapter: 1 };
}

/**
 * Planechase Planar Decks (Plane / Phenomenon) and Archenemy Scheme Decks
 * (Scheme) are free host-selectable lobby modes available to all players.
 * Sealed Planechase & Archenemy boxes grant only the normal playable Magic
 * cards / 60-card decks from those releases, stripping these oversized mode
 * cards from sealed drop tables.
 */
export function isFreeLobbyModeOversizedCard(
  card: MtgjsonCardInput | undefined,
): boolean {
  if (!card) return false;
  const layout = card.layout?.toLowerCase();
  if (layout === "planar" || layout === "scheme") return true;
  if (
    card.types?.some((t) => {
      const lower = t.toLowerCase();
      return lower === "plane" || lower === "phenomenon" || lower === "scheme";
    })
  ) {
    return true;
  }
  const typeLine = card.type?.toLowerCase() ?? "";
  return (
    typeLine.startsWith("plane") ||
    typeLine.startsWith("phenomenon") ||
    typeLine.startsWith("scheme") ||
    typeLine.startsWith("ongoing scheme")
  );
}

function buildEntryFromMtgjsonCard(params: {
  uuid: string;
  card: MtgjsonCardInput | undefined;
  setCode: string;
  weight: number;
  sheetKey?: string;
  sheetFoil?: boolean;
  squareCorners: boolean;
  fallbackName?: string;
  fallbackNumber?: string;
}): SealedCardEntry {
  const { card, uuid, setCode, weight, sheetKey, sheetFoil, squareCorners } = params;
  const colors = (card?.colors ?? []).filter((c): c is ManaColor =>
    VALID_COLORS.has(c as ManaColor),
  );
  const borderRaw = card?.borderColor?.toLowerCase();
  const borderColor: CardBorderColor =
    borderRaw === "white" ||
    borderRaw === "silver" ||
    borderRaw === "gold" ||
    borderRaw === "borderless"
      ? borderRaw
      : "black";

  const resolved = resolveMtgjsonCardFinish({
    ...(sheetKey ? { sheetKey } : {}),
    ...(sheetFoil !== undefined ? { sheetFoil } : {}),
    ...(card?.promoTypes ? { promoTypes: card.promoTypes } : {}),
    ...(card?.finishes ? { finishes: card.finishes } : {}),
    setCode,
  });

  return {
    printingId: uuid,
    name: card?.name ?? params.fallbackName ?? `Card ${uuid.slice(0, 8)}`,
    setCode,
    collectorNumber: card?.number ?? params.fallbackNumber ?? "1",
    rarity: normalizeRarity(card?.rarity),
    colors,
    weight: Math.max(1, Math.trunc(weight)),
    faceUrl: scryfallFaceUrl(card?.identifiers?.scryfallId),
    finishKind: resolved.finishKind,
    promoTypes: card?.promoTypes ?? [],
    ...(resolved.neonColor ? { neonColor: resolved.neonColor } : {}),
    ...(resolved.patternKind ? { patternKind: resolved.patternKind } : {}),
    ...(resolved.serialCap
      ? {
          serialPoolKey: `${setCode.toLowerCase()}:${uuid.slice(0, 8)}:${resolved.serialCap}`,
          serialCap: resolved.serialCap,
        }
      : {}),
    borderColor,
    squareCorners,
    layout: card?.layout ?? "normal",
  };
}

/**
 * Pick a representative set artwork URL from an MTGJSON set's mythics/rares
 * (using Scryfall `art_crop` derived deterministically from `scryfallId`).
 */
function pickSetArtUrl(cards: readonly MtgjsonCardInput[]): string | null {
  const candidate =
    cards.find((c) => c.rarity === "mythic" && c.identifiers?.scryfallId) ??
    cards.find((c) => c.rarity === "rare" && c.identifiers?.scryfallId) ??
    cards.find((c) => c.identifiers?.scryfallId);
  const id = candidate?.identifiers?.scryfallId;
  if (!id || id.length < 2) return null;
  return `https://cards.scryfall.io/art_crop/front/${id[0]}/${id[1]}/${id}.jpg`;
}

/**
 * Compile an entire MTGJSON v5 Set JSON into executable `SealedProductDefinition`s
 * covering every booster config, every preconstructed deck, and every sealed container
 * SKU in that set with authentic pull rates, foil treatments, and MSRP-proportional pricing.
 */
export function compileMtgjsonSetToSealedProducts(
  setInput: MtgjsonSetInput,
  extraCardsByUuid?: ReadonlyMap<string, MtgjsonCardInput & { setCode?: string }>,
): SealedProductDefinition[] {
  const setCode = setInput.code.toUpperCase();
  const releaseYear =
    Number.parseInt((setInput.releaseDate ?? "2024").slice(0, 4), 10) || 2024;
  const legalityScope = inferLegalityScope(setCode, setInput.type);
  const squareCorners = setCode === "CED" || setCode === "CEI";
  const setArtUrl = pickSetArtUrl(setInput.cards ?? []);

  const cardsByUuid = new Map<string, MtgjsonCardInput & { setCode?: string }>();
  if (extraCardsByUuid) {
    for (const [uuid, card] of extraCardsByUuid) cardsByUuid.set(uuid, card);
  }
  for (const c of setInput.cards ?? []) cardsByUuid.set(c.uuid, { ...c, setCode });
  for (const t of setInput.tokens ?? []) cardsByUuid.set(t.uuid, { ...t, setCode });

  const decksByLowerName = new Map<string, MtgjsonDeckInput>();
  for (const deck of setInput.decks ?? []) {
    decksByLowerName.set(deck.name.trim().toLowerCase(), deck);
  }

  const results: SealedProductDefinition[] = [];
  const boosterSkuByCode = new Map<string, string>();
  const seenSkus = new Set<string>();

  // 1. Compile every MTGJSON booster config (`default`, `play`, `draft`, `collector`, `set`, `prerelease`, `jumpstart`, etc.)
  for (const [boosterCode, config] of Object.entries(setInput.booster ?? {})) {
    const productLine = classifyMtgjsonProductLine(
      "booster_pack",
      boosterCode,
      `${setInput.name} ${boosterCode} Booster`,
    );
    const skuKey = `${setCode.toLowerCase()}_${slugifySkuSegment(boosterCode)}_booster`;
    boosterSkuByCode.set(boosterCode.toLowerCase(), skuKey);
    seenSkus.add(skuKey);

    const compiledSheets: Record<string, CollationSheet> = {};
    for (const [sheetKey, sheetDef] of Object.entries(config.sheets)) {
      const { chapter } = sheetFrontToBackOrder(sheetKey);
      const entries: SealedCardEntry[] = [];
      for (const [uuid, weight] of Object.entries(sheetDef.cards)) {
        const card = cardsByUuid.get(uuid);
        entries.push(
          buildEntryFromMtgjsonCard({
            uuid,
            card,
            setCode: card?.setCode ?? setCode,
            weight,
            sheetKey,
            sheetFoil: Boolean(sheetDef.foil),
            squareCorners,
          }),
        );
      }
      const sheetTreatment = resolveMtgjsonCardFinish({
        sheetKey,
        sheetFoil: Boolean(sheetDef.foil),
        setCode,
      });
      compiledSheets[sheetKey] = {
        sheetKey,
        entries,
        isFoil: Boolean(sheetDef.foil) || sheetTreatment.finishKind !== "nonfoil",
        finishKind: sheetTreatment.finishKind,
        isFixed: Boolean(sheetDef.fixed),
        balanceColors: Boolean(sheetDef.balanceColors),
        allowDuplicates: Boolean(sheetDef.allowDuplicates),
        revealChapter: chapter,
      };
    }

    const variants: WeightedBoosterVariant[] = config.boosters.map(
      (variant, variantIndex) => {
        const sortedSheetKeys = Object.entries(variant.contents).sort(
          ([a], [b]) =>
            sheetFrontToBackOrder(a).order - sheetFrontToBackOrder(b).order ||
            a.localeCompare(b),
        );
        const slots: CollationSlot[] = sortedSheetKeys.map(
          ([sheetKey, count], idx) => ({
            slotIndex: idx + 1,
            label: sheetKey,
            count,
            sheetKey,
            revealChapter: sheetFrontToBackOrder(sheetKey).chapter,
          }),
        );
        return {
          weight: Math.max(1, variant.weight),
          label: `Collation Variant #${variantIndex + 1}`,
          slots,
        };
      },
    );

    const sampleCardCount =
      variants[0]?.slots.reduce((sum, s) => sum + s.count, 0) ?? 15;
    const isCollector = productLine === "collector_booster";
    const msrpUsdCents = estimateMsrpUsdCents(productLine, {
      packCount: 1,
      cardCount: sampleCardCount,
      title: `${setInput.name} ${boosterCode} Booster`,
    });
    const basePriceCoins = coinsFromMsrpUsdCents(msrpUsdCents);
    const packEquivalentUnits = defaultPackEquivalentUnits(productLine, 1);

    results.push({
      skuKey,
      setCode,
      setName: setInput.name,
      title: `${setInput.name} ${boosterCode.charAt(0).toUpperCase()}${boosterCode.slice(1)} Booster`,
      releaseYear,
      era: releaseYear <= 1998 ? "Vintage" : releaseYear <= 2019 ? "Modern" : "Current",
      productLine,
      physicalModelKind: productLineToModelKind(productLine),
      legalityScope,
      packCount: 1,
      cardCount: sampleCardCount,
      isContainer: false,
      packThickness: defaultPackThicknessForProductLine(productLine),
      msrpUsdCents,
      basePriceCoins,
      packEquivalentUnits,
      accentColor: isCollector ? "#d9a96a" : "#7fa9d9",
      artUrl: setArtUrl,
      description: `Compiled directly from MTGJSON v5 ${setCode} (${boosterCode}) collation sheets with authentic slot weights and finishes.`,
      sheets: compiledSheets,
      variants,
    });
  }

  // Pre-assign stable SKU keys and UUID lookup for all sealedProduct entries in this set
  // so `contents.sealed` references always resolve cleanly to their exact child SKU!
  const sealedSkuAssignments: {
    sealed: MtgjsonSealedProductInput;
    skuKey: string;
    productLine: SealedProductLine;
  }[] = [];
  const sealedSkuByUuid = new Map<string, string>();
  const sealedSkuByLowerName = new Map<string, string>();

  for (const sealed of setInput.sealedProduct ?? []) {
    const productLine = classifyMtgjsonProductLine(
      sealed.category,
      sealed.subtype,
      sealed.name,
    );
    const baseSku = `${setCode.toLowerCase()}_${slugifySkuSegment(sealed.name) || "product"}`;
    let skuKey = baseSku;
    if (seenSkus.has(skuKey)) {
      const uuidTag = sealed.uuid?.slice(0, 6).toLowerCase();
      skuKey = uuidTag ? `${baseSku}_${uuidTag}` : baseSku;
      let suffix = 2;
      while (seenSkus.has(skuKey)) {
        skuKey = `${baseSku}_${suffix}`;
        suffix += 1;
      }
    }
    seenSkus.add(skuKey);
    if (sealed.uuid) sealedSkuByUuid.set(sealed.uuid, skuKey);
    sealedSkuByLowerName.set(sealed.name.trim().toLowerCase(), skuKey);
    sealedSkuAssignments.push({ sealed, skuKey, productLine });
  }

  // Helper to attach one MTGJSON contents block into components/sheets
  const appendContentsBlock = (
    contents: MtgjsonSealedContentsInput | undefined,
    components: ContainerComponent[],
    sheets: Record<string, CollationSheet>,
    prefix: string,
  ): number => {
    if (!contents) return 0;
    let packCountSum = 0;

    for (const packRef of contents.pack ?? []) {
      const targetCode = packRef.code.toLowerCase();
      const sameSet = packRef.set.toUpperCase() === setCode;
      const targetSku =
        (sameSet ? boosterSkuByCode.get(targetCode) : undefined) ??
        `${packRef.set.toLowerCase()}_${slugifySkuSegment(packRef.code)}_booster`;
      const qty = Math.max(1, packRef.count ?? 1);
      packCountSum += qty;
      if (seenSkus.has(targetSku)) {
        components.push({
          kind: "sub_product",
          skuKey: targetSku,
          quantity: qty,
          label: `${qty}x ${packRef.set.toUpperCase()} ${packRef.code} booster`,
        });
      } else {
        components.push({
          kind: "accessory",
          accessoryKind: "tokens",
          label: `${qty}x ${packRef.set.toUpperCase()} ${packRef.code} pack (cross-set)`,
        });
      }
    }

    for (const sealedRef of contents.sealed ?? []) {
      const qty = Math.max(1, sealedRef.count ?? 1);
      const childSku =
        (sealedRef.uuid ? sealedSkuByUuid.get(sealedRef.uuid) : undefined) ??
        sealedSkuByLowerName.get(sealedRef.name.trim().toLowerCase()) ??
        `${sealedRef.set.toLowerCase()}_${slugifySkuSegment(sealedRef.name) || "product"}`;
      packCountSum += qty;
      if (seenSkus.has(childSku)) {
        components.push({
          kind: "sub_product",
          skuKey: childSku,
          quantity: qty,
          label: `${qty}x ${sealedRef.name}`,
        });
      } else {
        components.push({
          kind: "accessory",
          accessoryKind: "tokens",
          label: `${qty}x ${sealedRef.name} (${sealedRef.set.toUpperCase()})`,
        });
      }
    }

    for (const [deckIdx, deckRef] of (contents.deck ?? []).entries()) {
      const matchedDeck = decksByLowerName.get(deckRef.name.trim().toLowerCase());
      if (matchedDeck) {
        const deckEntries: SealedCardEntry[] = [];
        const pushDeckCards = (
          list: readonly MtgjsonDeckCardInput[] | undefined,
          forceFoil = false,
        ): void => {
          for (const item of list ?? []) {
            const count = Math.max(1, item.count ?? 1);
            const card = cardsByUuid.get(item.uuid);
            if (isFreeLobbyModeOversizedCard(card)) continue;
            for (let i = 0; i < count; i += 1) {
              deckEntries.push(
                buildEntryFromMtgjsonCard({
                  uuid: item.uuid,
                  card,
                  setCode: (deckRef.set || setCode).toUpperCase(),
                  weight: 1,
                  sheetFoil: Boolean(item.isFoil || forceFoil),
                  squareCorners,
                }),
              );
            }
          }
        };
        pushDeckCards(matchedDeck.commander, true);
        pushDeckCards(matchedDeck.mainBoard, false);
        pushDeckCards(matchedDeck.sideBoard, false);

        if (deckEntries.length > 0) {
          const sheetKey = `${prefix}_deck_${deckIdx}`;
          sheets[sheetKey] = {
            sheetKey,
            entries: deckEntries,
            isFoil: false,
            finishKind: "nonfoil",
            isFixed: true,
            balanceColors: false,
            allowDuplicates: true,
            revealChapter: 1,
          };
          components.push({
            kind: "fixed_cards",
            sheetKey,
            label: `${deckRef.name} (${deckEntries.length} cards)`,
          });
          continue;
        }
      }
      components.push({
        kind: "accessory",
        accessoryKind: "deck_box",
        label: `Preconstructed Deck: ${deckRef.name} (${deckRef.set.toUpperCase()})`,
      });
    }

    if ((contents.card?.length ?? 0) > 0) {
      const fixedEntries: SealedCardEntry[] = (contents.card ?? [])
        .filter(
          (cardRef) =>
            !isFreeLobbyModeOversizedCard(cardsByUuid.get(cardRef.uuid)),
        )
        .map((cardRef) =>
          buildEntryFromMtgjsonCard({
            uuid: cardRef.uuid,
            card: cardsByUuid.get(cardRef.uuid),
            setCode: (cardRef.set ?? setCode).toUpperCase(),
            weight: 1,
            sheetFoil: Boolean(cardRef.foil),
            squareCorners,
            fallbackName: cardRef.name,
            ...(cardRef.number ? { fallbackNumber: cardRef.number } : {}),
          }),
        );
      if (fixedEntries.length > 0) {
        const anyFoil = fixedEntries.some((e) => e.finishKind !== "nonfoil");
        const sheetKey = `${prefix}_fixed_promos`;
        sheets[sheetKey] = {
          sheetKey,
          entries: fixedEntries,
          isFoil: anyFoil,
          finishKind: anyFoil ? "traditional" : "nonfoil",
          isFixed: true,
          balanceColors: false,
          allowDuplicates: true,
          revealChapter: 2,
        };
        components.push({
          kind: "fixed_cards",
          sheetKey,
          label: "Included Promo / Fixed Cards",
        });
      }
    }

    // Select variable config deterministically by highest MTGJSON probability (`chance / weight`).
    if ((contents.variable?.length ?? 0) > 0) {
      const probOf = (cfg: { variable_config?: { chance?: number; weight?: number } }): number => {
        const chance = cfg.variable_config?.chance ?? 1;
        const weight = Math.max(1, cfg.variable_config?.weight ?? 1);
        return chance / weight;
      };
      for (const [vIdx, variableBlock] of (contents.variable ?? []).entries()) {
        const configs = variableBlock.configs ?? [];
        const ranked = [...configs].sort((a, b) => probOf(b) - probOf(a));
        const pickedCfg = ranked[0];
        if (
          pickedCfg &&
          (pickedCfg.pack ||
            pickedCfg.sealed ||
            pickedCfg.card ||
            pickedCfg.deck ||
            (pickedCfg.variable?.length ?? 0) > 0)
        ) {
          packCountSum += appendContentsBlock(
            pickedCfg,
            components,
            sheets,
            `${prefix}_var_${vIdx}`,
          );
        } else {
          components.push({
            kind: "accessory",
            accessoryKind: "tokens",
            label: `Variable Bonus Slot (${configs.length || 1} configs)`,
          });
        }
      }
    }

    for (const other of contents.other ?? []) {
      const lower = other.name.toLowerCase();
      components.push({
        kind: "accessory",
        accessoryKind:
          lower.includes("spindown") || lower.includes("die")
            ? "spindown_d20"
            : lower.includes("box")
              ? "deck_box"
              : lower.includes("wheel")
                ? "life_wheel"
                : "rulebook",
        label: other.name,
      });
    }

    return packCountSum;
  };

  // 2. Compile every MTGJSON sealedProduct container (Boxes, Bundles, Prereleases, Commander Decks, Cases, etc.)
  for (const { sealed, skuKey, productLine } of sealedSkuAssignments) {
    const components: ContainerComponent[] = [];
    const sheets: Record<string, CollationSheet> = {};

    const totalPacks = appendContentsBlock(
      sealed.contents,
      components,
      sheets,
      slugifySkuSegment(sealed.name) || "sealed",
    );

    // If an MTGJSON booster_pack SKU has no explicit `contents.pack`, bind it cleanly to
    // the matching compiled booster config in this set so it opens directly into real cards!
    let inheritedVariants: readonly WeightedBoosterVariant[] | undefined;
    let inheritedSheets: Readonly<Record<string, CollationSheet>> | undefined;
    if (
      components.length === 0 &&
      productLineToModelKind(productLine) === "booster_pack"
    ) {
      const subLower = (sealed.subtype ?? "").toLowerCase();
      const matchedBoosterSku =
        boosterSkuByCode.get(subLower) ??
        boosterSkuByCode.get("default") ??
        boosterSkuByCode.get("draft") ??
        boosterSkuByCode.get("play") ??
        [...boosterSkuByCode.values()][0];
      const matchedBooster = matchedBoosterSku
        ? results.find((r) => r.skuKey === matchedBoosterSku)
        : undefined;
      if (matchedBooster) {
        inheritedVariants = matchedBooster.variants;
        inheritedSheets = matchedBooster.sheets;
      }
    }

    const isContainer =
      !inheritedVariants &&
      (totalPacks > 0 ||
        (sealed.contents?.sealed?.length ?? 0) > 0 ||
        productLine === "booster_box" ||
        productLine === "sealed_case" ||
        productLine === "prerelease_pack" ||
        productLine === "bundle" ||
        productLine === "gift_bundle");

    const packCount =
      totalPacks > 0
        ? totalPacks
        : inferPackCountFromContents(sealed.contents, productLine, sealed.name);
    const msrpUsdCents = estimateMsrpUsdCents(productLine, {
      packCount,
      cardCount: sealed.cardCount ?? null,
      title: sealed.name,
    });
    const basePriceCoins = coinsFromMsrpUsdCents(msrpUsdCents);
    const packEquivalentUnits = defaultPackEquivalentUnits(productLine, packCount, {
      title: sealed.name,
    });

    results.push({
      skuKey,
      setCode,
      setName: setInput.name,
      title: sealed.name,
      releaseYear,
      era: releaseYear <= 1998 ? "Vintage" : releaseYear <= 2019 ? "Modern" : "Current",
      productLine,
      physicalModelKind: resolveSealedModelKind(
        productLine,
        sealed.name,
        sealed.subtype,
        Number.parseInt(sealed.releaseDate ?? setInput.releaseDate ?? "", 10) || undefined,
        setCode,
      ),
      legalityScope,
      packCount,
      cardCount: sealed.cardCount ?? null,
      isContainer,
      ...(productLineToModelKind(productLine) === "booster_pack"
        ? { packThickness: defaultPackThicknessForProductLine(productLine) }
        : {}),
      msrpUsdCents,
      basePriceCoins,
      packEquivalentUnits,
      accentColor: productLine === "collector_booster" ? "#d9a96a" : "#c8a96e",
      artUrl: setArtUrl,
      description: `Authentic MTGJSON v5 sealed SKU (${sealed.category ?? productLine}${sealed.subtype ? ` · ${sealed.subtype}` : ""}) for ${setInput.name}.`,
      sheets: inheritedSheets ?? sheets,
      ...(inheritedVariants ? { variants: inheritedVariants } : {}),
      ...(components.length > 0 ? { components } : {}),
    });
  }

  return results;
}

/**
 * Compile MTGJSON v5 `SetList.json` into a lightweight index covering ALL 4,367+
 * real Magic: The Gathering sealed products across all 884 sets.
 */
export function compileMtgjsonSetListToIndex(
  sets: readonly {
    code: string;
    name: string;
    type?: string;
    releaseDate?: string;
    sealedProduct?: readonly MtgjsonSealedProductInput[];
  }[],
): SealedCatalogIndexEntry[] {
  const entries: SealedCatalogIndexEntry[] = [];
  const seenSkus = new Set<string>();

  for (const set of sets) {
    const setCode = set.code.toUpperCase();
    const releaseDate = set.releaseDate ?? "1993-08-05";
    const releaseYear = Number.parseInt(releaseDate.slice(0, 4), 10) || 1993;
    const legalityScope = inferLegalityScope(setCode, set.type);

    for (const sp of set.sealedProduct ?? []) {
      const productLine = classifyMtgjsonProductLine(sp.category, sp.subtype, sp.name);
      const physicalModelKind = resolveSealedModelKind(
        productLine,
        sp.name,
        sp.subtype,
        Number.parseInt(sp.releaseDate ?? set.releaseDate ?? "", 10) || undefined,
        setCode,
      );
      const baseSku = `${setCode.toLowerCase()}_${slugifySkuSegment(sp.name) || "product"}`;
      let skuKey = baseSku;
      if (seenSkus.has(skuKey)) {
        const tag = sp.uuid?.slice(0, 6).toLowerCase();
        skuKey = tag ? `${baseSku}_${tag}` : baseSku;
        let suffix = 2;
        while (seenSkus.has(skuKey)) {
          skuKey = `${baseSku}_${suffix}`;
          suffix += 1;
        }
      }
      seenSkus.add(skuKey);

      const packCount = inferPackCountFromContents(sp.contents, productLine, sp.name);
      const lowerTitle = sp.name.toLowerCase();
      const rawCardCount = sp.cardCount ?? null;
      const packEquivalentUnits = defaultPackEquivalentUnits(productLine, packCount, {
        title: sp.name,
      });
      const cardCount =
        lowerTitle.includes("beginner box")
          ? (rawCardCount && rawCardCount > 3 ? rawCardCount : 200)
          : productLine === "commander_deck"
            ? (rawCardCount && rawCardCount > 3 ? rawCardCount : 100)
            : productLine === "box_set" && (!rawCardCount || rawCardCount <= 3)
              ? Math.min(400, Math.max(60, packEquivalentUnits * 15))
              : rawCardCount;
      const msrpUsdCents = estimateMsrpUsdCents(productLine, {
        packCount,
        cardCount,
        title: sp.name,
      });
      const basePriceCoins = coinsFromMsrpUsdCents(msrpUsdCents);
      const isSetOfN =
        /\bset of \d+\b/i.test(sp.name) &&
        (packCount ?? 0) > 1 &&
        (productLine === "commander_deck" ||
          productLine === "precon_deck" ||
          productLine === "duel_deck" ||
          productLine === "starter_kit" ||
          productLine === "theme_booster" ||
          productLine === "secret_lair");
      const isContainer =
        isSetOfN ||
        productLine === "booster_box" ||
        productLine === "sealed_case" ||
        productLine === "prerelease_pack" ||
        productLine === "bundle" ||
        productLine === "gift_bundle";

      entries.push({
        skuKey,
        uuid: sp.uuid ?? null,
        setCode,
        setName: set.name,
        setType: set.type ?? "expansion",
        title: sp.name,
        releaseDate,
        releaseYear,
        productLine,
        physicalModelKind,
        legalityScope,
        packCount,
        cardCount,
        isContainer,
        msrpUsdCents,
        basePriceCoins,
        packEquivalentUnits,
        category: sp.category ?? productLine,
        subtype: sp.subtype ?? null,
      });
    }
  }

  return entries.sort(
    (a, b) =>
      b.releaseDate.localeCompare(a.releaseDate) ||
      a.setCode.localeCompare(b.setCode) ||
      a.title.localeCompare(b.title),
  );
}

/**
 * In-memory cache for on-demand compiled MTGJSON v5 sets so any set in Magic
 * history (Kaladesh, Innistrad, Neon Dynasty, Alpha, etc.) can be fetched and
 * opened live on the fly in Bun or the browser.
 */
const liveSetCatalogCache = new Map<string, Map<string, SealedProductDefinition>>();

const liveSetJsonCache = new Map<string, MtgjsonSetInput>();

async function fetchRawMtgjsonSet(
  code: string,
  baseUrl: string,
  fetcher: typeof fetch,
): Promise<MtgjsonSetInput | null> {
  const upper = code.trim().toUpperCase();
  const cached = liveSetJsonCache.get(upper);
  if (cached) return cached;
  try {
    const res = await fetcher(`${baseUrl}/${encodeURIComponent(upper)}.json`);
    if (!res.ok) return null;
    const payload = (await res.json()) as { data?: MtgjsonSetInput };
    if (!payload.data) return null;
    liveSetJsonCache.set(upper, payload.data);
    return payload.data;
  } catch {
    return null;
  }
}

export async function loadLiveMtgjsonSetCatalog(
  setCode: string,
  options: { baseUrl?: string; fetchFn?: typeof fetch } = {},
): Promise<ReadonlyMap<string, SealedProductDefinition>> {
  const code = setCode.trim().toUpperCase();
  const cached = liveSetCatalogCache.get(code);
  if (cached) return cached;

  const fetcher = options.fetchFn ?? globalThis.fetch;
  const baseUrl = options.baseUrl ?? "https://mtgjson.com/api/v5";
  const primary = await fetchRawMtgjsonSet(code, baseUrl, fetcher);
  if (!primary) {
    throw new Error(`Unable to fetch MTGJSON v5 set ${code}.`);
  }

  // Resolve companion sourceSetCodes (e.g. PKLD promos, MPS Inventions, NEC Commander, SPG Special Guests)
  // so every slot resolves to its real card name, foil promoType, and Scryfall image.
  const companionCounts = new Map<string, number>();
  for (const [boosterKey, config] of Object.entries(primary.booster ?? {})) {
    // Skip massive cross-year WPN promo soup unless it's a small focused companion list (<= 4 sets).
    const sources = config.sourceSetCodes ?? [];
    if (sources.length > 6 && boosterKey.includes("promo")) continue;
    for (const src of sources) {
      const upper = src.toUpperCase();
      if (upper !== code && upper !== "PLST") {
        companionCounts.set(upper, (companionCounts.get(upper) ?? 0) + 1);
      }
    }
  }
  const promoCompanion = `P${code}`;
  const companionCodes = [...companionCounts.entries()]
    .sort((a, b) => {
      const aPri = a[0] === promoCompanion ? 100 : 0;
      const bPri = b[0] === promoCompanion ? 100 : 0;
      return bPri - aPri || b[1] - a[1] || a[0].localeCompare(b[0]);
    })
    .slice(0, 6)
    .map(([c]) => c);

  const extraCardsByUuid = new Map<string, MtgjsonCardInput & { setCode?: string }>();
  if (companionCodes.length > 0) {
    const companionSets = await Promise.all(
      companionCodes.map((c) => fetchRawMtgjsonSet(c, baseUrl, fetcher)),
    );
    for (const comp of companionSets) {
      if (!comp) continue;
      const compCode = comp.code.toUpperCase();
      for (const card of comp.cards ?? []) {
        extraCardsByUuid.set(card.uuid, { ...card, setCode: compCode });
      }
      for (const token of comp.tokens ?? []) {
        extraCardsByUuid.set(token.uuid, { ...token, setCode: compCode });
      }
    }
  }

  const compiled = compileMtgjsonSetToSealedProducts(primary, extraCardsByUuid);
  const map = new Map<string, SealedProductDefinition>();
  for (const def of compiled) map.set(def.skuKey, def);
  liveSetCatalogCache.set(code, map);
  return map;
}

function sqlLiteral(value: string): string {
  return `'${value.replaceAll("\0", "").replaceAll("'", "''")}'`;
}

function sqlInt(value: number | null): string {
  if (value === null) return "NULL";
  if (!Number.isFinite(value)) {
    throw new Error(`Invalid numeric SQL value: ${String(value)}`);
  }
  return String(Math.trunc(value));
}

/** Generate an idempotent PostgreSQL seed script for `app.sealed_product` & `app.sealed_product_sheet`. */
export function generateCatalogSqlSeed(
  products: readonly SealedProductDefinition[],
): string {
  const lines: string[] = [
    "-- Auto-generated Magic: The Gathering Sealed Product Catalog seed.",
    "-- Compatible with migrations 20261128046000_sealed_product_catalog.sql + 20261129033000_sealed_product_full_coverage.sql.",
    "BEGIN;",
  ];

  for (const product of products) {
    const recipePayload =
      product.variants && product.variants.length > 0
        ? product.variants
        : product.components && product.components.length > 0
          ? product.components
          : [{ kind: "fixed_set", title: product.title }];

    lines.push(
      `INSERT INTO app.sealed_product (sku_key, set_code, title, product_line, physical_model_kind, legality_scope, pack_count, card_count, is_container, msrp_usd_cents, base_price_coins, pack_equivalent_units, recipe_json) VALUES (${sqlLiteral(product.skuKey)}, ${sqlLiteral(product.setCode)}, ${sqlLiteral(product.title)}, ${sqlLiteral(product.productLine)}, ${sqlLiteral(product.physicalModelKind)}, ${sqlLiteral(product.legalityScope)}, ${sqlInt(product.packCount)}, ${sqlInt(product.cardCount)}, ${product.isContainer ? "true" : "false"}, ${sqlInt(product.msrpUsdCents)}, ${sqlInt(product.basePriceCoins)}, ${sqlInt(product.packEquivalentUnits)}, ${sqlLiteral(JSON.stringify(recipePayload))}::jsonb) ON CONFLICT (sku_key) DO UPDATE SET set_code = EXCLUDED.set_code, title = EXCLUDED.title, product_line = EXCLUDED.product_line, physical_model_kind = EXCLUDED.physical_model_kind, legality_scope = EXCLUDED.legality_scope, pack_count = EXCLUDED.pack_count, card_count = EXCLUDED.card_count, is_container = EXCLUDED.is_container, msrp_usd_cents = EXCLUDED.msrp_usd_cents, base_price_coins = EXCLUDED.base_price_coins, pack_equivalent_units = EXCLUDED.pack_equivalent_units, recipe_json = EXCLUDED.recipe_json;`,
    );

    for (const sheet of Object.values(product.sheets)) {
      if (sheet.entries.length === 0) continue;
      const totalWeight = sheet.entries.reduce(
        (sum, entry) => sum + Math.max(1, Math.trunc(entry.weight)),
        0,
      );
      lines.push(
        `INSERT INTO app.sealed_product_sheet (sealed_product_id, sheet_key, entries_json, total_weight, is_foil, finish_kind, is_fixed, balance_colors, allow_duplicates, reveal_chapter) SELECT id, ${sqlLiteral(sheet.sheetKey)}, ${sqlLiteral(JSON.stringify(sheet.entries))}::jsonb, ${sqlInt(totalWeight)}, ${sheet.isFoil ? "true" : "false"}, ${sqlLiteral(sheet.finishKind)}, ${sheet.isFixed ? "true" : "false"}, ${sheet.balanceColors ? "true" : "false"}, ${sheet.allowDuplicates ? "true" : "false"}, ${sqlInt(sheet.revealChapter)} FROM app.sealed_product WHERE sku_key = ${sqlLiteral(product.skuKey)} ON CONFLICT (sealed_product_id, sheet_key) DO UPDATE SET entries_json = EXCLUDED.entries_json, total_weight = EXCLUDED.total_weight, is_foil = EXCLUDED.is_foil, finish_kind = EXCLUDED.finish_kind, is_fixed = EXCLUDED.is_fixed, balance_colors = EXCLUDED.balance_colors, allow_duplicates = EXCLUDED.allow_duplicates, reveal_chapter = EXCLUDED.reveal_chapter;`,
      );
    }
  }

  lines.push("COMMIT;");
  return `${lines.join("\n")}\n`;
}

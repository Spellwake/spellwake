#!/usr/bin/env bun
/**
 * Sync authentic per-set, per-product MTGJSON v5 booster collation sheets &
 * exact physical pack slot ordering into Postgres (`app.sealed_product_sheet`,
 * `app.sealed_product.booster_config_json`, and `app.booster_product.sealed_product_id`).
 *
 * Usage:
 *   bun scripts/sync-mtgjson-boosters.ts --sets=CHK,SHM,MH3,BLB,FDN,DSK,OTJ,WOE
 *   bun scripts/sync-mtgjson-boosters.ts --booster-products
 *   bun scripts/sync-mtgjson-boosters.ts --all
 */

import { spawnSync } from "node:child_process";

type MtgjsonCard = {
  uuid: string;
  identifiers?: { scryfallId?: string };
  promoTypes?: string[];
  frameEffects?: string[];
  finishes?: string[];
};

type MtgjsonSheet = {
  cards: Record<string, number>;
  foil?: boolean;
  balanceColors?: boolean;
  allowDuplicates?: boolean;
  fixed?: boolean;
  totalWeight?: number;
};

type MtgjsonBoosterDef = {
  boosters: Array<{ contents: Record<string, number>; weight: number }>;
  boostersTotalWeight?: number;
  sheets: Record<string, MtgjsonSheet>;
  sourceSetCodes?: string[];
};

type MtgjsonSealedEntry = {
  name: string;
  contents?: {
    pack?: Array<{ code: string; set: string }>;
  };
};

type MtgjsonSetResponse = {
  data: {
    code: string;
    name: string;
    cards?: MtgjsonCard[];
    booster?: Record<string, MtgjsonBoosterDef>;
    sealedProduct?: MtgjsonSealedEntry[];
  };
};

type SealedProductRow = {
  id: string;
  sku_key: string;
  set_code: string;
  title: string;
  product_line: string;
  is_container: boolean;
};

const VALID_FINISH_KINDS = new Set([
  "nonfoil",
  "traditional",
  "etched",
  "galaxy",
  "surge",
  "fractured",
  "halo",
  "gilded",
  "neon_ink",
  "pattern_foil",
  "double_rainbow",
  "confetti",
  "oil_slick",
  "textured",
  "raised_foil",
  "ripple",
  "first_place",
  "silver_scroll",
]);

function runPsql(sql: string, quiet = true): string {
  const args = [
    "exec",
    "-i",
    "supabase_db_spellwake-application-local",
    "psql",
    "-U",
    "postgres",
    "-d",
    "postgres",
    "-v",
    "ON_ERROR_STOP=1",
    ...(quiet ? ["-t", "-A"] : []),
  ];
  const res = spawnSync("docker", args, {
    input: sql,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (res.status !== 0) {
    throw new Error(`psql failed (${res.status}): ${res.stderr || res.stdout}`);
  }
  return res.stdout;
}

function sqlLiteral(val: string): string {
  return `'${val.replace(/'/g, "''")}'`;
}

/** Detect the most specific Spellwake v3 foil treatment from sheet key + card promoTypes. */
function resolveSheetFinishKind(
  sheetKey: string,
  sheet: MtgjsonSheet,
  sampleCards: MtgjsonCard[],
): string {
  const lower = sheetKey.toLowerCase();
  const isFoil =
    Boolean(sheet.foil) ||
    lower.includes("foil") ||
    lower.includes("etched") ||
    lower.includes("textured") ||
    lower.includes("gilded") ||
    lower.includes("halo") ||
    lower.includes("galaxy") ||
    lower.includes("surge") ||
    lower.includes("confetti") ||
    lower.includes("fractured") ||
    lower.includes("raised") ||
    lower.includes("ripple") ||
    lower.includes("oilslick") ||
    lower.includes("oil_slick") ||
    lower.includes("neonink") ||
    lower.includes("neon_ink") ||
    lower.includes("doublerainbow") ||
    lower.includes("silverscroll") ||
    lower.includes("firstplace");

  if (!isFoil) return "nonfoil";

  const promoSet = new Set<string>();
  for (const c of sampleCards) {
    for (const p of c.promoTypes ?? []) promoSet.add(p.toLowerCase());
  }

  if (lower.includes("etched") || promoSet.has("etched")) return "etched";
  if (lower.includes("fractured") || promoSet.has("fracturefoil")) return "fractured";
  if (lower.includes("textured") || promoSet.has("textured")) return "textured";
  if (lower.includes("raised") || promoSet.has("raisedfoil")) return "raised_foil";
  if (lower.includes("galaxy") || promoSet.has("galaxyfoil")) return "galaxy";
  if (lower.includes("surge") || promoSet.has("surgefoil")) return "surge";
  if (lower.includes("halo") || promoSet.has("halofoil")) return "halo";
  if (lower.includes("gilded") || promoSet.has("gilded")) return "gilded";
  if (lower.includes("confetti") || promoSet.has("confettifoil")) return "confetti";
  if (lower.includes("oilslick") || lower.includes("oil_slick") || promoSet.has("oilslick"))
    return "oil_slick";
  if (lower.includes("doublerainbow") || promoSet.has("doublerainbow")) return "double_rainbow";
  if (lower.includes("ripple") || promoSet.has("ripplefoil")) return "ripple";
  if (lower.includes("firstplace") || promoSet.has("firstplacefoil")) return "first_place";
  if (lower.includes("silverscroll") || promoSet.has("silverscroll")) return "silver_scroll";
  if (lower.includes("neon") || [...promoSet].some((p) => p.startsWith("neonink")))
    return "neon_ink";
  if (
    promoSet.has("stepandcompleat") ||
    promoSet.has("manafoil") ||
    promoSet.has("dragonscale")
  ) {
    return "pattern_foil";
  }
  return "traditional";
}

/**
 * Assign exact per-product-line physical pack order chapter (0..12) for a sheet key.
 * Different product lines (Draft, Play, Set, Collector, Promo, Tournament) have
 * genuinely different physical pack collation orders.
 */
function resolveRevealChapter(
  productLine: string,
  sheetKey: string,
  isFoil: boolean,
): number {
  const k = sheetKey.toLowerCase();
  const isLand = k.includes("land") || k.includes("basic");
  const isCommon = k.includes("common") && !k.includes("uncommon");
  const isUncommon = k.includes("uncommon");
  const isRareMythic =
    k.includes("rare") || k.includes("mythic") || k.endsWith("rm") || k.includes("rm");
  const isShowcaseOrFun =
    k.includes("showcase") ||
    k.includes("borderless") ||
    k.includes("extended") ||
    k.includes("retro") ||
    k.includes("commander") ||
    k.includes("boosterfun") ||
    k.includes("headturner") ||
    k.includes("serialized") ||
    k.includes("textured") ||
    k.includes("specialguest") ||
    k.includes("guest");
  const isList = k.includes("list") || k.includes("specialguest");
  const isWildcard = k.includes("wildcard");
  const isReprintOrBonus =
    k.includes("reprint") ||
    k.includes("bonus") ||
    k.includes("archive") ||
    k.includes("enchanting") ||
    k.includes("breaking") ||
    k.includes("bigscore") ||
    k.includes("multiverse") ||
    k.includes("timeshifted") ||
    k.includes("dfc") ||
    k.includes("lesson");

  if (productLine === "collector_booster") {
    // Collector Booster physical order:
    // Foil Commons -> Foil Uncommons -> Foil Land -> Foil Rare/Mythic ->
    // Nonfoil Booster Fun / Retro / Commander / Extended -> Foil Retro/Commander C/U ->
    // Nonfoil Showcase R/M -> Foil Showcase / Textured / Serialized Finale!
    if (isCommon && isFoil) return 0;
    if (isCommon) return 0;
    if (isUncommon && isFoil) return 1;
    if (isUncommon) return 1;
    if (isLand) return 2;
    if (isFoil && isRareMythic && !isShowcaseOrFun) return 3;
    if (!isFoil && isShowcaseOrFun && !isRareMythic) return 4;
    if (isFoil && isShowcaseOrFun && !isRareMythic) return 5;
    if (!isFoil && (isShowcaseOrFun || isRareMythic)) return 6;
    if (k.includes("serialized") || k.includes("textured") || k.includes("fractured")) return 8;
    return 7;
  }

  if (productLine === "play_booster") {
    // Play Booster physical order:
    // Commons -> Special Guest / The List -> Uncommons -> Bonus/Reprint -> Wildcards -> Rare/Mythic -> Foil -> Land
    if (isCommon && !isFoil) return 0;
    if (isList && !isFoil) return 1;
    if (isUncommon && !isFoil) return 2;
    if (isReprintOrBonus && !isFoil) return 3;
    if (isWildcard && !isFoil) return 4;
    if (isRareMythic && !isFoil) return 5;
    if (isFoil && !isLand) return 6;
    if (isLand) return 7;
    return isFoil ? 6 : 4;
  }

  if (productLine === "set_booster") {
    // Set Booster physical order:
    // Land -> Connected Commons -> Connected Uncommons -> Head-Turner/Showcase -> Wildcards -> Rare/Mythic -> Foil -> The List
    if (isLand) return 0;
    if (isCommon && !isFoil) return 1;
    if (isUncommon && !isFoil) return 2;
    if (isShowcaseOrFun && !isFoil && !isRareMythic) return 3;
    if (isWildcard && !isFoil) return 4;
    if (isRareMythic && !isFoil) return 5;
    if (isFoil) return 6;
    if (isList) return 7;
    return 4;
  }

  if (productLine === "promo_pack" || productLine === "prerelease_pack") {
    if (isCommon) return 0;
    if (isUncommon) return 1;
    if (isRareMythic && !isFoil) return 2;
    return 3;
  }

  // Classic & modern Draft Boosters + Tournament Packs:
  // Commons -> Uncommons -> Rare/Mythic -> Bonus/DFC/Archive -> Foil -> Basic Land
  if (isCommon && !isFoil) return 0;
  if (isUncommon && !isFoil) return 1;
  if (isRareMythic && !isFoil) return 2;
  if (isReprintOrBonus && !isFoil) return 3;
  if (isFoil && !isLand) return 4;
  if (isLand) return 5;
  return isFoil ? 4 : 3;
}

/** Pick the matching MTGJSON booster key for one `app.sealed_product` row. */
function matchBoosterKey(
  sp: SealedProductRow,
  availableKeys: string[],
): string | null {
  const keys = new Set(availableKeys);
  const sku = sp.sku_key.toLowerCase();
  const title = sp.title.toLowerCase();

  if (sku.includes("collector") && sku.includes("sample")) {
    return keys.has("collector-sample") ? "collector-sample" : null;
  }
  if (sp.product_line === "collector_booster" || sku.includes("collector")) {
    if (keys.has("collector")) return "collector";
    if (keys.has("collector-jp")) return "collector-jp";
    return null;
  }
  if (sku.includes("promo") || sp.product_line === "promo_pack") {
    if (keys.has("promo")) return "promo";
    return null;
  }
  if (sku.includes("prerelease") || sp.product_line === "prerelease_pack") {
    if (keys.has("prerelease")) return "prerelease";
    return null;
  }
  if (sp.product_line === "set_booster" || sku.includes("set-booster")) {
    if (keys.has("set")) return "set";
    return null;
  }
  if (sp.product_line === "play_booster") {
    if (sku.includes("value-booster") || sku.includes("nightmare")) return null;
    if (keys.has("play")) return "play";
    if (keys.has("default")) return "default";
    return null;
  }
  if (sp.product_line === "draft_booster") {
    if (keys.has("draft")) return "draft";
    if (keys.has("default")) return "default";
    return null;
  }
  if (sp.product_line === "tournament_pack" && keys.has("tournament")) {
    return "tournament";
  }
  if (sp.product_line === "jumpstart_booster" && keys.has("jumpstart")) {
    return "jumpstart";
  }
  if (sp.product_line === "theme_booster") {
    const themeKey = availableKeys.find((k) => k.startsWith("theme"));
    return themeKey ?? null;
  }
  if (title.includes("booster") && keys.has("default")) return "default";
  return null;
}

const companionCardCache = new Map<string, Map<string, MtgjsonCard>>();

async function loadCompanionCards(code: string): Promise<Map<string, MtgjsonCard>> {
  const upper = code.toUpperCase();
  const cached = companionCardCache.get(upper);
  if (cached) return cached;
  const map = new Map<string, MtgjsonCard>();
  try {
    const res = await fetch(
      `https://mtgjson.com/api/v5/${encodeURIComponent(upper)}.json`,
      { headers: { "User-Agent": "Spellwake-Collation-Sync/1.0" } },
    );
    if (res.ok) {
      const data = ((await res.json()) as MtgjsonSetResponse).data;
      for (const c of data.cards ?? []) map.set(c.uuid, c);
    }
  } catch {
    // Best-effort companion set fetch.
  }
  companionCardCache.set(upper, map);
  return map;
}

async function syncSet(
  setCode: string,
  products: SealedProductRow[],
  printingByScryfallFinish: Map<string, string>,
  printingByScryfallAny: Map<string, string>,
): Promise<{ syncedProducts: number; syncedSheets: number }> {
  const url = `https://mtgjson.com/api/v5/${encodeURIComponent(setCode)}.json`;
  const res = await fetch(url, {
    headers: { "User-Agent": "Spellwake-Collation-Sync/1.0" },
  });
  if (!res.ok) {
    console.warn(`  [skip] ${setCode}: MTGJSON HTTP ${res.status}`);
    return { syncedProducts: 0, syncedSheets: 0 };
  }
  const payload = (await res.json()) as MtgjsonSetResponse;
  const boosterMap = payload.data.booster ?? {};
  const availableKeys = Object.keys(boosterMap);
  if (availableKeys.length === 0) {
    return { syncedProducts: 0, syncedSheets: 0 };
  }

  const cardByUuid = new Map<string, MtgjsonCard>();
  for (const c of payload.data.cards ?? []) {
    cardByUuid.set(c.uuid, c);
  }
  companionCardCache.set(setCode.toUpperCase(), cardByUuid);

  const explicitPackCodeByTitle = new Map<string, string>();
  for (const entry of payload.data.sealedProduct ?? []) {
    const packCode = entry.contents?.pack?.[0]?.code;
    if (packCode && boosterMap[packCode]) {
      explicitPackCodeByTitle.set(entry.name.trim().toLowerCase(), packCode);
    }
  }

  let syncedProducts = 0;
  let syncedSheets = 0;
  const sqlStatements: string[] = [];

  for (const sp of products) {
    const explicitKey = explicitPackCodeByTitle.get(sp.title.trim().toLowerCase());
    const boosterKey = explicitKey ?? matchBoosterKey(sp, availableKeys);
    if (!boosterKey) continue;
    const def = boosterMap[boosterKey];
    if (!def || !def.boosters?.length || !def.sheets) continue;

    // Hydrate any cross-set cards referenced via def.sourceSetCodes (e.g. SPG, PIP, WHO, DBL).
    for (const srcCode of def.sourceSetCodes ?? []) {
      if (srcCode.toUpperCase() === setCode.toUpperCase()) continue;
      const companion = await loadCompanionCards(srcCode);
      for (const [u, c] of companion) {
        if (!cardByUuid.has(u)) cardByUuid.set(u, c);
      }
    }

    // Resolve each sheet's entries against our app.card_printing table.
    const validSheetMeta = new Map<
      string,
      {
        finishKind: string;
        isFoil: boolean;
        chapter: number;
        entries: Array<{ printingId: string; weight: number }>;
        totalWeight: number;
        isFixed: boolean;
        balanceColors: boolean;
        allowDuplicates: boolean;
      }
    >();

    for (const [sheetKey, sheet] of Object.entries(def.sheets)) {
      const sampleCards: MtgjsonCard[] = [];
      for (const uuid of Object.keys(sheet.cards).slice(0, 12)) {
        const c = cardByUuid.get(uuid);
        if (c) sampleCards.push(c);
      }
      const finishKind = resolveSheetFinishKind(sheetKey, sheet, sampleCards);
      const safeFinish = VALID_FINISH_KINDS.has(finishKind) ? finishKind : "nonfoil";
      const isFoil = safeFinish !== "nonfoil";
      const chapter = resolveRevealChapter(sp.product_line, sheetKey, isFoil);

      const entriesMap = new Map<string, number>();
      for (const [uuid, weight] of Object.entries(sheet.cards)) {
        const card = cardByUuid.get(uuid);
        const scryId = card?.identifiers?.scryfallId?.toLowerCase();
        if (!scryId) continue;
        const printingId =
          printingByScryfallFinish.get(`${scryId}:${isFoil ? "foil" : "nonfoil"}`) ??
          printingByScryfallAny.get(scryId);
        if (!printingId) continue;
        const w = Math.max(1, Math.round(Number(weight) || 1));
        entriesMap.set(printingId, (entriesMap.get(printingId) ?? 0) + w);
      }

      if (entriesMap.size === 0) continue;
      const entries = [...entriesMap.entries()]
        .sort((a, b) => a[0].localeCompare(b[0]))
        .map(([printingId, weight]) => ({ printingId, weight }));
      const totalWeight = entries.reduce((sum, e) => sum + e.weight, 0);

      validSheetMeta.set(sheetKey, {
        finishKind: safeFinish,
        isFoil,
        chapter,
        entries,
        totalWeight,
        isFixed: Boolean(sheet.fixed),
        balanceColors: Boolean(sheet.balanceColors),
        allowDuplicates: Boolean(sheet.allowDuplicates),
      });
    }

    // Build ordered variant slots for every booster variant whose sheets all resolved.
    const variants: Array<{
      weight: number;
      slots: Array<{ sheetKey: string; count: number; chapter: number }>;
    }> = [];

    for (const variant of def.boosters) {
      const slots: Array<{ sheetKey: string; count: number; chapter: number }> = [];
      let allResolved = true;
      for (const [sheetKey, count] of Object.entries(variant.contents)) {
        if (!count || count <= 0) continue;
        const meta = validSheetMeta.get(sheetKey);
        if (!meta) {
          // Skip unmapped bonus/list sheets only if non-essential; keep core slots intact
          // so we don't drop the whole variant if an out-of-set List card isn't in this set JSON.
          allResolved = false;
          continue;
        }
        slots.push({ sheetKey, count, chapter: meta.chapter });
      }
      if (slots.length === 0) continue;
      // Sort slots in exact product-line reveal chapter order, preserving deterministic sheetKey tiebreak.
      slots.sort((a, b) => a.chapter - b.chapter || a.sheetKey.localeCompare(b.sheetKey));
      if (allResolved || slots.reduce((s, x) => s + x.count, 0) >= 8) {
        variants.push({
          weight: Math.max(1, Math.round(Number(variant.weight) || 1)),
          slots,
        });
      }
    }

    if (variants.length === 0) continue;

    // Emit SQL upserts for sheets + booster_config_json.
    for (const [sheetKey, meta] of validSheetMeta.entries()) {
      sqlStatements.push(`
        INSERT INTO app.sealed_product_sheet (
          sealed_product_id, sheet_key, entries_json, total_weight,
          is_foil, finish_kind, is_fixed, balance_colors, allow_duplicates, reveal_chapter
        ) VALUES (
          ${sqlLiteral(sp.id)}::uuid,
          ${sqlLiteral(sheetKey)},
          ${sqlLiteral(JSON.stringify(meta.entries))}::jsonb,
          ${meta.totalWeight},
          ${meta.isFoil ? "true" : "false"},
          ${sqlLiteral(meta.finishKind)},
          ${meta.isFixed ? "true" : "false"},
          ${meta.balanceColors ? "true" : "false"},
          ${meta.allowDuplicates ? "true" : "false"},
          ${meta.chapter}
        )
        ON CONFLICT (sealed_product_id, sheet_key) DO UPDATE SET
          entries_json = EXCLUDED.entries_json,
          total_weight = EXCLUDED.total_weight,
          is_foil = EXCLUDED.is_foil,
          finish_kind = EXCLUDED.finish_kind,
          is_fixed = EXCLUDED.is_fixed,
          balance_colors = EXCLUDED.balance_colors,
          allow_duplicates = EXCLUDED.allow_duplicates,
          reveal_chapter = EXCLUDED.reveal_chapter;
      `);
      syncedSheets += 1;
    }

    const boosterConfig = {
      boosterKey,
      totalWeight: variants.reduce((sum, v) => sum + v.weight, 0),
      variants,
    };
    sqlStatements.push(`
      UPDATE app.sealed_product
      SET booster_config_json = ${sqlLiteral(JSON.stringify(boosterConfig))}::jsonb
      WHERE id = ${sqlLiteral(sp.id)}::uuid;
    `);
    syncedProducts += 1;
  }

  if (sqlStatements.length > 0) {
    runPsql(`BEGIN;\n${sqlStatements.join("\n")}\nCOMMIT;`);
  }
  return { syncedProducts, syncedSheets };
}

async function main() {
  const args = process.argv.slice(2);
  const setsArg = args.find((a) => a.startsWith("--sets="));
  const useBoosterProducts = args.includes("--booster-products");
  const useAll = args.includes("--all");
  const useMissingOnly = args.includes("--missing-only");

  let targetSetCodes: string[] = [];
  if (setsArg) {
    targetSetCodes = setsArg
      .slice("--sets=".length)
      .split(",")
      .map((s) => s.trim().toUpperCase())
      .filter(Boolean);
  } else if (useMissingOnly) {
    const out = runPsql(`
      SELECT DISTINCT upper(set_code)
      FROM app.sealed_product
      WHERE active
        AND NOT is_container
        AND authored_contents_json IS NULL
        AND booster_config_json IS NULL
      ORDER BY 1;
    `);
    targetSetCodes = out.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
  } else if (useBoosterProducts) {
    const out = runPsql(`
      SELECT DISTINCT upper(cs.code)
      FROM app.booster_product bp
      JOIN app.card_set cs ON cs.id = bp.set_id
      ORDER BY 1;
    `);
    targetSetCodes = out.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
  } else if (useAll) {
    const out = runPsql(`
      SELECT DISTINCT upper(set_code)
      FROM app.sealed_product
      WHERE active AND NOT is_container
      ORDER BY 1;
    `);
    targetSetCodes = out.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
  } else {
    console.error("Pass --sets=CHK,MH3,... or --booster-products or --all");
    process.exit(1);
  }

  console.log(`Target sets: ${targetSetCodes.length}`);

  // Load sealed_product rows for target sets.
  const spJson = runPsql(`
    SELECT COALESCE(jsonb_agg(row_to_json(t)), '[]'::jsonb)::text
    FROM (
      SELECT id, sku_key, upper(set_code) AS set_code, title, product_line, is_container
      FROM app.sealed_product
      WHERE active AND NOT is_container
        AND upper(set_code) = ANY(ARRAY[${targetSetCodes.map(sqlLiteral).join(",")}])
      ORDER BY set_code, sku_key
    ) t;
  `).trim();
  const sealedProducts = JSON.parse(spJson) as SealedProductRow[];
  const productsBySet = new Map<string, SealedProductRow[]>();
  for (const sp of sealedProducts) {
    const list = productsBySet.get(sp.set_code) ?? [];
    list.push(sp);
    productsBySet.set(sp.set_code, list);
  }

  // Load app.printing scryfall UUID -> printing_id map.
  console.log("Loading app.printing scryfall ID map from Postgres...");
  const printingOut = runPsql(`
    SELECT id::text || '|' || lower(external_printing_ref) || '|' || lower(finish)
    FROM app.printing
    WHERE external_printing_ref IS NOT NULL;
  `);
  const printingByScryfallFinish = new Map<string, string>();
  const printingByScryfallAny = new Map<string, string>();
  for (const line of printingOut.split(/\r?\n/)) {
    if (!line) continue;
    const [id, rawRef, finish] = line.split("|");
    if (!id || !rawRef) continue;
    const scryId = rawRef.replace(/^scryfall:/, "");
    const isFoil = finish !== "nonfoil" && finish !== "non-foil";
    printingByScryfallFinish.set(`${scryId}:${isFoil ? "foil" : "nonfoil"}`, id);
    if (!printingByScryfallAny.has(scryId) || !isFoil) {
      printingByScryfallAny.set(scryId, id);
    }
  }
  console.log(`Loaded ${printingByScryfallAny.size} unique Scryfall printings.`);

  let totalProducts = 0;
  let totalSheets = 0;
  for (const code of targetSetCodes) {
    const prods = productsBySet.get(code) ?? [];
    if (prods.length === 0) continue;
    const { syncedProducts, syncedSheets } = await syncSet(
      code,
      prods,
      printingByScryfallFinish,
      printingByScryfallAny,
    );
    totalProducts += syncedProducts;
    totalSheets += syncedSheets;
    if (syncedProducts > 0) {
      console.log(`  [ok] ${code}: ${syncedProducts} sealed products, ${syncedSheets} sheets`);
    }
  }

  // Link app.booster_product.sealed_product_id to the primary matching sealed_product.
  runPsql(`
    UPDATE app.booster_product bp
    SET sealed_product_id = matched.sp_id
    FROM (
      SELECT DISTINCT ON (bp2.id)
        bp2.id AS bp_id,
        sp.id AS sp_id
      FROM app.booster_product bp2
      JOIN app.card_set cs ON cs.id = bp2.set_id
      JOIN app.sealed_product sp
        ON sp.active
        AND NOT sp.is_container
        AND sp.booster_config_json IS NOT NULL
        AND upper(sp.set_code) = upper(cs.code)
        AND sp.sku_key NOT LIKE '%promo%'
        AND sp.sku_key NOT LIKE '%sample%'
        AND sp.sku_key NOT LIKE '%value%'
        AND sp.sku_key NOT LIKE '%nightmare%'
        AND (
          (lower(bp2.name) LIKE '%play booster%' AND sp.product_line = 'play_booster')
          OR (lower(bp2.name) LIKE '%collector booster%' AND sp.product_line = 'collector_booster')
          OR (lower(bp2.name) LIKE '%set booster%' AND sp.product_line = 'set_booster')
          OR (lower(bp2.name) LIKE '%draft booster%' AND sp.product_line = 'draft_booster')
          OR (lower(bp2.name) LIKE '%booster pack%' AND sp.product_line IN ('draft_booster', 'play_booster'))
        )
      ORDER BY bp2.id,
        CASE WHEN sp.sku_key LIKE '%-booster-pack' THEN 0 ELSE 1 END,
        sp.sku_key
    ) matched
    WHERE bp.id = matched.bp_id;
  `);

  const linkedCount = runPsql(`
    SELECT count(*) FROM app.booster_product WHERE sealed_product_id IS NOT NULL;
  `).trim();

  console.log(
    `\nDone! Synced ${totalProducts} sealed products (${totalSheets} sheets). Linked ${linkedCount} booster_products to real per-set MTGJSON collation.`,
  );
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});

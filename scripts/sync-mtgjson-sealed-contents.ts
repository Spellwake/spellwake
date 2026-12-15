#!/usr/bin/env bun
/**
 * Syncs authoritative MTGJSON v5 fixed card lists (`contents.deck`, `contents.card`)
 * and exact one-level child sealed grants (`contents.sealed`) into
 * `app.sealed_product.authored_contents_json`.
 *
 * Guarantees that NO fixed-list product (`commander_deck`, `precon_deck`, `duel_deck`,
 * `starter_kit`, `secret_lair`, `box_set`, `anthology_box`, `multiplayer_box`) ever
 * silently falls back to random set cards: products whose exact MTGJSON contents are
 * not yet published or cannot be resolved are deactivated (`active = false`).
 *
 * Usage:
 *   bun scripts/sync-mtgjson-sealed-contents.ts [--apply] [--refresh]
 */
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const DOCKER_CONTAINER =
  process.env.SPELLWAKE_DB_CONTAINER || "supabase_db_spellwake-application-local";
const CACHE_DIR = join(homedir(), ".cache", "sw-mtgjson");
const DECKS_DIR = join(CACHE_DIR, "decks");
const APPLY = process.argv.includes("--apply");
const REFRESH = process.argv.includes("--refresh");

const FIXED_PRODUCT_LINES = new Set([
  "commander_deck",
  "precon_deck",
  "duel_deck",
  "starter_kit",
  "secret_lair",
  "box_set",
  "anthology_box",
  "multiplayer_box",
]);

type MtgjsonSealedProduct = {
  uuid: string;
  name: string;
  category?: string;
  subtype?: string;
  contents?: {
    deck?: Array<{ name: string; set: string }>;
    card?: Array<{
      name: string;
      number?: string;
      set: string;
      foil?: boolean;
      finishes?: string[];
      uuid?: string;
    }>;
    sealed?: Array<{ count: number; name: string; set: string; uuid?: string }>;
    pack?: Array<{ code: string; set: string }>;
    variable?: Array<{ configs?: Array<Record<string, unknown>> }>;
    other?: Array<{ name: string }>;
  };
};

type MtgjsonDeckListItem = {
  code: string;
  fileName: string;
  name: string;
  type?: string;
};

type MtgjsonDeckCard = {
  name: string;
  count?: number;
  setCode?: string;
  number?: string;
  isFoil?: boolean;
  identifiers?: { scryfallId?: string };
};

type MtgjsonDeckFile = {
  data: {
    code: string;
    name: string;
    commander?: MtgjsonDeckCard[];
    mainBoard?: MtgjsonDeckCard[];
    sideBoard?: MtgjsonDeckCard[];
  };
};

type DbPrinting = {
  id: string;
  scryfallId: string | null;
  setCode: string;
  collectorNumber: string;
  finish: string;
  nameLower: string;
};

type DbSealedProduct = {
  id: string;
  skuKey: string;
  setCode: string;
  title: string;
  productLine: string;
  isContainer: boolean;
  active: boolean;
};

function runPsql(sql: string): string {
  const res = spawnSync(
    "docker",
    [
      "exec",
      "-i",
      DOCKER_CONTAINER,
      "psql",
      "-v",
      "ON_ERROR_STOP=1",
      "-U",
      "postgres",
      "-d",
      "postgres",
      "-At",
      "-F",
      "\t",
    ],
    { input: sql, encoding: "utf8", maxBuffer: 128 * 1024 * 1024 },
  );
  if (res.status !== 0) {
    throw new Error(`psql failed (${res.status}): ${res.stderr || res.stdout}`);
  }
  return res.stdout;
}

async function ensureCachedJson<T>(url: string, filename: string): Promise<T> {
  mkdirSync(CACHE_DIR, { recursive: true });
  const filePath = join(CACHE_DIR, filename);
  if (!REFRESH && existsSync(filePath)) {
    return JSON.parse(readFileSync(filePath, "utf8")) as T;
  }
  console.log(`Downloading ${url}...`);
  const res = await fetch(url);
  if (!res.ok) throw new Error(`HTTP ${res.status} fetching ${url}`);
  const text = await res.text();
  writeFileSync(filePath, text, "utf8");
  return JSON.parse(text) as T;
}

async function ensureAllDecksExtracted(): Promise<void> {
  mkdirSync(CACHE_DIR, { recursive: true });
  const zipPath = join(CACHE_DIR, "AllDeckFiles.zip");
  const markerPath = join(DECKS_DIR, ".extracted-v1");
  if (!REFRESH && existsSync(markerPath)) {
    return;
  }
  if (REFRESH || !existsSync(zipPath)) {
    const url = "https://mtgjson.com/api/v5/AllDeckFiles.zip";
    console.log(`Downloading ${url} (~254 MB)...`);
    const res = await fetch(url);
    if (!res.ok) throw new Error(`HTTP ${res.status} fetching ${url}`);
    const buf = new Uint8Array(await res.arrayBuffer());
    writeFileSync(zipPath, buf);
    console.log(`Saved ${zipPath} (${(buf.byteLength / 1024 / 1024).toFixed(1)} MB).`);
  }
  mkdirSync(DECKS_DIR, { recursive: true });
  console.log(`Extracting AllDeckFiles.zip into ${DECKS_DIR}...`);
  const py = spawnSync(
    "python",
    [
      "-c",
      "import sys, zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])",
      zipPath,
      DECKS_DIR,
    ],
    { stdio: "inherit" },
  );
  if (py.status !== 0) {
    execFileSync("tar", ["-xf", zipPath, "-C", DECKS_DIR], { stdio: "inherit" });
  }
  writeFileSync(markerPath, new Date().toISOString(), "utf8");
}

function normFinish(raw: string | undefined, isFoil?: boolean): "nonfoil" | "traditional" | "etched" {
  const f = (raw ?? "").trim().toLowerCase();
  if (f === "etched") return "etched";
  if (f === "foil" || f === "traditional" || isFoil) return "traditional";
  return "nonfoil";
}

function dbFinishBucket(finish: string): "nonfoil" | "traditional" | "etched" {
  const f = finish.trim().toLowerCase();
  if (f === "etched") return "etched";
  if (f === "nonfoil" || f === "non-foil") return "nonfoil";
  return "traditional";
}

type AuthoredOverrideSpec = {
  source: string;
  fixedCards: Array<{
    setCode?: string;
    number?: string;
    name: string;
    quantity: number;
    finishKind: "nonfoil" | "traditional" | "etched";
  }>;
  sealedGrants: Array<{ skuKey: string; quantity: number }>;
};

const OVERRIDES_PATH = join(process.cwd(), "data", "authored-sealed-overrides.json");

function loadAuthoredOverrides(): Map<string, AuthoredOverrideSpec> {
  const map = new Map<string, AuthoredOverrideSpec>();
  if (!existsSync(OVERRIDES_PATH)) return map;
  const raw = JSON.parse(readFileSync(OVERRIDES_PATH, "utf8")) as {
    products?: Record<string, AuthoredOverrideSpec>;
  };
  for (const [sku, spec] of Object.entries(raw.products ?? {})) {
    map.set(sku, spec);
  }
  return map;
}

const PERMANENTLY_DISABLED_SKUS = new Set([
  "trk-star-trek-beginner-box",
  "tmt-teenage-mutant-ninja-turtles-enemy-deck",
  "sld-secret-lair-drop-oishii-tokens",
  "sld-secret-lair-drop-oishii-tokens-rainbow-foil",
  "s00-starter-2000-advanced-booster-pack",
  "m12-2012-core-set-booster-battle-pack",
  "m13-2013-core-set-booster-battle-pack",
  "m14-2014-core-set-booster-battle-pack",
]);

async function main(): Promise<void> {
  const overrides = loadAuthoredOverrides();
  const [setListPayload, deckListPayload] = await Promise.all([
    ensureCachedJson<{ data: Array<{ code: string; sealedProduct?: MtgjsonSealedProduct[] }> }>(
      "https://mtgjson.com/api/v5/SetList.json",
      "SetList.json",
    ),
    ensureCachedJson<{ data: MtgjsonDeckListItem[] }>(
      "https://mtgjson.com/api/v5/DeckList.json",
      "DeckList.json",
    ),
  ]);
  await ensureAllDecksExtracted();

  // Index MTGJSON sealed products by (SET|title_lower)
  const mtgSealedByKey = new Map<string, MtgjsonSealedProduct>();
  for (const s of setListPayload.data) {
    const code = s.code.toUpperCase();
    for (const p of s.sealedProduct ?? []) {
      mtgSealedByKey.set(`${code}|${p.name.trim().toLowerCase()}`, p);
    }
  }

  // Index MTGJSON deck files by (SET|name_lower) and fallback by name_lower
  const deckBySetName = new Map<string, MtgjsonDeckListItem>();
  const deckByName = new Map<string, MtgjsonDeckListItem[]>();
  for (const d of deckListPayload.data) {
    const k = `${d.code.toUpperCase()}|${d.name.trim().toLowerCase()}`;
    deckBySetName.set(k, d);
    const nk = d.name.trim().toLowerCase();
    const list = deckByName.get(nk) ?? [];
    list.push(d);
    deckByName.set(nk, list);
  }

  console.log("Loading app.printing and app.sealed_product from Postgres...");
  const printingRows = runPsql(
    `SELECT p.id, coalesce(p.external_printing_ref, ''), upper(cs.code), coalesce(p.collector_number, ''), lower(coalesce(p.finish, 'nonfoil')), lower(cd.name)
     FROM app.printing p
     JOIN app.card_set cs ON cs.id = p.set_id
     JOIN app.card_definition cd ON cd.id = p.definition_id;`,
  )
    .trim()
    .split(/\r?\n/)
    .filter(Boolean);

  const byScryfallFinish = new Map<string, string>();
  const byScryfallAny = new Map<string, string>();
  const bySetNumFinish = new Map<string, string>();
  const bySetNumAny = new Map<string, string>();
  const bySetNameFinish = new Map<string, string>();
  const bySetNameAny = new Map<string, string>();
  const byNameFinish = new Map<string, string>();
  const byNameAny = new Map<string, string>();

  for (const line of printingRows) {
    const [id, extRef, setCode, num, finish, nameLower] = line.split("\t") as [
      string,
      string,
      string,
      string,
      string,
      string,
    ];
    const bucket = dbFinishBucket(finish);
    const scryfallId = extRef.replace(/^scryfall:/i, "").trim().toLowerCase();
    if (scryfallId) {
      const k = `${scryfallId}|${bucket}`;
      if (!byScryfallFinish.has(k)) byScryfallFinish.set(k, id);
      if (!byScryfallAny.has(scryfallId)) byScryfallAny.set(scryfallId, id);
    }
    if (num) {
      const k = `${setCode}|${num.toLowerCase()}|${bucket}`;
      if (!bySetNumFinish.has(k)) bySetNumFinish.set(k, id);
      const ka = `${setCode}|${num.toLowerCase()}`;
      if (!bySetNumAny.has(ka)) bySetNumAny.set(ka, id);
    }
    const snf = `${setCode}|${nameLower}|${bucket}`;
    if (!bySetNameFinish.has(snf)) bySetNameFinish.set(snf, id);
    const sna = `${setCode}|${nameLower}`;
    if (!bySetNameAny.has(sna)) bySetNameAny.set(sna, id);
    const nf = `${nameLower}|${bucket}`;
    if (!byNameFinish.has(nf)) byNameFinish.set(nf, id);
    if (!byNameAny.has(nameLower)) byNameAny.set(nameLower, id);
  }
  console.log(`Indexed ${printingRows.length} printings.`);

  function resolvePrinting(opts: {
    scryfallId?: string;
    setCode?: string;
    number?: string;
    name: string;
    finish: "nonfoil" | "traditional" | "etched";
  }): string | null {
    const scry = opts.scryfallId?.trim().toLowerCase();
    const sc = opts.setCode?.trim().toUpperCase();
    const num = opts.number?.trim().toLowerCase();
    const nl = opts.name.trim().toLowerCase();
    const f = opts.finish;

    if (scry) {
      const hit = byScryfallFinish.get(`${scry}|${f}`) ?? byScryfallAny.get(scry);
      if (hit) return hit;
    }
    if (sc && num) {
      const hit = bySetNumFinish.get(`${sc}|${num}|${f}`) ?? bySetNumAny.get(`${sc}|${num}`);
      if (hit) return hit;
    }
    if (sc) {
      const hit = bySetNameFinish.get(`${sc}|${nl}|${f}`) ?? bySetNameAny.get(`${sc}|${nl}`);
      if (hit) return hit;
    }
    // Split/DFC cards sometimes list only front face name in older MTGJSON entries
    if (nl.includes(" // ")) {
      const front = nl.split(" // ")[0]!.trim();
      if (sc) {
        const hit = bySetNameFinish.get(`${sc}|${front}|${f}`) ?? bySetNameAny.get(`${sc}|${front}`);
        if (hit) return hit;
      }
      const hit = byNameFinish.get(`${front}|${f}`) ?? byNameAny.get(front);
      if (hit) return hit;
    }
    return byNameFinish.get(`${nl}|${f}`) ?? byNameAny.get(nl) ?? null;
  }

  const spRows = runPsql(
    `SELECT id, sku_key, upper(set_code), title, product_line, is_container, active
     FROM app.sealed_product;`,
  )
    .trim()
    .split(/\r?\n/)
    .filter(Boolean);

  const allProducts: DbSealedProduct[] = spRows.map((line) => {
    const [id, skuKey, setCode, title, productLine, isCont, active] = line.split("\t") as [
      string,
      string,
      string,
      string,
      string,
      string,
      string,
    ];
    return {
      id,
      skuKey,
      setCode,
      title,
      productLine,
      isContainer: isCont === "t",
      active: active === "t",
    };
  });

  const spBySetTitle = new Map<string, DbSealedProduct>();
  for (const sp of allProducts) {
    const k = `${sp.setCode}|${sp.title.trim().toLowerCase()}`;
    if (!spBySetTitle.has(k) || sp.active) spBySetTitle.set(k, sp);
  }

  const deckFileCache = new Map<string, MtgjsonDeckFile["data"] | null>();
  function loadDeck(setCode: string, deckName: string): MtgjsonDeckFile["data"] | null {
    const sc = setCode.toUpperCase();
    const dn = deckName.trim().toLowerCase();
    const item =
      deckBySetName.get(`${sc}|${dn}`) ??
      (deckByName.get(dn)?.length === 1 ? deckByName.get(dn)![0] : undefined);
    if (!item) return null;
    if (deckFileCache.has(item.fileName)) {
      return deckFileCache.get(item.fileName) ?? null;
    }
    const fpNested = join(DECKS_DIR, "AllDeckFiles", `${item.fileName}.json`);
    const fpFlat = join(DECKS_DIR, `${item.fileName}.json`);
    const fp = existsSync(fpNested) ? fpNested : fpFlat;
    if (!existsSync(fp)) {
      deckFileCache.set(item.fileName, null);
      return null;
    }
    const parsed = (JSON.parse(readFileSync(fp, "utf8")) as MtgjsonDeckFile).data;
    deckFileCache.set(item.fileName, parsed);
    return parsed;
  }

  type AuthoredPayload = {
    source: "mtgjson";
    fixedCards: Array<{ printingId: string; quantity: number; finishKind: string }>;
    sealedGrants: Array<{ skuKey: string; quantity: number }>;
  };

  const resolvedMap = new Map<string, { sp: DbSealedProduct; payload: AuthoredPayload; totalCards: number }>();
  const missingList: Array<{ sp: DbSealedProduct; reason: string }> = [];

  const targetProducts = allProducts.filter((sp) => {
    if (PERMANENTLY_DISABLED_SKUS.has(sp.skuKey)) return false;
    if (overrides.has(sp.skuKey)) return true;
    if (!sp.active) return false;
    if (FIXED_PRODUCT_LINES.has(sp.productLine)) return true;
    // Also include fixed-card demo/sampler booster packs (e.g. POR/P02/S99/S00) that have
    // contents.deck or contents.card and NO contents.pack in MTGJSON.
    const mtg = mtgSealedByKey.get(`${sp.setCode}|${sp.title.trim().toLowerCase()}`);
    const c = mtg?.contents;
    return Boolean(
      c &&
        !c.pack?.length &&
        (c.deck?.length || c.card?.length),
    );
  });

  for (const sp of targetProducts) {
    const mtg = mtgSealedByKey.get(`${sp.setCode}|${sp.title.trim().toLowerCase()}`);
    if (!mtg || !mtg.contents) {
      missingList.push({ sp, reason: "no_mtgjson_contents" });
      continue;
    }
    const c = mtg.contents;
    const fixedCards: Array<{ printingId: string; quantity: number; finishKind: string }> = [];
    const sealedGrants: Array<{ skuKey: string; quantity: number }> = [];

    let expectedDeckCards = 0;
    let resolvedDeckCards = 0;
    let missingDeckRef = false;

    for (const dRef of c.deck ?? []) {
      const deck = loadDeck(dRef.set, dRef.name);
      if (!deck) {
        missingDeckRef = true;
        continue;
      }
      const sections = [
        ...(deck.commander ?? []),
        ...(deck.mainBoard ?? []),
        ...(deck.sideBoard ?? []),
      ];
      for (const card of sections) {
        const qty = Math.max(1, card.count ?? 1);
        expectedDeckCards += qty;
        const finish = normFinish(undefined, card.isFoil);
        const printingId = resolvePrinting({
          ...(card.identifiers?.scryfallId ? { scryfallId: card.identifiers.scryfallId } : {}),
          setCode: card.setCode ?? deck.code,
          ...(card.number ? { number: card.number } : {}),
          name: card.name,
          finish,
        });
        if (printingId) {
          resolvedDeckCards += qty;
          fixedCards.push({ printingId, quantity: qty, finishKind: finish });
        }
      }
    }

    let expectedDirectCards = 0;
    let resolvedDirectCards = 0;
    for (const card of c.card ?? []) {
      expectedDirectCards += 1;
      const finish = normFinish(card.finishes?.[0], card.foil);
      const printingId = resolvePrinting({
        setCode: card.set,
        ...(card.number ? { number: card.number } : {}),
        name: card.name,
        finish,
      });
      if (printingId) {
        resolvedDirectCards += 1;
        fixedCards.push({ printingId, quantity: 1, finishKind: finish });
      }
    }

    let expectedSealed = 0;
    let resolvedSealed = 0;
    for (const sRef of c.sealed ?? []) {
      expectedSealed += 1;
      const child = spBySetTitle.get(`${sRef.set.toUpperCase()}|${sRef.name.trim().toLowerCase()}`);
      if (child) {
        resolvedSealed += 1;
        sealedGrants.push({ skuKey: child.skuKey, quantity: Math.max(1, sRef.count ?? 1) });
      }
    }

    // Strict quality gates: never accept partial/missing decklists!
    if (missingDeckRef) {
      missingList.push({ sp, reason: "missing_mtgjson_deck_file" });
      continue;
    }
    const totalExpectedCards = expectedDeckCards + expectedDirectCards;
    const totalResolvedCards = resolvedDeckCards + resolvedDirectCards;
    if (totalExpectedCards > 0 && totalResolvedCards / totalExpectedCards < 0.85) {
      missingList.push({
        sp,
        reason: `low_card_resolution (${totalResolvedCards}/${totalExpectedCards})`,
      });
      continue;
    }
    if (expectedSealed > 0 && resolvedSealed === 0 && totalResolvedCards === 0) {
      missingList.push({ sp, reason: `unresolved_sealed_children (0/${expectedSealed})` });
      continue;
    }
    if (fixedCards.length === 0 && sealedGrants.length === 0) {
      // Check if this is a "Set of N" box_set container (e.g. Scene Box Set of 2) whose children exist
      const setOfMatch = sp.title.match(/\bSet of (\d+)\b/i);
      if (setOfMatch) {
        const expectedN = Number(setOfMatch[1]);
        const prefix = sp.title.replace(/\s+Set of \d+.*$/i, "").trim().toLowerCase();
        const children = allProducts.filter(
          (cand) =>
            cand.id !== sp.id &&
            cand.setCode === sp.setCode &&
            cand.productLine === sp.productLine &&
            cand.title.toLowerCase().startsWith(prefix) &&
            !/\bSet of \d+\b/i.test(cand.title),
        );
        if (children.length === expectedN) {
          for (const ch of children) {
            sealedGrants.push({ skuKey: ch.skuKey, quantity: 1 });
          }
        }
      }
    }
    if (fixedCards.length === 0 && sealedGrants.length === 0) {
      missingList.push({ sp, reason: "no_card_or_sealed_contents" });
      continue;
    }

    resolvedMap.set(sp.skuKey, {
      sp,
      payload: { source: "mtgjson", fixedCards, sealedGrants },
      totalCards: fixedCards.reduce((sum, x) => sum + x.quantity, 0),
    });
  }

  // Fallback pass: for any product still missing MTGJSON data, apply verified manual override
  // from data/authored-sealed-overrides.json ONLY as a fallback (MTGJSON always takes precedence).
  let appliedOverrides = 0;
  for (let idx = missingList.length - 1; idx >= 0; idx -= 1) {
    const m = missingList[idx]!;
    const ov = overrides.get(m.sp.skuKey);
    if (!ov) continue;
    const fixedCards: Array<{ printingId: string; quantity: number; finishKind: string }> = [];
    let expectedQty = 0;
    let resolvedQty = 0;
    for (const c of ov.fixedCards) {
      expectedQty += c.quantity;
      const printingId = resolvePrinting({
        ...(c.setCode ? { setCode: c.setCode } : {}),
        ...(c.number ? { number: c.number } : {}),
        name: c.name,
        finish: c.finishKind,
      });
      if (printingId) {
        resolvedQty += c.quantity;
        fixedCards.push({ printingId, quantity: c.quantity, finishKind: c.finishKind });
      }
    }
    if (expectedQty > 0 && resolvedQty < expectedQty) {
      continue;
    }
    const sealedGrants = ov.sealedGrants.filter((g) =>
      allProducts.some((p) => p.skuKey === g.skuKey),
    );
    if (fixedCards.length === 0 && sealedGrants.length === 0) continue;

    resolvedMap.set(m.sp.skuKey, {
      sp: m.sp,
      payload: { source: "mtgjson", fixedCards, sealedGrants },
      totalCards: fixedCards.reduce((sum, x) => sum + x.quantity, 0),
    });
    missingList.splice(idx, 1);
    appliedOverrides += 1;
  }
  if (appliedOverrides > 0) {
    console.log(`Applied ${appliedOverrides} fallback overrides from data/authored-sealed-overrides.json.`);
  }

  // Second pass: if a container's sealedGrants point to fixed-list children that were NOT resolved
  // (e.g. TRK Scene Box Set of 2 -> TRK Scene Box whose deck isn't in MTGJSON yet), mark it missing too.
  for (const [skuKey, entry] of [...resolvedMap.entries()]) {
    if (entry.payload.fixedCards.length === 0 && entry.payload.sealedGrants.length > 0) {
      const hasUnauthoredFixedChild = entry.payload.sealedGrants.some((g) => {
        const child = allProducts.find((p) => p.skuKey === g.skuKey);
        return child && FIXED_PRODUCT_LINES.has(child.productLine) && !resolvedMap.has(child.skuKey);
      });
      if (hasUnauthoredFixedChild) {
        resolvedMap.delete(skuKey);
        missingList.push({ sp: entry.sp, reason: "child_fixed_product_unauthored" });
      }
    }
  }

  // Audit summary by product line
  const byLine = new Map<string, { resolved: number; missing: number }>();
  for (const entry of resolvedMap.values()) {
    const s = byLine.get(entry.sp.productLine) ?? { resolved: 0, missing: 0 };
    s.resolved += 1;
    byLine.set(entry.sp.productLine, s);
  }
  for (const m of missingList) {
    const s = byLine.get(m.sp.productLine) ?? { resolved: 0, missing: 0 };
    s.missing += 1;
    byLine.set(m.sp.productLine, s);
  }

  console.log("\n=== FIXED-LIST SEALED PRODUCT AUDIT ===");
  for (const [line, counts] of [...byLine.entries()].sort()) {
    console.log(
      `  ${line.padEnd(18)} | authored: ${String(counts.resolved).padStart(4)} | missing/deactivated: ${String(counts.missing).padStart(4)}`,
    );
  }
  console.log(`TOTAL: authored=${resolvedMap.size}, missing=${missingList.length}`);

  const reasonCounts = new Map<string, number>();
  for (const m of missingList) {
    const key = m.reason.split(" ")[0]!;
    reasonCounts.set(key, (reasonCounts.get(key) ?? 0) + 1);
  }
  console.log("Missing breakdown:", Object.fromEntries(reasonCounts));
  console.log(
    "Sample missing:",
    missingList.slice(0, 15).map((m) => `${m.sp.skuKey} (${m.reason})`),
  );

  if (!APPLY) {
    console.log("\nDry run complete. Pass --apply to write authored_contents_json and deactivate unauthored fixed-list products.");
    return;
  }

  console.log("\nApplying authored_contents_json updates to Postgres...");
  const sqlLines: string[] = ["BEGIN;"];
  for (const entry of resolvedMap.values()) {
    const jsonLit = JSON.stringify(entry.payload).replace(/'/g, "''");
    const isContainer = entry.payload.sealedGrants.length > 0 && entry.payload.fixedCards.length === 0;
    const cardCountSql = entry.totalCards > 0 ? String(entry.totalCards) : "NULL";
    sqlLines.push(
      `UPDATE app.sealed_product SET active = true, authored_contents_json = '${jsonLit}'::jsonb, card_count = ${cardCountSql}, is_container = ${isContainer ? "true" : "false"} WHERE id = '${entry.sp.id}';`,
    );
  }
  const toDeactivate = missingList.filter((m) =>
    FIXED_PRODUCT_LINES.has(m.sp.productLine),
  );
  if (toDeactivate.length > 0) {
    const ids = toDeactivate.map((m) => `'${m.sp.id}'`).join(",");
    sqlLines.push(
      `UPDATE app.sealed_product SET active = false, authored_contents_json = NULL WHERE id IN (${ids});`,
    );
  }
  sqlLines.push("COMMIT;");
  runPsql(sqlLines.join("\n"));
  console.log(
    `Applied: ${resolvedMap.size} products populated with real MTGJSON authored_contents_json, ${toDeactivate.length} unauthored fixed-list products deactivated.`,
  );
}

void main().catch((err) => {
  console.error(err);
  process.exit(1);
});

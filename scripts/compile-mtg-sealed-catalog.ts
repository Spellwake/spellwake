#!/usr/bin/env bun
/**
 * Universal MTG Sealed Product Compiler & On-the-Fly Opening Harness.
 *
 * Usage:
 *   bun scripts/compile-mtg-sealed-catalog.ts --list
 *   bun scripts/compile-mtg-sealed-catalog.ts --open lea_vintage_starter_deck
 *   bun scripts/compile-mtg-sealed-catalog.ts --open fdn_master_case_6box --mode unpack_container
 *   bun scripts/compile-mtg-sealed-catalog.ts --verify-all
 *   bun scripts/compile-mtg-sealed-catalog.ts --from-mtgjson ./AllPrintings.json --out ./work/sealed-catalog
 *   bun scripts/compile-mtg-sealed-catalog.ts --fetch-mtgjson-sets FDN,MH3,LEA,NEO,ONE --out ./work/sealed-catalog
 */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  UNIVERSAL_SEALED_CATALOG,
  UNIVERSAL_SEALED_CATALOG_LIST,
  compileMtgjsonSetListToIndex,
  compileMtgjsonSetToSealedProducts,
  generateCatalogSqlSeed,
  loadLiveMtgjsonSetCatalog,
  openSealedProduct,
  type MtgjsonSetInput,
  type OpenSealedMode,
  type SealedProductDefinition,
} from "../packages/sealed-products/src/index.ts";

function parseArgs(argv: readonly string[]): Record<string, string | boolean> {
  const out: Record<string, string | boolean> = {};
  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i]!;
    if (!token.startsWith("--")) continue;
    const key = token.slice(2);
    const next = argv[i + 1];
    if (next && !next.startsWith("--")) {
      out[key] = next;
      i += 1;
    } else {
      out[key] = true;
    }
  }
  return out;
}

async function fetchSetJson(setCode: string): Promise<MtgjsonSetInput> {
  const url = `https://mtgjson.com/api/v5/${encodeURIComponent(setCode.toUpperCase())}.json`;
  const res = await fetch(url);
  if (!res.ok) {
    throw new Error(`Failed to fetch ${url} (HTTP ${res.status})`);
  }
  const payload = (await res.json()) as { data: MtgjsonSetInput };
  return payload.data;
}

async function main(): Promise<void> {
  const args = parseArgs(process.argv.slice(2));
  const outDir = typeof args.out === "string" ? args.out : "work/sealed-catalog";

  if (args["build-full-index"]) {
    const res = await fetch("https://mtgjson.com/api/v5/SetList.json", {
      headers: { "User-Agent": "SpellwakeSealedCompiler/1.0" },
    });
    if (!res.ok) {
      throw new Error(`Failed to fetch MTGJSON SetList.json (HTTP ${res.status})`);
    }
    const payload = (await res.json()) as {
      data: {
        code: string;
        name: string;
        type?: string;
        releaseDate?: string;
        sealedProduct?: MtgjsonSetInput["sealedProduct"];
      }[];
    };
    const index = compileMtgjsonSetListToIndex(payload.data);
    const targetPath =
      typeof args["index-out"] === "string"
        ? args["index-out"]
        : "apps/play/public/data/all-mtg-sealed-index.json";
    mkdirSync(join(targetPath, ".."), { recursive: true });
    writeFileSync(
      targetPath,
      JSON.stringify({
        generatedAt: new Date().toISOString(),
        source: "MTGJSON v5 SetList.json",
        totalSets: payload.data.length,
        setsWithSealedProducts: new Set(index.map((e) => e.setCode)).size,
        totalProducts: index.length,
        products: index,
      }),
      "utf8",
    );
    console.log(
      `Built full MTG sealed index: ${index.length} products across ${new Set(index.map((e) => e.setCode)).size} sets (of ${payload.data.length} total sets) -> ${targetPath}`,
    );
    return;
  }

  if (typeof args["open-live"] === "string") {
    const [setCodeRaw, skuRaw] = args["open-live"].split(":");
    if (!setCodeRaw) {
      throw new Error("Expected --open-live SET[:SKU], e.g. --open-live KLD:kld_kaladesh_prerelease_kit");
    }
    const setCatalog = await loadLiveMtgjsonSetCatalog(setCodeRaw);
    const chosenSku =
      skuRaw && setCatalog.has(skuRaw)
        ? skuRaw
        : skuRaw
          ? [...setCatalog.keys()].find((k) => k.includes(skuRaw.toLowerCase()))
          : [...setCatalog.keys()][0];
    if (!chosenSku) {
      throw new Error(
        `No SKU matching "${skuRaw ?? ""}" in set ${setCodeRaw}. Available: ${[...setCatalog.keys()].slice(0, 10).join(", ")}`,
      );
    }
    const mode: OpenSealedMode =
      args.mode === "unpack_container" ? "unpack_container" : "open_all";
    const opened = openSealedProduct(setCatalog, chosenSku, {
      mode,
      ...(typeof args.seed === "string" ? { seedHex: args.seed } : {}),
    });
    console.log(
      `Opened LIVE MTGJSON v5: ${opened.title} [${opened.skuKey}] (${opened.physicalModelKind}, ${opened.productLine})`,
    );
    console.log(
      `Packs: ${opened.packs.length} | Cards: ${opened.totalCards} | Accessories: ${opened.accessories.map((a) => a.label).join(", ") || "none"}`,
    );
    for (const pack of opened.packs.slice(0, 2)) {
      console.log(`\n  Pack #${pack.packIndex + 1}: ${pack.title} (${pack.cards.length} cards)`);
      for (const card of pack.cards) {
        const flags = [
          card.finishKind !== "nonfoil" ? card.finishKind : null,
          card.neonColor ? `neon:${card.neonColor}` : null,
          card.patternKind ? `pattern:${card.patternKind}` : null,
          card.serialNumber ? `#${card.serialNumber}` : null,
        ]
          .filter(Boolean)
          .join(", ");
        console.log(
          `    #${String(card.position).padStart(2, "0")} | ${card.rarity.padEnd(8)} | ${card.name} [${card.setCode} #${card.collectorNumber}]${flags ? ` {${flags}}` : ""}`,
        );
      }
    }
    return;
  }

  if (args.list) {
    console.log(`Built-in Universal Sealed Catalog (${UNIVERSAL_SEALED_CATALOG_LIST.length} SKUs):`);
    for (const item of UNIVERSAL_SEALED_CATALOG_LIST) {
      console.log(
        `  ${item.skuKey.padEnd(32)} | ${item.productLine.padEnd(18)} | ${item.physicalModelKind.padEnd(22)} | ${item.title}`,
      );
    }
    return;
  }

  if (args["verify-all"]) {
    const seedHex =
      "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let totalPacks = 0;
    let totalCards = 0;
    for (const item of UNIVERSAL_SEALED_CATALOG_LIST) {
      const opened = openSealedProduct(UNIVERSAL_SEALED_CATALOG, item.skuKey, {
        seedHex,
        mode: item.skuKey === "fdn_master_case_6box" ? "unpack_container" : "open_all",
      });
      totalPacks += opened.packs.length;
      totalCards += opened.totalCards;
    }
    console.log(
      `Verified all ${UNIVERSAL_SEALED_CATALOG_LIST.length} catalog SKUs (${totalPacks} opened packs, ${totalCards} ordered cards).`,
    );
    return;
  }

  if (typeof args.open === "string") {
    const mode: OpenSealedMode =
      args.mode === "unpack_container" ? "unpack_container" : "open_all";
    const opened = openSealedProduct(UNIVERSAL_SEALED_CATALOG, args.open, {
      mode,
      ...(typeof args.seed === "string" ? { seedHex: args.seed } : {}),
    });
    console.log(`Opened: ${opened.title} [${opened.skuKey}] (${opened.mintPolicy})`);
    console.log(`Receipt: ${opened.receiptId} | Model: ${opened.physicalModelKind} | Line: ${opened.productLine}`);
    if (opened.unpackedProducts.length > 0) {
      console.log("Unpacked Child Sealed Products:");
      for (const child of opened.unpackedProducts) {
        console.log(`  ${child.quantity}x ${child.title} (${child.skuKey})`);
      }
    }
    if (opened.accessories.length > 0) {
      console.log("Accessories:");
      for (const acc of opened.accessories) {
        console.log(`  - ${acc.label} (${acc.accessoryKind})`);
      }
    }
    for (const pack of opened.packs.slice(0, 3)) {
      console.log(`\nPack #${pack.packIndex + 1}: ${pack.title} (${pack.variantLabel})`);
      for (const card of pack.cards) {
        const badges = [
          card.finishKind !== "nonfoil" ? card.finishKind : null,
          card.serialNumber ? `#${card.serialNumber}` : null,
          card.squareCorners ? "square-corners" : null,
          card.borderColor !== "black" ? `${card.borderColor}-border` : null,
        ]
          .filter(Boolean)
          .join(", ");
        console.log(
          `  #${String(card.position).padStart(2, "0")} (${String(card.fromBack).padStart(2, "0")} from back) | ${card.rarity.padEnd(8)} | ${card.name} [${card.setCode} #${card.collectorNumber}]${badges ? ` {${badges}}` : ""}`,
        );
      }
    }
    if (opened.packs.length > 3) {
      console.log(`\n... +${opened.packs.length - 3} more packs (${opened.totalCards} total cards).`);
    }
    return;
  }

  let compiled: SealedProductDefinition[] = [];
  if (typeof args["from-mtgjson"] === "string") {
    const raw = JSON.parse(readFileSync(args["from-mtgjson"], "utf8")) as {
      data: Record<string, MtgjsonSetInput>;
    };
    for (const setData of Object.values(raw.data)) {
      compiled.push(...compileMtgjsonSetToSealedProducts(setData));
    }
  } else if (typeof args["fetch-mtgjson-sets"] === "string") {
    const codes = args["fetch-mtgjson-sets"]
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    for (const code of codes) {
      const setData = await fetchSetJson(code);
      compiled.push(...compileMtgjsonSetToSealedProducts(setData));
    }
  } else {
    compiled = [...UNIVERSAL_SEALED_CATALOG_LIST];
  }

  mkdirSync(outDir, { recursive: true });
  const jsonPath = join(outDir, "compiled-mtg-sealed-catalog.json");
  const sqlPath = join(outDir, "compiled-mtg-sealed-catalog.sql");
  writeFileSync(jsonPath, JSON.stringify(compiled, null, 2), "utf8");
  writeFileSync(sqlPath, generateCatalogSqlSeed(compiled), "utf8");
  console.log(`Compiled ${compiled.length} sealed products -> ${jsonPath} and ${sqlPath}`);
}

void main().catch((err: unknown) => {
  console.error(err);
  process.exit(1);
});

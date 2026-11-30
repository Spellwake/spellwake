#!/usr/bin/env bun
/**
 * Automated MTG Set Release, Pre-Prerelease Thursday (-8d 00:00 UTC), and
 * Spoiler-Season Phantom Preview Constructed Scheduler Worker.
 *
 * Fetches live Scryfall `/sets` + MTGJSON v5 `SetList.json`, evaluates every
 * upcoming or recently released paper Magic set through `evaluateAutomatedSetRelease`,
 * prints the active automated schedule, and optionally emits an idempotent SQL
 * upsert script for `app.automated_release_schedule`.
 *
 * Usage:
 *   bun scripts/sync-automated-releases.ts
 *   bun scripts/sync-automated-releases.ts --mau 2500 --sql-out work/automated-releases.sql
 */

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import {
  evaluateAutomatedSetRelease,
  type AutomatedReleaseDecision,
} from "../packages/sealed-products/src/index.ts";

type ScryfallSetEntry = {
  code: string;
  name: string;
  set_type: string;
  released_at?: string;
  card_count: number;
  digital?: boolean;
};

type MtgjsonSetListItem = {
  code: string;
  name: string;
  type?: string;
  baseSetSize?: number;
  totalSetSize?: number;
  releaseDate?: string;
  sealedProduct?: readonly unknown[];
};

const ELIGIBLE_SET_TYPES = new Set([
  "core",
  "expansion",
  "masters",
  "draft_innovation",
  "commander",
  "funny",
]);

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

function sqlLiteral(value: string): string {
  return `'${value.replaceAll("\0", "").replaceAll("'", "''")}'`;
}

function generateScheduleUpsertSql(
  decisions: readonly (AutomatedReleaseDecision & {
    setType: string;
    globalReleaseDate: string;
    spoiledCardCount: number;
    expectedSetSize: number;
    hasVerifiedCollationSheets: boolean;
  })[],
): string {
  const lines: string[] = [
    "-- Auto-generated automated set release & Phantom Preview schedule upsert.",
    "BEGIN;",
  ];
  for (const d of decisions) {
    lines.push(
      `INSERT INTO app.automated_release_schedule (set_code, set_name, set_type, global_release_date, supply_tier, relative_supply_ratio_bps, spoiled_card_count, expected_set_size, has_verified_collation_sheets, phase) VALUES (${sqlLiteral(d.setCode)}, ${sqlLiteral(d.setName)}, ${sqlLiteral(d.setType)}, ${sqlLiteral(d.globalReleaseDate)}::date, ${sqlLiteral(d.supplyTier)}, ${d.relativeSupplyRatioBps}, ${d.spoiledCardCount}, ${d.expectedSetSize}, ${d.hasVerifiedCollationSheets ? "true" : "false"}, ${sqlLiteral(d.phase)}) ON CONFLICT (set_code) DO UPDATE SET set_name = EXCLUDED.set_name, set_type = EXCLUDED.set_type, global_release_date = EXCLUDED.global_release_date, supply_tier = EXCLUDED.supply_tier, relative_supply_ratio_bps = EXCLUDED.relative_supply_ratio_bps, spoiled_card_count = EXCLUDED.spoiled_card_count, expected_set_size = EXCLUDED.expected_set_size, has_verified_collation_sheets = EXCLUDED.has_verified_collation_sheets, phase = EXCLUDED.phase, updated_at = clock_timestamp();`,
    );
  }
  lines.push("COMMIT;");
  return `${lines.join("\n")}\n`;
}

async function main(): Promise<void> {
  const args = parseArgs(process.argv.slice(2));
  const activeMau =
    typeof args.mau === "string" ? Math.max(1, Number.parseInt(args.mau, 10) || 1_000) : 1_000;
  const nowIso = typeof args.now === "string" ? args.now : new Date().toISOString();
  const nowMs = Date.parse(nowIso);

  const [scryRes, mtgjsonRes] = await Promise.all([
    fetch("https://api.scryfall.com/sets", {
      headers: { "User-Agent": "SpellwakeReleaseSync/1.0 (+https://spellwake.com)" },
    }),
    fetch("https://mtgjson.com/api/v5/SetList.json", {
      headers: { "User-Agent": "SpellwakeReleaseSync/1.0 (+https://spellwake.com)" },
    }),
  ]);
  if (!scryRes.ok) throw new Error(`Scryfall /sets failed (HTTP ${scryRes.status})`);
  if (!mtgjsonRes.ok) throw new Error(`MTGJSON SetList.json failed (HTTP ${mtgjsonRes.status})`);

  const scrySets = ((await scryRes.json()) as { data: ScryfallSetEntry[] }).data;
  const mtgjsonSets = ((await mtgjsonRes.json()) as { data: MtgjsonSetListItem[] }).data;
  const mtgByCode = new Map(mtgjsonSets.map((s) => [s.code.toUpperCase(), s] as const));

  // Window: sets released within the past 45 days or upcoming within the next 180 days.
  const windowStartMs = nowMs - 45 * 86_400_000;
  const windowEndMs = nowMs + 180 * 86_400_000;

  const evaluated: (AutomatedReleaseDecision & {
    setType: string;
    globalReleaseDate: string;
    spoiledCardCount: number;
    expectedSetSize: number;
    hasVerifiedCollationSheets: boolean;
  })[] = [];

  for (const scry of scrySets) {
    if (scry.digital || !scry.released_at || !ELIGIBLE_SET_TYPES.has(scry.set_type)) continue;
    const relMs = Date.parse(`${scry.released_at}T00:00:00.000Z`);
    if (!Number.isFinite(relMs) || relMs < windowStartMs || relMs > windowEndMs) continue;

    const code = scry.code.toUpperCase();
    const mtg = mtgByCode.get(code);
    const expectedSetSize = Math.max(
      scry.card_count,
      mtg?.baseSetSize ?? 0,
      scry.set_type === "expansion" || scry.set_type === "core" ? 260 : 100,
    );
    const hasVerifiedCollationSheets = Boolean(
      mtg && (mtg.sealedProduct?.length ?? 0) > 0 && (mtg.totalSetSize ?? 0) >= expectedSetSize * 0.9,
    );

    const decision = evaluateAutomatedSetRelease(
      {
        setCode: code,
        setName: scry.name,
        setType: scry.set_type,
        globalReleaseDate: scry.released_at,
        spoiledCardCount: scry.card_count,
        expectedSetSize,
        hasVerifiedCollationSheets,
        activeCollectionMau: activeMau,
      },
      nowIso,
    );

    evaluated.push({
      ...decision,
      setType: scry.set_type,
      globalReleaseDate: scry.released_at,
      spoiledCardCount: scry.card_count,
      expectedSetSize,
      hasVerifiedCollationSheets,
    });
  }

  evaluated.sort((a, b) => a.globalReleaseDate.localeCompare(b.globalReleaseDate));

  console.log(
    `Automated Release Sync @ ${nowIso} (MAU=${activeMau}): evaluated ${evaluated.length} active/upcoming Magic releases`,
  );
  for (const row of evaluated) {
    console.log(
      `  ${row.setCode.padEnd(6)} | ${row.globalReleaseDate} (Pre-Thu ${row.prePrereleaseAtIso.slice(0, 10)}) | ${row.phase.padEnd(31)} | ${String(row.spoiledCardCount).padStart(3)}/${row.expectedSetSize} cards | ${row.supplyTier.padEnd(23)} | events=${row.scheduledEvents.length} | ${row.setName}`,
    );
  }

  if (typeof args["sql-out"] === "string") {
    mkdirSync(dirname(args["sql-out"]), { recursive: true });
    writeFileSync(args["sql-out"], generateScheduleUpsertSql(evaluated), "utf8");
    console.log(`Wrote SQL upsert -> ${args["sql-out"]}`);
  }
}

void main().catch((err: unknown) => {
  console.error(err);
  process.exit(1);
});

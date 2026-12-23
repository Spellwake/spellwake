/**
 * Single-command local database wipe, migration replay, catalog/release restore,
 * and AI deck pool reconcile for Spellwake local development.
 *
 * Deletes all user accounts, decks, matches, games, custom cards, chats, and
 * ledger rows while keeping the local database immediately playable:
 *   1. Snapshots the 17 immutable reference catalog & qualified-release tables
 *      into `~/.cache/sw-native-runtime/local-catalog-seed.dump` (if not cached).
 *   2. Runs `supabase db reset --workdir services/application --yes`.
 *   3. Restores the immutable reference catalog & qualified-release snapshot
 *      (or skips it with `--fresh-catalog` to re-sync Scryfall/MTGJSON from scratch).
 *   4. Ensures the private `native-game-artifacts` Storage bucket exists.
 *   5. Triggers `/v1/internal/reconcile` against the local API (when running) for
 *      points, brackets, Crucible legality, and the AI deck pool.
 *
 * Usage:
 *   bun run local:reset                     Wipe user data, replay migrations, restore catalog & reconcile
 *   bun run local:reset -- --fresh-catalog  Also wipe cached catalog and re-sync Scryfall/MTGJSON
 *   bun run local:reset -- --refresh-snapshot  Update the cached catalog snapshot before wiping
 *   bun run local:reset -- --no-reconcile   Skip calling /v1/internal/reconcile after restore
 */
import { existsSync, mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import {
  LOCAL_API_URL,
  LOCAL_DEV_RECONCILE_SECRET,
  LOCAL_SUPABASE_URL,
  NATIVE_ARTIFACT_BUCKET,
  readDotEnvFile,
  resolveSupabaseKeys,
} from "./dev-local.ts";

const REPO_ROOT = resolve(import.meta.dir, "..");
const APPLICATION_DIR = resolve(REPO_ROOT, "services/application");
const DEFAULT_DB_CONTAINER = "supabase_db_spellwake-application-local";
export const DEFAULT_SNAPSHOT_PATH = join(
  homedir(),
  ".cache",
  "sw-native-runtime",
  "local-catalog-seed.dump",
);

/**
 * Closed set of immutable reference catalog, qualified-release, sealed-product,
 * and booster-sheet tables. Contains zero user accounts, decks, matches, or
 * custom cards.
 */
export const CATALOG_SEED_TABLES = [
  "app.format",
  "app.legality_revision",
  "app.table_profile_revision",
  "app.card_set",
  "app.card_definition",
  "app.card_definition_revision",
  "app.card_face",
  "app.printing",
  "app.card_legality",
  "app.qualified_release",
  "app.release_card_program",
  "app.booster_recipe",
  "app.booster_slot",
  "app.booster_slot_card",
  "app.sealed_product",
  "app.sealed_product_sheet",
  "app.set_supply_pool",
] as const;

export type ResetCliOptions = {
  freshCatalog: boolean;
  refreshSnapshot: boolean;
  skipReconcile: boolean;
  showHelp: boolean;
};

export function parseResetCliOptions(argv: readonly string[]): ResetCliOptions {
  const flags = new Set(argv);
  return {
    freshCatalog: flags.has("--fresh-catalog"),
    refreshSnapshot: flags.has("--refresh-snapshot"),
    skipReconcile: flags.has("--no-reconcile"),
    showHelp: flags.has("--help") || flags.has("-h"),
  };
}

export function isLoopbackUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw);
    return (
      parsed.hostname === "127.0.0.1" ||
      parsed.hostname === "localhost" ||
      parsed.hostname === "::1"
    );
  } catch {
    return false;
  }
}

export function buildCatalogDumpArgs(
  container: string = DEFAULT_DB_CONTAINER,
  containerDumpPath: string = "/tmp/local-catalog-seed.dump",
): string[] {
  const tableArgs: string[] = [];
  for (const table of CATALOG_SEED_TABLES) {
    tableArgs.push("-t", table);
  }
  return [
    "exec",
    container,
    "pg_dump",
    "-U",
    "postgres",
    "-d",
    "postgres",
    "-Fc",
    "--data-only",
    ...tableArgs,
    "-f",
    containerDumpPath,
  ];
}

export function buildCatalogClearSql(): string {
  const deletes = [...CATALOG_SEED_TABLES]
    .reverse()
    .map((table) => `DELETE FROM ${table};`)
    .join(" ");
  return `SET session_replication_role = replica; ${deletes}`;
}

export function planReconcileDomains(params: {
  restoredCatalog: boolean;
}): { inlineDomains: string[]; heavyDomains: string[] } {
  if (params.restoredCatalog) {
    return {
      inlineDomains: ["commander_brackets", "canlander_points"],
      heavyDomains: ["crucible_releases", "ai_system_pool"],
    };
  }
  return {
    inlineDomains: [
      "scryfall_catalog",
      "commander_brackets",
      "canlander_points",
      "mtgjson_sealed",
      "sealed_msrp",
    ],
    heavyDomains: ["crucible_releases", "ai_system_pool"],
  };
}

async function runCmd(
  cmd: readonly string[],
  opts: { cwd?: string; quiet?: boolean } = {},
): Promise<{ exitCode: number; stdout: string; stderr: string }> {
  const proc = Bun.spawn([...cmd], {
    cwd: opts.cwd ?? REPO_ROOT,
    stdout: opts.quiet ? "pipe" : "inherit",
    stderr: opts.quiet ? "pipe" : "inherit",
  });
  const [stdout, stderr, exitCode] = await Promise.all([
    opts.quiet && proc.stdout ? new Response(proc.stdout).text() : Promise.resolve(""),
    opts.quiet && proc.stderr ? new Response(proc.stderr).text() : Promise.resolve(""),
    proc.exited,
  ]);
  return { exitCode, stdout, stderr };
}

async function queryScalar(
  sql: string,
  container: string = DEFAULT_DB_CONTAINER,
): Promise<string | null> {
  const res = await runCmd(
    [
      "docker",
      "exec",
      container,
      "psql",
      "-U",
      "postgres",
      "-d",
      "postgres",
      "-tA",
      "-c",
      sql,
    ],
    { quiet: true },
  );
  if (res.exitCode !== 0) return null;
  return res.stdout.trim();
}

async function snapshotCatalog(
  snapshotPath: string,
  container: string = DEFAULT_DB_CONTAINER,
): Promise<boolean> {
  const countStr = await queryScalar(
    "SELECT count(*) FROM app.card_definition;",
    container,
  );
  const count = Number(countStr ?? "0");
  if (!Number.isFinite(count) || count === 0) {
    console.log(
      "[reset] Skipping catalog snapshot (local DB currently has 0 card definitions).",
    );
    return false;
  }
  console.log(
    `[reset] Snapshotting ${count} card definitions and qualified releases to ${snapshotPath}...`,
  );
  mkdirSync(dirname(snapshotPath), { recursive: true });
  const containerDump = "/tmp/local-catalog-seed.dump";
  const dump = await runCmd(["docker", ...buildCatalogDumpArgs(container, containerDump)]);
  if (dump.exitCode !== 0) return false;
  const copy = await runCmd([
    "docker",
    "cp",
    `${container}:${containerDump}`,
    snapshotPath,
  ]);
  await runCmd(["docker", "exec", container, "rm", "-f", containerDump], {
    quiet: true,
  });
  return copy.exitCode === 0;
}

export async function restoreCatalog(
  snapshotPath: string,
  container: string = DEFAULT_DB_CONTAINER,
): Promise<boolean> {
  console.log(`[reset] Restoring immutable catalog & qualified releases from ${snapshotPath}...`);
  const containerDump = "/tmp/local-catalog-seed.dump";
  const copy = await runCmd([
    "docker",
    "cp",
    snapshotPath,
    `${container}:${containerDump}`,
  ]);
  if (copy.exitCode !== 0) return false;

  const clear = await runCmd([
    "docker",
    "exec",
    container,
    "psql",
    "-U",
    "supabase_admin",
    "-d",
    "postgres",
    "-v",
    "ON_ERROR_STOP=1",
    "-c",
    buildCatalogClearSql(),
  ]);
  if (clear.exitCode !== 0) {
    await runCmd(["docker", "exec", container, "rm", "-f", containerDump], {
      quiet: true,
    });
    return false;
  }

  const restore = await runCmd([
    "docker",
    "exec",
    container,
    "pg_restore",
    "-U",
    "supabase_admin",
    "-d",
    "postgres",
    "--data-only",
    "--disable-triggers",
    "--no-owner",
    "--no-privileges",
    containerDump,
  ]);
  await runCmd(["docker", "exec", container, "rm", "-f", containerDump], {
    quiet: true,
  });
  if (restore.exitCode !== 0) return false;

  // Clearing app.format also clears formats added by migrations after the
  // snapshot was taken. Without this row, welcome grants silently skip Crucible
  // and the release reconciler cannot publish legality for the restored cards.
  const registered = await queryScalar(
    `INSERT INTO app.format (key, name, next_competitive_sequence, last_ranked_sequence)
     VALUES ('crucible', 'Crucible', 1, 0) ON CONFLICT (key) DO NOTHING;
     SELECT app.seed_commander_profiles();`,
    container,
  );
  return registered !== null;
}

async function ensurePrivateBucket(
  supabaseUrl: string,
  secretKey: string,
): Promise<void> {
  const base = supabaseUrl.replace(/\/$/, "");
  const headers = {
    apikey: secretKey,
    Authorization: `Bearer ${secretKey}`,
    "Content-Type": "application/json",
  };
  const check = await fetch(
    `${base}/storage/v1/bucket/${encodeURIComponent(NATIVE_ARTIFACT_BUCKET)}`,
    { headers },
  );
  if (check.ok) return;
  const create = await fetch(`${base}/storage/v1/bucket`, {
    method: "POST",
    headers,
    body: JSON.stringify({
      id: NATIVE_ARTIFACT_BUCKET,
      name: NATIVE_ARTIFACT_BUCKET,
      public: false,
    }),
  });
  if (!create.ok && create.status !== 409) {
    console.warn(
      `[reset] Could not create bucket ${NATIVE_ARTIFACT_BUCKET} (HTTP ${create.status}).`,
    );
  }
}

async function triggerReconcile(
  apiUrl: string,
  reconcileSecret: string,
  plan: ReturnType<typeof planReconcileDomains>,
): Promise<boolean> {
  // Heavy syncs share a single permit. Dispatch them in one ordered request
  // so the deck import waits for Crucible legality instead of being skipped.
  const batches = [...plan.inlineDomains.map((name) => [name]), plan.heavyDomains];
  for (const domains of batches) {
    const domain = domains.join(", ");
    console.log(`[reset] Reconciling ${domain}...`);
    const res = await fetch(`${apiUrl}/v1/internal/reconcile`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "x-spellwake-reconcile": reconcileSecret,
      },
      body: JSON.stringify({ domains }),
    });
    const text = await res.text();
    if (!res.ok && res.status !== 202) {
      console.warn(
        `[reset] Reconcile ${domain} returned HTTP ${res.status}: ${text}`,
      );
      return false;
    }
    console.log(`[reset] Reconcile ${domain} -> HTTP ${res.status}`);
  }
  return true;
}

function printHelp(): void {
  console.log(`Spellwake local database reset & re-hydrate

Usage:
  bun run local:reset                       Wipe user data, replay migrations, restore catalog & reconcile
  bun run local:reset -- --fresh-catalog    Skip catalog snapshot and re-sync Scryfall/MTGJSON from scratch
  bun run local:reset -- --refresh-snapshot Refresh cached catalog snapshot before wiping
  bun run local:reset -- --no-reconcile     Skip /v1/internal/reconcile after reset
`);
}

async function main(): Promise<number> {
  const options = parseResetCliOptions(process.argv.slice(2));
  if (options.showHelp) {
    printHelp();
    return 0;
  }

  const appDotEnv = readDotEnvFile(join(APPLICATION_DIR, ".env.local"));
  const playDotEnv = readDotEnvFile(join(REPO_ROOT, "apps/play/.env.local"));
  const supabaseUrl =
    process.env["SPELLWAKE_SUPABASE_URL"] ??
    appDotEnv["SPELLWAKE_SUPABASE_URL"] ??
    LOCAL_SUPABASE_URL;
  if (!isLoopbackUrl(supabaseUrl)) {
    console.error(
      `[error] Refusing to reset non-loopback Supabase URL: ${supabaseUrl}`,
    );
    return 1;
  }

  if (
    !options.freshCatalog &&
    (options.refreshSnapshot || !existsSync(DEFAULT_SNAPSHOT_PATH))
  ) {
    await snapshotCatalog(DEFAULT_SNAPSHOT_PATH);
  }

  console.log("[reset] Running supabase db reset --workdir services/application --yes...");
  const resetRes = await runCmd([
    process.execPath,
    "x",
    "supabase",
    "db",
    "reset",
    "--workdir",
    APPLICATION_DIR,
    "--yes",
  ]);
  if (resetRes.exitCode !== 0) {
    console.error(`[error] supabase db reset failed with exit code ${resetRes.exitCode}`);
    return resetRes.exitCode;
  }

  let restoredCatalog = false;
  if (!options.freshCatalog && existsSync(DEFAULT_SNAPSHOT_PATH)) {
    restoredCatalog = await restoreCatalog(DEFAULT_SNAPSHOT_PATH);
    if (!restoredCatalog) {
      console.error("[error] Failed to restore cached catalog snapshot.");
      return 1;
    }
  }

  // Always bootstrap the active current quarterly ranked season & upcoming
  // quarter so League Ranking, Standings, and Supply ballots work immediately
  // after a reset (even with --no-reconcile or --fresh-catalog).
  const seasonBootstrap = await queryScalar(
    "SELECT app.sweep_quarterly_seasons_and_supply()::text;",
  );
  if (seasonBootstrap) {
    console.log(`[reset] Bootstrapped quarterly seasons & supply: ${seasonBootstrap}`);
  } else {
    console.warn("[reset] Warning: failed to bootstrap quarterly seasons & supply.");
  }

  // Publish Crucible format legality from crucible_active_set whenever card_legality
  // has zero Crucible rows (prevents starter Crucible decks from flagging all cards illegal).
  const crucibleLegalCount = await queryScalar(
    "SELECT count(*)::text FROM app.card_legality cl JOIN app.format f ON f.id = cl.format_id WHERE f.key = 'crucible';",
  );
  if (crucibleLegalCount === "0") {
    const crucibleBootstrap = await queryScalar(
      "SELECT app.publish_crucible_legality('local:crucible-bootstrap', (SELECT coalesce(array_agg(set_code ORDER BY set_code), ARRAY[]::text[]) FROM app.crucible_active_set), ARRAY[]::text[])::text;",
    );
    if (crucibleBootstrap) {
      console.log(`[reset] Published Crucible legality: ${crucibleBootstrap}`);
    }
  }

  const keys = await resolveSupabaseKeys({
    baseEnv: process.env,
    appDotEnv,
    playDotEnv,
  });
  if (keys.status === "success") {
    await ensurePrivateBucket(supabaseUrl, keys.data.secretKey);
  }

  const apiUrl =
    process.env["SPELLWAKE_API_URL"] ?? LOCAL_API_URL;
  const reconcileSecret =
    process.env["SPELLWAKE_RECONCILE_SECRET"] ??
    appDotEnv["SPELLWAKE_RECONCILE_SECRET"] ??
    LOCAL_DEV_RECONCILE_SECRET;

  if (!options.skipReconcile) {
    let apiHealthy = false;
    try {
      const health = await fetch(`${apiUrl}/health`, {
        signal: AbortSignal.timeout(2000),
      });
      apiHealthy = health.ok;
    } catch {
      apiHealthy = false;
    }

    if (apiHealthy) {
      const plan = planReconcileDomains({ restoredCatalog });
      await triggerReconcile(apiUrl, reconcileSecret, plan);
    } else {
      console.log(
        "[reset] Local API is not running at " +
          apiUrl +
          ". Run `bun run local:dev` next to start the stack and auto-populate the AI deck pool.",
      );
    }
  }

  const summary = await queryScalar(
    "SELECT format('accounts=%s custom_cards=%s card_defs=%s releases=%s ai_pool=%s seasons=%s', (SELECT count(*) FROM app.account), (SELECT count(*) FROM app.custom_card), (SELECT count(*) FROM app.card_definition), (SELECT count(*) FROM app.qualified_release), (SELECT count(*) FROM app.ai_system_pool_entry), (SELECT count(*) FROM app.season WHERE state = 'active'));",
  );
  if (summary) {
    console.log(`[reset] Local DB ready: ${summary}`);
  }
  return 0;
}

if (import.meta.main) {
  process.exitCode = await main();
}

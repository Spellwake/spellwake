/**
 * Single-command local development stack launcher and health verifier for Spellwake.
 *
 * Orchestrates local Supabase (Auth/REST/Storage/Postgres/Mailpit), the Rust
 * `application_api` server (with native gameplay runtime, Commander release
 * admission, matchmaking supervisor, and AI runtime when available), the
 * `apps/play` Vite frontend dev server, and the `apps/site` landing page server.
 *
 * Usage:
 *   bun run local:dev                  Start missing services, verify health, stream logs
 *   bun run local:check                Verify all services and exit non-zero if any is down
 *   bun run local:dev -- --no-native   Skip native card catalog loading for fast UI dev
 *   bun run local:dev -- --no-ai       Disable the co-located AI bot runtime
 *   bun run local:dev -- --no-site     Skip building and serving the apps/site landing page
 *   bun run local:dev -- --build       Force rebuilding application_api before starting
 */
import {
  existsSync,
  readdirSync,
  readFileSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createConnection } from "node:net";
import { configureLocalStripe, pollLocalStripe } from "./stripe-settings.ts";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

/** Local Supabase CLI endpoints matching services/application/supabase/config.toml. */
export const LOCAL_SUPABASE_URL = "http://127.0.0.1:55431";
export const LOCAL_SUPABASE_AUTH_ISSUER = `${LOCAL_SUPABASE_URL}/auth/v1`;
export const LOCAL_POSTGRES_HOST = "127.0.0.1";
export const LOCAL_POSTGRES_PORT = 55432;
export const LOCAL_MAIL_URL = "http://127.0.0.1:55434";

/** Local Application API, Vite frontend, and landing page defaults. */
const configuredLocalApiPort = process.env["SPELLWAKE_LOCAL_API_PORT"]?.trim();
export const LOCAL_API_BIND =
  configuredLocalApiPort && /^\d+$/.test(configuredLocalApiPort)
    ? `127.0.0.1:${configuredLocalApiPort}`
    : "127.0.0.1:58080";
export const LOCAL_API_URL = `http://${LOCAL_API_BIND}`;
export const LOCAL_WEB_URL = "http://127.0.0.1:6204";
export const LOCAL_SITE_URL = "http://127.0.0.1:6236";
export const LOCAL_API_ORIGINS = [
  "http://127.0.0.1:6204",
  "http://localhost:6204",
  "http://tauri.localhost",
  "tauri://localhost",
].join(",");

/** Canonical free starter cosmetic UUIDs seeded by migration 20261206000700. */
export const LOCAL_FREE_COSMETICS = {
  backId: "00000000-0000-4000-8000-000000000001",
  sleeveId: "00000000-0000-4000-8000-000000000002",
  diceId: "00000000-0000-4000-8000-000000000003",
} as const;

/** Deterministic 32-byte base64url (no-pad) dev key for local room invitations. */
export const LOCAL_DEV_INVITATION_KEY =
  "c3BlbGx3YWtlLWxvY2FsLWRldi1pbnZpdGUta2V5LTA";
/** Deterministic loopback-only secret enabling local /v1/internal/reconcile automation syncs. */
export const LOCAL_DEV_RECONCILE_SECRET =
  "spellwake-local-dev-reconcile-secret";
export const NATIVE_ARTIFACT_BUCKET = "native-game-artifacts";
export const NATIVE_VIEWS_POOL = "dynamic-catalog-current";

const REPO_ROOT = resolve(import.meta.dir, "..");
const APPLICATION_DIR = resolve(REPO_ROOT, "services/application");
const PLAY_APP_DIR = resolve(REPO_ROOT, "apps/play");
const SITE_BUILD_SCRIPT = resolve(REPO_ROOT, "apps/site/build.mjs");

export type CliOptions = {
  isCheckOnly: boolean;
  shouldBuildApi: boolean;
  isNativeEnabled: boolean;
  isAiEnabled: boolean;
  isSiteEnabled: boolean;
  showHelp: boolean;
};

export type NativeRuntimeAssets = {
  cacheDir: string;
  metadataPath: string;
  cataloguePath: string;
  vocabularyPath: string;
  commanderManifestPath: string | null;
  commanderManifestSha256: string | null;
  constructedManifestPath?: string | null;
  constructedManifestSha256?: string | null;
};

export type SupabaseLocalKeys = {
  publishableKey: string;
  secretKey: string;
};

export type ApiEnvironmentResult = {
  env: Record<string, string>;
  hasNativeRuntime: boolean;
  hasCommanderAdmission: boolean;
  hasAiRuntime: boolean;
  notes: string[];
};

export type BinarySelection =
  | { status: "found"; path: string; profile: "release" | "dev-fast" | "debug" }
  | { status: "missing" };

export type ServiceHealth = {
  name: string;
  url: string;
  isHealthy: boolean;
  detail: string;
};

export type Result<T> =
  { status: "success"; data: T } | { status: "error"; message: string };

/**
 * Parse command-line flags for the local stack launcher.
 */
export function parseCliOptions(argv: readonly string[]): CliOptions {
  const flags = new Set(argv);
  return {
    isCheckOnly: flags.has("--check"),
    shouldBuildApi: flags.has("--build"),
    isNativeEnabled: !flags.has("--no-native"),
    isAiEnabled: !flags.has("--no-ai"),
    isSiteEnabled: !flags.has("--no-site"),
    showHelp: flags.has("--help") || flags.has("-h"),
  };
}

/**
 * Parse a simple `.env` file into key/value pairs without mutating `process.env`.
 */
export function parseDotEnv(content: string): Record<string, string> {
  const parsed: Record<string, string> = {};
  for (const rawLine of content.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const eqIdx = line.indexOf("=");
    if (eqIdx <= 0) continue;
    const key = line.slice(0, eqIdx).trim();
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(key)) continue;
    let value = line.slice(eqIdx + 1).trim();
    if (
      (value.startsWith('"') && value.endsWith('"')) ||
      (value.startsWith("'") && value.endsWith("'"))
    ) {
      value = value.slice(1, -1);
    }
    parsed[key] = value;
  }
  return parsed;
}

/**
 * Read a `.env` file if it exists, returning an empty object when absent.
 */
export function readDotEnvFile(filePath: string): Record<string, string> {
  if (!existsSync(filePath)) return {};
  return parseDotEnv(readFileSync(filePath, "utf8"));
}

/**
 * Extract publishable and secret keys from `supabase status -o json` output.
 */
export function parseSupabaseStatusJson(raw: string): SupabaseLocalKeys | null {
  const start = raw.indexOf("{");
  const end = raw.lastIndexOf("}");
  if (start < 0 || end <= start) return null;
  try {
    const parsed = JSON.parse(raw.slice(start, end + 1)) as Record<
      string,
      unknown
    >;
    const publishable = (
      typeof parsed["PUBLISHABLE_KEY"] === "string"
        ? parsed["PUBLISHABLE_KEY"]
        : typeof parsed["ANON_KEY"] === "string"
          ? parsed["ANON_KEY"]
          : ""
    ).trim();
    const secret = (
      typeof parsed["SECRET_KEY"] === "string"
        ? parsed["SECRET_KEY"]
        : typeof parsed["SERVICE_ROLE_KEY"] === "string"
          ? parsed["SERVICE_ROLE_KEY"]
          : ""
    ).trim();
    if (!publishable || !secret) return null;
    return { publishableKey: publishable, secretKey: secret };
  } catch {
    return null;
  }
}

/**
 * Resolve local Supabase publishable and secret keys from shell env, local
 * `.env.local` files, or a live `supabase status -o json` query.
 */
export async function resolveSupabaseKeys(params: {
  baseEnv: Record<string, string | undefined>;
  appDotEnv: Record<string, string>;
  playDotEnv: Record<string, string>;
  queryStatusJson?: () => Promise<string | null>;
}): Promise<Result<SupabaseLocalKeys>> {
  const { baseEnv, appDotEnv, playDotEnv, queryStatusJson } = params;
  let publishableKey = (
    baseEnv["SPELLWAKE_SUPABASE_PUBLISHABLE_KEY"] ??
    appDotEnv["SPELLWAKE_SUPABASE_PUBLISHABLE_KEY"] ??
    playDotEnv["VITE_SUPABASE_PUBLISHABLE_KEY"] ??
    ""
  ).trim();
  let secretKey = (
    baseEnv["SPELLWAKE_SUPABASE_SECRET_KEY"] ??
    appDotEnv["SPELLWAKE_SUPABASE_SECRET_KEY"] ??
    ""
  ).trim();

  if (!publishableKey || !secretKey) {
    const raw = queryStatusJson
      ? await queryStatusJson()
      : await queryLocalSupabaseStatusJson();
    if (raw) {
      const fromCli = parseSupabaseStatusJson(raw);
      if (fromCli) {
        if (!publishableKey) publishableKey = fromCli.publishableKey;
        if (!secretKey) secretKey = fromCli.secretKey;
      }
    }
  }

  if (!publishableKey || !secretKey) {
    return {
      status: "error",
      message:
        "Could not resolve local Supabase publishable/secret keys. Set SPELLWAKE_SUPABASE_PUBLISHABLE_KEY and SPELLWAKE_SUPABASE_SECRET_KEY in services/application/.env.local or ensure `supabase status --workdir services/application` succeeds.",
    };
  }

  return {
    status: "success",
    data: { publishableKey, secretKey },
  };
}

async function queryLocalSupabaseStatusJson(
  timeoutMs = 15_000,
): Promise<string | null> {
  const supabaseBin = Bun.which("supabase");
  const command = supabaseBin
    ? [supabaseBin, "status", "-o", "json", "--workdir", APPLICATION_DIR]
    : [
        process.execPath,
        "x",
        "supabase",
        "status",
        "-o",
        "json",
        "--workdir",
        APPLICATION_DIR,
      ];

  const proc = Bun.spawn(command, {
    cwd: REPO_ROOT,
    stdout: "pipe",
    stderr: "pipe",
  });

  const timer = setTimeout(() => {
    try {
      proc.kill();
    } catch {
      // Already exited.
    }
  }, timeoutMs);

  try {
    const [stdout, exitCode] = await Promise.all([
      new Response(proc.stdout).text(),
      proc.exited,
    ]);
    return exitCode === 0 ? stdout : null;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Discover cached native runtime files under `~/.cache/sw-native-runtime`.
 */
export function discoverNativeRuntimeAssets(
  cacheDir: string = join(homedir(), ".cache", "sw-native-runtime"),
): NativeRuntimeAssets | null {
  const metadataPath = join(cacheDir, "oracle-metadata.json");
  const cataloguePath = join(cacheDir, "oracle-cards.jsonl.gz");
  const vocabularyPath = join(cacheDir, "creature-vocabulary.input.v1.json");
  if (
    !existsSync(metadataPath) ||
    !existsSync(cataloguePath) ||
    !existsSync(vocabularyPath)
  ) {
    return null;
  }

  const commanderManifestPath = join(
    cacheDir,
    "commander-release-manifest.json",
  );
  const commanderShaPath = join(cacheDir, "commander-release-manifest.sha256");
  const hasCommander =
    existsSync(commanderManifestPath) && existsSync(commanderShaPath);
  const commanderManifestSha256 = hasCommander
    ? readFileSync(commanderShaPath, "utf8").trim()
    : null;

  const constructedManifestPath = join(
    cacheDir,
    "constructed-admission-manifest.json",
  );
  const constructedShaPath = join(
    cacheDir,
    "constructed-admission-manifest.sha256",
  );
  const hasConstructed =
    existsSync(constructedManifestPath) && existsSync(constructedShaPath);
  const constructedManifestSha256 = hasConstructed
    ? readFileSync(constructedShaPath, "utf8").trim()
    : null;

  return {
    cacheDir,
    metadataPath,
    cataloguePath,
    vocabularyPath,
    commanderManifestPath: hasCommander ? commanderManifestPath : null,
    commanderManifestSha256:
      commanderManifestSha256 && commanderManifestSha256.length > 0
        ? commanderManifestSha256
        : null,
    constructedManifestPath: hasConstructed ? constructedManifestPath : null,
    constructedManifestSha256:
      constructedManifestSha256 && constructedManifestSha256.length > 0
        ? constructedManifestSha256
        : null,
  };
}

/**
 * Locate the Codex CLI binary on Windows, macOS, or Linux for local ChatGPT AI bots.
 */
export function resolveCodexCliPath(
  baseEnv: Record<string, string | undefined>,
  homeDir: string = homedir(),
  platform: NodeJS.Platform = process.platform,
): string | null {
  const explicit = baseEnv["SPELLWAKE_AI_CODEX_CLI"]?.trim();
  if (explicit && existsSync(explicit)) return explicit;

  const onPath = Bun.which("codex");
  if (onPath && existsSync(onPath)) return onPath;

  const candidates: string[] = [];
  if (platform === "win32") {
    const localAppData =
      baseEnv["LOCALAPPDATA"] ?? join(homeDir, "AppData", "Local");
    const wingetRoot = join(localAppData, "Microsoft", "WinGet", "Packages");
    if (existsSync(wingetRoot)) {
      try {
        for (const entry of readdirSync(wingetRoot)) {
          if (!entry.startsWith("OpenAI.Codex_")) continue;
          candidates.push(
            join(wingetRoot, entry, "codex-x86_64-pc-windows-msvc.exe"),
            join(wingetRoot, entry, "codex.exe"),
          );
        }
      } catch {
        // Ignore unreadable WinGet directories and continue checking fallbacks.
      }
    }
    candidates.push(
      join(homeDir, ".codex", ".sandbox-bin", "codex.exe"),
      join(homeDir, "AppData", "Roaming", "npm", "codex.cmd"),
    );
  } else {
    candidates.push(
      "/opt/spellwake-codex/package/bin/codex",
      join(homeDir, ".local", "bin", "codex"),
      "/usr/local/bin/codex",
    );
  }

  for (const candidate of candidates) {
    if (existsSync(candidate)) return candidate;
  }
  return null;
}

/**
 * Choose the preferred existing `application_api` binary: prefers optimized
 * `release` or `dev-fast` (whichever is newer) over unoptimized `debug`,
 * falling back to `debug` only when no optimized binary is built yet.
 */
export function selectApiBinary(
  applicationDir: string = APPLICATION_DIR,
  platform: NodeJS.Platform = process.platform,
): BinarySelection {
  const exeName =
    platform === "win32" ? "application_api.exe" : "application_api";
  const optimized: Array<{
    profile: "release" | "dev-fast";
    path: string;
  }> = [
    { profile: "release", path: join(applicationDir, "target", "release", exeName) },
    { profile: "dev-fast", path: join(applicationDir, "target", "dev-fast", exeName) },
  ];

  let chosen: {
    profile: "release" | "dev-fast" | "debug";
    path: string;
    mtimeMs: number;
  } | null = null;

  for (const candidate of optimized) {
    if (!existsSync(candidate.path)) continue;
    const mtimeMs = statSync(candidate.path).mtimeMs;
    if (!chosen || mtimeMs > chosen.mtimeMs) {
      chosen = { ...candidate, mtimeMs };
    }
  }

  if (chosen) {
    return { status: "found", path: chosen.path, profile: chosen.profile };
  }

  const debugPath = join(applicationDir, "target", "debug", exeName);
  if (existsSync(debugPath)) {
    return { status: "found", path: debugPath, profile: "debug" };
  }
  return { status: "missing" };
}

/**
 * Assemble the complete `application_api` environment from defaults, `.env.local`,
 * explicit shell overrides, resolved Supabase keys, native runtime cache, and
 * local Codex CLI discovery.
 */
/**
 * Opt into Infisical for Pass 2 TypeSafe Jev username/table-title moderation
 * (`TYPESAFE_API_KEY`) when the local project binding is set, while preserving
 * offline startup and explicit env overrides for other contributors.
 */
export function configureLocalModeration(
  env: Record<string, string>,
  readSecret?: (projectId: string, profile?: string) => string | null,
): boolean {
  const existing =
    env["TYPESAFE_API_KEY"]?.trim() ||
    env["SPELLWAKE_TYPESAFE_API_KEY"]?.trim() ||
    env["SPELLWAKE_AI_TYPESAFE_API_KEY"]?.trim() ||
    env["JEV_API_KEY"]?.trim();
  if (existing) return true;

  const projectId = env["SPELLWAKE_INFISICAL_PROJECT_ID"]?.trim();
  if (!projectId) return false;
  const profile = env["SPELLWAKE_INFISICAL_PROFILE"]?.trim() || undefined;

  const fetched = readSecret
    ? readSecret(projectId, profile)
    : readInfisicalTypesafeApiKey(projectId, profile);
  if (!fetched) return false;
  env["TYPESAFE_API_KEY"] = fetched;
  return true;
}

function readInfisicalTypesafeApiKey(
  projectId: string,
  profile?: string,
): string | null {
  const cli = Bun.which("infisical");
  if (!cli) return null;
  const result = Bun.spawnSync(
    [
      cli,
      "secrets-manager",
      "secrets",
      "get",
      "TYPESAFE_API_KEY",
      "--projectId",
      projectId,
      "--env",
      "dev",
      "--recursive",
      "--output",
      "json",
      "--silent",
      ...(profile ? ["--profile", profile] : []),
    ],
    { stdin: "ignore", stdout: "pipe", stderr: "pipe", timeout: 20_000 },
  );
  if (result.exitCode !== 0) return null;
  try {
    const entries = JSON.parse(result.stdout.toString()) as unknown;
    if (!Array.isArray(entries)) return null;
    for (const entry of entries) {
      if (
        entry &&
        typeof entry === "object" &&
        (entry as { secretKey?: unknown }).secretKey === "TYPESAFE_API_KEY" &&
        typeof (entry as { secretValue?: unknown }).secretValue === "string"
      ) {
        const value = (entry as { secretValue: string }).secretValue.trim();
        if (value.length > 0) return value;
      }
    }
  } catch {
    return null;
  }
  return null;
}

export function buildApiEnvironment(params: {
  baseEnv: Record<string, string | undefined>;
  dotEnv: Record<string, string>;
  supabaseKeys: SupabaseLocalKeys;
  nativeAssets: NativeRuntimeAssets | null;
  codexCliPath: string | null;
  codexHomePath: string | null;
  options: Pick<CliOptions, "isNativeEnabled" | "isAiEnabled">;
}): ApiEnvironmentResult {
  const {
    baseEnv,
    dotEnv,
    supabaseKeys,
    nativeAssets,
    codexCliPath,
    codexHomePath,
    options,
  } = params;
  const notes: string[] = [];

  const env: Record<string, string> = {};
  for (const [key, value] of Object.entries(baseEnv)) {
    if (value !== undefined) env[key] = value;
  }

  const setDefault = (key: string, value: string): void => {
    if (!env[key] || env[key].trim().length === 0) {
      env[key] = value;
    }
  };

  // Apply services/application/.env.local values unless explicitly overridden in shell.
  for (const [key, value] of Object.entries(dotEnv)) {
    setDefault(key, value);
  }

  // Core local Supabase + API + starter cosmetic defaults.
  setDefault("SPELLWAKE_API_BIND", LOCAL_API_BIND);
  setDefault(
    "SPELLWAKE_CRUCIBLE_MANIFEST",
    resolve(REPO_ROOT, "formats/crucible/manifest.json"),
  );
  setDefault("SPELLWAKE_SUPABASE_URL", LOCAL_SUPABASE_URL);
  setDefault("SPELLWAKE_AUTH_ISSUER", LOCAL_SUPABASE_AUTH_ISSUER);
  setDefault("SPELLWAKE_SUPABASE_PUBLISHABLE_KEY", supabaseKeys.publishableKey);
  setDefault("SPELLWAKE_SUPABASE_SECRET_KEY", supabaseKeys.secretKey);
  setDefault("SPELLWAKE_FREE_BACK_ID", LOCAL_FREE_COSMETICS.backId);
  setDefault("SPELLWAKE_FREE_SLEEVE_ID", LOCAL_FREE_COSMETICS.sleeveId);
  setDefault("SPELLWAKE_FREE_DICE_ID", LOCAL_FREE_COSMETICS.diceId);
  setDefault("SPELLWAKE_API_ORIGINS", LOCAL_API_ORIGINS);
  setDefault("SPELLWAKE_ROOM_INVITATION_KEY", LOCAL_DEV_INVITATION_KEY);
  if (
    env["SPELLWAKE_SUPABASE_URL"] === LOCAL_SUPABASE_URL &&
    env["SPELLWAKE_API_BIND"] === LOCAL_API_BIND
  ) {
    setDefault("SPELLWAKE_RECONCILE_SECRET", LOCAL_DEV_RECONCILE_SECRET);
  }
  setDefault("RUST_LOG", "spellwake_application=info,application_api=info");

  let hasNativeRuntime = false;
  let hasCommanderAdmission = false;

  if (options.isNativeEnabled && nativeAssets) {
    setDefault("SPELLWAKE_NATIVE_VIEWS_POOL", NATIVE_VIEWS_POOL);
    // Cold command recovery counts history pages, events, facts and replayed
    // checkpoints separately. A 129-action duel already exceeds 250 records.
    setDefault("SPELLWAKE_NATIVE_RECOVERY_MAX_RECORDS", "10000");
    setDefault("SPELLWAKE_NATIVE_RECOVERY_MAX_BYTES", "67108864");
    setDefault("SPELLWAKE_NATIVE_ARTIFACT_BUCKET", NATIVE_ARTIFACT_BUCKET);
    setDefault("SPELLWAKE_CATALOGUE_METADATA", nativeAssets.metadataPath);
    setDefault("SPELLWAKE_CATALOGUE_INPUT", nativeAssets.cataloguePath);
    setDefault(
      "SPELLWAKE_CREATURE_VOCABULARY_INPUT",
      nativeAssets.vocabularyPath,
    );
    setDefault("SPELLWAKE_NATIVE_HOST_OWNER", "local-dev-api");
    hasNativeRuntime = true;

    if (
      nativeAssets.commanderManifestPath &&
      nativeAssets.commanderManifestSha256
    ) {
      setDefault(
        "SPELLWAKE_COMMANDER_RELEASE_MANIFEST",
        nativeAssets.commanderManifestPath,
      );
      setDefault(
        "SPELLWAKE_COMMANDER_RELEASE_MANIFEST_SHA256",
        nativeAssets.commanderManifestSha256,
      );
      hasCommanderAdmission = true;
      setDefault("SPELLWAKE_DYNAMIC_COMMANDER_REFRESH", "1");
    }

    if (
      nativeAssets.constructedManifestPath &&
      nativeAssets.constructedManifestSha256
    ) {
      setDefault(
        "SPELLWAKE_NATIVE_ADMISSION_MANIFEST",
        nativeAssets.constructedManifestPath,
      );
      setDefault(
        "SPELLWAKE_NATIVE_ADMISSION_MANIFEST_SHA256",
        nativeAssets.constructedManifestSha256,
      );
    }
  } else if (!options.isNativeEnabled) {
    for (const key of [
      "SPELLWAKE_NATIVE_VIEWS_POOL",
      "SPELLWAKE_COMMANDER_RELEASE_MANIFEST",
      "SPELLWAKE_COMMANDER_RELEASE_MANIFEST_SHA256",
      "SPELLWAKE_NATIVE_ADMISSION_MANIFEST",
      "SPELLWAKE_NATIVE_ADMISSION_MANIFEST_SHA256",
    ]) {
      delete env[key];
    }
    notes.push(
      "Native card catalog disabled (--no-native); API will boot immediately.",
    );
  } else {
    notes.push(
      "Native runtime cache (~/.cache/sw-native-runtime) not found; starting API without native gameplay.",
    );
  }

  let hasAiRuntime = false;
  const aiRequested =
    options.isAiEnabled &&
    (env["SPELLWAKE_AI_ENABLED"]?.toLowerCase() === "true" ||
      Boolean(env["SPELLWAKE_AI_PROVIDER"]) ||
      Boolean(env["SPELLWAKE_AI_NORMAL_PROVIDER"]) ||
      Boolean(env["SPELLWAKE_AI_ADVANCED_PROVIDER"]));

  if (!options.isAiEnabled) {
    env["SPELLWAKE_AI_ENABLED"] = "false";
    notes.push("AI runtime disabled (--no-ai).");
  } else if (aiRequested && !hasNativeRuntime) {
    env["SPELLWAKE_AI_ENABLED"] = "false";
    notes.push(
      "AI runtime disabled because native gameplay runtime is not enabled.",
    );
  } else if (aiRequested) {
    const provider = (env["SPELLWAKE_AI_PROVIDER"] ?? "chatgpt").toLowerCase();
    const normalProvider = (
      env["SPELLWAKE_AI_NORMAL_PROVIDER"] ?? ""
    ).toLowerCase();
    const advancedProvider = (
      env["SPELLWAKE_AI_ADVANCED_PROVIDER"] ?? ""
    ).toLowerCase();
    const usesCodex =
      provider === "chatgpt" ||
      provider === "codex" ||
      provider === "hybrid" ||
      provider === "auto" ||
      provider === "chatgpt+antigravity" ||
      normalProvider === "chatgpt" ||
      normalProvider === "codex" ||
      advancedProvider === "chatgpt" ||
      advancedProvider === "codex";
    if (usesCodex) {
      if (codexCliPath) {
        setDefault("SPELLWAKE_AI_CODEX_CLI", codexCliPath);
        if (codexHomePath) {
          setDefault("SPELLWAKE_AI_CODEX_HOME", codexHomePath);
        }
        hasAiRuntime = true;
      } else {
        env["SPELLWAKE_AI_ENABLED"] = "false";
        notes.push(
          "AI runtime disabled: Codex CLI binary was not found on PATH or in standard install locations.",
        );
      }
    } else {
      hasAiRuntime = true;
    }
  }

  // A local stack without an active AI runtime must not offer seats that can
  // never finish preparing.
  const disabled = ["0", "false", "off", "no"].includes(
    env["SPELLWAKE_AI_ENABLED"]?.trim().toLowerCase() ?? "",
  );
  if (disabled || !hasAiRuntime) {
    setDefault("SPELLWAKE_EVENT_BOTS", "off");
  }
  return {
    env,
    hasNativeRuntime,
    hasCommanderAdmission,
    hasAiRuntime,
    notes,
  };
}

/**
 * Ensure `apps/play/.env.local` exists and points to local Supabase and API.
 */
function ensurePlayEnvFile(publishableKey: string | null): void {
  const envPath = join(PLAY_APP_DIR, ".env.local");
  if (!existsSync(envPath)) {
    if (!publishableKey) {
      console.warn(
        "[warn] apps/play/.env.local is missing and no Supabase publishable key was resolved.",
      );
      return;
    }
    const content = [
      `VITE_SUPABASE_URL=${LOCAL_SUPABASE_URL}`,
      `VITE_SUPABASE_PUBLISHABLE_KEY=${publishableKey}`,
      `VITE_APPLICATION_API_URL=${LOCAL_API_URL}`,
      "",
    ].join("\n");
    writeFileSync(envPath, content, "utf8");
    console.log(`[setup] Created ${envPath} with local dev defaults.`);
    return;
  }

  const current = readDotEnvFile(envPath);
  if (current["VITE_SUPABASE_URL"] !== LOCAL_SUPABASE_URL) {
    console.warn(
      `[warn] apps/play/.env.local VITE_SUPABASE_URL is "${current["VITE_SUPABASE_URL"] ?? ""}" (expected ${LOCAL_SUPABASE_URL}).`,
    );
  }
  if (current["VITE_APPLICATION_API_URL"] !== LOCAL_API_URL) {
    console.warn(
      `[warn] apps/play/.env.local VITE_APPLICATION_API_URL is "${current["VITE_APPLICATION_API_URL"] ?? ""}" (expected ${LOCAL_API_URL}).`,
    );
  }
}

async function fetchWithTimeout(
  url: string,
  init: RequestInit = {},
  timeoutMs = 3000,
): Promise<Response | null> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    return await fetch(url, { ...init, signal: controller.signal });
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

function checkTcpPort(
  host: string,
  port: number,
  timeoutMs = 2000,
): Promise<boolean> {
  return new Promise((resolvePromise) => {
    const socket = createConnection({ host, port });
    let settled = false;
    const finish = (result: boolean): void => {
      if (settled) return;
      settled = true;
      socket.destroy();
      resolvePromise(result);
    };
    socket.setTimeout(timeoutMs);
    socket.once("connect", () => finish(true));
    socket.once("timeout", () => finish(false));
    socket.once("error", () => finish(false));
  });
}

async function probeSupabaseAuth(): Promise<ServiceHealth> {
  const url = `${LOCAL_SUPABASE_URL}/auth/v1/health`;
  const resp = await fetchWithTimeout(url);
  return {
    name: "Supabase Auth/API",
    url: LOCAL_SUPABASE_URL,
    isHealthy: resp !== null && resp.status === 200,
    detail: resp ? `HTTP ${resp.status}` : "unreachable",
  };
}

async function probePostgres(): Promise<ServiceHealth> {
  const ok = await checkTcpPort(LOCAL_POSTGRES_HOST, LOCAL_POSTGRES_PORT);
  return {
    name: "Postgres 17",
    url: `${LOCAL_POSTGRES_HOST}:${LOCAL_POSTGRES_PORT}`,
    isHealthy: ok,
    detail: ok ? "TCP open" : "unreachable",
  };
}

async function probeMailInbox(): Promise<ServiceHealth> {
  const resp = await fetchWithTimeout(`${LOCAL_MAIL_URL}/`);
  return {
    name: "Local Mail Inbox",
    url: LOCAL_MAIL_URL,
    isHealthy: resp !== null && resp.status === 200,
    detail: resp ? `HTTP ${resp.status}` : "unreachable",
  };
}

async function probeBackendApi(): Promise<ServiceHealth> {
  const resp = await fetchWithTimeout(`${LOCAL_API_URL}/health`, {
    headers: { Origin: LOCAL_WEB_URL },
  });
  if (!resp) {
    return {
      name: "Backend API",
      url: LOCAL_API_URL,
      isHealthy: false,
      detail: "unreachable",
    };
  }
  let detail = `HTTP ${resp.status}`;
  if (resp.status === 200) {
    try {
      const body = (await resp.json()) as {
        status?: string;
        data?: { gameplayEnabled?: boolean };
      };
      const gameplay = body.data?.gameplayEnabled
        ? "gameplay=on"
        : "gameplay=off";
      const cors = resp.headers.get("access-control-allow-origin")
        ? "cors=ok"
        : "cors=missing";
      detail = `HTTP 200 (${gameplay}, ${cors})`;
    } catch {
      detail = "HTTP 200";
    }
  }
  return {
    name: "Backend API",
    url: LOCAL_API_URL,
    isHealthy: resp.status === 200,
    detail,
  };
}

async function probeFrontendWeb(): Promise<ServiceHealth> {
  const resp = await fetchWithTimeout(`${LOCAL_WEB_URL}/`);
  return {
    name: "Frontend (apps/play)",
    url: LOCAL_WEB_URL,
    isHealthy: resp !== null && resp.status === 200,
    detail: resp ? `HTTP ${resp.status}` : "unreachable",
  };
}

async function probeLandingSite(): Promise<ServiceHealth> {
  const resp = await fetchWithTimeout(`${LOCAL_SITE_URL}/`);
  return {
    name: "Landing (apps/site)",
    url: LOCAL_SITE_URL,
    isHealthy: resp !== null && resp.status === 200,
    detail: resp ? `HTTP ${resp.status}` : "unreachable",
  };
}

/**
 * Ensure a private storage bucket exists in local Supabase.
 */
async function ensurePrivateBucket(
  bucket: string,
  supabaseUrl: string,
  secretKey: string,
): Promise<void> {
  const headers = {
    apikey: secretKey,
    Authorization: `Bearer ${secretKey}`,
  };
  const listResp = await fetchWithTimeout(`${supabaseUrl}/storage/v1/bucket`, {
    headers,
  });
  if (!listResp || !listResp.ok) return;
  try {
    const buckets = (await listResp.json()) as Array<{
      id?: string;
      name?: string;
    }>;
    if (
      buckets.some(
        (b) =>
          b.id === bucket || b.name === bucket,
      )
    ) {
      return;
    }
  } catch {
    return;
  }

  const createResp = await fetchWithTimeout(
    `${supabaseUrl}/storage/v1/bucket`,
    {
      method: "POST",
      headers: { ...headers, "Content-Type": "application/json" },
      body: JSON.stringify({
        id: bucket,
        name: bucket,
        public: false,
      }),
    },
  );
  if (createResp && createResp.ok) {
    console.log(
      `[supabase] Created private bucket "${bucket}".`,
    );
  }
}

/**
 * Apply any pending Supabase migrations to the running local Postgres stack so
 * `bun run local:dev` stays in sync with the current branch automatically.
 */
async function applyPendingLocalMigrations(): Promise<void> {
  const supabaseBin = Bun.which("supabase");
  const npxBin = Bun.which("npx");
  const command = supabaseBin
    ? [supabaseBin, "migration", "up", "--workdir", APPLICATION_DIR, "--local"]
    : npxBin
      ? [
          npxBin,
          "--yes",
          "supabase",
          "migration",
          "up",
          "--workdir",
          APPLICATION_DIR,
          "--local",
        ]
      : [
          process.execPath,
          "x",
          "supabase",
          "migration",
          "up",
          "--workdir",
          APPLICATION_DIR,
          "--local",
        ];
  const proc = Bun.spawn(command, {
    cwd: REPO_ROOT,
    stdin: "ignore",
    stdout: "pipe",
    stderr: "pipe",
  });
  const exitCode = await proc.exited;
  if (exitCode !== 0) {
    console.warn(
      `[supabase] Warning: could not auto-apply pending migrations (exit ${exitCode}).`,
    );
  }
}

/**
 * Start local Supabase if it is not already healthy.
 */
async function ensureSupabaseRunning(): Promise<Result<void>> {
  const [auth, pg] = await Promise.all([probeSupabaseAuth(), probePostgres()]);
  if (auth.isHealthy && pg.isHealthy) {
    console.log(`[supabase] Already running at ${LOCAL_SUPABASE_URL}`);
    await applyPendingLocalMigrations();
    return { status: "success", data: undefined };
  }

  console.log(
    "[supabase] Starting local Supabase stack (services/application)...",
  );
  const supabaseBin = Bun.which("supabase");
  const command = supabaseBin
    ? [supabaseBin, "start", "--workdir", APPLICATION_DIR]
    : [
        process.execPath,
        "x",
        "supabase",
        "start",
        "--workdir",
        APPLICATION_DIR,
      ];

  const proc = Bun.spawn(command, {
    cwd: REPO_ROOT,
    stdin: "inherit",
    stdout: "inherit",
    stderr: "inherit",
  });
  const exitCode = await proc.exited;
  if (exitCode !== 0) {
    return {
      status: "error",
      message: `Local Supabase failed to start (exit ${exitCode}). Ensure Docker Desktop is running.`,
    };
  }

  const verify = await probeSupabaseAuth();
  if (!verify.isHealthy) {
    return {
      status: "error",
      message: `Supabase started but ${LOCAL_SUPABASE_URL}/auth/v1/health is not responding.`,
    };
  }
  return { status: "success", data: undefined };
}

/**
 * Stream a child process readable stream line-by-line with a service prefix.
 */
function pipePrefixedLines(
  stream: ReadableStream<Uint8Array> | number | null | undefined,
  prefix: string,
  write: (line: string) => void,
): void {
  if (!stream || typeof stream === "number") return;
  const reader = stream.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  void (async () => {
    try {
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        const lines = buffer.split(/\r?\n/);
        buffer = lines.pop() ?? "";
        for (const line of lines) {
          if (line.length > 0) write(`${prefix} ${line}`);
        }
      }
      if (buffer.length > 0) write(`${prefix} ${buffer}`);
    } catch {
      // Stream closed during shutdown.
    }
  })();
}

async function waitForHealth(params: {
  label: string;
  probe: () => Promise<ServiceHealth>;
  processExit: Promise<number>;
  timeoutMs: number;
  progressIntervalMs?: number;
}): Promise<Result<ServiceHealth>> {
  const {
    label,
    probe,
    processExit,
    timeoutMs,
    progressIntervalMs = 10_000,
  } = params;
  const startedAt = Date.now();
  let lastProgressAt = startedAt;
  let exitedCode: number | null = null;
  void processExit.then((code) => {
    exitedCode = code;
  });

  while (Date.now() - startedAt < timeoutMs) {
    if (exitedCode !== null) {
      return {
        status: "error",
        message: `${label} exited prematurely with code ${exitedCode} before becoming healthy.`,
      };
    }
    const status = await probe();
    if (status.isHealthy) {
      return { status: "success", data: status };
    }
    const now = Date.now();
    if (now - lastProgressAt >= progressIntervalMs) {
      const elapsedSec = Math.round((now - startedAt) / 1000);
      console.log(`[${label}] Still initializing... (${elapsedSec}s elapsed)`);
      lastProgressAt = now;
    }
    await Bun.sleep(1000);
  }
  return {
    status: "error",
    message: `${label} did not become healthy within ${Math.round(timeoutMs / 1000)}s.`,
  };
}

function buildApiBinary(): Promise<number> {
  console.log("[api] Building application_api with cargo (dev-fast profile)...");
  const proc = Bun.spawn(
    [
      "cargo",
      "build",
      "--jobs",
      process.env["CARGO_BUILD_JOBS"] ?? "2",
      "--locked",
      "--profile",
      "dev-fast",
      "--manifest-path",
      join(APPLICATION_DIR, "Cargo.toml"),
      "--bin",
      "application_api",
    ],
    {
      cwd: REPO_ROOT,
      stdin: "inherit",
      stdout: "inherit",
      stderr: "inherit",
    },
  );
  return proc.exited;
}

/**
 * Ensures local dev always has an active quarterly ranked season covering the
 * current UTC quarter in `app.season`, and rolls over ended quarters even when
 * local Supabase runs without `pg_cron`.
 */
export async function ensureLocalActiveSeason(params: {
  supabaseUrl: string;
  secretKey: string;
  now?: Date;
  fetchImpl?: typeof fetch;
  runDbSweep?: () => Promise<{ ok: boolean; message?: string }>;
}): Promise<{ status: "ready" | "seeded" | "error"; message?: string }> {
  const doFetch = params.fetchImpl ?? fetch;
  const base = params.supabaseUrl.replace(/\/$/, "");
  const nowIso = encodeURIComponent((params.now ?? new Date()).toISOString());
  const readHeaders = {
    apikey: params.secretKey,
    Authorization: `Bearer ${params.secretKey}`,
    "Accept-Profile": "app",
  };
  try {
    const [currentCheck, staleCheck] = await Promise.all([
      doFetch(
        `${base}/rest/v1/season?state=eq.active&start_at=lte.${nowIso}&end_at=gt.${nowIso}&select=id&limit=1`,
        { headers: readHeaders },
      ),
      doFetch(
        `${base}/rest/v1/season?state=eq.active&end_at=lte.${nowIso}&select=id&limit=1`,
        { headers: readHeaders },
      ),
    ]);
    if (!currentCheck.ok) {
      return {
        status: "error",
        message: `season check HTTP ${currentCheck.status}`,
      };
    }
    if (!staleCheck.ok) {
      return {
        status: "error",
        message: `stale season check HTTP ${staleCheck.status}`,
      };
    }
    const currentRows = (await currentCheck.json()) as unknown[];
    const staleRows = (await staleCheck.json()) as unknown[];
    if (
      Array.isArray(currentRows) &&
      currentRows.length > 0 &&
      (!Array.isArray(staleRows) || staleRows.length === 0)
    ) {
      return { status: "ready" };
    }
    if (params.runDbSweep) {
      const outcome = await params.runDbSweep();
      return outcome.ok
        ? { status: "seeded" }
        : { status: "error", message: outcome.message ?? "season sweep failed" };
    }
    const proc = Bun.spawn(
      [
        "docker",
        "exec",
        "supabase_db_spellwake-application-local",
        "psql",
        "-U",
        "postgres",
        "-d",
        "postgres",
        "-v",
        "ON_ERROR_STOP=1",
        "-tAc",
        "SELECT app.sweep_quarterly_seasons_and_supply()::text;",
      ],
      { stdout: "pipe", stderr: "pipe" },
    );
    const [code, stderr] = await Promise.all([
      proc.exited,
      new Response(proc.stderr).text(),
    ]);
    if (code !== 0) {
      return {
        status: "error",
        message: `season sweep psql exit ${code}: ${stderr.trim() || "failed"}`,
      };
    }
    return { status: "seeded" };
  } catch (err) {
    return {
      status: "error",
      message: err instanceof Error ? err.message : String(err),
    };
  }
}

export type LocalAiPoolEnsureResult =
  | { status: "ready"; formatCount: number }
  | { status: "in-progress" }
  | { status: "triggered" }
  | { status: "error"; message: string };

/**
 * Ensures local dev has a populated multi-format AI deck pool after a fresh DB
 * reset or seed by checking `automation_sync_state` + `ai_system_pool_entry`
 * and checking actual Commander selection against the service's release.
 */
export async function ensureLocalAiDeckPool(params: {
  commanderManifestPath?: string | undefined;
  supabaseUrl: string;
  secretKey: string;
  apiUrl: string;
  reconcileSecret: string;
  fetchImpl?: typeof fetch;
}): Promise<LocalAiPoolEnsureResult> {
  const { supabaseUrl, secretKey, apiUrl, reconcileSecret } = params;
  const doFetch = params.fetchImpl ?? fetch;
  const base = supabaseUrl.replace(/\/$/, "");
  const headers = {
    apikey: secretKey,
    Authorization: `Bearer ${secretKey}`,
    "Accept-Profile": "app",
  };

  try {
    const stateRes = await doFetch(
      `${base}/rest/v1/automation_sync_state?domain=eq.ai_system_pool&select=last_success_at,lease_owner`,
      { headers },
    );
    if (!stateRes.ok) {
      return {
        status: "error",
        message: `automation_sync_state HTTP ${stateRes.status}`,
      };
    }
    const stateRows = (await stateRes.json()) as Array<{
      last_success_at?: string | null;
      lease_owner?: string | null;
    }>;
    const syncState = stateRows[0];
    if (syncState?.lease_owner) {
      return { status: "in-progress" };
    }

    const poolRes = await doFetch(
      `${base}/rest/v1/ai_system_pool_entry?active=eq.true&stage2_verified=eq.true&select=format_key&limit=500`,
      { headers },
    );
    if (!poolRes.ok) {
      return {
        status: "error",
        message: `ai_system_pool_entry HTTP ${poolRes.status}`,
      };
    }
    const poolRows = (await poolRes.json()) as Array<{ format_key?: string }>;
    const formats = new Set(
      poolRows
        .map((r) => r.format_key)
        .filter((k): k is string => typeof k === "string" && k.length > 0),
    );
    if (syncState?.last_success_at && formats.size >= 2 && formats.has("commander")) {
      const baseQuery: Record<string, unknown> = { formatKey: "commander", playMode: "open" };
      if (params.commanderManifestPath) {
        const manifest = JSON.parse(readFileSync(params.commanderManifestPath, "utf8"));
        if (!manifest?.legalityRevisionId || !manifest.releaseId) {
          return { status: "error", message: "Commander manifest is missing release or legality IDs" };
        }
        baseQuery.legalityRevisionId = manifest.legalityRevisionId;
        baseQuery.releaseId = manifest.releaseId;
      }
      // Verify real selectability across Commander Brackets 1 through 5 (exact match),
      // not merely non-zero database row counts or unbracketed fallback selection.
      let allBracketsReady = true;
      for (const bracket of [1, 2, 3, 4, 5]) {
        const selection = await doFetch(`${base}/rest/v1/rpc/select_ai_pool_deck`, {
          method: "POST",
          headers: { ...headers, "Content-Profile": "app", "Content-Type": "application/json" },
          body: JSON.stringify({
            p_query: { ...baseQuery, targetBracket: bracket, exactBracket: true },
          }),
        });
        if (!selection.ok) {
          return { status: "error", message: `select_ai_pool_deck HTTP ${selection.status}` };
        }
        const result = (await selection.json()) as { found: boolean; reason?: string };
        if (result.found !== true) {
          if (result.reason !== "empty_pool" && result.reason !== "no_legality_revision") {
            return {
              status: "error",
              message: `Commander bracket ${bracket} deck selection failed (${result.reason})`,
            };
          }
          allBracketsReady = false;
          break;
        }
      }
      if (allBracketsReady) return { status: "ready", formatCount: formats.size };
    }

    // Ensure local catalog has stage2_playable cards before importing AI decks
    // (fresh local DB resets start with 0 stage2_playable rows until scryfall_catalog runs).
    const cardRes = await doFetch(
      `${base}/rest/v1/card_definition?stage2_playable=eq.true&select=id&limit=1`,
      { headers },
    );
    const cardRows = cardRes.ok
      ? ((await cardRes.json()) as Array<{ id?: string }>)
      : [];
    const reconcileUrl = `${apiUrl.replace(/\/$/, "")}/v1/internal/reconcile`;
    const reconcileHeaders = {
      "Content-Type": "application/json",
      "x-spellwake-reconcile": reconcileSecret,
    };
    if (cardRes.ok && cardRows.length === 0) {
      const catRes = await doFetch(reconcileUrl, {
        method: "POST",
        headers: reconcileHeaders,
        body: JSON.stringify({ domains: ["scryfall_catalog"] }),
      });
      if (!catRes.ok) {
        return {
          status: "error",
          message: `scryfall_catalog reconcile HTTP ${catRes.status}`,
        };
      }
    }

    const recRes = await doFetch(reconcileUrl, {
      method: "POST",
      headers: reconcileHeaders,
      body: JSON.stringify({
        domains: ["commander_brackets", "canlander_points", "ai_system_pool"],
      }),
    });
    if (!recRes.ok) {
      return {
        status: "error",
        message: `reconcile HTTP ${recRes.status}`,
      };
    }
    return { status: "triggered" };
  } catch (error) {
    return {
      status: "error",
      message: error instanceof Error ? error.message : String(error),
    };
  }
}

function printHealthTable(services: readonly ServiceHealth[]): void {
  console.log("\nSpellwake Local Stack Status:");
  for (const service of services) {
    const badge = service.isHealthy ? "OK  " : "DOWN";
    console.log(
      `  [${badge}] ${service.name.padEnd(22)} ${service.url.padEnd(26)} ${service.detail}`,
    );
  }
  console.log("");
}

async function collectAllHealth(
  includeSite = true,
): Promise<ServiceHealth[]> {
  const probes = [
    probeFrontendWeb(),
    ...(includeSite ? [probeLandingSite()] : []),
    probeBackendApi(),
    probeSupabaseAuth(),
    probePostgres(),
    probeMailInbox(),
  ];
  return Promise.all(probes);
}

function printHelp(): void {
  console.log(`Spellwake Local Dev Stack

Usage:
  bun run local:dev                 Start all local services and verify health
  bun run local:check               Check health of all local services and exit
  bun run local:dev -- --no-native  Start API without loading the card catalog (fast boot)
  bun run local:dev -- --no-ai      Disable the co-located AI bot runtime
  bun run local:dev -- --no-site    Skip building and serving the apps/site landing page
  bun run local:dev -- --build      Rebuild application_api before starting (defaults to 2 Cargo jobs)
  bun run local:build:linux         Export the Linux API to services/application/target/local-linux
                                    with Docker Buildx (6 GiB RAM, 2 GiB swap, 2 CPUs)
`);
}

async function main(): Promise<number> {
  const options = parseCliOptions(process.argv.slice(2));
  if (options.showHelp) {
    printHelp();
    return 0;
  }

  if (options.isCheckOnly) {
    const services = await collectAllHealth();
    printHealthTable(services);
    return services.every((s) => s.isHealthy) ? 0 : 1;
  }

  const spawned: Array<{ label: string; proc: Bun.Subprocess }> = [];
  let isShuttingDown = false;
  let stripeTimer: ReturnType<typeof setInterval> | undefined;

  const shutdown = (signal: string): void => {
    if (isShuttingDown) return;
    isShuttingDown = true;
    clearInterval(stripeTimer);
    console.log(`\n[stack] Received ${signal}, stopping managed services...`);
    for (const child of spawned) {
      try {
        child.proc.kill();
      } catch {
        // Process already exited.
      }
    }
  };

  process.on("SIGINT", () => shutdown("SIGINT"));
  process.on("SIGTERM", () => shutdown("SIGTERM"));

  // 1. Local Supabase
  const supabaseResult = await ensureSupabaseRunning();
  if (supabaseResult.status === "error") {
    console.error(`[error] ${supabaseResult.message}`);
    return 1;
  }

  const appDotEnv = readDotEnvFile(join(APPLICATION_DIR, ".env.local"));
  const playDotEnv = readDotEnvFile(join(PLAY_APP_DIR, ".env.local"));

  // 2. Backend API (application_api)
  const existingApi = await probeBackendApi();
  let resolvedPublishableKey: string | null =
    playDotEnv["VITE_SUPABASE_PUBLISHABLE_KEY"] ??
    appDotEnv["SPELLWAKE_SUPABASE_PUBLISHABLE_KEY"] ??
    process.env["SPELLWAKE_SUPABASE_PUBLISHABLE_KEY"] ??
    null;

  if (existingApi.isHealthy && !options.shouldBuildApi) {
    console.log(
      `[api] Already running at ${LOCAL_API_URL} (${existingApi.detail})`,
    );
  } else {
    const keysResult = await resolveSupabaseKeys({
      baseEnv: process.env,
      appDotEnv,
      playDotEnv,
    });
    if (keysResult.status === "error") {
      console.error(`[error] ${keysResult.message}`);
      return 1;
    }
    resolvedPublishableKey = keysResult.data.publishableKey;

    let binary = selectApiBinary(APPLICATION_DIR);
    if (options.shouldBuildApi || binary.status === "missing") {
      const buildCode = await buildApiBinary();
      if (buildCode !== 0) {
        console.error(
          `[error] cargo build failed with exit code ${buildCode}. On Windows, run from a Visual Studio Developer shell (with link.exe on PATH) or use a prebuilt application_api binary.`,
        );
        return 1;
      }
      binary = selectApiBinary(APPLICATION_DIR);
      if (binary.status === "missing") {
        console.error("[error] application_api binary not found after build.");
        return 1;
      }
    }

    const nativeAssets = options.isNativeEnabled
      ? discoverNativeRuntimeAssets()
      : null;
    const codexCliPath = resolveCodexCliPath(process.env);
    const defaultCodexHome = join(homedir(), ".codex");
    const codexHomePath = existsSync(defaultCodexHome)
      ? defaultCodexHome
      : null;

    const apiEnv = buildApiEnvironment({
      baseEnv: process.env,
      dotEnv: appDotEnv,
      supabaseKeys: keysResult.data,
      nativeAssets,
      codexCliPath,
      codexHomePath,
      options,
    });

    if (
      binary.profile === "debug" && apiEnv.hasNativeRuntime &&
      apiEnv.env["SPELLWAKE_SUPABASE_URL"] === LOCAL_SUPABASE_URL &&
      apiEnv.env["SPELLWAKE_API_BIND"] === LOCAL_API_BIND
    ) {
      const tools = Bun.spawn(
        ["docker", "exec", "-i", "supabase_db_spellwake-application-local",
          "psql", "-X", "-q", "-U", "postgres", "-d", "postgres", "-v", "ON_ERROR_STOP=1"],
        { stdin: Bun.file(join(APPLICATION_DIR, "supabase/local/developer-tools.sql")), stderr: "inherit" },
      );
      if (await tools.exited !== 0) {
        console.warn("[api] Local match adjustments are unavailable.");
      }
    }

    const stripeEnabled = configureLocalStripe(apiEnv.env);
    if (stripeEnabled) {
      if (
        apiEnv.env["SPELLWAKE_SUPABASE_URL"] !== LOCAL_SUPABASE_URL ||
        apiEnv.env["SPELLWAKE_API_BIND"] !== LOCAL_API_BIND
      ) {
        throw new Error("Local Stripe requires the loopback API and Supabase stack.");
      }
      apiEnv.env["SPELLWAKE_RECONCILE_SECRET"] ??= crypto.randomUUID();
      await ensurePrivateBucket(
        apiEnv.env["SPELLWAKE_PAYMENT_EVIDENCE_BUCKET"]!,
        LOCAL_SUPABASE_URL,
        keysResult.data.secretKey,
      );
      const enableCheckout = Bun.spawn(
        [
          "docker",
          "exec",
          "-i",
          "supabase_db_spellwake-application-local",
          "psql",
          "-X",
          "-q",
          "-U",
          "postgres",
          "-d",
          "postgres",
          "-c",
          "UPDATE app.cosmetic_checkout SET provider = 'stripe' WHERE provider = 'off';",
        ],
        { stdout: "ignore", stderr: "pipe" },
      );
      if ((await enableCheckout.exited) !== 0) {
        console.warn("[api] Could not enable local cosmetic_checkout provider.");
      }
      console.log("[api] Stripe test mode enabled.");
    }
    if (configureLocalModeration(apiEnv.env)) {
      console.log("[api] TypeSafe Jev moderation enabled.");
    }
    for (const note of apiEnv.notes) {
      console.log(`[api] ${note}`);
    }

    if (apiEnv.hasNativeRuntime) {
      await ensurePrivateBucket(
        NATIVE_ARTIFACT_BUCKET,
        apiEnv.env["SPELLWAKE_SUPABASE_URL"] ?? LOCAL_SUPABASE_URL,
        keysResult.data.secretKey,
      );
    }

    const bootHint =
      binary.profile === "debug" && apiEnv.hasNativeRuntime
        ? " (debug build compiling the card catalog, ~60-100s)"
        : "";
    console.log(
      `[api] Starting ${binary.profile} binary: ${binary.path}${bootHint}`,
    );

    const apiProc = Bun.spawn([binary.path], {
      cwd: REPO_ROOT,
      env: apiEnv.env,
      stdout: "pipe",
      stderr: "pipe",
    });
    spawned.push({ label: "api", proc: apiProc });
    pipePrefixedLines(apiProc.stdout, "[api]", (line) => console.log(line));
    pipePrefixedLines(apiProc.stderr, "[api]", (line) => console.error(line));

    const apiReady = await waitForHealth({
      label: "api",
      probe: probeBackendApi,
      processExit: apiProc.exited,
      timeoutMs:
        binary.profile === "debug" && apiEnv.hasNativeRuntime
          ? 240_000
          : apiEnv.hasNativeRuntime
            ? 120_000
            : 30_000,
    });
    if (apiReady.status === "error") {
      console.error(`[error] ${apiReady.message}`);
      shutdown("startup-failure");
      return 1;
    }
    if (stripeEnabled) {
      stripeTimer = pollLocalStripe(
        LOCAL_API_URL,
        apiEnv.env["SPELLWAKE_RECONCILE_SECRET"]!,
      );
    }
    console.log(`[api] Ready at ${LOCAL_API_URL} (${apiReady.data.detail})`);

    const reconcileSecret = apiEnv.env["SPELLWAKE_RECONCILE_SECRET"];
    if (
      reconcileSecret &&
      apiEnv.env["SPELLWAKE_SUPABASE_URL"] === LOCAL_SUPABASE_URL &&
      apiEnv.env["SPELLWAKE_API_BIND"] === LOCAL_API_BIND
    ) {
      void ensureLocalActiveSeason({
        supabaseUrl: LOCAL_SUPABASE_URL,
        secretKey: keysResult.data.secretKey,
      }).then((seasonOutcome) => {
        if (seasonOutcome.status === "seeded") {
          console.log(
            "[api] Active quarterly season was missing; bootstrapped current season & supply.",
          );
        } else if (seasonOutcome.status === "error") {
          console.warn(
            `[api] Local active season check skipped: ${seasonOutcome.message}`,
          );
        }
      });
      void ensureLocalAiDeckPool({
        commanderManifestPath: apiEnv.env["SPELLWAKE_COMMANDER_RELEASE_MANIFEST"],
        supabaseUrl: LOCAL_SUPABASE_URL,
        secretKey: keysResult.data.secretKey,
        apiUrl: LOCAL_API_URL,
        reconcileSecret,
      }).then((outcome) => {
        if (outcome.status === "triggered") {
          console.log(
            "[api] Local AI deck pool was empty/incomplete; triggered background sync (commander_brackets, canlander_points, ai_system_pool).",
          );
        } else if (outcome.status === "error") {
          console.warn(
            `[api] Local AI deck pool check skipped: ${outcome.message}`,
          );
        }
      });
    }
  }

  // 3. Frontend .env.local check + Vite dev server (apps/play)
  ensurePlayEnvFile(resolvedPublishableKey);
  const existingWeb = await probeFrontendWeb();
  if (existingWeb.isHealthy) {
    console.log(`[web] Already running at ${LOCAL_WEB_URL}`);
  } else {
    console.log("[web] Starting apps/play Vite dev server...");
    const webProc = Bun.spawn(
      [process.execPath, "run", "--cwd", PLAY_APP_DIR, "dev"],
      {
        cwd: REPO_ROOT,
        env: process.env,
        stdout: "pipe",
        stderr: "pipe",
      },
    );
    spawned.push({ label: "web", proc: webProc });
    pipePrefixedLines(webProc.stdout, "[web]", (line) => console.log(line));
    pipePrefixedLines(webProc.stderr, "[web]", (line) => console.error(line));

    const webReady = await waitForHealth({
      label: "web",
      probe: probeFrontendWeb,
      processExit: webProc.exited,
      timeoutMs: 60_000,
    });
    if (webReady.status === "error") {
      console.error(`[error] ${webReady.message}`);
      shutdown("startup-failure");
      return 1;
    }
    console.log(`[web] Ready at ${LOCAL_WEB_URL}`);
  }

  // 4. Landing page server (apps/site)
  if (options.isSiteEnabled) {
    const existingSite = await probeLandingSite();
    if (existingSite.isHealthy) {
      console.log(`[site] Already running at ${LOCAL_SITE_URL}`);
    } else {
      console.log("[site] Building and starting apps/site landing page...");
      const siteProc = Bun.spawn(
        [process.execPath, SITE_BUILD_SCRIPT, "--serve"],
        {
          cwd: REPO_ROOT,
          env: {
            ...process.env,
            PORT: new URL(LOCAL_SITE_URL).port || "6236",
            SITE_PREVIEW_PLAY_PORT: new URL(LOCAL_WEB_URL).port || "6204",
          },
          stdout: "pipe",
          stderr: "pipe",
        },
      );
      spawned.push({ label: "site", proc: siteProc });
      pipePrefixedLines(siteProc.stdout, "[site]", (line) => console.log(line));
      pipePrefixedLines(siteProc.stderr, "[site]", (line) =>
        console.error(line),
      );

      const siteReady = await waitForHealth({
        label: "site",
        probe: probeLandingSite,
        processExit: siteProc.exited,
        timeoutMs: 60_000,
      });
      if (siteReady.status === "error") {
        console.error(`[error] ${siteReady.message}`);
        shutdown("startup-failure");
        return 1;
      }
      console.log(`[site] Ready at ${LOCAL_SITE_URL}`);
    }
  }

  // 5. Final full-stack verification banner
  const finalHealth = await collectAllHealth(options.isSiteEnabled);
  printHealthTable(finalHealth);
  if (!finalHealth.every((s) => s.isHealthy)) {
    console.error(
      "[error] One or more services failed final health verification.",
    );
    shutdown("health-check-failed");
    return 1;
  }

  if (spawned.length === 0) {
    console.log(
      "All local services were already running and verified healthy.",
    );
    return 0;
  }

  console.log(
    `Managing ${spawned.map((s) => s.label).join(", ")}. Press Ctrl+C to stop managed services.`,
  );

  // Watch spawned children; report immediately if any crashes unexpectedly.
  const firstExit = await Promise.race(
    spawned.map(async (child) => ({
      label: child.label,
      code: await child.proc.exited,
    })),
  );

  if (!isShuttingDown) {
    console.error(
      `[error] Managed service "${firstExit.label}" exited unexpectedly (code ${firstExit.code}). Stopping remaining managed services.`,
    );
    shutdown("child-crash");
    return firstExit.code === 0 ? 1 : firstExit.code;
  }

  await Promise.all(spawned.map((c) => c.proc.exited));
  return 0;
}

if (import.meta.main) {
  process.exitCode = await main();
}

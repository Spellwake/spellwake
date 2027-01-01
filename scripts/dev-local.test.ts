import { afterEach, describe, expect, test } from "bun:test";
import {
  mkdirSync,
  mkdtempSync,
  rmSync,
  utimesSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  buildApiEnvironment,
  configureLocalModeration,
  discoverNativeRuntimeAssets,
  ensureLocalActiveSeason,
  ensureLocalAiDeckPool,
  LOCAL_API_BIND,
  LOCAL_DEV_RECONCILE_SECRET,
  LOCAL_FREE_COSMETICS,
  LOCAL_SUPABASE_URL,
  NATIVE_ARTIFACT_BUCKET,
  NATIVE_VIEWS_POOL,
  parseCliOptions,
  parseDotEnv,
  parseSupabaseStatusJson,
  resolveSupabaseKeys,
  selectApiBinary,
  type SupabaseLocalKeys,
} from "./dev-local.ts";

const tempDirs: string[] = [];

const SAMPLE_KEYS: SupabaseLocalKeys = {
  publishableKey: "test-publishable-key",
  secretKey: "test-secret-key",
};

function makeTempDir(prefix: string): string {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop();
    if (dir) rmSync(dir, { recursive: true, force: true });
  }
});

describe("dev-local CLI, dotenv, and Supabase key resolution", () => {
  test("parses default CLI options and overrides", () => {
    expect(parseCliOptions([])).toEqual({
      isCheckOnly: false,
      shouldBuildApi: false,
      isNativeEnabled: true,
      isAiEnabled: true,
      isSiteEnabled: true,
      showHelp: false,
    });

    expect(
      parseCliOptions([
        "--check",
        "--build",
        "--no-native",
        "--no-ai",
        "--no-site",
        "-h",
      ]),
    ).toEqual({
      isCheckOnly: true,
      shouldBuildApi: true,
      isNativeEnabled: false,
      isAiEnabled: false,
      isSiteEnabled: false,
      showHelp: true,
    });
  });

  test("parses dotenv files ignoring comments, blanks, and unquoting values", () => {
    const parsed = parseDotEnv(`
      # Comment line
      SPELLWAKE_AI_ENABLED=true
      SPELLWAKE_AI_PROVIDER="hybrid"
      SPELLWAKE_AI_NORMAL_MODEL='gpt-6-luna'
      INVALID LINE
      =missing_key
      SPELLWAKE_AI_ADVANCED_MODEL=gemini-helium
    `);
    expect(parsed).toEqual({
      SPELLWAKE_AI_ENABLED: "true",
      SPELLWAKE_AI_PROVIDER: "hybrid",
      SPELLWAKE_AI_NORMAL_MODEL: "gpt-6-luna",
      SPELLWAKE_AI_ADVANCED_MODEL: "gemini-helium",
    });
  });

  test("parses supabase status JSON even with leading CLI warnings", () => {
    const output = `WARN: deprecated key\n{\n  "PUBLISHABLE_KEY": "pub-123",\n  "SECRET_KEY": "sec-456"\n}\n`;
    expect(parseSupabaseStatusJson(output)).toEqual({
      publishableKey: "pub-123",
      secretKey: "sec-456",
    });
  });

  test("resolves Supabase keys from dotenv and falls back to CLI status JSON", async () => {
    const fromEnv = await resolveSupabaseKeys({
      baseEnv: {},
      appDotEnv: { SPELLWAKE_SUPABASE_SECRET_KEY: "sec-from-app" },
      playDotEnv: { VITE_SUPABASE_PUBLISHABLE_KEY: "pub-from-play" },
      queryStatusJson: async () => null,
    });
    expect(fromEnv).toEqual({
      status: "success",
      data: { publishableKey: "pub-from-play", secretKey: "sec-from-app" },
    });

    const fromCli = await resolveSupabaseKeys({
      baseEnv: {},
      appDotEnv: {},
      playDotEnv: {},
      queryStatusJson: async () =>
        JSON.stringify({
          PUBLISHABLE_KEY: "pub-cli",
          SECRET_KEY: "sec-cli",
        }),
    });
    expect(fromCli).toEqual({
      status: "success",
      data: { publishableKey: "pub-cli", secretKey: "sec-cli" },
    });

    const missing = await resolveSupabaseKeys({
      baseEnv: {},
      appDotEnv: {},
      playDotEnv: {},
      queryStatusJson: async () => null,
    });
    expect(missing.status).toBe("error");
  });
});

describe("dev-local native asset discovery and binary selection", () => {
  test("discovers complete native runtime cache including commander manifest", () => {
    const cacheDir = makeTempDir("sw-native-cache-");
    writeFileSync(join(cacheDir, "oracle-metadata.json"), "{}");
    writeFileSync(join(cacheDir, "oracle-cards.jsonl.gz"), "gz");
    writeFileSync(join(cacheDir, "creature-vocabulary.input.v1.json"), "{}");
    writeFileSync(join(cacheDir, "commander-release-manifest.json"), "{}");
    writeFileSync(
      join(cacheDir, "commander-release-manifest.sha256"),
      "sha256:abcdef123456\n",
    );

    const discovered = discoverNativeRuntimeAssets(cacheDir);
    expect(discovered).not.toBeNull();
    expect(discovered?.commanderManifestSha256).toBe("sha256:abcdef123456");
    expect(discovered?.cataloguePath).toBe(
      join(cacheDir, "oracle-cards.jsonl.gz"),
    );
  });

  test("returns null when required native runtime files are missing", () => {
    const cacheDir = makeTempDir("sw-native-empty-");
    writeFileSync(join(cacheDir, "oracle-metadata.json"), "{}");
    expect(discoverNativeRuntimeAssets(cacheDir)).toBeNull();
  });

  test("prefers optimized release or dev-fast binaries over debug and falls back to debug when alone", () => {
    const appDir = makeTempDir("sw-app-bin-");
    const debugDir = join(appDir, "target", "debug");
    mkdirSync(debugDir, { recursive: true });

    const debugBin = join(debugDir, "application_api");
    writeFileSync(debugBin, "debug");
    expect(selectApiBinary(appDir, "linux")).toEqual({
      status: "found",
      path: debugBin,
      profile: "debug",
    });

    const releaseDir = join(appDir, "target", "release");
    mkdirSync(releaseDir, { recursive: true });
    const releaseBin = join(releaseDir, "application_api");
    writeFileSync(releaseBin, "release");

    const older = new Date("2026-01-01T00:00:00Z");
    const newer = new Date("2026-01-03T00:00:00Z");
    utimesSync(releaseBin, older, older);
    utimesSync(debugBin, newer, newer);

    // Even when debug has a newer timestamp, release is preferred over unoptimized debug.
    expect(selectApiBinary(appDir, "linux")).toEqual({
      status: "found",
      path: releaseBin,
      profile: "release",
    });

    const devFastDir = join(appDir, "target", "dev-fast");
    mkdirSync(devFastDir, { recursive: true });
    const devFastBin = join(devFastDir, "application_api");
    writeFileSync(devFastBin, "dev-fast");
    const devFastTime = new Date("2026-01-02T00:00:00Z");
    utimesSync(devFastBin, devFastTime, devFastTime);
    expect(selectApiBinary(appDir, "linux")).toEqual({
      status: "found",
      path: devFastBin,
      profile: "dev-fast",
    });
  });
});

describe("dev-local API environment assembly", () => {
  test("wires local Supabase, native gameplay, commander admission, and ChatGPT AI", () => {
    const result = buildApiEnvironment({
      baseEnv: { SPELLWAKE_API_BIND: "127.0.0.1:59090" },
      dotEnv: {
        SPELLWAKE_AI_ENABLED: "true",
        SPELLWAKE_AI_PROVIDER: "chatgpt",
        SPELLWAKE_AI_NORMAL_MODEL: "gpt-6-luna",
      },
      supabaseKeys: SAMPLE_KEYS,
      nativeAssets: {
        cacheDir: "/cache",
        metadataPath: "/cache/oracle-metadata.json",
        cataloguePath: "/cache/oracle-cards.jsonl.gz",
        vocabularyPath: "/cache/creature-vocabulary.input.v1.json",
        commanderManifestPath: "/cache/commander-release-manifest.json",
        commanderManifestSha256: "sha256:deadbeef",
      },
      codexCliPath: "/usr/local/bin/codex",
      codexHomePath: "/home/user/.codex",
      options: { isNativeEnabled: true, isAiEnabled: true },
    });

    expect(result.hasNativeRuntime).toBe(true);
    expect(result.hasCommanderAdmission).toBe(true);
    expect(result.hasAiRuntime).toBe(true);
    expect(result.env["SPELLWAKE_EVENT_BOTS"]).not.toBe("off");
    expect(result.env["SPELLWAKE_API_BIND"]).toBe("127.0.0.1:59090");
    expect(result.env["SPELLWAKE_CRUCIBLE_MANIFEST"]).toBe(
      join(import.meta.dir, "..", "formats", "crucible", "manifest.json"),
    );
    expect(result.env["SPELLWAKE_NATIVE_RECOVERY_MAX_RECORDS"]).toBe("10000");
    expect(result.env["SPELLWAKE_NATIVE_RECOVERY_MAX_BYTES"]).toBe("67108864");
    expect(result.env["SPELLWAKE_SUPABASE_URL"]).toBe(LOCAL_SUPABASE_URL);
    expect(result.env["SPELLWAKE_SUPABASE_PUBLISHABLE_KEY"]).toBe(
      SAMPLE_KEYS.publishableKey,
    );
    expect(result.env["SPELLWAKE_SUPABASE_SECRET_KEY"]).toBe(
      SAMPLE_KEYS.secretKey,
    );
    expect(result.env["SPELLWAKE_FREE_BACK_ID"]).toBe(
      LOCAL_FREE_COSMETICS.backId,
    );
    expect(result.env["SPELLWAKE_NATIVE_VIEWS_POOL"]).toBe(NATIVE_VIEWS_POOL);
    expect(result.env["SPELLWAKE_NATIVE_ARTIFACT_BUCKET"]).toBe(
      NATIVE_ARTIFACT_BUCKET,
    );
    expect(result.env["SPELLWAKE_AI_CODEX_CLI"]).toBe("/usr/local/bin/codex");
    expect(result.env["SPELLWAKE_AI_CODEX_HOME"]).toBe("/home/user/.codex");
  });

  test("gracefully disables AI when Codex CLI is missing instead of failing startup", () => {
    const result = buildApiEnvironment({
      baseEnv: { SPELLWAKE_NATIVE_RECOVERY_MAX_RECORDS: "12000" },
      dotEnv: {
        SPELLWAKE_AI_ENABLED: "true",
        SPELLWAKE_AI_PROVIDER: "chatgpt",
      },
      supabaseKeys: SAMPLE_KEYS,
      nativeAssets: {
        cacheDir: "/cache",
        metadataPath: "/cache/oracle-metadata.json",
        cataloguePath: "/cache/oracle-cards.jsonl.gz",
        vocabularyPath: "/cache/creature-vocabulary.input.v1.json",
        commanderManifestPath: null,
        commanderManifestSha256: null,
      },
      codexCliPath: null,
      codexHomePath: null,
      options: { isNativeEnabled: true, isAiEnabled: true },
    });

    expect(result.env["SPELLWAKE_API_BIND"]).toBe(LOCAL_API_BIND);
    expect(result.env["SPELLWAKE_NATIVE_RECOVERY_MAX_RECORDS"]).toBe("12000");
    expect(result.hasNativeRuntime).toBe(true);
    expect(result.hasCommanderAdmission).toBe(false);
    expect(result.hasAiRuntime).toBe(false);
    expect(result.env["SPELLWAKE_AI_ENABLED"]).toBe("false");
    expect(result.env["SPELLWAKE_EVENT_BOTS"]).toBe("off");
    expect(result.notes.some((n) => n.includes("Codex CLI"))).toBe(true);
  });

  test("wires Codex CLI defaults when SPELLWAKE_AI_PROVIDER=hybrid", () => {
    const result = buildApiEnvironment({
      baseEnv: {},
      dotEnv: {
        SPELLWAKE_AI_ENABLED: "true",
        SPELLWAKE_AI_PROVIDER: "hybrid",
      },
      supabaseKeys: SAMPLE_KEYS,
      nativeAssets: {
        metadataPath: "/tmp/oracle-metadata.json",
        snapshotPath: "/tmp/oracle-cards.jsonl.gz",
        vocabularyPath: "/tmp/creature-vocabulary.input.v1.json",
      },
      codexCliPath: "/usr/local/bin/codex",
      codexHomePath: "/home/user/.codex",
      options: { isNativeEnabled: true, isAiEnabled: true },
    });

    expect(result.hasAiRuntime).toBe(true);
    expect(result.env["SPELLWAKE_AI_CODEX_CLI"]).toBe("/usr/local/bin/codex");
    expect(result.env["SPELLWAKE_AI_CODEX_HOME"]).toBe("/home/user/.codex");
  });

  test("strips native runtime vars and disables AI when --no-native is passed", () => {
    const result = buildApiEnvironment({
      baseEnv: { SPELLWAKE_NATIVE_VIEWS_POOL: "dynamic-catalog-current" },
      dotEnv: {
        SPELLWAKE_AI_ENABLED: "true",
        SPELLWAKE_AI_PROVIDER: "chatgpt",
      },
      supabaseKeys: SAMPLE_KEYS,
      nativeAssets: null,
      codexCliPath: "/usr/local/bin/codex",
      codexHomePath: "/home/user/.codex",
      options: { isNativeEnabled: false, isAiEnabled: true },
    });

    expect(result.hasNativeRuntime).toBe(false);
    expect(result.hasAiRuntime).toBe(false);
    expect(result.env["SPELLWAKE_NATIVE_VIEWS_POOL"]).toBeUndefined();
    expect(result.env["SPELLWAKE_AI_ENABLED"]).toBe("false");
    expect(result.env["SPELLWAKE_EVENT_BOTS"]).toBe("off");
    expect(result.env["SPELLWAKE_RECONCILE_SECRET"]).toBe(
      LOCAL_DEV_RECONCILE_SECRET,
    );
  });

  test("does not set default local reconcile secret for non-loopback Supabase", () => {
    const result = buildApiEnvironment({
      baseEnv: { SPELLWAKE_SUPABASE_URL: "https://example.supabase.co" },
      dotEnv: {},
      supabaseKeys: SAMPLE_KEYS,
      nativeAssets: null,
      codexCliPath: null,
      codexHomePath: null,
      options: { isNativeEnabled: false, isAiEnabled: false },
    });

    expect(result.env["SPELLWAKE_RECONCILE_SECRET"]).toBeUndefined();
  });
});

describe("dev-local AI deck pool auto-sync", () => {
  test("skips reconcile when ai_system_pool already succeeded with multi-format decks", async () => {
    const calls: string[] = [];
    const fetchImpl = (async (input: string | URL | Request) => {
      const url = String(input);
      calls.push(url);
      if (url.endsWith("/rpc/select_ai_pool_deck")) {
        return Response.json({ found: true });
      }
      if (url.includes("automation_sync_state")) {
        return new Response(
          JSON.stringify([
            { last_success_at: "2026-12-12T17:00:00Z", lease_owner: null },
          ]),
          { status: 200 },
        );
      }
      return new Response(
        JSON.stringify([
          { format_key: "commander" },
          { format_key: "standard" },
          { format_key: "modern" },
        ]),
        { status: 200 },
      );
    }) as typeof fetch;

    const result = await ensureLocalAiDeckPool({
      supabaseUrl: LOCAL_SUPABASE_URL,
      secretKey: "sec",
      apiUrl: "http://127.0.0.1:58080",
      reconcileSecret: LOCAL_DEV_RECONCILE_SECRET,
      fetchImpl,
    });
    expect(result).toEqual({ status: "ready", formatCount: 3 });
    expect(
      calls.filter((u) => u.endsWith("/rpc/select_ai_pool_deck")).length,
    ).toBe(5);
    expect(calls.some((u) => u.includes("/v1/internal/reconcile"))).toBe(false);
  });

  test("triggers ai_system_pool reconcile when exact Commander Bracket 5 has no selectable deck", async () => {
    const reconcileBodies: unknown[] = [];
    const fetchImpl = (async (
      input: string | URL | Request,
      init?: RequestInit,
    ) => {
      const url = String(input);
      if (url.endsWith("/rpc/select_ai_pool_deck")) {
        const body = JSON.parse(String(init?.body ?? "{}")) as {
          p_query?: { targetBracket?: number };
        };
        return body.p_query?.targetBracket === 5
          ? Response.json({ found: false, reason: "empty_pool" })
          : Response.json({ found: true });
      }
      if (url.includes("automation_sync_state")) {
        return new Response(
          JSON.stringify([
            { last_success_at: "2026-12-12T17:00:00Z", lease_owner: null },
          ]),
          { status: 200 },
        );
      }
      if (url.includes("ai_system_pool_entry")) {
        return new Response(
          JSON.stringify([
            { format_key: "commander" },
            { format_key: "standard" },
            { format_key: "modern" },
          ]),
          { status: 200 },
        );
      }
      if (url.includes("card_definition")) {
        return new Response(JSON.stringify([{ id: "c1" }]), { status: 200 });
      }
      reconcileBodies.push(JSON.parse(String(init?.body ?? "{}")));
      return new Response(JSON.stringify({ status: "success" }), {
        status: 202,
      });
    }) as typeof fetch;

    const result = await ensureLocalAiDeckPool({
      supabaseUrl: LOCAL_SUPABASE_URL,
      secretKey: "sec",
      apiUrl: "http://127.0.0.1:58080",
      reconcileSecret: LOCAL_DEV_RECONCILE_SECRET,
      fetchImpl,
    });
    expect(result).toEqual({ status: "triggered" });
    expect(reconcileBodies).toEqual([
      { domains: ["commander_brackets", "canlander_points", "ai_system_pool"] },
    ]);
  });

  test("triggers scryfall_catalog then ai_system_pool when local catalog has 0 stage2_playable cards", async () => {
    const reconcileBodies: unknown[] = [];
    const fetchImpl = (async (
      input: string | URL | Request,
      init?: RequestInit,
    ) => {
      const url = String(input);
      if (url.includes("automation_sync_state")) {
        return new Response(
          JSON.stringify([{ last_success_at: null, lease_owner: null }]),
          { status: 200 },
        );
      }
      if (url.includes("ai_system_pool_entry")) {
        return new Response(JSON.stringify([{ format_key: "commander" }]), {
          status: 200,
        });
      }
      if (url.includes("card_definition")) {
        return new Response(JSON.stringify([]), { status: 200 });
      }
      reconcileBodies.push(JSON.parse(String(init?.body ?? "{}")));
      return new Response(JSON.stringify({ status: "success" }), {
        status: 202,
      });
    }) as typeof fetch;

    const result = await ensureLocalAiDeckPool({
      supabaseUrl: LOCAL_SUPABASE_URL,
      secretKey: "sec",
      apiUrl: "http://127.0.0.1:58080",
      reconcileSecret: LOCAL_DEV_RECONCILE_SECRET,
      fetchImpl,
    });
    expect(result).toEqual({ status: "triggered" });
    expect(reconcileBodies).toEqual([
      { domains: ["scryfall_catalog"] },
      { domains: ["commander_brackets", "canlander_points", "ai_system_pool"] },
    ]);
  });
});

describe("dev-local TypeSafe Jev moderation auto-load", () => {
  test("preserves existing TYPESAFE_API_KEY without calling Infisical", () => {
    let called = false;
    const env: Record<string, string> = {
      TYPESAFE_API_KEY: "explicit-key",
      SPELLWAKE_INFISICAL_PROJECT_ID: "proj-1",
    };
    expect(
      configureLocalModeration(env, () => {
        called = true;
        return "from-infisical";
      }),
    ).toBe(true);
    expect(called).toBe(false);
    expect(env["TYPESAFE_API_KEY"]).toBe("explicit-key");
  });

  test("auto-loads TYPESAFE_API_KEY from Infisical when project binding is set", () => {
    const calls: Array<{ projectId: string; profile?: string }> = [];
    const env: Record<string, string> = {
      SPELLWAKE_INFISICAL_PROJECT_ID: "proj-1",
      SPELLWAKE_INFISICAL_PROFILE: "work",
    };
    expect(
      configureLocalModeration(env, (projectId, profile) => {
        calls.push({ projectId, profile });
        return "fetched-jev-key";
      }),
    ).toBe(true);
    expect(calls).toEqual([{ projectId: "proj-1", profile: "work" }]);
    expect(env["TYPESAFE_API_KEY"]).toBe("fetched-jev-key");
  });

  test("returns false cleanly when no Infisical binding is present", () => {
    const env: Record<string, string> = {};
    expect(configureLocalModeration(env, () => "unused")).toBe(false);
    expect(env["TYPESAFE_API_KEY"]).toBeUndefined();
  });
});

describe("dev-local quarterly season rollover check", () => {
  test("returns ready when current UTC quarter is active and no expired active season exists", async () => {
    let swept = false;
    const result = await ensureLocalActiveSeason({
      supabaseUrl: LOCAL_SUPABASE_URL,
      secretKey: SAMPLE_KEYS.secretKey,
      now: new Date("2027-01-01T02:00:00Z"),
      fetchImpl: (async (url: string | URL | Request) => {
        const text = String(url);
        if (text.includes("start_at=lte.")) {
          return new Response(JSON.stringify([{ id: "season-27-q1" }]), { status: 200 });
        }
        return new Response(JSON.stringify([]), { status: 200 });
      }) as typeof fetch,
      runDbSweep: async () => {
        swept = true;
        return { ok: true };
      },
    });
    expect(result).toEqual({ status: "ready" });
    expect(swept).toBe(false);
  });

  test("runs rollover sweep when prior quarter is expired-active after UTC rollover", async () => {
    let swept = false;
    const result = await ensureLocalActiveSeason({
      supabaseUrl: LOCAL_SUPABASE_URL,
      secretKey: SAMPLE_KEYS.secretKey,
      now: new Date("2027-01-01T02:00:00Z"),
      fetchImpl: (async (url: string | URL | Request) => {
        const text = String(url);
        if (text.includes("start_at=lte.")) {
          return new Response(JSON.stringify([]), { status: 200 });
        }
        return new Response(JSON.stringify([{ id: "season-26-q4" }]), { status: 200 });
      }) as typeof fetch,
      runDbSweep: async () => {
        swept = true;
        return { ok: true };
      },
    });
    expect(result).toEqual({ status: "seeded" });
    expect(swept).toBe(true);
  });
});

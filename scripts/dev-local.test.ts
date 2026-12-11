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
  discoverNativeRuntimeAssets,
  LOCAL_API_BIND,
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
      showHelp: false,
    });

    expect(
      parseCliOptions(["--check", "--build", "--no-native", "--no-ai", "-h"]),
    ).toEqual({
      isCheckOnly: true,
      shouldBuildApi: true,
      isNativeEnabled: false,
      isAiEnabled: false,
      showHelp: true,
    });
  });

  test("parses dotenv files ignoring comments, blanks, and unquoting values", () => {
    const parsed = parseDotEnv(`
      # Comment line
      SPELLWAKE_AI_ENABLED=true
      SPELLWAKE_AI_PROVIDER="chatgpt"
      SPELLWAKE_AI_NORMAL_MODEL='gpt-6.1-terra'
      INVALID LINE
      =missing_key
      SPELLWAKE_AI_WORKER_URL=https://example.workers.dev
    `);
    expect(parsed).toEqual({
      SPELLWAKE_AI_ENABLED: "true",
      SPELLWAKE_AI_PROVIDER: "chatgpt",
      SPELLWAKE_AI_NORMAL_MODEL: "gpt-6.1-terra",
      SPELLWAKE_AI_WORKER_URL: "https://example.workers.dev",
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

  test("selects the newer binary between release and debug profiles", () => {
    const appDir = makeTempDir("sw-app-bin-");
    const debugDir = join(appDir, "target", "debug");
    const releaseDir = join(appDir, "target", "release");
    mkdirSync(debugDir, { recursive: true });
    mkdirSync(releaseDir, { recursive: true });

    const debugBin = join(debugDir, "application_api");
    const releaseBin = join(releaseDir, "application_api");
    writeFileSync(debugBin, "debug");
    writeFileSync(releaseBin, "release");

    const older = new Date("2026-01-01T00:00:00Z");
    const newer = new Date("2026-01-02T00:00:00Z");
    utimesSync(debugBin, older, older);
    utimesSync(releaseBin, newer, newer);

    expect(selectApiBinary(appDir, "linux")).toEqual({
      status: "found",
      path: releaseBin,
      profile: "release",
    });

    const newest = new Date("2026-01-03T00:00:00Z");
    utimesSync(debugBin, newest, newest);
    expect(selectApiBinary(appDir, "linux")).toEqual({
      status: "found",
      path: debugBin,
      profile: "debug",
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
        SPELLWAKE_AI_NORMAL_MODEL: "gpt-6.1-terra",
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
    expect(result.env["SPELLWAKE_API_BIND"]).toBe("127.0.0.1:59090");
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
      baseEnv: {},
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
    expect(result.hasNativeRuntime).toBe(true);
    expect(result.hasCommanderAdmission).toBe(false);
    expect(result.hasAiRuntime).toBe(false);
    expect(result.env["SPELLWAKE_AI_ENABLED"]).toBe("false");
    expect(result.notes.some((n) => n.includes("Codex CLI"))).toBe(true);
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
  });
});

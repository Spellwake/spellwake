import { describe, expect, test } from "bun:test";
import { matchesWebRelease } from "./verify-web-release";
import { releaseErrors } from "./release-preflight";
import { assetPublicationErrors } from "./release-asset-source";

const client = {
  VITE_SUPABASE_URL: "https://auth.example",
  VITE_APPLICATION_API_URL: "https://api.example",
  VITE_SUPABASE_PUBLISHABLE_KEY: "sb_publishable_test_only",
};

function preflight(
  values: Record<string, string>,
  assetScope: "internal-study" | "publication-cleared" = "internal-study",
): {
  code: number;
  log: string;
} {
  const errors = releaseErrors(values, assetScope);
  return { code: errors.length === 0 ? 0 : 1, log: errors.join("\n") };
}

describe("release publication boundary", () => {
  test("native publication requires a working public client configuration", () => {
    expect(preflight({ PUBLISH: "true" }).log).toContain("VITE_SUPABASE_URL");
    expect(
      preflight({ VITE_SUPABASE_URL: client.VITE_SUPABASE_URL }).code,
    ).not.toBe(0);
    const invalid = preflight({
      ...client,
      VITE_SUPABASE_PUBLISHABLE_KEY: "wrong-key-kind",
    });
    expect(invalid.log).toContain("VITE_SUPABASE_PUBLISHABLE_KEY");
    expect(invalid.log).not.toContain("wrong-key-kind");
    for (const origin of ["http://127.0.0.1:6204", "https://localhost"]) {
      expect(
        preflight({
          ...client,
          PUBLISH: "true",
          VITE_APPLICATION_API_URL: origin,
        }).log,
      ).toContain("non-loopback HTTPS");
    }
  });
  test("candidate builds require no signing or publishing credentials", () => {
    expect(preflight({ SIGNED_RELEASE: "false", PUBLISH: "false" }).code).toBe(
      0,
    );
  });
  test("publishing rejects an unsigned candidate and uncleared assets", () => {
    const result = preflight({
      PUBLISH: "true",
      GITHUB_REF: "refs/heads/main",
    });
    expect(result.code).not.toBe(0);
    expect(result.log).toContain("Publishing requires signed packages");
    expect(result.log).toContain("RELEASE_ASSETS_APPROVED");
    expect(result.log).toContain("WEB_RELEASE_URL");
  });
  test("signed builds require main and report missing credentials by name", () => {
    const result = preflight({
      SIGNED_RELEASE: "true",
      GITHUB_REF: "refs/heads/dev",
    });
    expect(result.code).not.toBe(0);
    expect(result.log).toContain("must use main");
    expect(result.log).toContain("APPLE_CERTIFICATE");
    expect(result.log).toContain("WINDOWS_SIGNING_PROFILE");
    expect(result.log).toContain("TAURI_SIGNING_PRIVATE_KEY");
    expect(result.log).toContain("SPELLWAKE_UPDATER_PUBLIC_KEY");
  });
  test("diagnostics never include supplied credential values", () => {
    const result = preflight({
      SIGNED_RELEASE: "true",
      APPLE_CERTIFICATE: "private-test-value",
    });
    expect(result.code).not.toBe(0);
    expect(result.log).not.toContain("private-test-value");
    expect(result.log).not.toContain(
      "Missing release setting: APPLE_CERTIFICATE\n",
    );
  });
  test("a PFX does not bypass the configured Azure signing requirements", () => {
    const result = preflight({
      SIGNED_RELEASE: "true",
      GITHUB_REF: "refs/heads/main",
      WINDOWS_CERTIFICATE: "private-test-pfx",
      WINDOWS_CERTIFICATE_PASSWORD: "private-test-password",
    });
    expect(result.code).not.toBe(0);
    expect(result.log).toContain("WINDOWS_AZURE_CLIENT_ID");
    expect(result.log).toContain("WINDOWS_SIGNING_PROFILE");
    expect(result.log).not.toContain("private-test-pfx");
    expect(result.log).not.toContain("private-test-password");
  });
});

test("publication requires an HTTPS web destination", () => {
  const result = preflight({
    PUBLISH: "true",
    SIGNED_RELEASE: "true",
    GITHUB_REF: "refs/heads/main",
    WEB_RELEASE_URL: "http://spellwake.example",
  });
  expect(result.log).toContain("must use HTTPS");
});

test("distribution only reads the live manifest and requires a matching build", async () => {
  const status = new URL("https://spellwake.example/release.json");
  const expected = { commit: "abc", assetRevision: "def", version: "1.0.0" };
  async function verify(response: Response) {
    return matchesWebRelease(status, expected, async (url, options) => {
      expect(url.href).toBe(status.href);
      expect(options.method).toBe("GET");
      expect(options.cache).toBe("no-store");
      expect(options.redirect).toBe("error");
      return response;
    });
  }
  expect(await verify(Response.json(expected))).toBe(true);
  for (const field of Object.keys(expected)) {
    expect(await verify(Response.json({ ...expected, [field]: "stale" }))).toBe(
      false,
    );
  }
  expect(await verify(Response.json(expected, { status: 503 }))).toBe(false);
  expect(await verify(Response.json(null))).toBe(false);
});

test("desktop signing and web settings suffice without mobile store credentials", () => {
  const values = Object.fromEntries(
    [
      "APPLE_CERTIFICATE",
      "APPLE_CERTIFICATE_PASSWORD",
      "APPLE_SIGNING_IDENTITY",
      "WINDOWS_AZURE_CLIENT_ID",
      "WINDOWS_AZURE_TENANT_ID",
      "WINDOWS_AZURE_SUBSCRIPTION_ID",
      "WINDOWS_SIGNING_ENDPOINT",
      "WINDOWS_SIGNING_ACCOUNT",
      "WINDOWS_SIGNING_PROFILE",
      "APPLE_API_KEY",
      "APPLE_API_ISSUER",
      "APPLE_API_PRIVATE_KEY",
    ].map((name) => [name, "configured-test-value"]),
  );
  const result = preflight(
    {
      ...values,
      ...client,
      SPELLWAKE_UPDATER_PUBLIC_KEY: "test-public-key",
      UPDATER_SIGNING_CONFIGURED: "true",
      SIGNED_RELEASE: "true",
      PUBLISH: "true",
      GITHUB_REF: "refs/heads/main",
      RELEASE_ASSETS_APPROVED: "true",
      WEB_RELEASE_URL: "https://spellwake.example",
    },
    "publication-cleared",
  );
  expect(result).toEqual({ code: 0, log: "" });
});

test("public web and native releases share the immutable asset scope boundary", () => {
  expect(assetPublicationErrors("internal-study", true)).not.toHaveLength(0);
  expect(assetPublicationErrors("publication-cleared", false)).not.toHaveLength(
    0,
  );
  expect(assetPublicationErrors("publication-cleared", true)).toEqual([]);
});

test("web preview approval never authorizes study assets or native/store publication", () => {
  expect(assetPublicationErrors("public-preview", false, true)).toEqual([]);
  expect(assetPublicationErrors("public-preview", false)).not.toHaveLength(0);
  expect(assetPublicationErrors("public-preview", true)).not.toHaveLength(0);
  expect(assetPublicationErrors("internal-study", true, true)).not.toHaveLength(
    0,
  );
  expect(
    releaseErrors(
      {
        PUBLISH: "true",
        RELEASE_PREVIEW_APPROVED: "true",
        GITHUB_REF: "refs/heads/main",
      },
      "public-preview",
    ),
  ).not.toEqual([]);
});

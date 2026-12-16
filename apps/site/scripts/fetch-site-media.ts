import { createHash } from "node:crypto";
import { mkdir, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";

type SiteMediaManifest = {
  revision: string;
  path: string;
  files: Record<string, { sha256: string }>;
};

const root = resolve(import.meta.dir, "../../..");
const token = process.env.SPELLWAKE_ASSETS_TOKEN;
const provider = (process.env.SPELLWAKE_ASSETS_PROVIDER ?? "github")
  .trim()
  .toLowerCase();
if (provider !== "github" && provider !== "gitlab") {
  console.error(
    `Unsupported SPELLWAKE_ASSETS_PROVIDER "${provider}". Expected "github" or "gitlab".`,
  );
  process.exit(1);
}
const repo = (
  process.env.SPELLWAKE_ASSETS_REPO ??
  (provider === "gitlab"
    ? "aaron3cassar/spellwake-assets"
    : "Spellwake/spellwake-assets")
).trim();
const gitlabHost = (
  process.env.SPELLWAKE_ASSETS_GITLAB_HOST ?? "https://gitlab.com"
)
  .trim()
  .replace(/\/+$/, "");

const manifest = (await Bun.file(
  resolve(root, "apps/site/release-media.json"),
).json()) as SiteMediaManifest;

if (!token || !/^[a-f0-9]{40}$/.test(manifest.revision)) {
  console.error(
    "Set SPELLWAKE_ASSETS_TOKEN and pin a 40-character commit revision in apps/site/release-media.json.",
  );
  process.exit(1);
}

function mediaRequest(name: string): { url: URL; headers: Record<string, string> } {
  const repoFilePath = `${manifest.path}/${name}`;
  if (provider === "gitlab") {
    const url = new URL(
      `${gitlabHost}/api/v4/projects/${encodeURIComponent(repo)}/repository/files/${encodeURIComponent(repoFilePath)}/raw`,
    );
    url.searchParams.set("ref", manifest.revision);
    return { url, headers: { "PRIVATE-TOKEN": token! } };
  }
  const url = new URL(
    `https://api.github.com/repos/${repo}/contents/${repoFilePath}`,
  );
  url.searchParams.set("ref", manifest.revision);
  return {
    url,
    headers: {
      Authorization: `Bearer ${token!}`,
      Accept: "application/vnd.github.raw+json",
      "X-GitHub-Api-Version": "2022-11-28",
    },
  };
}

const staging = await mkdtemp(join(root, ".release-site-media-"));
try {
  const entries = Object.entries(manifest.files);
  for (const [name, { sha256 }] of entries) {
    if (!/^[a-z0-9._-]+$/i.test(name) || !/^[a-f0-9]{64}$/.test(sha256)) {
      throw new Error(`Invalid site media manifest entry: ${name}`);
    }
    const { url, headers } = mediaRequest(name);
    const response = await fetch(url, {
      headers,
      signal: AbortSignal.timeout(120_000),
    });
    if (!response.ok) {
      throw new Error(`Site media unavailable (${response.status}): ${name}`);
    }
    const bytes = new Uint8Array(await response.arrayBuffer());
    const digest = createHash("sha256").update(bytes).digest("hex");
    if (digest !== sha256) {
      throw new Error(`Site media SHA-256 mismatch for ${name}.`);
    }
    await writeFile(join(staging, name), bytes);
  }
  const destination = join(root, ".release-assets", "site");
  await mkdir(join(root, ".release-assets"), { recursive: true });
  await rm(destination, { recursive: true, force: true });
  await rename(staging, destination);
  console.info(
    `Prepared ${entries.length} site release media files from ${manifest.revision}.`,
  );
} catch (error: unknown) {
  console.error(
    error instanceof Error ? error.message : "Site release media staging failed.",
  );
  process.exitCode = 1;
} finally {
  await rm(staging, { recursive: true, force: true });
}

import { copyFile, mkdir, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { siteBackgrounds } from "../../site/chapter-art";
import { appAssets } from "./app-assets";
import { checkRuntimeAsset } from "./check-runtime-asset";
import { runtimeAssets } from "./runtime-assets";
import { releaseAssetPackage } from "./release-asset-source";

const token = process.env.SPELLWAKE_ASSETS_TOKEN;
const fromCheckout = process.argv.includes("--from-checkout");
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

const assetPackage = await releaseAssetPackage();
const rawRevision = assetPackage.revision;
if ((!fromCheckout && !token) || !rawRevision || !/^[a-f0-9]{40}$/.test(rawRevision)) {
  console.error(
    "Set SPELLWAKE_ASSETS_TOKEN and pin the manually exported runtime package commit in apps/play/release-assets.json.",
  );
  process.exit(1);
}
const revision: string = rawRevision;
const root = resolve(import.meta.dir, "../../..");
const staging = await mkdtemp(join(root, ".release-assets-"));
const files = [
  "logo.svg",
  ...runtimeAssets.map((path) => `tabletop/${path}`),
  ...appAssets.map((path) => `app/${path}`),
  ...siteBackgrounds.map((path) => `app/${path}`),
];

function assetRequest(path: string): { url: URL; headers: Record<string, string> } {
  const repoFilePath = `${assetPackage.path}/${path}`;
  if (provider === "gitlab") {
    const url = new URL(
      `${gitlabHost}/api/v4/projects/${encodeURIComponent(repo)}/repository/files/${encodeURIComponent(repoFilePath)}/raw`,
    );
    url.searchParams.set("ref", revision);
    return {
      url,
      headers: {
        "PRIVATE-TOKEN": token!,
      },
    };
  }
  const url = new URL(
    `https://api.github.com/repos/${repo}/contents/${repoFilePath}`,
  );
  url.searchParams.set("ref", revision);
  return {
    url,
    headers: {
      Authorization: `Bearer ${token!}`,
      Accept: "application/vnd.github.raw+json",
      "X-GitHub-Api-Version": "2022-11-28",
    },
  };
}

try {
  // Bound simultaneous downloads of large binary assets. Wait for in-flight
  // writes before removing the staging directory on failure.
  const queue = files.values();
  const results = await Promise.allSettled(
    Array.from({ length: 6 }, async () => {
      for (const path of queue) {
        const destination = join(staging, path);
        await mkdir(dirname(destination), { recursive: true });
        if (fromCheckout) {
          // Stage only the same allowlist used by the API and omit Git metadata.
          const source = join(root, ".release-assets-input", assetPackage.path, path);
          if (path !== "logo.svg") {
            checkRuntimeAsset(source, path.slice(path.indexOf("/") + 1));
          }
          await copyFile(source, destination);
          continue;
        }
        const { url, headers } = assetRequest(path);
        let response: Response;
        try {
          response = await fetch(url, {
            headers,
            signal: AbortSignal.timeout(60000),
          });
        } catch {
          throw new Error(`Could not download runtime asset: ${path}`);
        }
        if (!response.ok)
          throw new Error(
            `Runtime asset unavailable (${response.status}): ${path}`,
          );
        await writeFile(
          destination,
          new Uint8Array(await response.arrayBuffer()),
        );
      }
    }),
  );
  const failure = results.find((result) => result.status === "rejected");
  if (failure?.status === "rejected") {
    throw failure.reason instanceof Error
      ? failure.reason
      : new Error("Runtime asset download failed.");
  }
  const destination = join(root, ".release-assets");
  await rm(destination, { recursive: true, force: true });
  await rename(staging, destination);
  console.info(
    `Prepared ${files.length} runtime assets from pinned revision ${revision}.`,
  );
} catch (error: unknown) {
  console.error(
    error instanceof Error ? error.message : "Runtime asset staging failed.",
  );
  process.exitCode = 1;
} finally {
  await rm(staging, { recursive: true, force: true });
}

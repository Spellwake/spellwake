import {
  desktopRelease,
  publishedLinks,
  releaseVersion,
  verifyUploadedInstallers,
} from "./desktop-installers";
import { installerLinks } from "./installer-links";

type Release = {
  id: number;
  tag_name: string;
  target_commitish: string;
  draft: boolean;
  prerelease: boolean;
  assets: { name: string; digest: string; state: string; size: number }[];
};

export function missingUploads(
  files: Awaited<ReturnType<typeof desktopRelease>>,
  release: Release,
  tag: string,
  sha: string,
) {
  if (
    release.tag_name !== tag ||
    release.target_commitish !== sha ||
    release.prerelease
  ) {
    throw new Error("Release belongs to a different revision");
  }
  const missing = new Map(files.map((file) => [file.name, file]));
  for (const asset of release.assets) {
    const file = missing.get(asset.name);
    if (
      !file ||
      asset.state !== "uploaded" ||
      asset.digest !== file.digest ||
      asset.size !== file.size
    ) {
      throw new Error(
        "Existing release asset differs from the qualified artifact",
      );
    }
    missing.delete(asset.name);
  }
  if (!release.draft && missing.size)
    throw new Error("Incomplete published release");
  return [...missing.values()];
}

if (import.meta.main) {
  const repo = "Spellwake/spellwake";
  const sha = process.env.GITHUB_SHA;
  if (
    !sha ||
    process.env.GITHUB_REPOSITORY !== repo ||
    process.env.GITHUB_REF !== "refs/heads/main" ||
    process.env.GITHUB_EVENT_NAME !== "push" ||
    !process.env.GH_TOKEN
  )
    throw new Error("Requires a main push");
  const gh = (...args: string[]) => {
    const result = Bun.spawnSync(["gh", ...args], { stderr: "inherit" });
    if (result.exitCode !== 0)
      throw new Error("GitHub release operation failed");
    return result.stdout.toString().trim();
  };
  const api = (path: string) => gh("api", "repos/" + repo + "/" + path);
  const assertHead = () => {
    if (JSON.parse(api("git/ref/heads/main")).object.sha !== sha)
      throw new Error("Superseded by newer main");
  };
  assertHead();
  const { version } = await Bun.file("src-tauri/tauri.conf.json").json();
  const tag = "app-v" + version;
  const latest: Release = JSON.parse(api("releases/latest"));
  if (latest.tag_name !== tag) releaseVersion(tag, latest.tag_name);
  const files = await desktopRelease(
    "release-artifacts",
    tag,
    process.env.SPELLWAKE_UPDATER_PUBLIC_KEY ?? "",
  );
  const links = installerLinks(version);
  for (const [key, url] of Object.entries(links)) {
    if (url.split("/").at(-1) !== files.find((f) => f.key === key)?.name)
      throw new Error("Installer name differs from site");
  }
  const assertTag = () => {
    const refs: { ref: string }[] = JSON.parse(
      api("git/matching-refs/tags/" + tag),
    );
    if (
      refs.some((r) => r.ref === "refs/tags/" + tag) &&
      JSON.parse(api("commits/" + tag)).sha !== sha
    ) {
      throw new Error("Existing tag targets another revision");
    }
  };
  assertTag();
  const releases: Release[] = JSON.parse(api("releases?per_page=100"));
  let id = releases.find((r) => r.tag_name === tag)?.id;
  if (!id) {
    assertHead();
    gh(
      "release",
      "create",
      tag,
      "--repo",
      repo,
      "--target",
      sha,
      "--draft",
      "--title",
      "Spellwake " + version,
      "--notes",
      "Shared source revision: " +
        sha +
        ". The web deployment includes the mobile PWA.",
    );
    id = Number(
      gh(
        "release",
        "view",
        tag,
        "--repo",
        repo,
        "--json",
        "databaseId",
        "--jq",
        ".databaseId",
      ),
    );
  }
  const read = (): Release => JSON.parse(api("releases/" + id));
  for (const file of missingUploads(files, read(), tag, sha)) {
    for (let attempt = 0; ; attempt++) {
      try {
        gh("release", "upload", tag, file.path, "--repo", repo);
        break;
      } catch (error) {
        if (attempt >= 2) throw error;
        await Bun.sleep(5000 * (attempt + 1));
        assertHead();
        // A lost response can mean the upload succeeded. Never overwrite.
        const remaining = missingUploads(files, read(), tag, sha);
        if (!remaining.some((entry) => entry.name === file.name)) break;
      }
    }
  }
  const ready = read();
  verifyUploadedInstallers(files, ready.assets);
  if (ready.draft) {
    assertHead();
    assertTag();
    releaseVersion(tag, JSON.parse(api("releases/latest")).tag_name);
    gh("release", "edit", tag, "--repo", repo, "--draft=false", "--latest");
  }
  if (
    JSON.parse(api("releases/latest")).id !== id ||
    JSON.parse(api("commits/" + tag)).sha !== sha
  )
    throw new Error("Latest release does not point to this commit");
  const verified = await publishedLinks(files, tag, async (url, init) => {
    // Allow newly published URLs to propagate. Digest checks are never retried.
    for (let attempt = 0; ; attempt++) {
      try {
        const response = await fetch(url, {
          ...init,
          signal: AbortSignal.timeout(
            url.startsWith("https://api.") ? 15000 : 300000,
          ),
        });
        if (
          attempt >= 4 ||
          (response.status < 500 && ![404, 429].includes(response.status))
        )
          return response;
        await response.body?.cancel();
      } catch (error) {
        if (attempt >= 4) throw error;
      }
      await Bun.sleep(2000 * 2 ** attempt);
    }
  });
  for (const [key, url] of Object.entries(links)) {
    if (verified[key] !== url) throw new Error("Published link mismatch");
  }
  console.info("Published and verified", files.length, "assets for", tag);
}

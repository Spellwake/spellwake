import {
  assetPublicationErrors,
  releaseAssetPackage,
} from "./release-asset-source";

type WebRelease = { commit: string; assetRevision: string; version: string };

// Render deploys checked main pushes. Pinning a second deploy to a commit
// disables automatic deployments, so distribution is strictly read-only.
export async function matchesWebRelease(
  status: URL,
  expected: WebRelease,
  request: (url: URL, options: RequestInit) => Promise<Response> = fetch,
): Promise<boolean> {
  const response = await request(status, {
    method: "GET",
    cache: "no-store",
    redirect: "error",
    signal: AbortSignal.timeout(10_000),
  });
  if (!response.ok) return false;
  const data: unknown = await response.json();
  return (
    typeof data === "object" &&
    data !== null &&
    "commit" in data &&
    data.commit === expected.commit &&
    "assetRevision" in data &&
    data.assetRevision === expected.assetRevision &&
    "version" in data &&
    data.version === expected.version
  );
}

if (import.meta.main) {
  const version = process.env.RELEASE_VERSION;
  const site = process.env.WEB_RELEASE_URL;
  const commit = process.env.GITHUB_SHA;
  const assetPackage = await releaseAssetPackage();
  const assetRevision = assetPackage.revision;
  const publicationErrors = assetPublicationErrors(
    assetPackage.scope,
    process.env.RELEASE_ASSETS_APPROVED === "true",
    process.env.RELEASE_PREVIEW_APPROVED === "true",
  );
  if (publicationErrors.length > 0) {
    console.error(publicationErrors.join("\n"));
    process.exit(1);
  }
  if (!version || !site || !commit || !assetRevision) {
    console.error("Web release URL, version and revisions are required.");
    process.exit(1);
  }
  const status = new URL(
    "release.json",
    site.endsWith("/") ? site : `${site}/`,
  );
  if (status.protocol !== "https:") {
    console.error("The deployed web release must use HTTPS.");
    process.exit(1);
  }
  for (let attempt = 0; attempt < 60; attempt++) {
    if (attempt) await Bun.sleep(10_000);
    try {
      if (await matchesWebRelease(status, { commit, assetRevision, version })) {
        console.info(
          `Verified web release ${version} at ${commit} with assets ${assetRevision}.`,
        );
        process.exit(0);
      }
    } catch {
      console.info("Waiting for the web deployment to become reachable.");
    }
  }
  console.error(
    "Render did not serve the matching checked main deployment. Check the deploy and automatic deployment settings before retrying.",
  );
  process.exit(1);
}

import type { PortraitSealId } from "@spellwake/rank-emblem/spec";

function trimTrailingSlash(url: string): string {
  return url.replace(/\/+$/, "");
}

function sealAssetRoot(): string {
  const env = (import.meta.env ?? {}) as Record<string, string | undefined>;
  const configured = env["VITE_SEAL_ASSET_BASE"];
  if (configured && configured.trim().length > 0) {
    return trimTrailingSlash(configured.trim());
  }
  return `${trimTrailingSlash(env["BASE_URL"] ?? "/")}/seals`;
}

/** Canonical URL for any of the 27 baked 512px transparent 2D WebP portrait seals. */
export function seal2dUrl(sealId: PortraitSealId): string {
  return `${sealAssetRoot()}/2d/${sealId}.webp`;
}

/** Base URL serving the 27 locked Meshy 3D portrait seal GLBs (`<sealId>.glb`). */
export function sealGlbBaseUrl(): string {
  return `${sealAssetRoot()}/glb`;
}

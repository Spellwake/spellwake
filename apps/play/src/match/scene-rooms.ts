import {
  joinAssetUrl,
  type RoomCatalog,
  type RoomCatalogEntry,
  type RoomMountRequest,
} from "@spellwake/game-scene";

/** Resolve the configured 3D room asset base URL (local dev middleware or external CDN). */
export function resolveSceneAssetBaseUrl(): string {
  const configured = import.meta.env.VITE_SCENE_ASSET_BASE;
  if (typeof configured === "string" && configured.trim().length > 0) {
    return configured.trim();
  }
  return import.meta.env.DEV ? "/__rooms" : `${import.meta.env.BASE_URL}rooms`;
}

/** Match identifiers stay on the local developer host, never the public asset CDN. */
export function localRoomMatch(base: string, seed?: string | null): string | undefined {
  return import.meta.env.DEV && base === "/__rooms" && seed ? seed : undefined;
}

/** Options that guide automatic/random 3D room selection for a match. */
export interface RoomResolveOptions {
  /**
   * Stable per-match or per-game identifier (e.g. `matchId ?? gameId`).
   * When present and multiple baked rooms exist, `"auto"` / `"random"`
   * deterministically selects one room for every player and spectator at
   * the same table without requiring a server round-trip.
   */
  seed?: string | null | undefined;
  /** Number of seated players at the table (filters out rooms with smaller `maxSeats`). */
  seatCount?: number | undefined;
}

/** Deterministic 32-bit FNV-1a hash for stable per-match room selection across clients. */
function hashRoomSeed(seed: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < seed.length; i += 1) {
    hash ^= seed.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash >>> 0;
}

/**
 * Resolve the match room choice ("auto", "random", or explicit ID)
 * into a concrete RoomMountRequest.
 *
 * When the catalog contains multiple baked rooms and `preferredRoomId` is
 * `"auto"` or `"random"`, a room is deterministically chosen from `options.seed`
 * (filtered by `options.seatCount` when provided) so all players and spectators
 * at the same table land in the same random 3D room.
 */
export function resolveRoomMountRequest(
  preferredRoomId: string,
  catalog: RoomCatalog,
  assetBaseUrl: string,
  options?: RoomResolveOptions,
): RoomMountRequest | null {
  if (!assetBaseUrl.trim()) return null;
  const seatCount = options?.seatCount ?? 0;
  const pool = catalog.rooms.filter((room) => room.maxSeats >= seatCount);
  if (pool.length === 0) return null;

  let entry: RoomCatalogEntry | undefined;
  if (preferredRoomId === "auto" || preferredRoomId === "random") {
    const seed = options?.seed?.trim();
    if (seed) {
      pool.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
      entry = pool[hashRoomSeed(seed) % pool.length];
    } else if (catalog.defaultRoomId) {
      entry = pool.find((room) => room.id === catalog.defaultRoomId);
    } else {
      entry = pool[0];
    }
  } else {
    entry = pool.find((room) => room.id === preferredRoomId);
  }
  if (!entry?.manifestPath.trim()) return null;

  const dracoRel = entry.dracoPath ?? catalog.dracoPath ?? "draco/";
  const texturesRel = entry.texturesBasePath ?? catalog.texturesBasePath;

  return {
    roomId: entry.id,
    manifestUrl: joinAssetUrl(assetBaseUrl, entry.manifestPath),
    dracoPath: joinAssetUrl(assetBaseUrl, dracoRel),
    texturesBaseUrl: texturesRel
      ? joinAssetUrl(assetBaseUrl, texturesRel)
      : undefined,
  };
}

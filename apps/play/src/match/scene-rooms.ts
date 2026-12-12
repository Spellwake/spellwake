import { useEffect, useState } from "react";
import {
  fetchRoomCatalog,
  joinAssetUrl,
  PROCEDURAL_FELT_CATALOG_ENTRY,
  PROCEDURAL_FELT_ROOM_ID,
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
  return import.meta.env.DEV ? "/__rooms" : "";
}

const FALLBACK_CATALOG: RoomCatalog = {
  version: 1,
  defaultRoomId: PROCEDURAL_FELT_ROOM_ID,
  rooms: [PROCEDURAL_FELT_CATALOG_ENTRY],
};

/** Cache resolved room catalogs by base URL so subsequent matches mount the real 3D room immediately. */
const cachedRoomCatalogs = new Map<string, RoomCatalog>();

/** Load the hosted 3D room catalog once per base URL, failing cleanly to procedural felt. */
export function useRoomCatalog(): {
  catalog: RoomCatalog;
  assetBaseUrl: string;
  isLoading: boolean;
} {
  const assetBaseUrl = resolveSceneAssetBaseUrl();
  const cached = assetBaseUrl ? cachedRoomCatalogs.get(assetBaseUrl) : undefined;
  const [catalog, setCatalog] = useState<RoomCatalog>(
    () => cached ?? FALLBACK_CATALOG,
  );
  const [isLoading, setIsLoading] = useState<boolean>(
    () => Boolean(assetBaseUrl) && !cached,
  );

  useEffect(() => {
    if (!assetBaseUrl) {
      setCatalog(FALLBACK_CATALOG);
      setIsLoading(false);
      return;
    }
    const existing = cachedRoomCatalogs.get(assetBaseUrl);
    if (existing) {
      setCatalog(existing);
      setIsLoading(false);
      return;
    }
    setIsLoading(true);
    const controller = new AbortController();
    void fetchRoomCatalog(assetBaseUrl, controller.signal).then((result) => {
      if (controller.signal.aborted) return;
      const next = result.status === "success" ? result.data : FALLBACK_CATALOG;
      if (result.status === "success") {
        cachedRoomCatalogs.set(assetBaseUrl, next);
      }
      setCatalog(next);
      setIsLoading(false);
    });
    return () => controller.abort();
  }, [assetBaseUrl]);

  return { catalog, assetBaseUrl, isLoading };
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

/** Return baked (non-procedural) rooms from the catalog that have a valid manifest path. */
function listBakedRooms(catalog: RoomCatalog): readonly RoomCatalogEntry[] {
  return catalog.rooms.filter(
    (room) => room.id !== PROCEDURAL_FELT_ROOM_ID && room.manifestPath.length > 0,
  );
}

/**
 * Resolve a user's `roomId` preference ("auto", "random", or explicit ID)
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
): RoomMountRequest {
  let entry: RoomCatalogEntry | undefined;

  if (preferredRoomId === "auto" || preferredRoomId === "random") {
    const baked = listBakedRooms(catalog);
    const seatCount = options?.seatCount;
    const seatEligible =
      seatCount && seatCount > 0
        ? baked.filter((room) => room.maxSeats >= seatCount)
        : baked;
    const pool = seatEligible.length > 0 ? seatEligible : baked;

    if (pool.length > 1 && options?.seed && options.seed.trim().length > 0) {
      const index = hashRoomSeed(options.seed.trim()) % pool.length;
      entry = pool[index];
    } else if (pool.length === 1) {
      entry = pool[0];
    } else {
      const defaultId = catalog.defaultRoomId ?? catalog.rooms[0]?.id;
      entry =
        pool.find((room) => room.id === defaultId) ??
        pool[0] ??
        catalog.rooms.find((room) => room.id === defaultId);
    }
  } else {
    entry = catalog.rooms.find((room) => room.id === preferredRoomId);
  }

  if (!entry || entry.id === PROCEDURAL_FELT_ROOM_ID || !entry.manifestPath) {
    return { roomId: PROCEDURAL_FELT_ROOM_ID };
  }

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

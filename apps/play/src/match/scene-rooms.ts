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

/** Resolve a user's `roomId` preference ("auto" or explicit ID) into a concrete RoomMountRequest. */
export function resolveRoomMountRequest(
  preferredRoomId: string,
  catalog: RoomCatalog,
  assetBaseUrl: string,
): RoomMountRequest {
  const effectiveId =
    preferredRoomId === "auto"
      ? (catalog.defaultRoomId ??
        catalog.rooms[0]?.id ??
        PROCEDURAL_FELT_ROOM_ID)
      : preferredRoomId;

  const entry: RoomCatalogEntry | undefined = catalog.rooms.find(
    (room) => room.id === effectiveId,
  );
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

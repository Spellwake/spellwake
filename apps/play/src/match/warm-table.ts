import type { QueryClient } from "@tanstack/react-query";
import { dirnameUrl, fetchRoomCatalog, fetchRoomManifest, joinAssetUrl } from "@spellwake/game-scene";
import { localRoomMatch, resolveRoomMountRequest, resolveSceneAssetBaseUrl } from "./scene-rooms";

// Only warm a known selection. Random rooms need the eventual match seed
// unless there is just one compatible room. Never create a speculative GPU context.
export async function warmTable(
  client: QueryClient, seatCount: number, seed?: string,
) {
  const base = resolveSceneAssetBaseUrl();
  if (!base || !seatCount) return;
  const match = localRoomMatch(base, seed);
  const result = await client.fetchQuery({
    queryKey: ["room-catalog", base, match],
    queryFn: () => fetchRoomCatalog(base, undefined, match),
    staleTime: (query) => !match && query.state.data?.status === "success" ? Infinity : 0,
    retry: false,
  });
  if (result.status !== "success") return;
  const roomId = match ? result.data.matchRoom : "auto";
  if (!roomId) return;
  const catalog = result.data;
  if (!seed && (roomId === "auto" || roomId === "random") &&
      catalog.rooms.filter((r) => r.maxSeats >= seatCount).length !== 1) return;
  const request = resolveRoomMountRequest(roomId, catalog, base, { seed, seatCount });
  if (!request) return;
  await client.fetchQuery({
    queryKey: ["room-preload", request.manifestUrl],
    staleTime: 30_000, gcTime: 30_000, retry: false,
    queryFn: async () => {
      const manifest = await fetchRoomManifest(request.manifestUrl);
      if (manifest.status !== "success") throw new Error(manifest.reason);
      const root = dirnameUrl(request.manifestUrl);
      for (const file of [manifest.data.glbFile, manifest.data.probeFile, ...Object.values(manifest.data.atlases)]) {
        const link = document.createElement("link");
        link.rel = "preload";
        link.as = /\.hdr$|\.glb$/i.test(file) ? "fetch" : "image";
        link.crossOrigin = "anonymous";
        link.href = joinAssetUrl(root, file);
        document.head.appendChild(link);
        window.setTimeout(() => link.remove(), 30_000);
      }
      return true;
    },
  });
}

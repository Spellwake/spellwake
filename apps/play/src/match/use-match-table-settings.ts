import { useCallback, useEffect, useMemo } from "react";
import { useAtomValue } from "jotai";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { fetchRoomCatalog } from "@spellwake/game-scene";
import { toast } from "@spellwake/ui";
import { matchPreferences, readPreferences, useDeveloperScene } from "./table-panels";
import {
  localRoomMatch,
  resolveRoomMountRequest,
  resolveSceneAssetBaseUrl,
  type RoomResolveOptions,
} from "./scene-rooms";

/** Resolve the same required hosted room for play, replay and spectating. */
export function useMatchTableSettings({ seed, seatCount }: RoomResolveOptions, enabled = true) {
  const rawPrefs = useAtomValue(matchPreferences);
  const [{ graphicsQuality, cameraAngle }] = useDeveloperScene();
  const preferences = useMemo(() => ({
    ...readPreferences(rawPrefs), graphicsQuality, cameraAngle,
  }), [rawPrefs, graphicsQuality, cameraAngle]);
  const base = resolveSceneAssetBaseUrl();
  const match = localRoomMatch(base, seed);
  const client = useQueryClient();
  const queryKey = useMemo(() => ["room-catalog", base, match], [base, match]);
  const refresh = useCallback(() => client.invalidateQueries({ queryKey }), [client, queryKey]);
  useEffect(() => {
    if (!match || !import.meta.hot) return;
    const hot = import.meta.hot;
    hot.on("spellwake:room-change", refresh);
    return () => { hot.off("spellwake:room-change", refresh); };
  }, [match, refresh]);
  const query = useQuery({
    enabled,
    queryKey,
    queryFn: async ({ signal }) => {
      const result = await fetchRoomCatalog(base, signal, match);
      if (result.status === "fail" && !signal.aborted) {
        console.error("Unable to load the room catalog", result.reason);
        throw new Error(result.reason || "Room catalog unavailable");
      }
      return result;
    },
    staleTime: (query) =>
      query.state.data?.status === "success" ? (match ? 10_000 : Infinity) : 0,
    refetchOnWindowFocus: Boolean(match),
    retry: 3,
    refetchInterval: ({ state }) => state.status === "error" ? 15_000 : false,
    retryDelay: (attempt) => Math.min(4_000, 600 * 2 ** attempt),
  });
  const catalog = query.data?.status === "success" ? query.data.data : null;
  const choice = match ? catalog?.matchRoom : "auto";
  const request = useMemo(
    () => catalog && choice
      ? resolveRoomMountRequest(choice, catalog, base, { seed, seatCount })
      : null,
    [choice, catalog, base, seed, seatCount],
  );
  const select = useCallback(async (roomId: string) => {
    if (!match) return;
    if (roomId !== "auto" && !catalog?.rooms.some(
      (room) => room.id === roomId && room.maxSeats >= (seatCount ?? 0),
    )) {
      toast.error("That room is unavailable for this match.");
      return;
    }
    try {
      const params = new URLSearchParams({ match, room: roomId });
      const result = await fetch(base + "/catalog.json?" + params, { method: "PUT" });
      if (!result.ok) throw new Error("Room selection rejected");
      await refresh();
    } catch {
      toast.error("Couldn’t change the match room.");
    }
  }, [match, base, refresh, catalog, seatCount]);
  return { preferences, request, catalog, query, choice, select: match ? select : undefined };
}

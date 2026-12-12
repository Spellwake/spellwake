import { useMemo } from "react";
import { useAtomValue } from "jotai";
import type { RoomMountRequest } from "@spellwake/game-scene";
import {
  matchPreferences,
  readPreferences,
  type MatchPreferences,
} from "./table-panels";
import {
  resolveRoomMountRequest,
  useRoomCatalog,
  type RoomResolveOptions,
} from "./scene-rooms";

/**
 * Shared client tabletop settings hook used by Match, Replay, and Spectator
 * surfaces so every 3D table honors the player's chosen room, graphics tier,
 * camera tilt, and Spike Fast Mode.
 */
export function useMatchTableSettings(options?: RoomResolveOptions): {
  preferences: MatchPreferences;
  roomRequest: RoomMountRequest;
  roomCatalogLoading: boolean;
} {
  const rawPrefs = useAtomValue(matchPreferences);
  const preferences = useMemo(() => readPreferences(rawPrefs), [rawPrefs]);
  const { catalog, assetBaseUrl, isLoading } = useRoomCatalog();
  const seed = options?.seed ?? null;
  const seatCount = options?.seatCount;
  const roomRequest = useMemo(
    () =>
      resolveRoomMountRequest(preferences.roomId, catalog, assetBaseUrl, {
        seed,
        seatCount,
      }),
    [preferences.roomId, catalog, assetBaseUrl, seed, seatCount],
  );
  return { preferences, roomRequest, roomCatalogLoading: isLoading };
}

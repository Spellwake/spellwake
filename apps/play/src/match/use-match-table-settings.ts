import { useMemo } from "react";
import { useAtomValue } from "jotai";
import type { RoomMountRequest } from "@spellwake/game-scene";
import {
  matchPreferences,
  readPreferences,
  type MatchPreferences,
} from "./table-panels";
import { resolveRoomMountRequest, useRoomCatalog } from "./scene-rooms";

/**
 * Shared client tabletop settings hook used by Match, Replay, and Spectator
 * surfaces so every 3D table honors the player's chosen room, graphics tier,
 * camera tilt, and Spike Fast Mode.
 */
export function useMatchTableSettings(): {
  preferences: MatchPreferences;
  roomRequest: RoomMountRequest;
} {
  const rawPrefs = useAtomValue(matchPreferences);
  const preferences = useMemo(() => readPreferences(rawPrefs), [rawPrefs]);
  const { catalog, assetBaseUrl } = useRoomCatalog();
  const roomRequest = useMemo(
    () => resolveRoomMountRequest(preferences.roomId, catalog, assetBaseUrl),
    [preferences.roomId, catalog, assetBaseUrl],
  );
  return { preferences, roomRequest };
}

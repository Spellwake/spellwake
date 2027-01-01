import { useEffect, useRef, useState } from "react";
import { useAtom, useAtomValue } from "jotai";
import { useSearchParams } from "react-router-dom";
import { matchmakingMusic } from "./matchmaking-music";
import { matchPreferences, readPreferences } from "../match/table-panels";
import {
  getMatchMusicIntensity,
  subscribeMatchMusicIntensity,
  type MatchMusicIntensity,
} from "./audio-ducking";
import {
  createClientMusicEngine,
  resolveClientMusicSelection,
  type ClientMusicEngine,
} from "./client-music";

/**
 * Drives Spellwake's unified client & match soundtrack across every screen.
 * Mounted once in `AppShell` so transitions between Hub, Deckbuilder, Lobbies,
 * Drafts, and Matches crossfade seamlessly without interrupting playback.
 */
export function useClientMusic({
  pathname,
  isEntering,
  isRestricted,
}: {
  pathname: string;
  isEntering: boolean;
  isRestricted: boolean;
}): void {
  const [queue, setQueue] = useAtom(matchmakingMusic);
  const [params] = useSearchParams();
  const roomId = pathname === "/match" ? params.get("room") : null;
  useEffect(() => {
    if (!roomId) return;
    return () => {
      setQueue((current) =>
        current && "roomId" in current && current.roomId === roomId ? null : current,
      );
    };
  }, [roomId, setQueue]);
  const rawPrefs = useAtomValue(matchPreferences);
  const { master, music } = readPreferences(rawPrefs);
  const volume = (master * music) / 10000;

  const [matchIntensity, setMatchIntensity] = useState<MatchMusicIntensity | null>(
    () => getMatchMusicIntensity(),
  );
  const engineRef = useRef<ClientMusicEngine | null>(null);

  useEffect(() => {
    const engine = createClientMusicEngine();
    engineRef.current = engine;
    const unsubscribe = subscribeMatchMusicIntensity(setMatchIntensity);
    return () => {
      unsubscribe();
      engine.close();
      if (engineRef.current === engine) engineRef.current = null;
    };
  }, []);

  useEffect(() => {
    engineRef.current?.setVolume(volume);
  }, [volume]);

  useEffect(() => {
    const selection = resolveClientMusicSelection({
      pathname,
      isEntering,
      isRestricted,
      matchIntensity,
      queue,
      roomId,
    });
    engineRef.current?.setSelection(selection);
  }, [pathname, isEntering, isRestricted, matchIntensity, queue, roomId]);
}

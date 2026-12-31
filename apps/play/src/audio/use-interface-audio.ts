import { createContext, useCallback, useEffect, useRef, type MouseEvent, type RefObject } from "react";
import { useAtomValue } from "jotai";
import { matchPreferences, readPreferences } from "../match/table-panels";
import { buttonCue, createInterfaceAudio, interfaceGain } from "./interface-audio";

type InterfaceAudio = ReturnType<typeof createInterfaceAudio>;
export const PackAudio = createContext<RefObject<Pick<InterfaceAudio, "playPack" | "stopPack"> | null> | null>(null);

export function useInterfaceAudio(enabled: boolean, packLibrary: boolean) {
  const { master, effects } = readPreferences(useAtomValue(matchPreferences));
  const gain = enabled ? interfaceGain(master, effects) : 0;
  const engine = useRef<InterfaceAudio | null>(null);

  useEffect(() => {
    const audio = createInterfaceAudio();
    engine.current = audio;
    return () => {
      engine.current = null;
      audio.close();
    };
  }, []);

  useEffect(() => {
    engine.current?.setGain(gain, packLibrary);
  }, [gain, packLibrary]);

  const playMenu = useCallback(() => {
    void engine.current?.play("menu");
  }, []);

  function onAction(event: MouseEvent) {
    const cue = buttonCue(event.target);
    if (cue) void engine.current?.play(cue);
  }

  return { playMenu, onAction, engine };
}

// URL-backed panels can open from several places. Ignore initial deep links,
// switching sections inside a panel, and closing it.
export function useMenuOpening(open: boolean, playMenu: () => void) {
  const previous = useRef(open);
  useEffect(() => {
    if (open && !previous.current) playMenu();
    previous.current = open;
  }, [open, playMenu]);
}

import { atom } from "jotai";

// The search dialog unmounts before the table has finished loading.
export type MatchmakingMusic =
  | { phase: "searching" }
  | { phase: "found" | "loading" | "ready" | "failed"; roomId: string };

export const matchmakingMusic = atom<MatchmakingMusic | null>(null);

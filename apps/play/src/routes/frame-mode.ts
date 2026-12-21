import { createContext, useContext, useLayoutEffect } from "react";
import { useMatches } from "react-router-dom";

/** A task that takes over its existing route without remounting the source. */
export const FocusTask = createContext<{
  active: boolean;
  setActive: (active: boolean) => void;
} | null>(null);

export function useFocusTask(): boolean {
  const task = useContext(FocusTask);
  const setActive = task?.setActive;
  useLayoutEffect(() => {
    setActive?.(true);
    return () => setActive?.(false);
  }, [setActive]);
  // The two headers share the messages/profile refs. Wait for the browse
  // header to leave before mounting the task's utility buttons.
  return task?.active ?? true;
}

/**
 * How much of the application frame a screen keeps.
 * - browse: header, sections and destinations. The default.
 * - focus: one full-screen task with its own task header, such as the deck builder.
 * - immersive: the screen owns everything and floats its own controls, such as a match.
 */
export type FrameMode = "browse" | "focus" | "immersive";
export type FrameHandle = { frame: FrameMode; allowBack?: boolean };

const isFrameHandle = (handle: unknown): handle is FrameHandle =>
  typeof handle === "object" &&
  handle !== null &&
  "frame" in handle &&
  (handle.frame === "browse" ||
    handle.frame === "focus" ||
    handle.frame === "immersive");

/** The frame handle declared by the deepest matched route. */
export function useFrameHandle(): FrameHandle {
  const matches = useMatches();
  for (let index = matches.length - 1; index >= 0; index -= 1) {
    const handle = matches[index]?.handle;
    if (isFrameHandle(handle)) return handle;
  }
  return { frame: "browse" };
}

/** The frame mode declared by the deepest matched route. */
export function useFrameMode(): FrameMode {
  return useFrameHandle().frame;
}

import { createContext } from "react";

export type ButtonEmphasis = "primary" | "secondary" | "tertiary" | "neutral";

/**
 * Default emphasis for `ActionButton` instances that do not pass an explicit
 * `emphasis` prop. `EmptyState` provides `"tertiary"` so zero-state actions
 * stay quiet without the secondary blue spotlight hover.
 */
export const DefaultButtonEmphasisContext =
  createContext<ButtonEmphasis>("secondary");

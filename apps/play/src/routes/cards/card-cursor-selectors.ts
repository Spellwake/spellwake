/**
 * Single canonical CSS selector map for `[data-card-cursor]` across every
 * in-match and menu card surface, matching `resolveCardCursor` /
 * `resolveMenuCardCursor` in `@spellwake/game-scene/physical-card`.
 */
export const CARD_CURSOR_SELECTORS = {
  '&[data-card-cursor="grab"]': { cursor: "grab" },
  '&[data-card-cursor="grab"]:active': { cursor: "grabbing" },
  '&[data-card-cursor="grabbing"]': { cursor: "grabbing" },
  '&[data-card-cursor="pointer"]': { cursor: "pointer" },
  '&[data-card-cursor="crosshair"]': { cursor: "crosshair" },
  '&[data-card-cursor="default"]': { cursor: "default" },
} as const;

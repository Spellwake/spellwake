import { style } from "@vanilla-extract/css";

/**
 * Canonical browse-stage empty-state container. Optically centers empty states
 * horizontally and 60% up from the bottom (2:3 vertical flex split) across
 * Decks, Cubes, Cards, Packs, Market, and League.
 */
export const stageEmpty = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  paddingInline: "24px",
  paddingBlock: "24px",
  selectors: {
    "&::before": {
      content: '""',
      flex: "2 1 0",
    },
    "&::after": {
      content: '""',
      flex: "3 1 0",
    },
  },
});

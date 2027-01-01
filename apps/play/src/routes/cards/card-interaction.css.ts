import { style } from "@vanilla-extract/css";
import { CARD_CURSOR_SELECTORS } from "./card-cursor-selectors";

export const cardCursor = style({
  selectors: {
    ...CARD_CURSOR_SELECTORS,
  },
});

export const grip = style({
  cursor: "grab",
  userSelect: "none",
  selectors: {
    "&:active": { cursor: "grabbing" },
    ...CARD_CURSOR_SELECTORS,
  },
});

export const turn = style({
  position: "relative",
  width: "100%",
  height: "100%",
});

export const tiltSurface = style({
  display: "block",
  width: "100%",
  aspectRatio: "63 / 88",
});

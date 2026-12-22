import { style } from "@vanilla-extract/css";

export const grip = style({
  cursor: "grab",
  userSelect: "none",
  selectors: { "&:active": { cursor: "grabbing" } },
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

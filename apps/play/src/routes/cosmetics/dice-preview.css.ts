import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const preview = style({
  position: "absolute",
  inset: "0 0 118px",
  width: "100%",
  boxSizing: "border-box",
  display: "grid",
  "@media": {
    "(max-width: 820px)": { inset: "0 0 88px" },
  },
});

export const stage = style({
  appearance: "none",
  border: "none",
  padding: 0,
  background: "transparent",
  height: "100%",
  width: "100%",
  position: "relative",
  cursor: "grab",
  touchAction: "none",
  overflow: "hidden",
  selectors: {
    "&[data-hover-piece]": { cursor: "pointer" },
    '&[data-dragging="true"], &:active': { cursor: "grabbing" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-4px",
    },
  },
});

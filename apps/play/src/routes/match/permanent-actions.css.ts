import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const layer = style({
  position: "absolute",
  inset: 0,
  zIndex: 12,
  pointerEvents: "auto",
});

export const wheel = style({
  position: "absolute",
  boxSizing: "border-box",
  transform: "translate(-50%, -50%)",
  borderRadius: "50%",
  filter: "drop-shadow(0 12px 28px rgba(0, 0, 0, 0.72))",
});

export const svg = style({
  display: "block",
  width: "100%",
  height: "100%",
  overflow: "visible",
});

export const slice = style({
  cursor: "pointer",
  outline: "none",
  transition: "filter 120ms ease-out",
  selectors: {
    "&:hover": {
      filter: "brightness(1.16) saturate(1.08)",
    },
    "&:focus-visible": {
      filter: "brightness(1.22) saturate(1.12)",
    },
    '&[aria-disabled="true"]': {
      cursor: "default",
      filter: "saturate(0.45) brightness(0.7)",
    },
  },
});

export const slicePath = style({
  stroke: "rgba(9, 12, 18, 0.88)",
  strokeWidth: 2.2,
  strokeLinejoin: "round",
  selectors: {
    [`${slice}:focus-visible &`]: {
      stroke: t.ink.goldBright,
      strokeWidth: 3.2,
    },
  },
});

globalStyle(`${slice} image`, {
  pointerEvents: "none",
});

export const rim = style({
  fill: "none",
  stroke: "rgba(232, 196, 122, 0.42)",
  strokeWidth: 2,
  pointerEvents: "none",
});

export const outerRim = style({
  fill: "none",
  stroke: "rgba(7, 10, 16, 0.92)",
  strokeWidth: 4.5,
  pointerEvents: "none",
});

export const hubCircle = style({
  fill: "#12151e",
  stroke: "rgba(232, 196, 122, 0.42)",
  strokeWidth: 2,
  pointerEvents: "none",
});

export const hubIcon = style({
  pointerEvents: "none",
  opacity: 0.82,
});

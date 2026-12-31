import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const sans = t.font.face;

export const cost = style({
  fontFamily: sans,
  WebkitFontSmoothing: "antialiased",
  fontSize: 15,
  fontWeight: 600,
  lineHeight: 1.15,
  color: t.color.ink,
  textShadow: "0 1px 3px rgba(0, 0, 0, 0.65)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: 12,
  selectors: {
    '&[data-size="payment"]': {
      fontSize: 20,
      gap: 10,
      letterSpacing: ".015em",
    },
  },
});

export const symbols = style({
  display: "inline-flex",
  alignItems: "center",
  gap: 4,
  flexWrap: "wrap",
});

globalStyle(`${symbols} img`, {
  display: "block",
  width: 24,
  height: 24,
  filter: "drop-shadow(0 2px 3px rgba(0, 0, 0, 0.6))",
});

globalStyle(`${cost}[data-size="payment"] img`, { width: 32, height: 32 });

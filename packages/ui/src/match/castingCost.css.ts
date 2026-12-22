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

export const picker = style({
  width: 280,
  maxWidth: "100%",
  color: t.color.ink,
  fontFamily: sans,
});

globalStyle(`${picker} ${cost}`, { paddingInlineEnd: 12 });

export const row = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: 12,
  padding: "0 0 8px 4px",
  marginBottom: 8,
  borderBottom: "1px solid rgba(255, 244, 214, 0.14)",
});

export const x = style({
  fontSize: 16,
  fontWeight: 600,
  color: t.color.gold,
  lineHeight: 1,
});

export const max = style({
  selectors: {
    "&&": {
      height: 36,
      minHeight: 0,
      minWidth: 68,
      padding: "0 14px",
      borderRadius: 999,
      font: `600 ${t.type.xs}/1 ${sans}`,
      border: `1px solid ${t.color.goldEdge}`,
      boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.14)",
      background: "rgba(215, 183, 124, 0.16)",
      backdropFilter: "blur(12px)",
      WebkitBackdropFilter: "blur(12px)",
      color: t.color.gold,
      textShadow: "none",
    },
    "&&:enabled:hover": {
      borderColor: t.color.gold,
      background: "rgba(215, 183, 124, 0.28)",
    },
  },
});

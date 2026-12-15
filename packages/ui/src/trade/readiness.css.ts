import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const serif = '"Lora", Georgia, serif';

export const badge = style({
  boxSizing: "border-box",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  verticalAlign: "middle",
  borderRadius: 999,
  border: "1px solid rgba(134, 214, 152, 0.45)",
  paddingInline: 18,
  height: 42,
  color: "#d4f5db",
  background: "rgba(22, 46, 34, 0.52)",
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  boxShadow: "inset 0 1px 0 rgba(212, 245, 219, 0.18)",
  minWidth: 132,
  font: `600 17px/1 ${t.font.face}`,
  WebkitFontSmoothing: "antialiased",
  selectors: {
    '&[data-status="editing"]': {
      minWidth: 118,
      borderColor: t.color.edge,
      color: t.color.ink,
      background: "rgba(13, 17, 25, 0.52)",
      boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.12)",
    },
    '&[data-status="confirmed"]': {
      minWidth: 132,
      borderColor: t.color.gold,
      color: t.color.gold,
      background: "rgba(215, 183, 124, 0.16)",
      boxShadow: "inset 0 1px 0 rgba(255, 248, 224, 0.2)",
    },
  },
});

export const badgeContent = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: 7,
});

export const mark = style({
  width: 15,
  height: 15,
  flex: "none",
  color: "#8ce0a0",
  selectors: {
    [`${badge}[data-status="editing"] &`]: {
      width: 14,
      height: 14,
      color: t.color.muted,
    },
    [`${badge}[data-status="confirmed"] &`]: {
      color: t.color.gold,
    },
  },
});

export const statusLine = style({ width: "100%", minWidth: 0 });

export const sentence = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "16px",
  font: `italic 19px/1.3 ${serif}`,
  color: t.color.muted,
  textAlign: "center",
  WebkitFontSmoothing: "antialiased",
  selectors: {
    "&::before, &::after": {
      content: '""',
      flex: "1 1 0",
      height: 1,
      background:
        "linear-gradient(90deg, transparent, rgba(215, 183, 124, 0.45))",
    },
    "&::after": { transform: "scaleX(-1)" },
  },
});

export const words = style({
  minWidth: 0,
  maxWidth: "86%",
  overflowWrap: "anywhere",
});

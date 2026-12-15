import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const sans = t.font.face;

export const group = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1.3fr) minmax(0, 1fr)",
  alignItems: "center",
  gap: "12px",
  boxSizing: "border-box",
  width: "min(100%, 420px)",
  minWidth: 0,
  selectors: {
    "&[data-editing]": {
      gridTemplateColumns: "minmax(0, 1.5fr) minmax(0, 0.9fr)",
      gap: "12px",
      width: "min(100%, 380px)",
    },
  },
});

export const primary = style({
  selectors: {
    "&&": {
      minWidth: 0,
      justifyContent: "center",
      height: 44,
      padding: "0 18px",
      border: `1px solid ${t.color.gold}`,
      borderRadius: 10,
      color: t.ink.inverse,
      background:
        "linear-gradient(180deg, rgba(246, 224, 170, 0.96), rgba(203, 169, 102, 0.96))",
      boxShadow:
        "inset 0 1px 0 rgba(255, 250, 232, 0.55), 0 8px 22px rgba(0, 0, 0, 0.36)",
      textShadow: "none",
      font: `600 ${t.type.sm}/1.1 ${sans}`,
    },
    "&&:enabled:hover": {
      filter: "brightness(1.06)",
    },
    "&&:disabled": {
      opacity: 0.48,
      border: `1px solid ${t.color.edge}`,
      background: t.glass.recessed,
      color: t.color.muted,
      boxShadow: "none",
    },
  },
});

export const cancel = style({
  selectors: {
    "&&": {
      minWidth: 0,
      height: 44,
      padding: "0 14px",
      justifyContent: "center",
      border: `1px solid ${t.color.edge}`,
      borderRadius: 10,
      background: t.glass.control,
      backdropFilter: t.glass.blurControl,
      WebkitBackdropFilter: t.glass.blurControl,
      boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.12)",
      color: t.color.ink,
      font: `500 ${t.type.sm}/1.1 ${sans}`,
    },
    "&&:enabled:hover": {
      borderColor: t.color.goldEdge,
      background: t.glass.elevated,
    },
  },
});

globalStyle(`${group}[data-editing] ${cancel}`, {
  borderColor: "transparent",
  background: "transparent",
  boxShadow: "none",
  color: t.color.muted,
});

globalStyle(`${primary}${primary}, ${cancel}${cancel}`, {
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});

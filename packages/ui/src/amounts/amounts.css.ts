import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";

const focus = { outline: `2px solid ${t.color.focus}`, outlineOffset: "2px" };
export const group = style({
  display: "inline-flex",
  alignItems: "stretch",
  flexShrink: 0,
  gap: "8px",
  fontFamily: t.font.mono,
  fontSize: "19px",
  fontWeight: 600,
  lineHeight: 1,
  color: t.color.ink,
  userSelect: "none",
  WebkitUserSelect: "none",
});
export const cell = style({
  display: "inline-grid",
  placeItems: "center",
  boxSizing: "border-box",
  padding: 0,
  margin: 0,
  height: "44px",
  border: `1px solid ${t.color.edge}`,
  borderRadius: "10px",
  background: t.color.field,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  color: "inherit",
  font: "inherit",
  textAlign: "center",
  fontVariantNumeric: "lining-nums tabular-nums",
  selectors: {
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45 },
    '&[aria-invalid="true"]': { borderColor: "#f0a49b" },
  },
});
export const button = style({
  width: "44px",
  cursor: "pointer",
  selectors: {
    "&:enabled:hover": {
      backgroundColor: t.color.hover,
      borderColor: t.color.goldEdge,
    },
    "&:disabled": { cursor: "default" },
  },
  "@media": {
    [standardMotion]: {
      transition: `transform ${feedbackTransition}, background-color ${feedbackTransition}`,
      selectors: { "&:active:enabled": { transform: "scale(.93)" } },
    },
  },
});
export const input = style({ display: "block", placeItems: "normal" });
export const increment = style({
  selectors: {
    "&:enabled": {
      borderColor: "rgba(255, 255, 255, 0.16)",
      color: t.color.ink,
    },
  },
});
export const center = style({ width: "52px", minWidth: 0 });
export const joined = style({
  gap: 0,
  border: `1px solid ${t.color.edge}`,
  borderRadius: "8px",
  background: t.color.field,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
});
export const joinedCell = style({
  background: "transparent",
  border: 0,
  height: "36px",
  width: "38px",
});
export const joinedValue = style({
  width: "76px",
  textAlign: "center",
  paddingInline: "6px",
  borderInline: `1px solid ${t.color.edge}`,
  borderRadius: 0,
});
export const pill = style({
  fontSize: t.type.sm,
  gap: 0,
  background: t.color.surface,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  border: `1px solid ${t.color.goldEdge}`,
  borderRadius: "999px",
  boxShadow: "inset 0 1px 0 rgba(250, 238, 214, 0.16), 0 6px 18px rgba(0, 0, 0, 0.36)",
  color: t.color.ink,
});
export const pillCell = style({
  background: "transparent",
  border: 0,
  borderRadius: "999px",
  height: "1.35em",
  width: "1.45em",
});
export const glyph = style({
  width: ".88em",
  height: ".88em",
  pointerEvents: "none",
});
export const incrementGlyph = style({ width: "1.07em", height: "1.07em" });
export const coin = style({
  display: "inline-flex",
  gap: ".42em",
  alignItems: "center",
  verticalAlign: "middle",
  whiteSpace: "nowrap",
  fontFamily: t.font.face,
  fontSize: "21px",
  fontWeight: 600,
  lineHeight: 1,
  letterSpacing: "-0.01em",
  color: t.ink.gold,
  fontVariantNumeric: "lining-nums tabular-nums",
  selectors: {
    '&[data-tone="primary"]': { color: t.ink.primary },
    '&[data-tone="muted"]': { color: t.ink.muted },
    '&[data-tone="inverse"]': { color: t.ink.inverse },
  },
});
export const coinText = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "0.28em",
  lineHeight: 1,
});
export const coinValue = style({
  display: "inline-flex",
  alignItems: "center",
  lineHeight: 1,
});
export const coinUnit = style({
  fontFamily: t.font.face,
  fontSize: "0.62em",
  fontWeight: 500,
  lineHeight: 1,
  letterSpacing: "0",
  color: t.color.muted,
  whiteSpace: "nowrap",
});
export const icon = style({
  width: "1.55em",
  height: "1.55em",
  objectFit: "contain",
  display: "block",
  flexShrink: 0,
  filter: "drop-shadow(0 2px 6px rgba(0, 0, 0, 0.5))",
});
export const srOnly = style({
  position: "absolute",
  width: 1,
  height: 1,
  padding: 0,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
});

export const ivory = style({
  selectors: {
    "&&": {
      boxSizing: "border-box",
      justifyContent: "space-evenly",
      alignItems: "center",
      width: 149,
      height: 44,
      font: `600 22px/1 ${t.font.mono}`,
      color: "#151008",
      border: "1px solid #d2b88c",
      background: "linear-gradient(#fff4df,#e7d4b2 58%,#d5ba8e)",
      boxShadow: "inset 0 1px 1px #fff9,0 2px 3px #17200c70",
    },
  },
});
globalStyle(`${ivory} ${cell}`, {
  boxSizing: "border-box",
  height: 36,
  width: 44,
});
globalStyle(`${ivory} ${glyph}`, { width: 24, height: 24, strokeWidth: 2 });
globalStyle(`${ivory} ${button}:enabled:hover`, {
  backgroundColor: "#ad885b39",
});
globalStyle(`${ivory} ${button}:focus-visible`, {
  outline: "2px solid #4a381e",
  outlineOffset: -3,
});

export const trade = style({
  fontSize: 24,
  background: "linear-gradient(#242526,#101516 65%,#181a18)",
  borderRadius: 9,
  borderColor: "#b5a38d",
});
globalStyle(`${trade} ${joinedCell}`, { height: 38, width: 40 });
globalStyle(`${trade} ${joinedValue}`, {
  width: 70,
  borderInline: "1px solid #252625",
  background: "linear-gradient(#111416,#0e1215)",
  padding: 0,
  textAlign: "center",
});
// A fingertip needs 44 pixels; the trade amount keeps its look and grows to that on touch screens.
globalStyle(`${trade} ${joinedCell}`, {
  "@media": {
    "(pointer: coarse)": {
      height: "max(38px, 44PX)",
      width: "max(40px, 44PX)",
    },
  },
});
// The joined stepper grows to a fingertip on touch screens, as the trade stepper does.
globalStyle(`${joined} ${joinedCell}`, {
  "@media": {
    "(pointer: coarse)": { height: "max(1.85em, 44PX)", minWidth: "44PX" },
  },
});

/* -------------------------------------------------------------------------- */
/* QuantityStepper (standardized inspector row & compact dialog pill)         */
/* -------------------------------------------------------------------------- */

const stepperEdge = "rgba(255, 255, 255, 0.12)";
const stepperEdgeHover = "rgba(255, 255, 255, 0.24)";

export const stepperRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 14px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  backgroundColor: "rgba(255, 255, 255, 0.035)",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const stepperRowLabel = style({
  fontSize: t.type.sm,
  fontWeight: 500,
  color: "rgba(246, 242, 232, 0.62)",
});

export const stepperRowControls = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const stepperRowBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "38px",
  height: "38px",
  borderRadius: "8px",
  border: `1px solid ${stepperEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.05)",
  color: "#f4efe4",
  fontFamily: t.font.face,
  fontSize: "20px",
  fontWeight: 600,
  lineHeight: 1,
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  touchAction: "manipulation",
  selectors: {
    "&:disabled": { opacity: 0.35, cursor: "default" },
    "&:focus-visible": focus,
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover:not(:disabled)": {
          borderColor: stepperEdgeHover,
          backgroundColor: "rgba(255, 255, 255, 0.10)",
        },
      },
    },
    [standardMotion]: {
      transition: `transform ${feedbackTransition}, background-color ${feedbackTransition}, border-color ${feedbackTransition}`,
      selectors: { "&:active:not(:disabled)": { transform: "scale(0.93)" } },
    },
  },
});

export const stepperRowValue = style({
  minWidth: "32px",
  textAlign: "center",
  fontSize: t.type.md,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: "#f6f2e8",
});

export const stepperRowMax = style({
  appearance: "none",
  border: 0,
  background: "none",
  padding: "6px 8px",
  color: "#d7b77c",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:disabled": { opacity: 0.4, cursor: "default" },
    "&:focus-visible": focus,
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover:not(:disabled)": { color: "#f3dca8" },
      },
    },
  },
});

export const stepperPillLine = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const stepperPillSolo = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const stepperPillLabel = style({
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  color: "rgba(246, 242, 232, 0.66)",
});

export const stepperPill = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  minWidth: "148px",
  height: "46px",
  padding: "0 8px",
  borderRadius: "999px",
  border: `1px solid ${stepperEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.04)",
});

export const stepperPillBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "34px",
  height: "34px",
  borderRadius: "999px",
  border: 0,
  backgroundColor: "transparent",
  color: "#ece7dc",
  fontFamily: t.font.face,
  fontSize: "20px",
  lineHeight: 1,
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  touchAction: "manipulation",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: "rgba(255, 255, 255, 0.1)" },
    "&:disabled": { opacity: 0.32, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "1px",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `transform ${feedbackTransition}, background-color ${feedbackTransition}`,
      selectors: { "&:active:not(:disabled)": { transform: "scale(0.92)" } },
    },
  },
});

export const stepperPillValue = style({
  minWidth: "28px",
  textAlign: "center",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  color: "#f6f2e8",
  fontVariantNumeric: "tabular-nums",
});

export const stepperPillMax = style({
  appearance: "none",
  height: "46px",
  padding: "0 18px",
  borderRadius: "999px",
  border: `1px solid ${stepperEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  color: "#e6e0d4",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: stepperEdgeHover,
      backgroundColor: "rgba(255, 255, 255, 0.09)",
    },
    "&:disabled": { opacity: 0.38, cursor: "default" },
    "&:focus-visible": focus,
  },
});

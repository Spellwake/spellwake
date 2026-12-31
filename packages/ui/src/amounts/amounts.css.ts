import { style, styleVariants } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";

const focus = { outline: `2px solid ${t.color.focus}`, outlineOffset: "2px" };
const stepperEdge = "rgba(255, 255, 255, 0.12)";
const stepperEdgeHover = "rgba(255, 255, 255, 0.24)";

/* -------------------------------------------------------------------------- */
/* Canonical Spellwake Quantity Pill Stepper (sole stepper visual across app) */
/* -------------------------------------------------------------------------- */

export const stepperLine = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const stepperSolo = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  flexShrink: 0,
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const stepperLabel = style({
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  color: "rgba(246, 242, 232, 0.66)",
});

export const pill = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "space-between",
  boxSizing: "border-box",
  flexShrink: 0,
  borderRadius: t.radius.pill,
  border: `1px solid ${stepperEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  color: t.ink.primary,
  fontFamily: t.font.face,
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:has([aria-invalid='true'])": {
      borderColor: "#f0a49b",
    },
  },
});

export const pillGlass = style({
  backgroundColor: t.glass.elevated,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  borderColor: t.color.goldEdge,
  boxShadow:
    "inset 0 1px 0 rgba(250, 238, 214, 0.16), 0 8px 22px rgba(0, 0, 0, 0.56)",
});

export const pillSize = styleVariants({
  xs: {
    minWidth: "82px",
    height: "28px",
    padding: "0 3px",
    gap: "2px",
  },
  sm: {
    minWidth: "108px",
    height: "36px",
    padding: "0 5px",
    gap: "4px",
  },
  md: {
    minWidth: "132px",
    height: "42px",
    padding: "0 6px",
    gap: "6px",
  },
  lg: {
    minWidth: "148px",
    height: "46px",
    padding: "0 8px",
    gap: "8px",
  },
});

export const pillBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  padding: 0,
  margin: 0,
  borderRadius: t.radius.pill,
  border: 0,
  backgroundColor: "transparent",
  color: t.ink.ivory,
  cursor: "pointer",
  flexShrink: 0,
  userSelect: "none",
  WebkitUserSelect: "none",
  touchAction: "manipulation",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: "rgba(255, 255, 255, 0.10)" },
    "&:disabled": { opacity: 0.32, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "1px",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `transform ${feedbackTransition}, background-color ${feedbackTransition}`,
      selectors: { "&:active:enabled": { transform: "scale(0.92)" } },
    },
  },
});

export const pillBtnSize = styleVariants({
  xs: { width: "22px", height: "22px" },
  sm: {
    width: "28px",
    height: "28px",
    "@media": { "(pointer: coarse)": { width: "36px", height: "36px" } },
  },
  md: {
    width: "32px",
    height: "32px",
    "@media": { "(pointer: coarse)": { width: "40px", height: "40px" } },
  },
  lg: {
    width: "34px",
    height: "34px",
    "@media": { "(pointer: coarse)": { width: "42px", height: "42px" } },
  },
});

export const glyphSize = styleVariants({
  xs: { width: "12px", height: "12px", pointerEvents: "none" },
  sm: { width: "14px", height: "14px", pointerEvents: "none" },
  md: { width: "15px", height: "15px", pointerEvents: "none" },
  lg: { width: "16px", height: "16px", pointerEvents: "none" },
});

export const pillValue = style({
  display: "inline-grid",
  placeItems: "center",
  boxSizing: "border-box",
  textAlign: "center",
  fontFamily: t.font.face,
  fontWeight: 600,
  lineHeight: 1,
  color: t.ink.primary,
  fontVariantNumeric: "lining-nums tabular-nums",
  minWidth: "24px",
});

export const pillValueSize = styleVariants({
  xs: { minWidth: "20px", fontSize: t.type.xs, paddingInline: "2px" },
  sm: { minWidth: "26px", fontSize: t.type.sm, paddingInline: "4px" },
  md: { minWidth: "30px", fontSize: t.type.md, paddingInline: "4px" },
  lg: { minWidth: "32px", fontSize: t.type.md, paddingInline: "6px" },
});

export const pillInput = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  color: "inherit",
  font: "inherit",
  textAlign: "center",
  width: "44px",
  minWidth: "28px",
  padding: "2px 4px",
  margin: 0,
  borderRadius: t.radius.sm,
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "1px",
      backgroundColor: "rgba(255, 255, 255, 0.06)",
    },
    "&:disabled": { opacity: 0.45 },
  },
});

export const pillMax = style({
  appearance: "none",
  padding: "0 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${stepperEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  color: t.ink.ivory,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  cursor: "pointer",
  flexShrink: 0,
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

export const pillMaxSize = styleVariants({
  xs: { height: "28px", padding: "0 10px", fontSize: t.type.xs },
  sm: { height: "36px", padding: "0 14px", fontSize: t.type.xs },
  md: { height: "42px", padding: "0 16px", fontSize: t.type.sm },
  lg: { height: "46px", padding: "0 18px", fontSize: t.type.sm },
});

/* -------------------------------------------------------------------------- */
/* CoinAmount & Shared Amount Primitives                                      */
/* -------------------------------------------------------------------------- */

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

import { style, globalStyle, keyframes } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import { standardMotion, feedbackTransition } from "../control-motion";

export const boxLabel = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "9px",
  minHeight: "34px",
  position: "relative",
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  fontFamily: t.font.face,
  color: t.color.ink,
  fontSize: t.font.small,
  fontWeight: 500,
  lineHeight: 1.2,
  WebkitFontSmoothing: "antialiased",
  selectors: { "&:has(input:disabled)": { cursor: "default", opacity: 0.55 } },
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});

export const box = style({
  appearance: "none",
  WebkitAppearance: "none",
  boxSizing: "border-box",
  flexShrink: 0,
  margin: 0,
  display: "grid",
  placeContent: "center",
  width: "21px",
  height: "21px",
  font: "inherit",
  cursor: "inherit",
  border: "1px solid rgba(255, 255, 255, 0.22)",
  borderRadius: t.radius.sm,
  backgroundColor: "#10131a",
  color: t.ink.primary,
  selectors: {
    "&::before": {
      content: '""',
      width: "9px",
      height: "5px",
      boxSizing: "content-box",
      borderLeft: "2px solid currentColor",
      borderBottom: "2px solid currentColor",
      transform: "translateY(-1px) rotate(-45deg) scale(.5)",
      opacity: 0,
    },
    "&:hover:not(:disabled)": {
      borderColor: "rgba(239, 233, 216, 0.48)",
      backgroundColor: "rgba(255, 255, 255, 0.08)",
    },
    "&:checked": {
      background: "rgba(239, 233, 216, 0.16)",
      borderColor: "rgba(239, 233, 216, 0.78)",
      color: t.ink.primary,
      boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.14)",
    },
    "&:checked::before": {
      transform: "translateY(-1px) rotate(-45deg) scale(1)",
      opacity: 1,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    "&:disabled": { opacity: 0.5 },
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color ${feedbackTransition}, border-color ${feedbackTransition}, box-shadow ${feedbackTransition}`,
      selectors: {
        "&::before": {
          transition: `transform ${feedbackTransition}, opacity ${feedbackTransition}`,
        },
      },
    },
    "(forced-colors: active)": {
      appearance: "auto",
      WebkitAppearance: "revert",
      selectors: { "&::before": { display: "none" } },
    },
  },
});

export const outlined = style({
  selectors: {
    "&:checked": {
      background: "rgba(239, 233, 216, 0.14)",
      borderColor: "#efe9d8",
      color: t.ink.primary,
    },
  },
});

export const chip = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  boxSizing: "border-box",
  minHeight: "38px",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  borderRadius: t.preference.pill,
  paddingInline: "14px",
  whiteSpace: "nowrap",
  fontFamily: t.font.face,
  fontSize: t.font.small,
  fontWeight: 500,
  lineHeight: 1,
  color: t.ink.primary,
  background: "rgba(255, 255, 255, 0.06)",
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    '&[data-visual="true"]': {
      paddingInline: "10px 11px",
      gap: "6px",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    "&:hover": {
      backgroundColor: "rgba(255, 255, 255, 0.11)",
      borderColor: "rgba(255, 255, 255, 0.26)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color ${feedbackTransition}, border-color ${feedbackTransition}`,
    },
  },
});

export const compact = style({
  fontSize: t.type.sm,
  minHeight: "34px",
  paddingInline: "13px",
  borderRadius: t.radius.pill,
  color: t.color.ink,
  background: "rgba(255, 255, 255, 0.06)",
  borderColor: "rgba(255, 255, 255, 0.14)",
});

export const outlinedChip = style({
  fontSize: t.type.md,
  minHeight: "38px",
  paddingInline: "15px",
  borderRadius: t.radius.pill,
  background: "rgba(239, 233, 216, 0.12)",
  borderColor: "rgba(239, 233, 216, 0.34)",
  color: t.ink.primary,
});

globalStyle(`${chip} svg`, {
  width: "16px",
  height: "16px",
  strokeWidth: 2,
  flexShrink: 0,
});

const appear = keyframes({
  from: { opacity: 0, transform: "scale(.95)" },
  to: { opacity: 1, transform: "scale(1)" },
});

export const chipEntry = style({
  display: "inline-flex",
  alignItems: "center",
  "@media": {
    [standardMotion]: { animation: `${appear} ${feedbackTransition}` },
  },
});

export const chipVisual = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
});

globalStyle(`${chipVisual} img`, {
  width: "18px",
  height: "18px",
  display: "block",
  flexShrink: 0,
});

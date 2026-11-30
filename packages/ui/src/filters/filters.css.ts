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
  width: "22px",
  height: "22px",
  font: "inherit",
  cursor: "inherit",
  border: `1px solid ${t.color.goldEdge}`,
  borderRadius: "6px",
  backgroundColor: t.color.field,
  backdropFilter: "blur(12px) saturate(150%)",
  WebkitBackdropFilter: "blur(12px) saturate(150%)",
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.1)",
  color: "#15120c",
  selectors: {
    "&::before": {
      content: '""',
      width: "8px",
      height: "4.5px",
      boxSizing: "content-box",
      borderLeft: "2px solid currentColor",
      borderBottom: "2px solid currentColor",
      transform: "translateY(-1px) rotate(-45deg) scale(.5)",
      opacity: 0,
    },
    "&:hover:not(:disabled)": {
      borderColor: t.color.gold,
      backgroundColor: t.color.hover,
    },
    "&:checked": {
      background:
        "linear-gradient(180deg, rgba(247, 226, 173, 0.96), rgba(203, 169, 102, 0.96))",
      borderColor: t.color.gold,
      color: "#15120c",
      boxShadow:
        "inset 0 1px 0 rgba(255, 250, 232, 0.5), 0 0 10px rgba(215, 183, 124, 0.25)",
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
      background: "rgba(215, 183, 124, 0.16)",
      borderColor: t.color.gold,
      color: t.color.gold,
    },
  },
});

export const chip = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  boxSizing: "border-box",
  minHeight: "40px",
  border: `1px solid ${t.color.goldEdge}`,
  borderRadius: t.preference.pill,
  paddingInline: "16px",
  whiteSpace: "nowrap",
  fontFamily: t.font.face,
  fontSize: t.font.small,
  fontWeight: 500,
  lineHeight: 1,
  color: t.color.gold,
  background: "rgba(13, 17, 25, 0.5)",
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.16), 0 6px 18px rgba(0, 0, 0, 0.28)",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    "&:hover": {
      backgroundColor: "rgba(26, 33, 46, 0.68)",
      borderColor: t.color.gold,
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color ${feedbackTransition}, border-color ${feedbackTransition}`,
    },
  },
});

export const compact = style({
  fontSize: "16px",
  minHeight: "34px",
  paddingInline: "13px",
  borderRadius: "9px",
  color: t.color.ink,
  background: "rgba(13, 17, 25, 0.46)",
  borderColor: t.color.edge,
});

export const outlinedChip = style({
  fontSize: "17px",
  minHeight: "40px",
  paddingInline: "15px",
  borderRadius: "10px",
  background: "rgba(226, 188, 114, 0.16)",
  borderColor: t.color.goldEdge,
  color: "#f7e8c6",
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
  "@media": {
    [standardMotion]: { animation: `${appear} ${feedbackTransition}` },
  },
});

import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { feedbackTransition, standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../shell/glass.css";

const phone = ':root[data-device="phone"] &';

const activeHaloPulse = keyframes({
  "0%, 100%": {
    opacity: 0.68,
    transform: "scale(1)",
  },
  "50%": {
    opacity: 1,
    transform: "scale(1.05)",
  },
});

const completionBurstRing = keyframes({
  "0%": {
    opacity: 0.9,
    transform: "scale(0.94)",
  },
  "100%": {
    opacity: 0,
    transform: "scale(1.42)",
  },
});

const completionShimmer = keyframes({
  "0%": {
    opacity: 0,
    transform: "translateX(-120%) rotate(22deg)",
  },
  "25%": {
    opacity: 0.65,
  },
  "100%": {
    opacity: 0,
    transform: "translateX(140%) rotate(22deg)",
  },
});

export const root = style({
  position: "relative",
  width: "172px",
  height: "172px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    '&[data-size="milestone"]': {
      width: "212px",
      height: "212px",
    },
    [phone]: {
      width: "142px",
      height: "142px",
    },
    [`${phone}[data-size="milestone"]`]: {
      width: "172px",
      height: "172px",
    },
  },
});

export const halo = style({
  position: "absolute",
  inset: "-14px",
  borderRadius: "50%",
  background:
    "radial-gradient(circle, rgba(243, 214, 146, 0.28) 0%, rgba(226, 196, 137, 0.10) 48%, transparent 72%)",
  pointerEvents: "none",
  animation: `${activeHaloPulse} 3.6s ease-in-out infinite`,
  "@media": {
    "(prefers-reduced-motion: reduce)": {
      animation: "none",
    },
  },
});

export const burstRing = style({
  position: "absolute",
  inset: "-4px",
  borderRadius: "50%",
  border: "2px solid rgba(252, 224, 152, 0.85)",
  boxShadow: "0 0 22px rgba(244, 206, 120, 0.65)",
  pointerEvents: "none",
  animation: `${completionBurstRing} 760ms cubic-bezier(0.22, 1, 0.36, 1) forwards`,
  "@media": {
    "(prefers-reduced-motion: reduce)": {
      display: "none",
    },
  },
});

export const shimmerClip = style({
  position: "absolute",
  inset: "2px",
  borderRadius: "50%",
  overflow: "hidden",
  pointerEvents: "none",
});

export const shimmerBeam = style({
  position: "absolute",
  top: "-30%",
  bottom: "-30%",
  left: "0",
  width: "52%",
  background:
    "linear-gradient(90deg, transparent 0%, rgba(255, 246, 214, 0.42) 50%, transparent 100%)",
  animation: `${completionShimmer} 720ms cubic-bezier(0.22, 1, 0.36, 1) forwards`,
  "@media": {
    "(prefers-reduced-motion: reduce)": {
      display: "none",
    },
  },
});

export const dial = style({
  position: "relative",
  boxSizing: "border-box",
  width: "100%",
  height: "100%",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  background:
    "radial-gradient(circle at 50% 24%, rgba(30, 38, 56, 0.96) 0%, rgba(13, 17, 27, 0.98) 68%, rgba(8, 10, 16, 0.99) 100%)",
  border: "1.6px solid rgba(215, 183, 124, 0.52)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 245, 220, 0.14), inset 0 0 0 4px rgba(10, 13, 20, 0.84), inset 0 0 0 5px rgba(215, 183, 124, 0.18), 0 16px 34px rgba(0, 0, 0, 0.56)",
  color: t.color.ink,
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "3px",
    },
    '&[data-tier="high"]': {
      borderWidth: "2px",
      borderColor: "rgba(236, 198, 122, 0.78)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 248, 228, 0.22), inset 0 0 0 4px rgba(14, 15, 20, 0.86), inset 0 0 0 5.5px rgba(232, 194, 118, 0.34), 0 16px 36px rgba(0, 0, 0, 0.62), 0 0 22px rgba(232, 194, 118, 0.16)",
    },
    '&[data-state="completed"]': {
      borderColor: "rgba(248, 214, 138, 0.90)",
      background:
        "radial-gradient(circle at 50% 28%, rgba(68, 52, 24, 0.96) 0%, rgba(26, 22, 16, 0.97) 72%, rgba(14, 13, 12, 0.99) 100%)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 248, 228, 0.28), inset 0 0 0 4px rgba(22, 18, 12, 0.84), inset 0 0 24px rgba(242, 200, 112, 0.24), 0 14px 32px rgba(0, 0, 0, 0.54), 0 0 26px rgba(242, 200, 112, 0.24)",
    },
    '&[data-state="locked"]': {
      borderColor: "rgba(255, 255, 255, 0.13)",
      background:
        "radial-gradient(circle at 50% 26%, rgba(22, 26, 38, 0.92) 0%, rgba(12, 15, 23, 0.96) 72%, rgba(9, 11, 17, 0.98) 100%)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 255, 255, 0.06), inset 0 0 0 4px rgba(9, 11, 17, 0.78), 0 12px 26px rgba(0, 0, 0, 0.46)",
    },
    '&[data-phoenix="burning"]': {
      borderColor: "rgba(244, 132, 48, 0.88)",
      boxShadow:
        "inset 0 0 26px rgba(224, 86, 24, 0.34), 0 12px 30px rgba(0, 0, 0, 0.65), 0 0 24px rgba(242, 118, 36, 0.36)",
    },
    '&[data-phoenix="rebirth"]': {
      borderColor: "rgba(255, 228, 152, 0.95)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 250, 230, 0.36), inset 0 0 28px rgba(248, 204, 112, 0.34), 0 14px 34px rgba(0, 0, 0, 0.58), 0 0 32px rgba(248, 204, 112, 0.42)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `border-color ${feedbackTransition}, box-shadow ${feedbackTransition}`,
    },
  },
});

export const ringSvg = style({
  position: "absolute",
  inset: "3px",
  width: "calc(100% - 6px)",
  height: "calc(100% - 6px)",
  transform: "rotate(-90deg)",
  overflow: "visible",
  pointerEvents: "none",
});

export const ringTrack = style({
  stroke: "rgba(255, 244, 214, 0.09)",
  strokeWidth: 4,
});

export const ringFill = style({
  strokeWidth: 4.2,
  strokeLinecap: "round",
  filter: "drop-shadow(0 0 6px rgba(238, 198, 116, 0.55))",
});

export const face = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  textAlign: "center",
  gap: "3px",
  padding: "16px 16px 22px",
  width: "100%",
  height: "100%",
  boxSizing: "border-box",
  selectors: {
    [phone]: {
      padding: "13px 12px 18px",
      gap: "2px",
    },
  },
});

export const crest = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "4px",
  height: "22px",
  flexShrink: 0,
  color: "#d9bc82",
  selectors: {
    '&[data-state="completed"]': {
      color: "#f6d994",
    },
    '&[data-state="locked"]': {
      color: "rgba(164, 170, 184, 0.45)",
    },
    [phone]: {
      height: "18px",
    },
  },
});

export const valueRow = style({
  display: "inline-flex",
  alignItems: "baseline",
  justifyContent: "center",
  gap: "2px",
  fontFamily: t.font.display,
  fontVariantNumeric: "lining-nums tabular-nums",
  lineHeight: 1.02,
  color: "#f6efe1",
  selectors: {
    '&[data-state="completed"]': {
      color: "#fae5b2",
    },
    '&[data-state="locked"]': {
      color: "#7f8492",
    },
  },
});

export const valueCurrent = style({
  fontSize: "26px",
  fontWeight: 600,
  color: "#fff5dc",
  selectors: {
    [`${valueRow}[data-state="locked"] &`]: {
      color: "#9aa0ad",
    },
    [phone]: {
      fontSize: "22px",
    },
  },
});

export const valueSlash = style({
  fontSize: "16px",
  fontWeight: 400,
  color: "rgba(244, 218, 152, 0.55)",
  selectors: {
    [`${valueRow}[data-state="locked"] &`]: {
      color: "rgba(154, 160, 173, 0.45)",
    },
  },
});

export const valueTarget = style({
  fontSize: "17px",
  fontWeight: 500,
  color: "#c2b69f",
  selectors: {
    [`${valueRow}[data-state="locked"] &`]: {
      color: "#767b88",
    },
    [phone]: {
      fontSize: "15px",
    },
  },
});

export const checkIcon = style({
  width: "28px",
  height: "28px",
  color: "#fbe4a8",
  filter: "drop-shadow(0 0 8px rgba(244, 218, 152, 0.7))",
  selectors: {
    [phone]: {
      width: "24px",
      height: "24px",
    },
  },
});

export const objective = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: "13px", /* token-allow: circular astrolabe dial micro-scale */
  fontWeight: 500,
  lineHeight: 1.2,
  color: "#ede4d3",
  maxWidth: "132px",
  textWrap: "balance",
  display: "-webkit-box",
  WebkitLineClamp: 3,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  selectors: {
    '&[data-one-off="true"]': {
      fontSize: "14px",
      WebkitLineClamp: 3,
      marginTop: "2px",
    },
    '&[data-size="milestone"]': {
      maxWidth: "146px",
      fontSize: "14px", /* token-allow: circular astrolabe dial micro-scale */
      lineHeight: 1.24,
      WebkitLineClamp: 4,
    },
    '&[data-size="milestone"][data-one-off="true"]': {
      maxWidth: "150px",
      fontSize: "14.5px", /* token-allow: circular astrolabe dial micro-scale */
      lineHeight: 1.25,
      WebkitLineClamp: 5,
    },
    '&[data-size="milestone"][data-dense="true"]': {
      maxWidth: "150px",
      fontSize: "13px", /* token-allow: circular astrolabe dial micro-scale */
      lineHeight: 1.2,
      WebkitLineClamp: 5,
    },
    '&[data-size="milestone"][data-very-dense="true"]': {
      maxWidth: "156px",
      fontSize: "11.5px", /* token-allow: circular astrolabe dial micro-scale for long story objectives */
      lineHeight: 1.15,
      WebkitLineClamp: 6,
    },
    '&[data-state="completed"]': {
      color: "#f5ebd4",
    },
    '&[data-state="locked"]': {
      color: "#8f94a0",
    },
    [phone]: {
      fontSize: "12px",
      maxWidth: "108px",
    },
    [`${phone}[data-size="milestone"]`]: {
      fontSize: "12px", /* token-allow: circular astrolabe dial micro-scale */
      maxWidth: "120px",
      WebkitLineClamp: 4,
    },
    [`${phone}[data-size="milestone"][data-very-dense="true"]`]: {
      fontSize: "10.5px", /* token-allow: circular astrolabe dial micro-scale for long story objectives */
      maxWidth: "126px",
      lineHeight: 1.15,
      WebkitLineClamp: 5,
    },
  },
});

export const coinPill = style({
  position: "absolute",
  bottom: "-14px",
  left: "50%",
  transform: "translateX(-50%)",
  zIndex: 4,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  height: "29px",
  padding: "0 12px 0 9px",
  borderRadius: "999px",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1,
  whiteSpace: "nowrap",
  background: "linear-gradient(180deg, #242119 0%, #14130f 100%)",
  border: "1px solid rgba(226, 196, 137, 0.56)",
  color: "#f3dfb2",
  boxShadow:
    "0 0 12px rgba(226, 196, 137, 0.22), 0 4px 12px rgba(0, 0, 0, 0.55)",
  selectors: {
    '&[data-state="locked"]': {
      background: "#131722",
      borderColor: "rgba(255, 255, 255, 0.14)",
      color: "#8e8c85",
      boxShadow: "0 4px 10px rgba(0, 0, 0, 0.42)",
    },
    '&[data-tier="high"]:not([data-state="locked"])': {
      borderColor: "rgba(248, 214, 138, 0.84)",
      boxShadow:
        "0 0 14px rgba(244, 206, 120, 0.34), 0 4px 12px rgba(0, 0, 0, 0.6)",
    },
    [phone]: {
      height: "25px",
      fontSize: "13px",
      padding: "0 9px 0 7px",
      bottom: "-11px",
    },
  },
});

export const coinIcon = style({
  width: "16px",
  height: "16px",
  flexShrink: 0,
  display: "block",
  objectFit: "contain",
});

export const swap = style({
  appearance: "none",
  position: "absolute",
  top: "4px",
  right: "4px",
  zIndex: 5,
  display: "grid",
  placeItems: "center",
  width: "28px",
  height: "28px",
  padding: 0,
  borderRadius: "50%",
  border: "1.5px solid rgba(232, 194, 118, 0.55)",
  background: "linear-gradient(180deg, #1d2230 0%, #10131c 100%)",
  color: "#e9d29f",
  boxShadow: "0 4px 10px rgba(0, 0, 0, 0.6)",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      color: "#fff5d8",
      borderColor: "#f7de9c",
      background: "linear-gradient(180deg, #2d2618 0%, #18140d 100%)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    "&:disabled": { cursor: "default", opacity: 0.45 },
  },
  "@media": {
    [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET },
    [standardMotion]: {
      transition: `color ${feedbackTransition}, border-color ${feedbackTransition}, background-color ${feedbackTransition}, transform 240ms cubic-bezier(0.22, 1, 0.36, 1)`,
      selectors: {
        "&:hover:not(:disabled)": { transform: "rotate(90deg)" },
      },
    },
  },
});
globalStyle(`${swap} > svg`, {
  width: "13px",
  height: "13px",
  strokeWidth: 2,
});

export const readoutPopover = style({
  position: "fixed",
  transform: "translate(-50%, -100%)",
  zIndex: 9999,
  maxWidth: "320px",
  padding: "10px 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.color.goldEdge}`,
  backgroundColor: t.color.menu,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  boxShadow: t.shadow.panel,
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.35,
  textAlign: "center",
  textWrap: "balance",
  pointerEvents: "none",
});

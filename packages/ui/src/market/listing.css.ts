// TODO(legacy-ui): Legacy UI styles — rework onto shared obsidian-glass tokens and BrowseTile/stage primitives.
import { globalStyle, style } from "@vanilla-extract/css";
import { feedbackTransition, standardMotion } from "../control-motion";
import { controlTokens as t } from "../controls.css";

const sans = t.font.face;
const serif = '"Lora", Georgia, serif';

export const row = style({
  appearance: "none",
  display: "block",
  width: "100%",
  position: "relative",
  boxSizing: "border-box",
  padding: "12px 16px",
  minHeight: 78,
  border: 0,
  borderRadius: 12,
  background: "transparent",
  textAlign: "start",
  cursor: "pointer",
  isolation: "isolate",
  selectors: {
    "&[data-kind=pack]": { minHeight: 88, paddingBlock: "10px" },
    "&::after": {
      content: '""',
      position: "absolute",
      inset: "auto 12px 0",
      height: 1,
      background:
        "linear-gradient(90deg, transparent, rgba(255, 244, 214, 0.14) 8%, rgba(255, 244, 214, 0.14) 92%, transparent)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: -2,
      borderRadius: 12,
    },
    "&:hover": { backgroundColor: "rgba(255, 244, 214, 0.05)" },
  },
  "@media": {
    [standardMotion]: { transition: `background-color ${feedbackTransition}` },
  },
});

export const selection = style({
  position: "absolute",
  zIndex: -1,
  inset: "2px 0",
  borderRadius: 12,
  pointerEvents: "none",
  border: `1px solid ${t.color.gold}`,
  boxShadow:
    "inset 0 1px 0 rgba(255, 244, 214, 0.16), 0 0 14px rgba(215, 183, 124, 0.18)",
  background: "rgba(22, 28, 40, 0.62)",
  backdropFilter: "blur(16px) saturate(160%)",
  WebkitBackdropFilter: "blur(16px) saturate(160%)",
});

export const summary = style({
  position: "relative",
  display: "flex",
  minWidth: 0,
  width: "100%",
  alignItems: "center",
  gap: "18px",
  font: `400 17.5px/1.35 ${sans}`,
  color: t.color.muted,
  WebkitFontSmoothing: "antialiased",
  textAlign: "start",
  selectors: {
    "&[data-layout=detail]": {
      alignItems: "flex-start",
      gap: "22px",
      fontSize: 19,
    },
  },
});

export const art = style({
  flex: "0 0 68px",
  width: 68,
  minWidth: 44,
  display: "grid",
  placeItems: "center",
  height: 92,
  borderRadius: 7,
  overflow: "hidden",
  selectors: {
    [`${summary}[data-kind=pack][data-layout=inline] &`]: {
      height: "auto",
      maxHeight: 84,
    },
    [`${summary}[data-layout=detail] &`]: {
      height: "auto",
      flexBasis: 160,
      width: 160,
      maxWidth: "38%",
      aspectRatio: "200/280",
    },
  },
});

globalStyle(`${art} > :is(img,svg)`, {
  display: "block",
  maxWidth: "100%",
  maxHeight: "100%",
  objectFit: "contain",
});

export const copy = style({
  display: "flex",
  flex: "1 1 0",
  minWidth: 0,
  flexDirection: "column",
  gap: 3,
  overflowWrap: "anywhere",
  whiteSpace: "pre-wrap",
  selectors: {
    [`${summary}[data-layout=detail] &`]: { gap: 6, paddingBlockStart: 8 },
  },
});

export const title = style({
  fontFamily: serif,
  fontWeight: 500,
  fontSize: 21,
  color: t.color.ink,
  lineHeight: 1.2,
  selectors: {
    [`${summary}[data-layout=detail] &`]: { fontSize: 26, marginBottom: 4 },
  },
});

export const price = style({
  alignSelf: "center",
  flex: "0 0 auto",
  fontFamily: t.font.mono,
  fontSize: 20,
  fontWeight: 600,
  color: t.color.gold,
});

globalStyle(`${price} > span`, { gap: ".42em" });

globalStyle(`${summary}[data-layout=inspector]`, {
  flexDirection: "column",
  alignItems: "stretch",
  gap: 16,
  fontSize: 14.5,
});

globalStyle(`${summary}[data-layout=inspector] ${art}`, {
  width: "min(100%, 240px)",
  maxWidth: "100%",
  aspectRatio: "300/418",
  height: "auto",
  flex: "none",
  borderRadius: 10,
});

globalStyle(`${summary}[data-layout=inspector] ${art} img`, {
  width: "100%",
  height: "100%",
  objectFit: "contain",
});

globalStyle(`${summary}[data-layout=inspector] ${title}`, {
  fontSize: 22,
  marginBottom: 2,
});

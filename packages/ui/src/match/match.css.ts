import { globalStyle, style } from "@vanilla-extract/css";
import { feedbackTransition, standardMotion } from "../control-motion";
import { controlTokens as t } from "../controls.css";

const serif = '"Lora", Georgia, serif';
const sans = t.font.face;
const ink = t.color.ink;
const mutedInk = t.color.muted;
const brass = t.color.gold;
const smokedGlass = "rgba(12, 16, 24, 0.54)";
const touch = "(pointer: coarse)";
const TOUCH_TARGET = "44PX";

export const panel = style({
  boxSizing: "border-box",
  width: "100%",
  maxWidth: 360,
  minHeight: 78,
  padding: "10px 14px 10px",
  position: "relative",
  borderRadius: 12,
  border: "1px solid rgba(255, 244, 214, 0.16)",
  background: smokedGlass,
  backdropFilter: "blur(18px) saturate(165%)",
  WebkitBackdropFilter: "blur(18px) saturate(165%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 244, 214, 0.14), 0 12px 30px rgba(0, 0, 0, 0.44)",
  color: ink,
  fontFamily: sans,
  fontWeight: 500,
  WebkitFontSmoothing: "antialiased",
  textShadow: "0 1px 2px rgba(0, 0, 0, 0.65)",
});

export const heading = style({
  padding: "0 2px 8px",
  lineHeight: 1.2,
  fontFamily: serif,
  fontSize: "19.5px",
  letterSpacing: ".02em",
  textAlign: "center",
  background:
    "linear-gradient(90deg, transparent, rgba(226, 188, 114, .42) 12%, rgba(226, 188, 114, .42) 88%, transparent) bottom/100% 1px no-repeat",
});

globalStyle(`${heading} span`, { marginInline: 4, color: brass });

export const phases = style({
  listStyle: "none",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  margin: "7px 0 0",
  padding: 0,
});

export const phase = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  width: 38,
  height: 32,
  "@media": {
    [touch]: {
      width: `max(38px, ${TOUCH_TARGET})`,
      height: `max(32px, ${TOUCH_TARGET})`,
    },
  },
  selectors: {
    "&:not(:last-child)::after": {
      content: '""',
      position: "absolute",
      left: "calc(100% + 4px)",
      width: "clamp(6px, 1.1vw, 14px)",
      height: 1,
      background: "rgba(215, 183, 124, 0.3)",
      pointerEvents: "none",
    },
  },
});

export const phaseButton = style({
  position: "relative",
  isolation: "isolate",
  background: "transparent",
  border: 0,
  width: 36,
  height: 32,
  "@media": {
    [touch]: {
      width: `max(36px, ${TOUCH_TARGET})`,
      height: `max(32px, ${TOUCH_TARGET})`,
    },
  },
  borderRadius: 8,
  display: "grid",
  placeItems: "center",
  padding: 0,
  color: mutedInk,
  cursor: "default",
  selectors: {
    '&[aria-current="step"]': { color: "#fff6e1" },
  },
});

globalStyle(`${phaseButton} svg`, {
  width: 20,
  height: 20,
  filter: "drop-shadow(0 1px 2px rgba(0, 0, 0, 0.55))",
});

export const marker = style({
  position: "absolute",
  inset: "1px 0",
  zIndex: -1,
  borderRadius: 8,
  border: `1px solid ${brass}`,
  background:
    "linear-gradient(160deg, rgba(215, 183, 124, .34), rgba(169, 138, 89, .16))",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 224, .32), 0 0 12px rgba(215, 183, 124, .34)",
});

export const actions = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "flex-end",
  gap: 8,
  width: "100%",
  fontFamily: sans,
});

const action = style({
  fontFamily: sans,
  fontWeight: 600,
  letterSpacing: ".015em",
  lineHeight: 1.15,
  color: ink,
  border: "1px solid rgba(255, 244, 214, 0.18)",
  textShadow: "0 1px 2px rgba(0, 0, 0, 0.5)",
  background: smokedGlass,
  backdropFilter: "blur(18px) saturate(165%)",
  WebkitBackdropFilter: "blur(18px) saturate(165%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 244, 214, 0.14), 0 8px 22px rgba(0, 0, 0, 0.36)",
  selectors: {
    "&:enabled:hover": {
      background: "rgba(24, 31, 44, 0.72)",
      borderColor: brass,
    },
    "&:disabled": {
      opacity: 0.52,
      color: mutedInk,
      background: "rgba(14, 18, 26, 0.45)",
      borderColor: "rgba(255, 244, 214, 0.1)",
      boxShadow: "none",
    },
    '&[aria-busy="true"]': {
      color: ink,
      borderColor: brass,
      background: "rgba(24, 31, 44, 0.72)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `box-shadow ${feedbackTransition}, transform ${feedbackTransition}, background-color ${feedbackTransition}, border-color ${feedbackTransition}`,
    },
  },
});

export const primary = style([
  action,
  {
    flex: "1 1 130px",
    order: 2,
    minHeight: 50,
    height: "auto",
    borderRadius: 10,
    fontSize: "19px",
    padding: "10px 20px",
    color: "#151008",
    textShadow: "none",
    borderColor: brass,
    background:
      "linear-gradient(180deg, #fae5b2 0%, #c49648 100%)",
    boxShadow:
      "inset 0 1px 0 rgba(255, 253, 244, 0.72), 0 10px 26px rgba(0, 0, 0, 0.44), 0 0 22px rgba(232, 192, 114, 0.24)",
    selectors: {
      "&:enabled:hover": {
        filter: "brightness(1.06)",
        background:
          "linear-gradient(180deg, #fff0c9 0%, #d5a756 100%)",
      },
      "&:disabled": {
        color: mutedInk,
        background: "rgba(18, 22, 32, 0.5)",
        borderColor: "rgba(255, 244, 214, 0.12)",
      },
    },
  },
]);

export const secondary = style([
  action,
  {
    flex: "1 1 116px",
    order: 1,
    minHeight: 50,
    height: "auto",
    borderRadius: 10,
    fontSize: "18.5px",
    padding: "10px 16px",
  },
]);

export const status = style({
  order: 3,
  flex: "1 0 100%",
  paddingTop: 2,
  fontSize: "12.5px",
  color: mutedInk,
  textShadow: "0 1px 3px rgba(0, 0, 0, 0.85)",
  textAlign: "right",
  width: "100%",
  selectors: { "&:empty": { display: "none" } },
});

const payment = `${actions}[data-layout="payment"]`;
globalStyle(payment, { gap: 8 });
globalStyle(`${payment} button`, {
  borderRadius: 10,
  minHeight: 40,
});
globalStyle(`${payment} ${secondary}`, { fontSize: "13.5px" });
globalStyle(`${payment} ${primary}`, { fontSize: "14px" });
globalStyle(`${payment} button`, {
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});
globalStyle(`${payment} button:disabled`, {
  opacity: 0.5,
  borderColor: "rgba(255, 244, 214, 0.12)",
  color: mutedInk,
  background: "rgba(16, 20, 28, 0.45)",
  boxShadow: "none",
});

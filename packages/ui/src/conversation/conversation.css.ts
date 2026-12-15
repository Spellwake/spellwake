import { style, globalStyle } from "@vanilla-extract/css";
import { standardMotion, feedbackTransition } from "../control-motion";
import { controlTokens as t } from "../controls.css";

const sans = t.font.face;
const focus = { outline: `2px solid ${t.color.focus}`, outlineOffset: -2 };

export const hidden = style({
  position: "absolute",
  width: 1,
  height: 1,
  clipPath: "inset(50%)",
  overflow: "hidden",
  whiteSpace: "nowrap",
});

export const tableMessage = style({
  WebkitFontSmoothing: "antialiased",
  font: `400 var(--chat-text-size, 18px)/1.4 ${sans}`,
  color: t.color.ink,
  textShadow: "0 1px 2px rgba(0, 0, 0, 0.72)",
  overflowWrap: "anywhere",
});

export const author = style({
  color: t.color.gold,
  marginInlineEnd: 6,
  fontWeight: 600,
});

export const body = style({ whiteSpace: "pre-wrap" });

export const directMessage = style({
  display: "flex",
  alignItems: "flex-start",
  width: "100%",
  gap: 12,
  color: t.color.ink,
  WebkitFontSmoothing: "antialiased",
  font: `400 18.5px/1.4 ${sans}`,
  selectors: { "&[data-outgoing=true]": { justifyContent: "flex-end" } },
});

export const bubble = style({
  borderRadius: 12,
  border: "1px solid rgba(255, 244, 214, 0.14)",
  background: "rgba(13, 17, 25, 0.56)",
  backdropFilter: "blur(16px) saturate(160%)",
  WebkitBackdropFilter: "blur(16px) saturate(160%)",
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.12), 0 6px 18px rgba(0, 0, 0, 0.25)",
  padding: "9px 14px",
  minWidth: 0,
  maxWidth: "78%",
  whiteSpace: "pre-wrap",
  overflowWrap: "anywhere",
  selectors: {
    [`${directMessage}[data-outgoing=true] &`]: {
      background:
        "linear-gradient(140deg, rgba(215, 183, 124, 0.26), rgba(150, 118, 66, 0.22))",
      borderColor: "rgba(215, 183, 124, 0.42)",
    },
  },
});

export const timestamp = style({
  color: t.color.muted,
  flex: "none",
  alignSelf: "center",
  marginInlineStart: "auto",
  fontFamily: t.font.mono,
  fontSize: 14.5,
  whiteSpace: "nowrap",
  selectors: {
    [`${directMessage}[data-outgoing=true] &`]: { marginInlineStart: 10 },
  },
});

export const composer = style({
  width: "100%",
  color: t.color.ink,
  font: `400 18.5px/1.35 ${sans}`,
  selectors: {
    "&[data-surface=table]": {
      WebkitFontSmoothing: "antialiased",
      font: `400 18px/1.35 ${sans}`,
    },
  },
});

export const field = style({
  boxSizing: "border-box",
  display: "flex",
  width: "100%",
  alignItems: "center",
  minHeight: 50,
  margin: 0,
  background: t.color.field,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  border: `1px solid ${t.color.edge}`,
  borderRadius: 12,
  boxShadow: "inset 0 1px 0 rgba(255, 248, 228, 0.16), 0 8px 22px rgba(0, 0, 0, 0.3)",
  selectors: {
    [`${composer}[data-surface=table] &`]: {
      minHeight: 46,
      borderRadius: 999,
      borderColor: "rgba(255, 244, 214, 0.18)",
      background: t.color.field,
    },
    "&:focus-within:not([data-blocked=true])": {
      borderColor: t.color.gold,
      boxShadow:
        "inset 0 1px 0 rgba(255, 244, 214, 0.16), 0 0 0 3px rgba(215, 183, 124, 0.18)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `border-color ${feedbackTransition}, box-shadow ${feedbackTransition}`,
    },
  },
});

globalStyle(`${field} textarea`, {
  display: "block",
  boxSizing: "border-box",
  margin: 0,
  minWidth: 0,
  flex: 1,
  resize: "none",
  height: "2.5em",
  padding: "9px 0 7px 14px",
  font: "inherit",
  lineHeight: 1.35,
  background: "transparent",
  color: "inherit",
  border: 0,
  outline: 0,
});

globalStyle(`${composer}[data-surface=table] textarea`, {
  padding: "8px 0 6px 14px",
  height: "2.3em",
});

globalStyle(`${field} textarea::placeholder`, {
  color: t.color.hint,
  opacity: 1,
});
globalStyle(`${field}[data-blocked=true] textarea`, { color: t.color.muted });

globalStyle(`${field} button`, {
  alignSelf: "stretch",
  width: 44,
  display: "grid",
  placeItems: "center",
  background: "transparent",
  color: t.color.gold,
  border: 0,
  borderRadius: "inherit",
  padding: 0,
  cursor: "pointer",
});

globalStyle(`${field} button`, {
  "@media": { "(pointer: coarse)": { minWidth: "44PX", minHeight: "44PX" } },
});
globalStyle(`${field}`, {
  "@media": { "(pointer: coarse)": { alignItems: "center" } },
});
globalStyle(`${field} button span, ${field} button svg`, { display: "block" });
globalStyle(`${field} button:disabled`, {
  color: "rgba(189, 181, 167, 0.45)",
  cursor: "default",
});
globalStyle(`${field} button:focus-visible`, focus);
globalStyle(`${field} button:enabled:active span`, {
  "@media": { [standardMotion]: { transform: "scale(.92)" } },
});

export const blocked = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: 8,
  minHeight: 32,
  margin: "0 0 10px",
  padding: "4px 12px",
  borderRadius: 10,
  border: "1px solid rgba(255, 244, 214, 0.1)",
  background: "rgba(13, 17, 25, 0.56)",
  backdropFilter: "blur(12px)",
  WebkitBackdropFilter: "blur(12px)",
  font: `500 13px/1.3 ${sans}`,
  color: t.color.muted,
});

export const readOnly = style({
  WebkitFontSmoothing: "antialiased",
  font: `italic 13px/1.4 ${sans}`,
  color: t.color.muted,
  margin: 0,
});

export const limit = style({
  margin: "4px 0 0",
  fontSize: 12,
  color: t.color.gold,
});

export const tableArrow = style({
  display: "block",
  width: 18,
  height: 16,
  background: "linear-gradient(130deg, #ffe3a2, currentColor 75%)",
  clipPath: "polygon(0 0, 100% 50%, 0 100%, 18% 50%)",
});

globalStyle(`${field}[data-blocked=true]`, {
  minHeight: 38,
  background: "rgba(13, 17, 25, 0.36)",
});
globalStyle(`${field}[data-blocked=true] textarea`, {
  height: 36,
  paddingTop: 7,
  paddingBottom: 6,
});

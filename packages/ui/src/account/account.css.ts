import { style, globalStyle } from "@vanilla-extract/css";
import { feedbackTransition, standardMotion } from "../control-motion";
import { controlTokens as t } from "../controls.css";

const font = t.font.face;
const ring = { outline: `2px solid ${t.color.focus}`, outlineOffset: 2 };

export const providers = style({
  containerType: "inline-size",
  display: "grid",
  gap: "var(--provider-gap, 10px)",
  width: "100%",
});

export const provider = style({
  selectors: {
    "&&": {
      display: "flex",
      alignItems: "center",
      justifyContent: "center",
      width: "100%",
      height: "44px",
      gap: "11px",
      padding: "0 16px",
      border: `1px solid ${t.color.edge}`,
      borderRadius: "10px",
      background: "rgba(13, 17, 25, 0.52)",
      backdropFilter: "blur(18px) saturate(165%)",
      WebkitBackdropFilter: "blur(18px) saturate(165%)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 244, 214, 0.14), 0 6px 18px rgba(0, 0, 0, 0.28)",
      font: `500 14.5px/1.15 ${font}`,
      color: t.color.ink,
      textShadow: "0 1px 2px rgba(0, 0, 0, 0.45)",
    },
    "&&:enabled:hover": {
      background: "rgba(24, 31, 44, 0.72)",
      borderColor: t.color.goldEdge,
    },
    "&&:focus-visible": ring,
    "&&:disabled": { opacity: 0.48, cursor: "default" },
  },
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { minHeight: "44PX" } } },
  },
});

globalStyle(`${provider} img`, {
  width: "20px",
  height: "20px",
  objectFit: "contain",
});

export const codeForm = style({
  containerType: "inline-size",
  fontFamily: font,
  color: t.color.ink,
  width: "100%",
  margin: 0,
  WebkitFontSmoothing: "antialiased",
});

export const hidden = style({
  position: "absolute",
  width: 1,
  height: 1,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
});

export const label = style({
  display: "block",
  fontSize: "17px",
  fontWeight: 600,
  letterSpacing: "0.02em",
  lineHeight: 1.25,
  color: t.color.muted,
  marginBottom: "12px",
});

export const inputWrap = style({ position: "relative" });

export const slots = style({
  display: "grid",
  gridTemplateColumns: "repeat(6, minmax(0, 1fr))",
  gap: "10px",
});

export const slot = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  boxSizing: "border-box",
  height: "58px",
  border: `1px solid ${t.color.edge}`,
  borderRadius: "11px",
  background: t.color.field,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  boxShadow: "inset 0 1px 0 rgba(255, 248, 228, 0.14)",
  color: t.color.ink,
  font: `600 24px/1 ${t.font.mono}`,
  fontVariantNumeric: "tabular-nums",
  textShadow: "0 1px 2px rgba(0, 0, 0, 0.45)",
  selectors: {
    "&[data-selected=true]": { background: "rgba(215, 183, 124, 0.16)" },
    "&[data-active=true]": {
      borderColor: t.color.gold,
      boxShadow:
        "inset 0 0 0 1px rgba(244, 223, 166, 0.4), 0 0 14px rgba(215, 183, 124, 0.24)",
    },
    "&[data-invalid=true][data-active=true]": {
      borderColor: "#d96057",
      boxShadow: "0 0 12px rgba(240, 117, 108, 0.35)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `box-shadow ${feedbackTransition}, border-color ${feedbackTransition}, background-color ${feedbackTransition}`,
    },
    "(pointer: coarse)": { minHeight: "44PX" },
  },
});

export const native = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  padding: 0,
  margin: 0,
  border: 0,
  opacity: 0,
  fontSize: 20,
  cursor: "text",
  boxSizing: "border-box",
});

export const caret = style({
  position: "absolute",
  height: "46%",
  width: 2,
  borderRadius: 1,
  background: t.color.gold,
});

export const error = style({
  margin: "8px 0 0",
  fontSize: "13px",
  lineHeight: 1.35,
  color: "#f28e85",
});

export const verify = style({
  selectors: {
    "&&": {
      width: "100%",
      marginTop: "18px",
      height: "50px",
      minHeight: 0,
      padding: "0 18px",
      border: `1px solid ${t.color.gold}`,
      borderRadius: "10px",
      font: `600 18.5px/1 ${font}`,
      color: "#15120c",
      background:
        "linear-gradient(180deg, rgba(246, 224, 170, 0.96), rgba(203, 169, 102, 0.96))",
      boxShadow:
        "inset 0 1px 0 rgba(255, 250, 232, 0.55), 0 8px 20px rgba(0, 0, 0, 0.34)",
      textShadow: "none",
    },
    "&&:enabled:hover": {
      filter: "brightness(1.06)",
    },
    "&&:disabled": {
      opacity: 0.45,
      color: t.color.muted,
      background: "rgba(22, 27, 37, 0.55)",
      borderColor: t.color.edge,
      boxShadow: "none",
      cursor: "default",
    },
    "&&[data-pending=true]": {
      opacity: 0.78,
    },
    "&&:focus-visible": ring,
  },
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { minHeight: "44PX" } } },
  },
});

export const resend = style({
  display: "flex",
  justifyContent: "center",
  alignItems: "baseline",
  gap: "5px",
  marginTop: "12px",
  fontSize: "13px",
  lineHeight: 1.35,
  color: t.color.muted,
  selectors: { "&:has(button:disabled)": { opacity: 0.6 } },
});

globalStyle(`${resend} button`, {
  appearance: "none",
  cursor: "pointer",
  minHeight: "24PX",
  "@media": { "(pointer: coarse)": { minHeight: "44PX", minWidth: "44PX" } },
  padding: 0,
  border: 0,
  background: "transparent",
  font: "inherit",
  fontWeight: 600,
  color: t.color.gold,
  textDecoration: "underline",
  textUnderlineOffset: 3,
});

globalStyle(`${resend} button:disabled`, {
  color: "inherit",
  textDecoration: "none",
  cursor: "default",
});

globalStyle(`${resend} button:focus-visible`, ring);

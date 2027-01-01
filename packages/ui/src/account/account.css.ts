import { style, globalStyle } from "@vanilla-extract/css";
import { feedbackTransition, standardMotion } from "../control-motion";
import { controlTokens as t } from "../controls.css";

const font = t.font.face;
const ring = { outline: `2px solid ${t.color.focus}`, outlineOffset: 2 };

export const providers = style({
  containerType: "inline-size",
  display: "grid",
  gap: "var(--provider-gap, 12px)",
  width: "100%",
});

export const provider = style({
  selectors: {
    "&&": {
      display: "flex",
      alignItems: "center",
      justifyContent: "center",
      width: "100%",
      height: t.size.control,
      gap: "12px",
      padding: "0 20px",
      border: `1px solid ${t.glass.border}`,
      borderRadius: t.size.radius,
      background: "rgba(255, 255, 255, 0.04)",
      boxShadow: "none",
      font: `500 ${t.font.size}/1.15 ${font}`,
      color: t.ink.primary,
      textShadow: "none",
    },
    "&&:enabled:hover": {
      background: "rgba(255, 255, 255, 0.085)",
      borderColor: "rgba(255, 255, 255, 0.2)",
    },
    "&&:enabled:active": {
      background: "rgba(255, 255, 255, 0.06)",
    },
    "&&:focus-visible": ring,
    "&&:disabled": { opacity: 0.45, cursor: "default" },
  },
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { minHeight: "44PX" } } },
  },
});

globalStyle(`${provider} img`, {
  width: "22px",
  height: "22px",
  objectFit: "contain",
});

export const codeForm = style({
  containerType: "inline-size",
  fontFamily: font,
  color: t.ink.primary,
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
  fontSize: t.font.small,
  fontWeight: 500,
  letterSpacing: "0.01em",
  lineHeight: 1.25,
  color: t.ink.muted,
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
  height: "66px",
  border: `1px solid ${t.color.fieldEdge}`,
  borderRadius: t.size.radius,
  background: t.color.field,
  boxShadow: "none",
  color: t.ink.primary,
  font: `600 ${t.type.xl}/1 ${t.font.mono}`,
  fontVariantNumeric: "tabular-nums",
  textShadow: "none",
  selectors: {
    "&[data-selected=true]": { background: "rgba(237, 227, 207, 0.12)" },
    "&[data-active=true]": {
      borderColor: "rgba(237, 227, 207, 0.55)",
      boxShadow: "0 0 0 2px rgba(237, 227, 207, 0.12)",
    },
    "&[data-invalid=true]": {
      borderColor: "rgba(239, 108, 102, 0.65)",
    },
    "&[data-invalid=true][data-active=true]": {
      borderColor: "#ef6c66",
      boxShadow: "0 0 0 2px rgba(239, 108, 102, 0.2)",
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
  background: t.ink.ivory,
});

export const error = style({
  margin: "10px 0 0",
  fontSize: t.font.small,
  lineHeight: 1.35,
  color: t.status.dangerInk,
});

export const verify = style({
  selectors: {
    "&&": {
      width: "100%",
      marginTop: "20px",
      height: t.size.control,
      minHeight: 0,
      padding: "0 22px",
      border: "none",
      borderRadius: t.size.radius,
      font: `600 ${t.font.size}/1 ${font}`,
      color: t.ink.inverse,
      background: t.ink.ivory,
      boxShadow: "none",
      textShadow: "none",
    },
    "&&:enabled:hover": {
      background: t.ink.ivoryHover,
    },
    "&&:disabled": {
      opacity: 1,
      color: t.ink.muted,
      background: "rgba(255, 255, 255, 0.07)",
      border: `1px solid ${t.glass.divider}`,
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
  gap: "6px",
  marginTop: "18px",
  fontSize: t.font.small,
  lineHeight: 1.35,
  color: t.ink.muted,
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
  fontWeight: 500,
  color: t.ink.ivory,
  textDecoration: "underline",
  textUnderlineOffset: 3,
});

globalStyle(`${resend} button:disabled`, {
  color: "inherit",
  textDecoration: "none",
  cursor: "default",
});

globalStyle(`${resend} button:focus-visible`, ring);

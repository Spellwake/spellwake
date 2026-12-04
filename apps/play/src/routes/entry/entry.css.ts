import {
  globalFontFace,
  globalStyle,
  keyframes,
  style,
} from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { touch, TOUCH_TARGET } from "../../components/shell/glass.css";

/**
 * Account entry: clean Prebreak-inspired inset panel built with Spellwake's
 * unified smoked-obsidian surface & warm-ivory primary CTA system.
 */
const sans = '"Plus Jakarta Sans", system-ui, -apple-system, sans-serif';
const heading = "Lora, Georgia, serif";
const fontUrl = (file: string): string =>
  `url("${import.meta.env.BASE_URL}fonts/${file}") format("woff2")`;
globalFontFace("Lora", {
  src: fontUrl("lora.woff2"),
  fontDisplay: "swap",
});
const focus = { outline: `2px solid ${t.color.focus}`, outlineOffset: "3px" };

export const scene = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  display: "grid",
  placeItems: "safe center",
  padding:
    "max(24px, env(safe-area-inset-top, 0px)) max(16px, env(safe-area-inset-right, 0px)) max(10dvh, 32px) max(16px, env(safe-area-inset-left, 0px))",
});

export const stack = style({
  width: "min(440px, 100%)",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "18px",
});

export const card = style({
  vars: {
    [t.font.face]: sans,
    [t.font.size]: "14.5px",
    [t.font.small]: "13px",
    [t.font.hint]: "12.5px",
    [t.size.control]: "44px",
  },
  boxSizing: "border-box",
  width: "100%",
  padding: "36px 36px 34px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  borderRadius: "18px",
  background: "rgba(16, 19, 26, 0.92)",
  backdropFilter: "blur(24px) saturate(140%)",
  WebkitBackdropFilter: "blur(24px) saturate(140%)",
  boxShadow: "0 24px 64px rgba(0, 0, 0, 0.56), inset 0 1px 0 rgba(255, 255, 255, 0.06)",
  color: "#ede6d6",
  font: `14.5px/1.45 ${sans}`,
  textAlign: "center",
  WebkitFontSmoothing: "antialiased",
  "@media": {
    [touch]: { vars: { [t.size.control]: `max(44px, ${TOUCH_TARGET})` } },
    "(max-width: 460PX)": { padding: "28px 22px 26px", borderRadius: "16px" },
    "(forced-colors: active)": {
      background: "Canvas",
      borderColor: "CanvasText",
    },
  },
});

export const mark = style({
  display: "block",
  width: "38px",
  height: "42px",
  margin: "0 auto",
});

export const title = style({
  margin: "16px 0 22px",
  font: `500 24px/1.24 ${heading}`,
  letterSpacing: "-0.01em",
  color: "#f4efe4",
  textWrap: "balance",
  selectors: { "&:focus-visible": { outline: "none" } },
});

/** A heading with a line of context under it sits closer to that line. */
export const titleWithLede = style({ marginBottom: "8px" });

export const lede = style({
  margin: "0 0 22px",
  fontSize: "14px",
  lineHeight: 1.45,
  color: "#9aa3b2",
  overflowWrap: "anywhere",
});

export const or = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  padding: "18px 0",
  color: "#768092",
  font: `500 12px/1 ${sans}`,
  letterSpacing: "0.08em",
  selectors: {
    "&::before, &::after": {
      content: '""',
      flex: 1,
      height: "1px",
      background: "rgba(255, 255, 255, 0.10)",
    },
  },
});

export const form = style({ display: "grid", gap: "14px", textAlign: "left" });

export const field = style({});
globalStyle(`${field} div:has(> input[aria-invalid="true"])`, {
  borderColor: "#ef6c66",
  boxShadow: "0 0 0 2px rgba(239, 108, 102, 0.18)",
  outlineColor: "#ef6c66",
});
globalStyle(`${field}:has(input[aria-invalid="true"]) > :last-child`, {
  color: "#f28e85",
});

/** Warm-ivory primary action, held to the card's width. */
export const submit = style({
  selectors: {
    "&&": {
      width: "100%",
      minHeight: "44px",
      border: 0,
      borderRadius: "10px",
      background: "#ede3cf",
      color: "#141210",
      font: `600 14.5px/1.1 ${sans}`,
      textShadow: "none",
      boxShadow: "none",
    },
    "&&:enabled:hover": { background: "#f7f0e2" },
    "&&:enabled:active": { background: "#e2d6be" },
    "&&:disabled": {
      background: "rgba(255, 255, 255, 0.08)",
      color: "#7f8899",
      opacity: 1,
      cursor: "default",
    },
    "&&:focus-visible": focus,
  },
  "@media": { [touch]: { selectors: { "&&": { minHeight: TOUCH_TARGET } } } },
});

/** Quiet footer link under the card: switch mode, change email. */
export const link = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexWrap: "wrap",
  gap: "6px",
  minHeight: "max(32px, 24PX)",
  padding: "5px 8px",
  border: 0,
  borderRadius: "8px",
  background: "transparent",
  color: "#9aa3b2",
  font: `13.5px/1.25 ${sans}`,
  textDecoration: "none",
  textShadow: "0 1px 4px rgba(0, 0, 0, 0.65)",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});

globalStyle(`${link} svg`, {
  transition: "transform 180ms cubic-bezier(0.22, 1, 0.36, 1)",
});

globalStyle(`${link}:hover:not(:disabled) svg:last-child`, {
  transform: "translateX(4px)",
});

globalStyle(`${link}:hover:not(:disabled) svg:first-child`, {
  transform: "translateX(-4px)",
});

export const linkAccent = style({
  color: "#ede3cf",
  fontWeight: 500,
});

/** Quiet legal agreement note inside the sign-in / sign-up card. */
export const consentNote = style({
  maxWidth: "320px",
  margin: "20px auto 0",
  padding: "14px 4px 2px",
  borderTop: "1px solid rgba(255, 255, 255, 0.07)",
  color: "#80899a",
  font: `12px/1.55 ${sans}`,
  textAlign: "center",
  textWrap: "balance",
});

export const consentLink = style({
  appearance: "none",
  padding: 0,
  border: 0,
  background: "transparent",
  color: "#c5ccd8",
  font: "inherit",
  textDecoration: "underline",
  textDecorationColor: "rgba(197, 204, 216, 0.35)",
  textUnderlineOffset: "2px",
  cursor: "pointer",
  transition: "color 140ms ease, text-decoration-color 140ms ease",
  selectors: {
    "&:hover": {
      color: "#f4efe4",
      textDecorationColor: "rgba(244, 239, 228, 0.72)",
    },
    "&:focus-visible": {
      ...focus,
      borderRadius: "4px",
    },
  },
});

/** Quiet legal affiliation notice centered beneath the Sign-In / Sign-Up title. */
export const affiliationNotice = style({
  maxWidth: "340px",
  margin: "-10px auto 20px",
  color: "#9aa3b4",
  font: `14px/1.45 ${sans}`,
  textAlign: "center",
  textWrap: "balance",
});

const spin = keyframes({ to: { rotate: "1turn" } });

/** The large ring on the checking card. */
export const bigSpinner = style({
  display: "block",
  width: "32px",
  height: "32px",
  margin: "18px auto 4px",
  color: "#ede3cf",
  "@media": { [standardMotion]: { animation: `${spin} 0.9s linear infinite` } },
});

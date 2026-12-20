import {
  globalFontFace,
  globalStyle,
  keyframes,
  style,
} from "@vanilla-extract/css";
import { standardMotion } from "@spellwake/ui/motion";
import { controlTokens as t, dividerTop } from "@spellwake/ui/tokens";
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
  fontWeight: "400 700",
  fontDisplay: "swap",
});
const focus = { outline: `2px solid ${t.color.focus}`, outlineOffset: "3px" };

export const scene = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding:
    "max(24px, env(safe-area-inset-top, 0px)) max(20px, env(safe-area-inset-right, 0px)) max(18px, env(safe-area-inset-bottom, 0px)) max(20px, env(safe-area-inset-left, 0px))",
});

export const stack = style({
  width: "min(440px, 100%)",
  margin: "auto 0",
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
  background: t.glass.elevated,
  WebkitBackdropFilter: t.glass.blurPanel,
  backdropFilter: t.glass.blurPanel,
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

const markBreath = keyframes({
  /* token-allow: brand-gold emblem hover glow matching AppHeader */
  "0%, 100%": { filter: "drop-shadow(0 0 6px rgba(255, 198, 108, 0.32))" },
  "50%": { filter: "drop-shadow(0 0 15px rgba(255, 210, 126, 0.72))" },
});

export const mark = style({
  display: "grid",
  placeItems: "center",
  width: "56px",
  height: "56px",
  margin: "-6px auto -4px",
  cursor: "default",
  "@media": {
    [standardMotion]: {
      selectors: {
        "&:hover": {
          animation: `${markBreath} 2.1s ease-in-out infinite`,
        },
      },
    },
  },
});

export const markLoader = style({
  display: "grid",
  placeItems: "center",
  width: "56px",
  height: "56px",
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

/** A heading with no body controls beneath it (e.g. "Signing you in"). */
export const titleSolo = style({ margin: "18px 0 4px" });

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

export const form = style({
  display: "flex",
  flexDirection: "column",
  textAlign: "left",
});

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
      marginTop: "14px",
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
  padding: "5px 12px",
  border: 0,
  borderRadius: "999px",
  background: "rgba(9, 13, 20, 0.45)",
  color: "#c5cddb",
  font: `13.5px/1.25 ${sans}`,
  textDecoration: "none",
  textShadow: "0 1px 6px rgba(0, 0, 0, 0.85)",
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
export const consentNote = style([
  dividerTop,
  {
    maxWidth: "320px",
    margin: "20px auto 0",
    padding: "14px 4px 2px",
    color: "#80899a",
    font: `12px/1.55 ${sans}`,
    textAlign: "center",
    textWrap: "balance",
  },
]);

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

/** Quiet footer anchored at the bottom edge of the entry viewport. */
export const pageFooter = style({
  width: "100%",
  paddingTop: "24px",
  display: "flex",
  justifyContent: "center",
});

/** Quiet verbatim Wizards of the Coast Fan Content Policy notice. */
export const fanContentNotice = style({
  maxWidth: "740px",
  margin: 0,
  color: t.ink.quiet,
  opacity: 0.72,
  fontFamily: sans,
  fontSize: t.type.xs,
  lineHeight: 1.5,
  textAlign: "center",
  textWrap: "balance",
  textShadow: "0 1px 4px rgba(0, 0, 0, 0.72)",
});

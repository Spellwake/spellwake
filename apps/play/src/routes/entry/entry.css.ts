import {
  globalFontFace,
  globalStyle,
  keyframes,
  style,
} from "@vanilla-extract/css";
import { standardMotion } from "@spellwake/ui/motion";
import {
  controlTokens as t,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { touch, TOUCH_TARGET } from "../../components/shell/glass.css";

/**
 * Account entry and onboarding share one focused obsidian card, centred over
 * the illustrated world: emblem, heading, then a single column of content.
 */
globalFontFace("Lora", {
  src: `url("${import.meta.env.BASE_URL}fonts/lora.woff2") format("woff2")`,
  fontWeight: "400 700",
  fontDisplay: "swap",
});
const focus = {
  outline: `${t.ring.line} solid ${t.color.focus}`,
  outlineOffset: "3px",
};
/** A phone on its side: height is scarce, so the card tightens. */
export const shortScreen = "(max-height: 500px)";

export const scene = style({
  vars: {
    // The display scale takes the smallest roles under 12 real pixels.
    [t.font.hint]: "max(12PX, 15px)",
    [t.type.xs]: "max(12PX, 15px)",
  },
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding:
    "max(24px, env(safe-area-inset-top, 0px)) max(20px, env(safe-area-inset-right, 0px)) max(18px, env(safe-area-inset-bottom, 0px)) max(20px, env(safe-area-inset-left, 0px))",
  "@media": {
    // Phones are read at arm's length: hold the larger roles up as well.
    [touch]: {
      vars: {
        [t.font.size]: "max(15PX, 19px)",
        [t.font.small]: "max(13PX, 17px)",
        [t.type.sm]: "max(13PX, 17px)",
        [t.type.md]: "max(14PX, 19px)",
        [t.type.lg]: "max(16PX, 21px)",
        [t.type.hero]: "max(25PX, 34px)",
      },
    },
  },
});

export const stack = style({
  width: "min(540px, 100%)",
  margin: "auto 0",
});

export const card = style({
  vars: { [t.size.control]: "54px" },
  width: "100%",
  padding: "44px 48px 28px",
  border: `1px solid ${stage.shellBorder}`,
  borderRadius: stage.shellRadius,
  background: stage.shellBg,
  boxShadow: stage.shellShadow,
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontSize: t.font.size,
  lineHeight: 1.45,
  textAlign: "center",
  WebkitFontSmoothing: "antialiased",
  "@media": {
    [touch]: { vars: { [t.size.control]: `max(54px, ${TOUCH_TARGET})` } },
    "(max-width: 460px)": { padding: "36px 26px 22px" },
    [shortScreen]: { padding: "24px 36px 16px" },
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

const markBox = style({
  display: "grid",
  placeItems: "center",
  width: "76px",
  height: "76px",
  margin: "0 auto",
  "@media": { [shortScreen]: { width: "52px", height: "52px" } },
});

export const mark = style([
  markBox,
  {
    cursor: "default",
    "@media": {
      [standardMotion]: {
        selectors: {
          "&:hover": { animation: `${markBreath} 2.1s ease-in-out infinite` },
        },
      },
    },
  },
]);

export const markLoader = style([markBox]);

export const title = style({
  margin: "16px 0 30px",
  fontFamily: t.font.display,
  fontSize: t.type.hero,
  fontWeight: 500,
  lineHeight: 1.2,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
  textWrap: "balance",
  // Headings take focus only so a new screen is announced.
  selectors: { "&:focus": { outline: "none" } },
  "@media": { [shortScreen]: { margin: "8px 0 18px" } },
});

/** A heading with a line of context under it sits closer to that line. */
export const titleWithLede = style({
  marginBottom: "10px",
  "@media": { [shortScreen]: { marginBottom: "6px" } },
});

/** A heading with no body controls beneath it (e.g. "Signing you in"). */
export const titleSolo = style({ marginBottom: "16px" });

export const lede = style({
  margin: "0 0 28px",
  fontSize: t.type.md,
  lineHeight: 1.45,
  color: t.ink.muted,
  textWrap: "balance",
  overflowWrap: "anywhere",
  "@media": { [shortScreen]: { marginBottom: "18px" } },
});

export const or = style({
  display: "flex",
  alignItems: "center",
  gap: "16px",
  padding: "20px 0 14px",
  color: t.ink.muted,
  fontSize: t.type.sm,
  lineHeight: 1,
  selectors: {
    "&::before, &::after": {
      content: '""',
      flex: 1,
      height: "1px",
      background: dividerTokens.cutX,
    },
  },
});

export const form = style({
  display: "flex",
  flexDirection: "column",
  textAlign: "left",
});

/** A labelled field whose frame and message turn rose when its entry is refused. */
export const field = style({ textAlign: "left" });
globalStyle(`${field} label`, { fontSize: t.type.sm });
globalStyle(`${field} [id$="-description"]`, { color: t.ink.muted });
globalStyle(`${field} div:has(> input[aria-invalid="true"])`, {
  borderColor: t.status.dangerInk,
  boxShadow: `0 0 0 2px ${t.status.dangerFill}`,
});
globalStyle(`${field}:has(input[aria-invalid="true"]) [id$="-description"]`, {
  color: t.status.dangerInk,
});

/** Warm-ivory primary action, held to its column's width. */
export const primary = style({
  selectors: {
    "&&": {
      width: "100%",
      border: 0,
      borderRadius: t.size.radius,
      background: t.ink.ivory,
      color: t.ink.inverse,
      fontWeight: 600,
      boxShadow: "none",
    },
    "&&:enabled:hover": { background: t.ink.ivoryHover },
    '&&:disabled:not([aria-busy="true"])': {
      background: "rgba(255, 255, 255, 0.07)",
      color: t.ink.muted,
      opacity: 1,
    },
    "&&:focus-visible": focus,
  },
});

export const submit = style([primary, { marginTop: "16px" }]);

/** Closes the card: switch mode, change email, install. */
export const cardFooter = style([
  dividerTop,
  {
    marginTop: "24px",
    paddingTop: "14px",
    "@media": { [shortScreen]: { marginTop: "18px", paddingTop: "8px" } },
  },
]);

export const link = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexWrap: "wrap",
  gap: "8px",
  minHeight: "max(40px, 24PX)",
  padding: "8px 14px",
  border: 0,
  borderRadius: t.radius.md,
  background: "transparent",
  color: t.ink.muted,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  lineHeight: 1.25,
  cursor: "pointer",
  selectors: {
    "&:enabled:hover": { color: t.ink.primary },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
  "@media": {
    [touch]: { minHeight: TOUCH_TARGET },
    [standardMotion]: { transition: "color 140ms ease" },
  },
});

globalStyle(`${link} svg`, {
  "@media": {
    [standardMotion]: {
      transition: "transform 180ms cubic-bezier(0.22, 1, 0.36, 1)",
    },
  },
});
globalStyle(`${link}:hover:not(:disabled) svg:last-child`, {
  transform: "translateX(3px)",
});
globalStyle(`${link}:hover:not(:disabled) svg:first-child`, {
  transform: "translateX(-3px)",
});

export const linkAccent = style({ color: t.ink.ivory, fontWeight: 600 });

/** Quiet legal agreement note under the email form. */
export const consentNote = style({
  margin: "18px auto 0",
  color: t.ink.muted,
  fontSize: t.type.xs,
  lineHeight: 1.55,
  textWrap: "balance",
});

export const consentLink = style({
  appearance: "none",
  padding: 0,
  border: 0,
  borderRadius: t.radius.sm,
  background: "transparent",
  color: t.ink.secondary,
  font: "inherit",
  textDecoration: "underline",
  textDecorationColor: t.color.goldEdge,
  textUnderlineOffset: "3px",
  cursor: "pointer",
  selectors: {
    "&:hover": {
      color: t.ink.primary,
      textDecorationColor: "currentColor",
    },
    "&:focus-visible": focus,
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
  maxWidth: "940px",
  margin: 0,
  color: t.ink.muted,
  fontSize: t.type.xs,
  lineHeight: 1.5,
  textAlign: "center",
  textWrap: "balance",
  textShadow: "0 1px 4px rgba(0, 0, 0, 0.9)",
});

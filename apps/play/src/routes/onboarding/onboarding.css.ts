import { globalStyle, style } from "@vanilla-extract/css";
import { standardMotion } from "@spellwake/ui/motion";
import { controlTokens as t, dividerTop } from "@spellwake/ui/tokens";
import { touch, TOUCH_TARGET } from "../../components/shell/glass.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import * as entry from "../entry/entry.css";

const arrive = cssEase(m.ease.arrive);
const focus = {
  outline: `${t.ring.line} solid ${t.color.focus}`,
  outlineOffset: "3px",
};
const phonePortrait =
  ':root[data-device="phone"][data-orientation="portrait"] &';
const phone = ':root[data-device="phone"] &';

/** Setup continues on the sign-in card, a little wider for its choices. */
export const stage = style({
  width: "min(720px, 100%)",
  margin: "auto 0",
  selectors: {
    // Steps differ in height here, so hang them all from the same line.
    [phonePortrait]: { margin: "5dvh 0 auto" },
  },
});

/**
 * One size for every step on larger screens, so the emblem, heading and
 * actions hold still while the content changes.
 */
export const card = style([
  entry.card,
  {
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    minHeight: "714px",
    paddingBottom: "36px",
    selectors: { [phone]: { minHeight: 0, paddingBottom: "28px" } },
  },
]);

export const mark = style({
  width: "76px",
  height: "76px",
  flexShrink: 0,
  "@media": { [entry.shortScreen]: { width: "52px", height: "52px" } },
});

/** Four thin progress lines with a sliding gold highlight. */
export const progressRail = style({
  display: "flex",
  justifyContent: "center",
  gap: "8px",
  margin: "16px 0 0",
  padding: 0,
  listStyle: "none",
  "@media": { [entry.shortScreen]: { marginTop: "8px" } },
});

export const progressSegment = style({
  position: "relative",
  width: "44px",
  height: "3px",
  borderRadius: t.radius.pill,
  background: "rgba(255, 255, 255, 0.14)",
  selectors: {
    '&[data-state="done"]': { background: t.color.goldEdge },
  },
  "@media": {
    [standardMotion]: { transition: `background 240ms ${arrive}` },
  },
});

export const progressActive = style({
  position: "absolute",
  inset: 0,
  borderRadius: t.radius.pill,
  background: t.ink.gold,
});

export const stepBody = style({
  width: "100%",
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
});

export const titleBlock = style({ width: "100%", flexShrink: 0 });

/** Holds the middle of the card, so short steps sit between heading and actions. */
export const content = style({
  width: "100%",
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "22px",
});

/* Username ------------------------------------------------------------------ */

export const usernameForm = style({
  width: "100%",
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
});

export const narrowField = style({ width: "min(440px, 100%)" });

/* Two ways to play ---------------------------------------------------------- */

export const modeList = style({
  width: "100%",
  display: "flex",
  flexDirection: "column",
  textAlign: "left",
});

/** Information, not a control: no frame, only a hairline between the two. */
export const modeRow = style({
  display: "flex",
  alignItems: "center",
  gap: "20px",
  padding: "14px 20px",
  "@media": { "(max-width: 460px)": { paddingInline: "4px", gap: "16px" } },
});

export const modeRowDivided = style([dividerTop]);

export const modeGlyph = style({
  width: "34px",
  height: "34px",
  flexShrink: 0,
  color: t.ink.gold,
});

export const modeBody = style({ flex: 1, minWidth: 0 });

export const modeTitle = style({
  margin: "0 0 3px",
  fontFamily: t.font.display,
  fontSize: t.type.lg,
  fontWeight: 500,
  lineHeight: 1.25,
  color: t.ink.primary,
});

export const modeCopy = style({
  margin: 0,
  fontSize: t.type.sm,
  lineHeight: 1.5,
  color: t.ink.secondary,
  textWrap: "pretty",
});

/** The one row that goes somewhere, so the one with a frame. */
export const patreonLink = style([
  modeRow,
  {
    marginTop: "10px",
    border: `1px solid ${t.glass.border}`,
    borderRadius: t.radius.lg,
    background: t.chrome.hover,
    color: "inherit",
    textDecoration: "none",
    selectors: {
      "&:hover": {
        background: t.chrome.selected,
        borderColor: t.chrome.selectedBorder,
      },
      "&:focus-visible": focus,
    },
    "@media": {
      "(max-width: 460px)": { paddingInline: "16px" },
      [standardMotion]: {
        transition: `background 160ms ${arrive}, border-color 160ms ${arrive}`,
      },
    },
  },
]);

export const patreonGlyph = style({
  width: "30px",
  height: "30px",
  marginInline: "2px",
  flexShrink: 0,
  background: t.ink.gold,
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  maskPosition: "center",
  WebkitMaskPosition: "center",
});

export const patreonExternal = style({
  display: "inline-flex",
  flexShrink: 0,
  color: t.ink.muted,
  selectors: { [`${patreonLink}:hover &`]: { color: t.ink.primary } },
});

/* Starter halves ------------------------------------------------------------ */

export const halfRow = style({
  width: "100%",
  display: "grid",
  gridTemplateColumns: "repeat(5, minmax(0, 1fr))",
  gap: "12px",
  selectors: {
    // Five tiles leave an orphan in two columns, so an upright phone lists them.
    [phonePortrait]: { gridTemplateColumns: "minmax(0, 1fr)", gap: "10px" },
  },
});

export const halfTile = style({
  appearance: "none",
  position: "relative",
  minWidth: 0,
  padding: "34px 8px 24px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "18px",
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.radius.lg,
  background: t.chrome.hover,
  color: t.ink.primary,
  fontFamily: t.font.face,
  cursor: "pointer",
  selectors: {
    "&:enabled:hover": {
      background: t.chrome.selected,
      borderColor: "rgba(255, 255, 255, 0.24)",
    },
    "&:focus-visible": focus,
    '&[data-selected="true"], &[data-selected="true"]:enabled:hover': {
      background: t.chrome.selected,
      borderColor: t.ink.ivory,
      boxShadow: `inset 0 0 0 1px ${t.ink.ivory}`,
    },
    "&:disabled": { cursor: "default" },
    [phonePortrait]: {
      flexDirection: "row",
      gap: "16px",
      padding: "12px 16px",
      textAlign: "left",
    },
  },
  "@media": {
    [entry.shortScreen]: { padding: "20px 8px 16px", gap: "12px" },
    [standardMotion]: {
      transition: `background 160ms ${arrive}, border-color 160ms ${arrive}, box-shadow 160ms ${arrive}`,
    },
  },
});

export const checkDot = style({
  position: "absolute",
  top: "10px",
  right: "10px",
  width: "24px",
  height: "24px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  background: t.ink.ivory,
  color: t.ink.inverse,
  fontSize: t.type.xs,
  selectors: {
    [phonePortrait]: {
      top: "50%",
      right: "16px",
      transform: "translateY(-50%)",
    },
  },
});

export const manaIcon = style({
  width: "50px",
  height: "50px",
  flexShrink: 0,
  selectors: {
    // Two are picked: the rest step back but stay readable and selectable.
    '[data-dimmed="true"] > &': { opacity: 0.45 },
    [phonePortrait]: { width: "38px", height: "38px" },
  },
  "@media": {
    [entry.shortScreen]: { width: "40px", height: "40px" },
    [standardMotion]: { transition: `opacity 160ms ${arrive}` },
  },
});

export const halfMeta = style({
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "4px",
});

export const halfName = style({
  fontFamily: t.font.display,
  fontSize: t.type.lg,
  fontWeight: 500,
  lineHeight: 1.2,
  selectors: { '[data-dimmed="true"] &': { color: t.ink.secondary } },
});

export const halfTheme = style({
  fontSize: t.type.xs,
  lineHeight: 1.35,
  color: t.ink.muted,
  textWrap: "balance",
});

export const summaryLine = style({
  margin: 0,
  fontSize: t.type.sm,
  lineHeight: 1.45,
  color: t.ink.secondary,
  textWrap: "balance",
});

/* Discovery ----------------------------------------------------------------- */

export const referralWrap = style({
  width: "100%",
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "12px",
});

export const referralPill = style({
  appearance: "none",
  minHeight: "48px",
  padding: "10px 22px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.chrome.hover,
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.2,
  cursor: "pointer",
  selectors: {
    "&:enabled:hover": {
      background: t.chrome.selected,
      borderColor: "rgba(255, 255, 255, 0.24)",
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
    '&[data-selected="true"], &[data-selected="true"]:enabled:hover': {
      background: t.ink.ivory,
      borderColor: t.ink.ivory,
      color: t.ink.inverse,
    },
    "&:disabled": { cursor: "default" },
  },
  "@media": {
    [touch]: { minHeight: TOUCH_TARGET },
    [standardMotion]: {
      transition: `background 150ms ${arrive}, border-color 150ms ${arrive}, color 150ms ${arrive}`,
    },
  },
});

export const detailWrap = style({
  width: "min(440px, 100%)",
  overflow: "hidden",
});

/** Room for the field's focus ring inside the clipped, animated wrapper. */
export const detailInner = style({ padding: "3px", textAlign: "left" });
globalStyle(`${detailInner} label`, { fontSize: t.type.sm });

/* Actions ------------------------------------------------------------------- */

/** Back beside Continue keeps the primary action in one place on every step. */
export const actions = style({
  width: "min(440px, 100%)",
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  gap: "12px",
  marginTop: "28px",
  "@media": { [entry.shortScreen]: { marginTop: "18px" } },
});

export const continueButton = style([entry.primary, { flex: "1 1 0" }]);

export const arrowNudge = style({
  display: "inline-flex",
  selectors: {
    [`${continueButton}:enabled:hover &`]: { transform: "translateX(3px)" },
  },
  "@media": {
    [standardMotion]: { transition: `transform 180ms ${arrive}` },
  },
});

export const backButton = style({
  appearance: "none",
  height: t.size.control,
  padding: "0 20px",
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.size.radius,
  background: "transparent",
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.font.size,
  fontWeight: 500,
  cursor: "pointer",
  selectors: {
    "&:enabled:hover": {
      background: t.chrome.selected,
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

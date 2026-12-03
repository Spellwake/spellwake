import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const arrive = cssEase(m.ease.arrive);
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const scene = style({
  minHeight: "100dvh",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  padding: "28px 20px",
  boxSizing: "border-box",
});

/** Smoked-obsidian workbench container matching Deck Builder glass panes. */
export const stage = style({
  width: "min(860px, 100%)",
  borderRadius: "16px",
  background:
    "linear-gradient(180deg, rgba(25, 29, 39, 0.82), rgba(16, 20, 29, 0.88))",
  backdropFilter: "blur(22px) saturate(1.14)",
  WebkitBackdropFilter: "blur(22px) saturate(1.14)",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 22px 54px rgba(0, 0, 0, 0.42)",
  overflow: "hidden",
  display: "flex",
  flexDirection: "column",
});

export const header = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  padding: "16px 24px",
  borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
  background: "rgba(10, 13, 20, 0.36)",
  flexWrap: "wrap",
});

export const brand = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
});

export const mark = style({
  width: "26px",
  height: "26px",
  objectFit: "contain",
});

export const brandTitle = style({
  fontFamily: shellTokens.serif,
  fontSize: "16px",
  fontWeight: 500,
  color: shellTokens.ink,
  letterSpacing: "0.02em",
});

export const stepRail = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  margin: 0,
  padding: 0,
  listStyle: "none",
  flexWrap: "wrap",
});

export const stepPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "5px 10px",
  borderRadius: "999px",
  font: `500 12px/1 ${t.font.face}`,
  color: "rgba(218, 223, 232, 0.48)",
  border: "1px solid transparent",
  transition: `color 180ms ${arrive}, border-color 180ms ${arrive}, background 180ms ${arrive}`,
  selectors: {
    '&[data-state="active"]': {
      color: "#f5e6c4",
      background: "rgba(215, 183, 124, 0.14)",
      borderColor: "rgba(215, 183, 124, 0.38)",
    },
    '&[data-state="done"]': {
      color: "rgba(232, 221, 198, 0.82)",
      background: "rgba(255, 255, 255, 0.04)",
      borderColor: "rgba(255, 255, 255, 0.09)",
    },
  },
});

export const stepIndex = style({
  fontFamily: t.font.mono,
  fontSize: "11px",
  opacity: 0.78,
});

export const body = style({
  padding: "28px 28px 24px",
  display: "flex",
  flexDirection: "column",
  gap: "22px",
  "@media": {
    "(max-width: 640px)": {
      padding: "20px 16px 18px",
      gap: "18px",
    },
  },
});

export const titleBlock = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const title = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "clamp(24px, 3vw, 30px)",
  fontWeight: 500,
  lineHeight: 1.18,
  color: shellTokens.ink,
  selectors: {
    "&:focus": { outline: "none" },
  },
});

export const subtitle = style({
  margin: 0,
  font: `400 14.5px/1.45 ${t.font.face}`,
  color: "rgba(220, 225, 235, 0.74)",
});

/* Step 1: Username --------------------------------------------------------- */

export const formRow = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  maxWidth: "420px",
});

/* Step 2: Two Modes -------------------------------------------------------- */

export const modeGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "14px",
  "@media": {
    "(max-width: 680px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const modeCard = style({
  borderRadius: "14px",
  padding: "20px",
  background: "rgba(12, 16, 24, 0.62)",
  border: "1px solid rgba(255, 255, 255, 0.1)",
  boxShadow: "inset 0 1px 0 rgba(255, 248, 228, 0.06)",
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  selectors: {
    '&[data-accent="gold"]': {
      borderColor: "rgba(215, 183, 124, 0.28)",
      background:
        "linear-gradient(180deg, rgba(34, 30, 24, 0.66), rgba(14, 17, 25, 0.78))",
    },
  },
});

export const modeHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const modeTitleWrap = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
});

export const modeIcon = style({
  width: "34px",
  height: "34px",
  borderRadius: "10px",
  display: "grid",
  placeItems: "center",
  background: "rgba(255, 255, 255, 0.06)",
  border: "1px solid rgba(255, 255, 255, 0.1)",
  color: "#e6c88a",
  fontSize: "15px",
  flexShrink: 0,
});

export const modeTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "19px",
  fontWeight: 500,
  color: shellTokens.ink,
});

export const freeBadge = style({
  padding: "4px 9px",
  borderRadius: "999px",
  font: `600 11px/1 ${t.font.face}`,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: "#f2d699",
  background: "rgba(215, 183, 124, 0.14)",
  border: "1px solid rgba(215, 183, 124, 0.3)",
});

export const modeBullets = style({
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const modeBullet = style({
  display: "flex",
  alignItems: "flex-start",
  gap: "9px",
  font: `400 13.5px/1.4 ${t.font.face}`,
  color: "rgba(226, 231, 240, 0.84)",
});

export const bulletIcon = style({
  color: "#d7b77c",
  marginTop: "3px",
  flexShrink: 0,
  fontSize: "12px",
});

/* Step 3: Foundations 2-of-5 Half-Decks ------------------------------------ */

export const halfGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(5, minmax(0, 1fr))",
  gap: "10px",
  "@media": {
    "(max-width: 780px)": {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
    },
  },
});

export const halfCard = style({
  appearance: "none",
  textAlign: "left",
  position: "relative",
  borderRadius: "13px",
  padding: "14px 12px 13px",
  background: "rgba(12, 16, 24, 0.68)",
  border: "1px solid rgba(255, 255, 255, 0.1)",
  color: shellTokens.ink,
  cursor: "pointer",
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  transition: `transform 160ms ${arrive}, border-color 160ms ${arrive}, background 160ms ${arrive}, box-shadow 160ms ${arrive}`,
  selectors: {
    "&:hover": {
      transform: "translateY(-2px)",
      borderColor: "rgba(255, 255, 255, 0.22)",
      background: "rgba(20, 25, 36, 0.82)",
    },
    "&:focus-visible": focus,
    '&[data-selected="true"]': {
      borderColor: "rgba(227, 191, 120, 0.78)",
      background:
        "linear-gradient(180deg, rgba(44, 38, 28, 0.74), rgba(18, 22, 32, 0.9))",
      boxShadow:
        "inset 0 1px 0 rgba(255, 243, 212, 0.22), 0 10px 26px rgba(0, 0, 0, 0.34)",
      transform: "translateY(-2px)",
    },
    '&[data-dimmed="true"]': {
      opacity: 0.54,
    },
  },
});

export const halfTop = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});

export const manaOrb = style({
  width: "28px",
  height: "28px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  background: "rgba(0, 0, 0, 0.36)",
  border: "1px solid rgba(255, 255, 255, 0.14)",
});

export const manaIcon = style({
  width: "20px",
  height: "20px",
  display: "block",
});

export const keyCap = style({
  display: "inline-grid",
  placeItems: "center",
  minWidth: "20px",
  height: "20px",
  padding: "0 5px",
  borderRadius: "5px",
  fontFamily: t.font.mono,
  fontSize: "11px",
  color: "rgba(226, 231, 240, 0.65)",
  background: "rgba(255, 255, 255, 0.06)",
  border: "1px solid rgba(255, 255, 255, 0.12)",
});

export const selectedBadge = style({
  width: "20px",
  height: "20px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  background: "#d7b77c",
  color: "#12151d",
  fontSize: "11px",
});

export const halfName = style({
  fontFamily: shellTokens.serif,
  fontSize: "16px",
  fontWeight: 500,
  color: shellTokens.ink,
  lineHeight: 1.15,
});

export const halfArchetype = style({
  font: `500 12px/1.25 ${t.font.face}`,
  color: "#dfc289",
});

export const cardPreviewList = style({
  margin: 0,
  padding: "8px 0 0",
  borderTop: "1px solid rgba(255, 255, 255, 0.07)",
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "4px",
});

export const cardPreviewItem = style({
  font: `400 11.5px/1.25 ${t.font.face}`,
  color: "rgba(218, 224, 235, 0.72)",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const deckSummaryBar = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "12px 16px",
  borderRadius: "12px",
  background: "rgba(10, 14, 21, 0.64)",
  border: "1px solid rgba(255, 255, 255, 0.09)",
  flexWrap: "wrap",
});

export const summaryLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  font: `500 13.5px/1.3 ${t.font.face}`,
  color: shellTokens.ink,
});

export const summaryMeta = style({
  fontFamily: t.font.mono,
  fontSize: "12px",
  color: "rgba(232, 213, 174, 0.86)",
});

/* Step 4: Referral --------------------------------------------------------- */

export const referralGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(175px, 1fr))",
  gap: "10px",
});

export const referralPill = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  padding: "12px 14px",
  borderRadius: "11px",
  background: "rgba(12, 16, 24, 0.66)",
  border: "1px solid rgba(255, 255, 255, 0.1)",
  color: shellTokens.ink,
  font: `500 13.5px/1.2 ${t.font.face}`,
  cursor: "pointer",
  transition: `border-color 150ms ${arrive}, background 150ms ${arrive}`,
  selectors: {
    "&:hover": {
      borderColor: "rgba(255, 255, 255, 0.22)",
      background: "rgba(20, 25, 36, 0.8)",
    },
    "&:focus-visible": focus,
    '&[data-selected="true"]': {
      borderColor: "rgba(227, 191, 120, 0.76)",
      background: "rgba(215, 183, 124, 0.14)",
      color: "#f8ebd0",
    },
  },
});

export const detailRow = style({
  maxWidth: "440px",
});

/* Footer Actions ----------------------------------------------------------- */

export const footer = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "16px 28px",
  borderTop: "1px solid rgba(255, 255, 255, 0.08)",
  background: "rgba(10, 13, 20, 0.42)",
  flexWrap: "wrap",
  "@media": {
    "(max-width: 640px)": {
      padding: "14px 16px",
    },
  },
});

export const kbdHint = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  font: `400 12px/1 ${t.font.face}`,
  color: "rgba(210, 216, 228, 0.56)",
});

export const footerActions = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  marginLeft: "auto",
});

globalStyle(`${stepPill} svg`, { width: "12px", height: "12px" });

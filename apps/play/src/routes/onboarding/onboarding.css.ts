import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const arrive = cssEase(m.ease.arrive);
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "3px",
} as const;

/**
 * Concept A: Floating Minimalist Stage.
 * Softly blurs and vignettes the full-bleed Scryfall land art behind an open,
 * borderless stage with zero outer modal chrome.
 */
export const scene = style({
  position: "relative",
  minHeight: "100dvh",
  width: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-start",
  padding: "clamp(88px, 17dvh, 168px) 24px 48px",
  boxSizing: "border-box",
  background:
    "radial-gradient(ellipse 75% 65% at 50% 48%, rgba(11, 14, 21, 0.56) 0%, rgba(7, 9, 15, 0.84) 100%)",
  backdropFilter: "blur(12px) saturate(1.06)",
  WebkitBackdropFilter: "blur(12px) saturate(1.06)",
});

export const stage = style({
  width: "min(960px, 100%)",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "32px",
  textAlign: "center",
});

export const topChrome = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "20px",
});

export const mark = style({
  width: "80px",
  height: "80px",
  flexShrink: 0,
  filter: "drop-shadow(0 6px 22px rgba(215, 183, 124, 0.32))",
});

/** Four ultra-thin progress hairlines (Concept A) with sliding gold highlight. */
export const progressRail = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  margin: 0,
  padding: 0,
  listStyle: "none",
});

export const progressSegment = style({
  position: "relative",
  width: "76px",
  height: "2px",
  borderRadius: "999px",
  background: "rgba(255, 255, 255, 0.16)",
  transition: `background 240ms ${arrive}`,
  "@media": {
    "(max-width: 520px)": {
      width: "48px",
    },
  },
  selectors: {
    '&[data-state="done"]': {
      background: "rgba(236, 226, 204, 0.56)",
    },
  },
});

export const progressActiveGlow = style({
  position: "absolute",
  inset: "-0.5px 0",
  borderRadius: "999px",
  background:
    "linear-gradient(90deg, rgba(247, 224, 170, 0.96), rgba(215, 183, 124, 1))",
  boxShadow: "0 0 14px rgba(232, 194, 116, 0.62)",
});

export const stepBody = style({
  width: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "30px",
});

export const titleBlock = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "8px",
  maxWidth: "740px",
});

export const title = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "clamp(32px, 3.8vw, 44px)",
  fontWeight: 500,
  lineHeight: 1.14,
  letterSpacing: "-0.01em",
  textWrap: "balance",
  color: "#f4efe4",
  textShadow: "0 2px 18px rgba(0, 0, 0, 0.35)",
  selectors: {
    "&:focus": { outline: "none" },
  },
});

export const subtitle = style({
  margin: 0,
  font: `400 16.5px/1.45 ${t.font.face}`,
  color: "rgba(220, 225, 236, 0.68)",
});

/* Step 1: Username --------------------------------------------------------- */

export const usernameForm = style({
  width: "min(360px, 100%)",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "24px",
  textAlign: "center",
});

export const usernameField = style({
  width: "100%",
});

globalStyle(`${usernameField} input`, {
  textAlign: "center",
});

globalStyle(`${usernameField} [role="alert"], ${usernameField} p`, {
  textAlign: "center",
});

/* Step 2: Two Modes -------------------------------------------------------- */

export const modeGrid = style({
  width: "min(820px, 100%)",
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "18px",
  "@media": {
    "(max-width: 640px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const modeTile = style({
  borderRadius: "16px",
  padding: "32px 28px",
  background: "rgba(18, 22, 31, 0.76)",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 18px 40px rgba(0, 0, 0, 0.28)",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "13px",
  textAlign: "center",
  selectors: {
    '&[data-accent="gold"]': {
      borderColor: "rgba(215, 183, 124, 0.34)",
      background:
        "linear-gradient(180deg, rgba(36, 31, 23, 0.66), rgba(16, 20, 29, 0.72))",
      boxShadow:
        "inset 0 1px 0 rgba(255, 242, 210, 0.14), 0 18px 44px rgba(0, 0, 0, 0.32)",
    },
  },
});

export const modeGlyph = style({
  width: "36px",
  height: "36px",
  color: "#e6c47e",
});

export const modeTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "26px",
  fontWeight: 500,
  color: "#f4efe4",
});

export const modeCopy = style({
  margin: 0,
  font: `400 16px/1.55 ${t.font.face}`,
  color: "rgba(222, 227, 238, 0.78)",
  maxWidth: "330px",
});

export const modeBottomTile = style({
  gridColumn: "1 / -1",
  position: "relative",
  overflow: "hidden",
  isolation: "isolate",
  textDecoration: "none",
  color: "inherit",
  cursor: "pointer",
  borderRadius: "14px",
  padding: "22px 28px",
  background: "rgba(18, 22, 31, 0.72)",
  border: "1px solid rgba(255, 255, 255, 0.1)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.07), 0 14px 34px rgba(0, 0, 0, 0.24)",
  display: "flex",
  alignItems: "center",
  gap: "20px",
  textAlign: "left",
  transition: `border-color 200ms ${arrive}, background 200ms ${arrive}, box-shadow 200ms ${arrive}`,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      zIndex: 0,
      pointerEvents: "none",
      opacity: 0,
      transition: `opacity 220ms ${arrive}`,
      background:
        "radial-gradient(240px circle at var(--spot-x, 50%) var(--spot-y, 50%), rgba(116, 174, 255, 0.22), rgba(78, 136, 232, 0.07) 48%, transparent 72%)",
    },
    "&:hover": {
      borderColor: "rgba(136, 188, 255, 0.36)",
      background: "rgba(21, 28, 44, 0.68)",
      boxShadow:
        "inset 0 1px 0 rgba(190, 220, 255, 0.16), 0 16px 38px rgba(0, 0, 0, 0.3)",
    },
    "&:hover::before": {
      opacity: 1,
    },
    "&:focus-visible": focus,
  },
  "@media": {
    "(max-width: 680px)": {
      flexDirection: "column",
      textAlign: "center",
      gap: "12px",
      padding: "22px 22px",
    },
  },
});

export const patreonGlyph = style({
  position: "relative",
  zIndex: 1,
  width: "32px",
  height: "32px",
  flexShrink: 0,
  display: "inline-block",
  background: "#e6c47e",
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  maskPosition: "center",
  WebkitMaskPosition: "center",
});

export const modeBottomBody = style({
  position: "relative",
  zIndex: 1,
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minWidth: 0,
});

export const patreonExternal = style({
  position: "relative",
  zIndex: 1,
  flexShrink: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  color: "rgba(176, 206, 255, 0.56)",
  transition: `transform 180ms ${arrive}, color 180ms ${arrive}`,
  selectors: {
    [`${modeBottomTile}:hover &`]: {
      color: "rgba(212, 230, 255, 0.94)",
      transform: "translate(2px, -2px)",
    },
  },
  "@media": {
    "(max-width: 680px)": {
      display: "none",
    },
  },
});

export const modeBottomTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "22px",
  fontWeight: 500,
  color: "#f4efe4",
});

export const modeBottomCopy = style({
  margin: 0,
  font: `400 15.5px/1.5 ${t.font.face}`,
  color: "rgba(222, 227, 238, 0.76)",
});

/* Step 3: Pick Two Foundations Halves (Concept A Floating Tiles) ----------- */

export const halfRow = style({
  width: "min(860px, 100%)",
  display: "grid",
  gridTemplateColumns: "repeat(5, minmax(0, 1fr))",
  gap: "14px",
  "@media": {
    "(max-width: 780px)": {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
    },
  },
});

export const halfTile = style({
  appearance: "none",
  position: "relative",
  borderRadius: "14px",
  padding: "30px 16px 26px",
  minHeight: "194px",
  background: "rgba(18, 22, 31, 0.74)",
  border: "1px solid rgba(255, 255, 255, 0.1)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.06), 0 14px 34px rgba(0, 0, 0, 0.28)",
  color: "#f4efe4",
  cursor: "pointer",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "18px",
  transition: `transform 180ms ${arrive}, border-color 180ms ${arrive}, background 180ms ${arrive}, box-shadow 180ms ${arrive}, opacity 180ms ${arrive}`,
  selectors: {
    "&:hover": {
      transform: "translateY(-3px)",
      borderColor: "rgba(255, 255, 255, 0.24)",
      background: "rgba(24, 29, 40, 0.76)",
    },
    "&:focus-visible": focus,
    '&[data-selected="true"]': {
      border: "1.5px solid rgba(232, 198, 128, 0.92)",
      background:
        "linear-gradient(180deg, rgba(44, 38, 27, 0.72), rgba(18, 21, 30, 0.84))",
      boxShadow:
        "inset 0 1px 0 rgba(255, 244, 214, 0.26), 0 0 28px rgba(226, 189, 114, 0.24), 0 16px 38px rgba(0, 0, 0, 0.36)",
      transform: "translateY(-3px)",
    },
    '&[data-dimmed="true"]': {
      opacity: 0.56,
    },
  },
});

export const checkDot = style({
  position: "absolute",
  top: "10px",
  right: "10px",
  width: "20px",
  height: "20px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  background: "linear-gradient(180deg, #f3dca4, #cfa352)",
  color: "#14120e",
  fontSize: "10px",
  boxShadow: "0 2px 8px rgba(0, 0, 0, 0.35)",
});

export const manaIcon = style({
  width: "42px",
  height: "42px",
  display: "block",
  filter: "drop-shadow(0 4px 12px rgba(0, 0, 0, 0.35))",
});

export const halfMeta = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "7px",
});

export const halfName = style({
  fontFamily: shellTokens.serif,
  fontSize: "22px",
  fontWeight: 500,
  color: "#f4efe4",
  lineHeight: 1.1,
});

export const halfTheme = style({
  font: `400 13.5px/1.3 ${t.font.face}`,
  color: "rgba(222, 226, 236, 0.72)",
});

export const summaryLine = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "15.5px",
  color: "rgba(238, 228, 206, 0.84)",
  letterSpacing: "0.01em",
});

/* Step 4: Discovery (Floating Pills) --------------------------------------- */

export const referralWrap = style({
  width: "min(640px, 100%)",
  margin: "12px 0",
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "12px",
});

export const referralPill = style({
  appearance: "none",
  padding: "11px 20px",
  borderRadius: "999px",
  background: "rgba(18, 22, 31, 0.76)",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  color: "rgba(236, 240, 248, 0.88)",
  font: `500 14px/1.2 ${t.font.face}`,
  cursor: "pointer",
  transition: `transform 150ms ${arrive}, border-color 150ms ${arrive}, background 150ms ${arrive}, color 150ms ${arrive}`,
  selectors: {
    "&:hover": {
      transform: "translateY(-1px)",
      borderColor: "rgba(255, 255, 255, 0.24)",
      background: "rgba(26, 31, 44, 0.78)",
    },
    "&:focus-visible": focus,
    '&[data-selected="true"]': {
      borderColor: "rgba(232, 198, 128, 0.88)",
      background: "rgba(215, 183, 124, 0.18)",
      color: "#faeed2",
      boxShadow: "0 0 18px rgba(226, 189, 114, 0.18)",
    },
  },
});

export const detailWrap = style({
  width: "min(360px, 100%)",
  overflow: "hidden",
});

export const detailInner = style({
  paddingBlock: "2px",
  textAlign: "center",
});

globalStyle(`${detailInner} input`, {
  textAlign: "center",
});

/* Actions: Single Brushed-Gold Pill + Quiet Text Link ---------------------- */

export const actionColumn = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "12px",
});

export const goldPill = style({
  appearance: "none",
  position: "relative",
  overflow: "hidden",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "9px",
  minWidth: "168px",
  height: "46px",
  padding: "0 28px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 243, 208, 0.55)",
  background:
    "linear-gradient(180deg, #f3dca4 0%, #dfb86b 54%, #c69847 100%)",
  color: "#15120d",
  fontFamily: shellTokens.serif,
  fontSize: "16.5px",
  fontWeight: 600,
  cursor: "pointer",
  boxShadow:
    "inset 0 1px 0 rgba(255, 252, 240, 0.65), 0 8px 26px rgba(215, 175, 96, 0.28)",
  transition: `transform 160ms ${arrive}, filter 160ms ${arrive}, box-shadow 180ms ${arrive}, opacity 160ms ${arrive}`,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      borderRadius: "inherit",
      pointerEvents: "none",
      opacity: 0,
      background:
        "radial-gradient(130px circle at var(--spot-x, 50%) var(--spot-y, 50%), rgba(255, 253, 240, 0.52), transparent 68%)",
      transition: `opacity 180ms ${arrive}`,
    },
    "&:enabled:hover::before": {
      opacity: 1,
    },
    "&:hover:not(:disabled)": {
      filter: "brightness(1.04)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 252, 240, 0.78), 0 10px 28px rgba(215, 175, 96, 0.34)",
    },
    "&:active:not(:disabled)": {
      transform: "scale(0.985)",
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.42,
      cursor: "default",
      boxShadow: "none",
    },
  },
});

export const arrowNudge = style({
  display: "inline-flex",
  transition: `transform 180ms ${arrive}`,
  selectors: {
    [`${goldPill}:hover:not(:disabled) &`]: {
      transform: "translateX(4px)",
    },
  },
});

export const optionalNote = style({
  font: `400 13px/1.2 ${t.font.face}`,
  color: "rgba(214, 220, 232, 0.52)",
  userSelect: "none",
});

export const subtleLink = style({
  appearance: "none",
  background: "transparent",
  border: "none",
  padding: "4px 10px",
  borderRadius: "6px",
  font: `400 13.5px/1.2 ${t.font.face}`,
  color: "rgba(214, 220, 232, 0.6)",
  cursor: "pointer",
  transition: `color 150ms ${arrive}`,
  selectors: {
    "&:hover:not(:disabled)": {
      color: "rgba(244, 239, 228, 0.92)",
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.4,
      cursor: "default",
    },
  },
});

export const spinner = style({
  width: "16px",
  height: "16px",
  animation: "spin 0.85s linear infinite",
});

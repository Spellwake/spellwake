import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion, feedbackTransition } from "@spellwake/ui/motion";
import {
  glassEdge,
  navigationGlass,
  touch,
  TOUCH_TARGET,
} from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";

/* Direct Up-In-Your-Face Card Inspection (S1-07 Rev 2) ------------------- */

export const inspectBackdrop = style({
  position: "fixed",
  inset: 0,
  zIndex: 40,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  padding: "24px",
  background: t.glass.recessed,
  backdropFilter: t.glass.blurControl,
});

export const inspectCardFrame = style({
  position: "relative",
  width: "min(480px, 84vw, 72vh)",
  aspectRatio: "63 / 88",
  borderRadius: t.radius.lg,
  boxShadow: t.shadow.modal,
  overflow: "hidden",
  background: t.ink.inverse,
  flexShrink: 0,
});

export const inspectCardImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  userSelect: "none",
  pointerEvents: "none",
});

export const inspectFallbackFace = style({
  position: "absolute",
  inset: 0,
  display: "flex",
  flexDirection: "column",
  padding: "18px",
  gap: "10px",
  background: t.glass.elevated,
  color: t.ink.ivory,
  fontFamily: shellTokens.serif,
});

export const inspectFallbackHeader = style({
  display: "flex",
  justifyContent: "space-between",
  alignItems: "baseline",
  gap: "8px",
  paddingBottom: "8px",
  borderBottom: `1px solid ${glassEdge}`,
  fontSize: t.type.xl,
  fontWeight: 600,
});

export const inspectFallbackType = style({
  fontSize: t.type.sm,
  color: t.ink.gold,
  letterSpacing: "0.02em",
});

export const inspectFallbackRules = style({
  flex: 1,
  margin: 0,
  fontSize: t.type.sm,
  lineHeight: 1.45,
  color: t.ink.secondary,
  whiteSpace: "pre-wrap",
  overflowY: "auto",
});

/** Interactive ability overlay anchored directly inside the printed rules-text box on the card face. */
export const onCardAbilityLayer = style({
  position: "absolute",
  left: "6.5%",
  right: "6.5%",
  top: "62%",
  bottom: "8.5%",
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "6px",
  pointerEvents: "auto",
});

export const onCardAbilityBand = style({
  appearance: "none",
  width: "100%",
  textAlign: "left",
  padding: "8px 10px",
  borderRadius: t.radius.sm,
  border: `1.5px solid ${t.ink.gold}`,
  ...navigationGlass,
  boxShadow: t.shadow.card,
  color: t.ink.ivoryHover,
  font: `500 ${t.type.xs}/1.3 ${t.font.face}`,
  cursor: "pointer",
  transition:
    "border-color 140ms ease, background 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.status.infoInk,
      background: t.glass.elevated,
    },
    "&:disabled": {
      opacity: 0.55,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const onCardAbilityTag = style({
  display: "inline-block",
  marginRight: "6px",
  padding: "1px 5px",
  borderRadius: t.radius.sm,
  background: t.chrome.selected,
  border: `1px solid ${glassEdge}`,
  color: t.ink.gold,
  fontSize: t.type.xs,
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  verticalAlign: "middle",
});

/* Universal Folded-Fan Stack Browser (S1-06 Rev 2) ----------------------- */

export const fanBackdrop = style({
  position: "fixed",
  inset: 0,
  zIndex: 35,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "18px",
  padding: "68px 24px 28px",
  overscrollBehavior: "contain",
  outline: "none",
  userSelect: "none",
  background: t.glass.recessed,
  backdropFilter: t.glass.blurControl,
});

export const fanStage = style({
  position: "relative",
  width: "min(1240px, 94vw)",
  height: "min(410px, 54vh)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  perspective: "1200px",
  overflow: "visible",
  pointerEvents: "none",
});

export const fanCardButton = style({
  appearance: "none",
  position: "absolute",
  left: "50%",
  top: "50%",
  width: "min(206px, 26vh)",
  aspectRatio: "63 / 88",
  padding: 0,
  borderRadius: t.radius.md,
  border: `1px solid ${glassEdge}`,
  background: t.ink.inverse,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
  cursor: "pointer",
  pointerEvents: "auto",
  willChange: "transform",
  transition: "border-color 140ms ease, box-shadow 140ms ease",
  selectors: {
    '&[data-focused="true"]': {
      borderColor: t.ink.gold,
      boxShadow: t.shadow.panel,
    },
    '&[data-hidden-face="true"]': {
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const fanCardImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  pointerEvents: "none",
  userSelect: "none",
});

export const fanCardFallback = style({
  position: "absolute",
  inset: 0,
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  padding: "10px",
  background: t.glass.elevated,
  color: t.ink.ivory,
  textAlign: "left",
  fontFamily: shellTokens.serif,
  fontSize: t.type.xs,
});

export const fanScrubWrap = style({
  width: "min(392px, 84vw)",
  display: "flex",
  alignItems: "center",
  gap: "12px",
  padding: "8px 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  boxShadow: t.shadow.card,
});

export const fanEmpty = style({
  padding: "22px 28px",
  borderRadius: t.radius.md,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.secondary,
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
});

/** Anchor below the tallest resource strip, even as it grows or disappears. */
export const returnSeatWrap = style({
  position: "absolute",
  top: "calc(100% + 14px)",
  left: "50%",
  transform: "translateX(-50%)",
  zIndex: 4,
  pointerEvents: "auto",
  selectors: {
    // The compact spell stack occupies the right side immediately under the seats.
    ':root[data-shell="compact"] &': {
      left: "14px",
      transform: "none",
    },
  },
});

export const returnSeatButton = style({
  ...navigationGlass,
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "9px",
  padding: "0 19px 0 15px",
  minHeight: "42px",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  boxShadow: t.shadow.card,
  color: t.ink.primary,
  font: `600 ${t.type.md}/1.2 ${t.font.face}`,
  whiteSpace: "nowrap",
  cursor: "pointer",
  "@media": {
    [touch]: { minHeight: `max(42px, ${TOUCH_TARGET})` },
    [standardMotion]: {
      transition: `color ${feedbackTransition}, border-color ${feedbackTransition}, transform ${feedbackTransition}`,
    },
  },
  selectors: {
    "&:hover": {
      borderColor: t.chrome.selectedBorder,
      color: t.ink.goldBright,
      backgroundImage: `linear-gradient(${t.chrome.hover}, ${t.chrome.hover})`,
    },
    "&:active": { transform: "scale(0.98)" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "3px",
    },
  },
});

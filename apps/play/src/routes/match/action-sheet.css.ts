import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import {
  glassEdge,
  navigationGlass,
  TOUCH_TARGET,
} from "../../components/shell/glass.css";

/* Action Sheet & Modal Fallback Picker — 100% tokenized Obsidian Glass & Gold */

export const sheetBackdrop = style({
  position: "fixed",
  inset: 0,
  zIndex: 45,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  padding: t.space.lg,
  background: t.glass.recessed,
  backdropFilter: t.glass.blurControl,
});

export const sheetPanel = style({
  width: "min(460px, 92vw)",
  maxHeight: "82vh",
  display: "flex",
  flexDirection: "column",
  gap: t.space.md,
  padding: t.space.lg,
  borderRadius: t.size.radius,
  border: `${t.preference.thin} solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.primary,
  fontFamily: t.font.face,
  overflowY: "auto",
});

export const sheetHeader = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.xs,
});

export const sheetTitle = style({
  margin: 0,
  fontFamily: t.font.display,
  fontSize: t.type.lg,
  fontWeight: 600,
  color: t.ink.primary,
  lineHeight: 1.25,
});

export const sheetSubtitle = style({
  margin: 0,
  fontSize: t.type.sm,
  color: t.ink.muted,
  lineHeight: 1.35,
});

export const sheetSection = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.xs,
});

export const sheetLabel = style({
  fontSize: t.type.xs,
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: t.ink.gold,
});

export const optionList = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.xs,
  maxHeight: "40vh",
  overflowY: "auto",
});

export const optionGrid = style({
  display: "flex",
  flexWrap: "wrap",
  gap: t.space.xs,
});

export const optionButton = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: t.space.sm,
  width: "100%",
  textAlign: "left",
  padding: `${t.space.sm} ${t.space.md}`,
  borderRadius: t.preference.adjustRadius,
  border: `${t.preference.thin} solid ${t.glass.border}`,
  background: t.glass.recessed,
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.color.goldEdge,
      background: t.color.hover,
    },
    '&[data-selected="true"]': {
      borderColor: t.ink.gold,
      background: t.color.emphasis,
      color: t.ink.goldBright,
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: t.ring.offset,
    },
  },
});

export const chipButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.xs,
  padding: `${t.space.xs} ${t.space.md}`,
  borderRadius: t.preference.pill,
  border: `${t.preference.thin} solid ${t.glass.border}`,
  background: t.glass.recessed,
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.color.goldEdge,
      background: t.color.hover,
    },
    '&[data-selected="true"]': {
      borderColor: t.ink.gold,
      background: t.color.emphasis,
      color: t.ink.goldBright,
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: t.ring.offset,
    },
  },
});

export const stepperRow = style({
  display: "flex",
  alignItems: "center",
  gap: t.space.sm,
});

export const stepperButton = style({
  appearance: "none",
  width: t.preference.adjustButton,
  height: t.preference.adjustButton,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  borderRadius: t.preference.adjustRadius,
  border: `${t.preference.thin} solid ${t.glass.border}`,
  background: t.glass.recessed,
  color: t.ink.primary,
  fontFamily: t.font.mono,
  fontSize: t.type.md,
  fontWeight: 600,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.color.goldEdge,
      background: t.color.hover,
    },
    "&:disabled": {
      opacity: 0.4,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: t.ring.offset,
    },
  },
});

export const stepperValue = style({
  minWidth: "48px",
  textAlign: "center",
  fontFamily: t.font.mono,
  fontSize: t.type.lg,
  fontWeight: 600,
  color: t.ink.goldBright,
});

export const sheetFooter = style({
  display: "flex",
  justifyContent: "flex-end",
  gap: t.space.sm,
  paddingTop: t.space.xs,
  borderTop: `${t.preference.thin} solid ${t.glass.divider}`,
});

export const emptyNote = style({
  margin: 0,
  fontSize: t.type.sm,
  color: t.ink.muted,
});

/* Quiet Inspect Action Bar (below card in CardInspectOverlay) */

export const inspectActionRow = style({
  position: "absolute",
  zIndex: 1201,
  left: "50%",
  transform: "translateX(-50%)",
  width: "max-content",
  paddingBlock: t.space.xs,
  boxSizing: "border-box",
  overflowY: "auto",
  display: "flex",
  flexShrink: 0,
  flexWrap: "wrap",
  justifyContent: "center",
  gap: t.space.sm,
  maxWidth: "min(520PX, 92vw)",
  overflowWrap: "anywhere",
});

export const inspectActionButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  maxWidth: "100%",
  minHeight: TOUCH_TARGET,
  gap: t.space.xs,
  padding: `${t.space.sm} ${t.space.md}`,
  borderRadius: t.preference.adjustRadius,
  border: `${t.preference.thin} solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.primary,
  fontFamily: t.font.display,
  fontSize: t.type.lg,
  fontWeight: 500,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.ink.gold,
      background: t.color.emphasis,
      color: t.ink.goldBright,
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: t.ring.offset,
    },
  },
});

export const inspectPrimaryActionButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "min(148PX, 80vw)",
  minHeight: TOUCH_TARGET,
  gap: t.space.xs,
  padding: `${t.space.sm} ${t.space.md}`,
  borderRadius: t.preference.adjustRadius,
  border: `${t.preference.thin} solid ${t.ink.gold}`,
  background: t.color.primaryFill,
  color: t.ink.inverse,
  fontFamily: t.font.display,
  fontSize: t.type.lg,
  fontWeight: 600,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      background: t.ink.ivoryHover,
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: t.ring.offset,
    },
  },
});

/* Fallback modal spell picker when printedModesByName is unavailable */

export const fallbackModeCard = style({
  width: "min(440px, 90vw)",
  display: "flex",
  flexDirection: "column",
  gap: t.space.md,
  padding: t.space.lg,
  borderRadius: t.size.radius,
  border: `${t.preference.thin} solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.primary,
});

export const fallbackModeCardTitle = style({
  margin: 0,
  fontFamily: t.font.display,
  fontSize: t.type.lg,
  fontWeight: 600,
  color: t.ink.goldBright,
  textAlign: "center",
});

export const fallbackModeReason = style({
  fontSize: t.type.xs,
  color: t.ink.muted,
});

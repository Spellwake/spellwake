import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import {
  glassEdge,
  navigationGlass,
  TOUCH_TARGET,
} from "../../components/shell/glass.css";

/* Action sheet */

export const sheetSubtitle = style({
  margin: 0,
  fontSize: t.type.xl,
  color: t.ink.muted,
  lineHeight: 1.35,
});

export const sheetSection = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.xs,
});

export const sheetLabel = style({
  fontSize: t.type.md,
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: t.status.infoInk,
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
  fontSize: t.type.xl,
  fontWeight: 500,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.status.infoBorder,
      background: t.color.hover,
    },
    '&[data-selected="true"]': {
      borderColor: t.status.infoInk,
      background: t.status.infoFill,
      color: t.ink.ivory,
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
  fontSize: t.type.xl,
  fontWeight: 500,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.status.infoBorder,
      background: t.color.hover,
    },
    '&[data-selected="true"]': {
      borderColor: t.status.infoInk,
      background: t.status.infoFill,
      color: t.ink.ivory,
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

export const emptyNote = style({
  margin: 0,
  fontSize: t.type.xl,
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

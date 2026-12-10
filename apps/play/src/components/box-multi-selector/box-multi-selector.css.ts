import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const root = style({
  display: "flex",
  flexDirection: "column",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  overflow: "hidden",
});

export const searchBar = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  padding: "8px 12px",
  borderBottom: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.control,
});

export const searchIcon = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  color: t.ink.muted,
  flexShrink: 0,
});

export const searchInput = style({
  flex: 1,
  minWidth: 0,
  height: "28px",
  padding: 0,
  border: 0,
  backgroundColor: "transparent",
  color: t.ink.primary,
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  selectors: {
    "&::placeholder": {
      color: t.ink.muted,
    },
    "&:focus": {
      outline: "none",
    },
  },
});

export const selectionMeta = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  flexShrink: 0,
});

export const countPill = style({
  display: "inline-flex",
  alignItems: "center",
  height: "22px",
  padding: "0 8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.chrome.selectedBorder}`,
  backgroundColor: t.chrome.selected,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.gold,
  whiteSpace: "nowrap",
});

export const clearBtn = style({
  appearance: "none",
  border: 0,
  padding: "2px 6px",
  borderRadius: t.radius.sm,
  backgroundColor: "transparent",
  color: t.ink.muted,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: "color 120ms ease, background-color 120ms ease",
    },
  },
  selectors: {
    "&:hover": {
      color: t.ink.primary,
      backgroundColor: t.chrome.hover,
    },
    "&:focus-visible": focus,
  },
});

export const list = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  padding: "6px",
  maxHeight: "320px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const optionRow = style({
  appearance: "none",
  width: "100%",
  display: "flex",
  alignItems: "center",
  gap: "12px",
  padding: "8px 10px",
  borderRadius: t.radius.md,
  border: "1px solid transparent",
  backgroundColor: "transparent",
  color: t.ink.primary,
  textAlign: "left",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: "background-color 120ms ease, border-color 120ms ease",
    },
  },
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: t.chrome.hover,
    },
    '&[aria-selected="true"]': {
      backgroundColor: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
    },
    "&:disabled": {
      opacity: 0.48,
      cursor: "not-allowed",
    },
    "&:focus-visible": focus,
  },
});

export const boxStill = style({
  width: "38px",
  height: "38px",
  objectFit: "contain",
  flexShrink: 0,
  display: "block",
});

export const optionText = style({
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "2px",
});

export const optionTitle = style({
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const optionSubtitle = style({
  font: `400 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const trailingBadge = style({
  flexShrink: 0,
  display: "inline-flex",
  alignItems: "center",
});

export const issueBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "2px 6px",
  borderRadius: t.radius.sm,
  backgroundColor: t.status.dangerFill,
  border: `1px solid ${t.status.dangerBorder}`,
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  color: t.status.dangerInk,
  whiteSpace: "nowrap",
});

export const checkBox = style({
  width: "20px",
  height: "20px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  color: t.ink.inverse,
  "@media": {
    [standardMotion]: {
      transition: "background-color 120ms ease, border-color 120ms ease",
    },
  },
  selectors: {
    '&[data-selected="true"]': {
      backgroundColor: t.ink.ivory,
      borderColor: t.ink.ivory,
    },
  },
});

export const emptyWrap = style({
  padding: "24px 12px",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  textAlign: "center",
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.muted,
});

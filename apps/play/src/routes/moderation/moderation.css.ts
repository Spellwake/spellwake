import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const stack = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
});

export const fieldGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const label = style({
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  color: t.ink.secondary,
});

export const textarea = style({
  width: "100%",
  minHeight: "84px",
  padding: "10px 12px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  lineHeight: 1.45,
  resize: "vertical",
  outline: "none",
  selectors: {
    "&:focus-visible": {
      borderColor: t.ink.gold,
    },
  },
});

export const searchInput = style({
  width: "100%",
  height: "42px",
  padding: "0 12px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  outline: "none",
  selectors: {
    "&:focus-visible": {
      borderColor: t.ink.gold,
    },
  },
});

export const messageList = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  maxHeight: "180px",
  overflowY: "auto",
  padding: "8px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
});

export const messageRow = style({
  display: "flex",
  alignItems: "flex-start",
  gap: "8px",
  padding: "6px 8px",
  borderRadius: t.radius.sm,
  cursor: "pointer",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  color: t.ink.primary,
  selectors: {
    "&:hover": {
      backgroundColor: t.chrome.hover,
    },
  },
});

export const previewBox = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  padding: "10px 12px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  color: t.ink.muted,
});

export const receiptCode = style({
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  color: t.ink.gold,
  letterSpacing: "0.04em",
});

export const page = style({
  display: "flex",
  minHeight: 0,
  overflowY: "auto",
  flexDirection: "column",
  gap: "16px",
  maxWidth: "1280px",
  width: "100%",
  margin: "0 auto",
  padding: "24px",
  color: t.ink.primary,
});

export const header = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
});

export const title = style({
  margin: 0,
  fontFamily: t.font.display,
  fontSize: t.type.display,
  fontWeight: 500,
  color: t.ink.primary,
});

export const toolbar = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
});

export const tabList = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  padding: "4px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
});

export const tabButton = style({
  appearance: "none",
  border: "1px solid transparent",
  backgroundColor: "transparent",
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  padding: "6px 14px",
  borderRadius: t.radius.pill,
  cursor: "pointer",
  transition: "background-color 140ms ease, color 140ms ease, border-color 140ms ease",
  selectors: {
    "&:hover": {
      color: t.ink.primary,
      backgroundColor: t.chrome.hover,
    },
    '&[aria-selected="true"]': {
      color: t.ink.primary,
      backgroundColor: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.ink.gold}`,
      outlineOffset: "1px",
    },
  },
});

export const workspace = style({
  display: "grid",
  gridTemplateColumns: "minmax(280px, 380px) minmax(0, 1fr)",
  gap: "16px",
  "@media": {
    "(max-width: 900px)": {
      gridTemplateColumns: "1fr",
    },
  },
});

export const panel = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "16px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
});

export const caseRow = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  width: "100%",
  textAlign: "left",
  padding: "10px 12px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: "transparent",
  color: t.ink.primary,
  cursor: "pointer",
  fontFamily: t.font.face,
  selectors: {
    "&:hover": {
      backgroundColor: t.chrome.hover,
    },
    '&[data-selected="true"]': {
      backgroundColor: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.ink.gold}`,
      outlineOffset: "1px",
    },
  },
});

export const rowMeta = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  fontSize: t.type.xs,
  color: t.ink.muted,
});

export const pill = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "2px 8px",
  borderRadius: t.radius.pill,
  fontSize: t.type.xs,
  fontWeight: 500,
  border: `1px solid ${t.glass.border}`,
  color: t.ink.secondary,
});

export const sectionHeading = style({
  margin: 0,
  fontFamily: t.font.display,
  fontSize: t.type.lg,
  fontWeight: 500,
  color: t.ink.primary,
});

export const metricGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fit, minmax(120px, 1fr))",
  gap: "8px",
});

export const metricCard = style({
  padding: "8px 10px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  color: t.ink.muted,
});

export const metricValue = style({
  display: "block",
  marginTop: "2px",
  fontSize: t.type.md,
  fontWeight: 600,
  color: t.ink.primary,
});

export const actionRow = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "8px",
});

export const noticeBar = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  flexWrap: "wrap",
  gap: "12px",
  padding: "8px 18px",
  borderBottom: `1px solid ${t.status.warningBorder}`,
  backgroundColor: t.status.warningFill,
  color: t.status.warningInk,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
});

export const noticeText = style({
  fontWeight: 500,
});

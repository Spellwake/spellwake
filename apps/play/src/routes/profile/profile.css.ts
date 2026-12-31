import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerLeft,
  dividerTop,
} from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const shell = style({
  selectors: {
    "&&": {
      width: "min(860px, 92vw)",
    },
  },
});

export const unavailableShell = style({
  selectors: { "&&": { width: "min(460px, 90vw)" } },
});

globalStyle(`${unavailableShell} > [data-dialog-body]`, {
  display: "flex",
  flexDirection: "column",
  padding: 0,
});

export const heroStack = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "16px",
  width: "100%",
  textAlign: "center",
});

export const username = style({
  margin: "-8px 0 0",
  maxWidth: "100%",
  font: `500 ${t.type.display}/1.18 ${shellTokens.serif}`,
  letterSpacing: "-0.01em",
  color: shellTokens.ink,
  textShadow: "0 2px 18px rgba(0, 0, 0, 0.72)",
  overflowWrap: "anywhere",
});

export const heroSubtitle = style({
  margin: "-10px 0 2px",
  font: `500 ${t.type.xs}/1.3 ${t.font.face}`,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  color: "rgba(215, 183, 124, 0.86)",
});

export const heroSubtitleMuted = style([
  heroSubtitle,
  {
    color: t.color.muted,
  },
]);

export const heroActions = style({
  width: "min(272px, 100%)",
  display: "flex",
  flexDirection: "column",
  alignItems: "stretch",
  gap: "8px",
  marginTop: "4px",
});

export const heroActionBar = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  width: "100%",
});

export const heroActionRow = style({
  flex: 1,
  minWidth: 0,
  display: "grid",
  gridTemplateColumns: "1fr 1fr",
  gap: "8px",
});

export const heroOverflowBtn = style({
  appearance: "none",
  flexShrink: 0,
  width: t.size.compact,
  height: t.size.compact,
  padding: 0,
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  background: "rgba(255, 255, 255, 0.05)",
  color: shellTokens.ink,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition: "background-color 140ms ease, border-color 140ms ease, opacity 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(255, 255, 255, 0.1)",
      borderColor: "rgba(255, 255, 255, 0.24)",
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.55,
      cursor: "default",
    },
  },
});

/** Unified composite split button: primary action on the left, overflow menu on the right. */
export const heroSplit = style({
  display: "flex",
  alignItems: "stretch",
  width: "100%",
  height: t.size.compact,
  borderRadius: "10px",
  overflow: "hidden",
  selectors: {
    '&[data-tone="primary"]': {
      border: "1px solid #efe9d8",
      background: "#efe9d8",
    },
    '&[data-tone="ghost"]': {
      border: "1px solid rgba(255, 255, 255, 0.14)",
      background: "rgba(255, 255, 255, 0.05)",
    },
  },
});

export const heroSplitPrimaryMain = style({
  appearance: "none",
  flex: 1,
  minWidth: 0,
  height: "100%",
  padding: "0 14px",
  border: 0,
  background: "transparent",
  color: "#14151a",
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  cursor: "pointer",
  transition: "background-color 140ms ease, opacity 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(255, 255, 255, 0.35)",
    },
    "&:focus-visible": { ...focus, outlineOffset: "-2px" },
    "&:disabled": { opacity: 0.55, cursor: "default" },
  },
});

export const heroSplitMenuPrimary = style([
  dividerLeft,
  {
    appearance: "none",
    flexShrink: 0,
    width: "40px",
    height: "100%",
    padding: 0,
    border: 0,
    background: "rgba(20, 21, 26, 0.06)",
    color: "#14151a",
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    cursor: "pointer",
    transition: "background-color 140ms ease, opacity 140ms ease",
    selectors: {
      "&:hover:not(:disabled)": {
        background: "rgba(20, 21, 26, 0.14)",
      },
      "&:focus-visible": { ...focus, outlineOffset: "-2px" },
      "&:disabled": { opacity: 0.55, cursor: "default" },
    },
  },
]);

export const heroSplitGhostMain = style({
  appearance: "none",
  flex: 1,
  minWidth: 0,
  height: "100%",
  padding: "0 14px",
  border: 0,
  background: "transparent",
  color: shellTokens.ink,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  cursor: "pointer",
  transition: "background-color 140ms ease, opacity 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(255, 255, 255, 0.08)",
    },
    "&:focus-visible": { ...focus, outlineOffset: "-2px" },
    "&:disabled": { opacity: 0.55, cursor: "default" },
  },
});

export const heroSplitMenuGhost = style([
  dividerLeft,
  {
    appearance: "none",
    flexShrink: 0,
    width: "40px",
    height: "100%",
    padding: 0,
    border: 0,
    background: "rgba(255, 255, 255, 0.03)",
    color: shellTokens.ink,
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    cursor: "pointer",
    transition: "background-color 140ms ease, opacity 140ms ease",
    selectors: {
      "&:hover:not(:disabled)": {
        background: "rgba(255, 255, 255, 0.1)",
      },
      "&:focus-visible": { ...focus, outlineOffset: "-2px" },
      "&:disabled": { opacity: 0.55, cursor: "default" },
    },
  },
]);

export const heroPrimaryBtn = style({
  appearance: "none",
  width: "100%",
  height: t.size.compact,
  padding: "0 14px",
  borderRadius: "10px",
  border: "1px solid #efe9d8",
  background: "#efe9d8",
  color: "#14151a",
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  cursor: "pointer",
  transition: "background-color 140ms ease, border-color 140ms ease, opacity 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "#f8f3e6",
      borderColor: "#f8f3e6",
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.55,
      cursor: "default",
    },
  },
});

export const heroGhostBtn = style({
  appearance: "none",
  width: "100%",
  height: t.size.compact,
  padding: "0 14px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  background: "rgba(255, 255, 255, 0.05)",
  color: shellTokens.ink,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  cursor: "pointer",
  transition: "background-color 140ms ease, border-color 140ms ease, opacity 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(255, 255, 255, 0.1)",
      borderColor: "rgba(255, 255, 255, 0.24)",
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.55,
      cursor: "default",
    },
  },
});

export const heroQuietRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "16px",
  marginTop: "2px",
});

export const heroTextLink = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  padding: "5px 8px",
  borderRadius: "6px",
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.color.muted,
  cursor: "pointer",
  transition: "color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      color: shellTokens.ink,
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.5,
      cursor: "default",
    },
  },
});

export const heroDangerLink = style([
  heroTextLink,
  {
    color: "rgba(248, 134, 134, 0.84)",
    selectors: {
      "&:hover:not(:disabled)": {
        color: "#fca5a5",
      },
    },
  },
]);

export const rightPane = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  paddingTop: "4px",
});

export const rightHeader = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  paddingRight: "40px",
});

export const sectionTitle = style({
  margin: 0,
  font: `500 ${t.type.display}/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});

export const recordSummary = style({
  margin: 0,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.color.muted,
});

export const ranks = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  selectors: { "&:focus-visible": focus },
});

export const rankList = style([
  dividerTop,
  {
    listStyle: "none",
    margin: 0,
    padding: 0,
    display: "flex",
    flexDirection: "column",
  },
]);

export const rankRow = style([
  dividerBottom,
  {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "16px",
    padding: "13px 10px",
    borderRadius: "10px",
    transition: "background-color 140ms ease",
    selectors: {
      "&:hover": {
        background: "rgba(255, 255, 255, 0.035)",
      },
    },
  },
]);

export const rankFormat = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});

export const formatName = style({
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
  color: shellTokens.ink,
});

export const record = style({
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.color.muted,
  fontVariantNumeric: "tabular-nums",
});

export const rankMeta = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  flexShrink: 0,
});

export const tierPill = style({
  flexShrink: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "28px",
  padding: "0 11px",
  borderRadius: "999px",
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  border: "1px solid rgba(255, 255, 255, 0.12)",
  backgroundColor: "rgba(255, 255, 255, 0.05)",
  color: shellTokens.ink,
  selectors: {
    '&[data-tier="bronze"]': {
      borderColor: "rgba(227, 166, 115, 0.38)",
      backgroundColor: "rgba(205, 133, 74, 0.14)",
      color: "#ebb485",
    },
    '&[data-tier="silver"]': {
      borderColor: "rgba(206, 218, 232, 0.36)",
      backgroundColor: "rgba(186, 202, 224, 0.12)",
      color: "#dce6f2",
    },
    '&[data-tier="gold"]': {
      borderColor: "rgba(240, 204, 124, 0.44)",
      backgroundColor: "rgba(232, 188, 98, 0.15)",
      color: "#f5d78c",
    },
    '&[data-tier="platinum"]': {
      borderColor: "rgba(142, 224, 207, 0.42)",
      backgroundColor: "rgba(114, 204, 186, 0.14)",
      color: "#9ef2df",
    },
    '&[data-tier="diamond"]': {
      borderColor: "rgba(144, 200, 255, 0.44)",
      backgroundColor: "rgba(110, 178, 245, 0.15)",
      color: "#a8d8ff",
    },
    '&[data-tier="mythic"]': {
      borderColor: "rgba(228, 166, 255, 0.46)",
      backgroundColor: "rgba(214, 134, 242, 0.16)",
      color: "#f0beff",
    },
    '&[data-tier="unranked"]': {
      borderColor: "rgba(255, 255, 255, 0.10)",
      backgroundColor: "rgba(255, 255, 255, 0.04)",
      color: t.color.muted,
      fontWeight: 500,
    },
  },
});

export const rating = style({
  minWidth: "56px",
  textAlign: "right",
  font: `600 ${t.type.md}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: shellTokens.ink,
});

export const emptyState = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "10px",
  padding: "20px 16px",
  textAlign: "center",
  selectors: {
    "&::before": {
      content: '""',
      flex: "2 1 0",
    },
    "&::after": {
      content: '""',
      flex: "3 1 0",
    },
  },
});

export const emptyMedallion = style({
  width: "48px",
  height: "48px",
  borderRadius: "50%",
  display: "grid",
  placeItems: "center",
  border: "1px solid rgba(215, 183, 124, 0.28)",
  background: "rgba(65, 48, 29, 0.28)",
  color: "rgba(215, 183, 124, 0.85)",
  marginBottom: "2px",
});

export const emptyTitle = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.25 ${t.font.face}`,
  color: shellTokens.ink,
});

export const emptySub = style({
  margin: 0,
  maxWidth: "320px",
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  color: t.color.muted,
});

export const note = style({
  margin: "24px 0",
  textAlign: "center",
  font: `400 ${t.type.md}/1.4 ${t.font.face}`,
  color: t.color.muted,
});

export const skeleton = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  marginTop: "12px",
});

export const unavailable = style({
  margin: 0,
  padding: "40px 28px",
  textAlign: "center",
  font: `500 ${t.type.xl}/1.3 ${t.font.face}`,
  color: shellTokens.ink,
});

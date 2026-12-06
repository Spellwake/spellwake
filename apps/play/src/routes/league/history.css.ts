import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const phone = ':root[data-device="phone"] &';

const glassSurface = t.glass.panel;
const glassEdge = t.glass.border;
const rowDivider = t.glass.divider;
const champagne = t.ink.gold;
const muted = t.ink.muted;
const brightInk = t.ink.primary;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const page = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 28px`,
  containerName: "history",
  containerType: "inline-size",
  selectors: {
    [compactPortrait]: { paddingBottom: "110px" },
    [phone]: { padding: "16px 16px 120px", gap: "14px" },
  },
});

/* -------------------------------------------------------------------------- */
/* Right Column: Toolbar + 3-Metric Ledger Strip + Match Table                */
/* -------------------------------------------------------------------------- */

export const mainColumn = style({
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "16px",
});

export const topBar = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  gap: "12px",
  flexWrap: "wrap",
});

export const searchField = style({
  flex: "1 1 240px",
  maxWidth: "380px",
  minWidth: "200px",
  selectors: {
    [phone]: { flex: "1 1 100%", maxWidth: "none", minWidth: 0 },
  },
});

globalStyle(`${searchField} > div > div`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: t.radius.lg,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  borderColor: t.glass.border,
  boxShadow: "none",
});

globalStyle(`${searchField} input`, {
  height: "100%",
  border: 0,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  boxShadow: "none",
});

export const topBarActions = style({
  marginLeft: "auto",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexWrap: "wrap",
  selectors: {
    [phone]: { marginLeft: 0 },
  },
});

/* -------------------------------------------------------------------------- */
/* 3-Metric Ledger Strip                                                      */
/* -------------------------------------------------------------------------- */

export const ledgerStrip = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  borderRadius: t.radius.xl,
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassSurface,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
  selectors: {
    [phone]: {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const ledgerCell = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "16px 24px",
  borderRight: `1px solid ${rowDivider}`,
  selectors: {
    "&:last-child": { borderRight: "none" },
    [phone]: {
      borderRight: "none",
      borderBottom: `1px solid ${rowDivider}`,
      padding: "12px 16px",
    },
  },
});

export const ledgerLabel = style({
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  letterSpacing: "0.09em",
  textTransform: "uppercase",
  color: muted,
});

export const ledgerValue = style({
  font: `500 ${t.type.display}/1.15 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: brightInk,
  letterSpacing: "-0.015em",
  display: "flex",
  alignItems: "baseline",
  gap: "8px",
});

export const ledgerLossAccent = style({
  color: t.status.dangerInk,
});

export const ledgerWinAccent = style({
  color: t.status.successInk,
});

export const ledgerSub = style({
  font: `400 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: muted,
});

export const winRateTrack = style({
  width: "100%",
  maxWidth: "180px",
  height: "3px",
  borderRadius: t.radius.pill,
  backgroundColor: "rgba(255, 255, 255, 0.1)",
  overflow: "hidden",
  marginTop: "2px",
});

export const winRateFill = style({
  height: "100%",
  borderRadius: t.radius.pill,
  backgroundColor: champagne,
  transition: "width 240ms ease",
});

/* -------------------------------------------------------------------------- */
/* Match Log Columns & Rows (inside standingsCss.boardCard)                   */
/* -------------------------------------------------------------------------- */

const matchColumns =
  "116px minmax(160px, 1.1fr) minmax(180px, 1.3fr) 68px 108px 92px 84px";
const compactMatchColumns =
  "102px minmax(130px, 1fr) minmax(120px, 1fr) 74px 72px";

export const tableHead = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: matchColumns,
  alignItems: "center",
  gap: "12px",
  padding: "12px 28px",
  borderBottom: `1px solid ${rowDivider}`,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.09em",
  textTransform: "uppercase",
  color: muted,
  selectors: {
    [compact]: {
      gridTemplateColumns: compactMatchColumns,
      padding: "10px 18px",
      gap: "8px",
    },
  },
});

export const tableBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
  selectors: {
    "&:focus-visible": focus,
  },
});

export const row = style({
  display: "grid",
  gridTemplateColumns: matchColumns,
  alignItems: "center",
  gap: "12px",
  minHeight: "62px",
  padding: "10px 28px",
  borderBottom: `1px solid ${rowDivider}`,
  transition: "background-color 150ms ease",
  selectors: {
    "&:hover": {
      backgroundColor: "rgba(255, 255, 255, 0.035)",
    },
    "&:last-child": {
      borderBottom: "none",
    },
    [compact]: {
      gridTemplateColumns: compactMatchColumns,
      padding: "10px 18px",
      gap: "8px",
    },
  },
});

export const resultCell = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
});

export const outcomePill = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "46px",
  padding: "3px 8px",
  borderRadius: t.radius.sm,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.01em",
  selectors: {
    '&[data-outcome="won"]': {
      color: t.status.successInk,
      backgroundColor: t.status.successFill,
      border: `1px solid ${t.status.successBorder}`,
    },
    '&[data-outcome="lost"]': {
      color: t.status.dangerInk,
      backgroundColor: t.status.dangerFill,
      border: `1px solid ${t.status.dangerBorder}`,
    },
    '&[data-outcome="draw"]': {
      color: t.ink.secondary,
      backgroundColor: "rgba(180, 188, 200, 0.14)",
      border: "1px solid rgba(180, 188, 200, 0.24)",
    },
    '&[data-outcome="no-result"]': {
      color: muted,
      backgroundColor: "rgba(255, 255, 255, 0.06)",
      border: `1px solid ${rowDivider}`,
    },
  },
});

export const gamesScore = style({
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: brightInk,
});

export const opponentCell = style({
  minWidth: 0,
  display: "flex",
  alignItems: "center",
});

export const opponentButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  maxWidth: "100%",
  padding: "2px 6px 2px 2px",
  border: 0,
  borderRadius: t.radius.pill,
  backgroundColor: "transparent",
  color: brightInk,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  textAlign: "left",
  cursor: "pointer",
  transition: "color 150ms ease",
  selectors: {
    "&:hover:not(:disabled)": { color: champagne },
    "&:disabled": { cursor: "default" },
    "&:focus-visible": focus,
  },
});

export const opponentName = style({
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const formatDeckCell = style({
  minWidth: 0,
  display: "flex",
  alignItems: "center",
  gap: "8px",
  color: brightInk,
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
});

export const formatDeckText = style({
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const deckSub = style({
  color: muted,
});

export const rankedTag = style({
  flexShrink: 0,
  padding: "2px 7px",
  borderRadius: t.radius.pill,
  border: "1px solid rgba(231, 207, 159, 0.25)",
  backgroundColor: "rgba(231, 207, 159, 0.08)",
  color: champagne,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
});

export const hideCompact = style({
  selectors: {
    [compact]: { display: "none" },
  },
});

export const durationCell = style({
  font: `400 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: muted,
  selectors: {
    [compact]: { display: "none" },
  },
});

export const ratingCell = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "7px",
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: brightInk,
  selectors: {
    [compact]: { display: "none" },
  },
});

export const ratingDelta = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    '&[data-sign="pos"]': { color: champagne },
    '&[data-sign="neg"]': { color: t.status.dangerInk },
    '&[data-sign="zero"]': { color: muted },
  },
});

export const playedCell = style({
  font: `400 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: muted,
  whiteSpace: "nowrap",
});

export const replayCell = style({
  display: "flex",
  justifyContent: "flex-end",
});

export const quietState = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  color: muted,
  textAlign: "center",
});

const pulse = keyframes({
  "0%, 100%": { opacity: 0.25 },
  "50%": { opacity: 0.55 },
});

export const skeletonBar = style({
  display: "block",
  height: "14px",
  borderRadius: t.radius.sm,
  backgroundColor: "rgba(255, 255, 255, 0.12)",
  "@media": {
    [standardMotion]: {
      animation: `${pulse} 1.4s ease-in-out infinite`,
    },
  },
});

/** Smoked-glass 48px pill SelectMenu wrapper matching Cards / Decks / Cubes / Custom Cards. */
export const selectWrap = style({
  minWidth: "152px",
  flexShrink: 0,
});

globalStyle(`${selectWrap} button`, {
  width: "100%",
  height: "48px",
  minHeight: "48px",
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  borderColor: t.glass.border,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  boxShadow: "none",
});

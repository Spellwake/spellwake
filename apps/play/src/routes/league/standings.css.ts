import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const phone = ':root[data-device="phone"] &';

const glassSurface = "rgba(12, 13, 18, 0.78)";
const glassEdge = "rgba(255, 255, 255, 0.11)";
const rowDivider = "rgba(255, 255, 255, 0.07)";
const champagne = "#e7cf9f";
const muted = "#a8a296";
const brightInk = "#f6f2e9";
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
  containerName: "standings",
  containerType: "inline-size",
  selectors: {
    [compactPortrait]: { paddingBottom: "110px" },
    [phone]: { padding: "16px 16px 120px", gap: "14px" },
  },
});

/**
 * Exact mirror of `InspectorStage`'s split grid (`416px` rail + `minmax(0, 1fr)`
 * main stage, `24px` gap), collapsing to single-column on compact/mobile shells.
 */
export const splitLayout = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "416px minmax(0, 1fr)",
  gap: "24px",
  alignItems: "stretch",
  selectors: {
    [compact]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "14px",
    },
  },
});

/** Shared 78px header band so both panels align along the exact same hairline. */
const panelHeaderBase = {
  height: "78px",
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  borderBottom: `1px solid ${rowDivider}`,
} as const;

/* -------------------------------------------------------------------------- */
/* Left Format Rail (416px desktop, matches InspectorStage frosted glass)     */
/* -------------------------------------------------------------------------- */

export const formatRail = style({
  display: "flex",
  flexDirection: "column",
  minHeight: 0,
  borderRadius: "18px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassSurface,
  backdropFilter: "blur(22px)",
  WebkitBackdropFilter: "blur(22px)",
  boxShadow: "0 20px 48px rgba(0, 0, 0, 0.42)",
  overflow: "hidden",
  selectors: {
    [compact]: { display: "none" },
  },
});

export const railHeader = style({
  ...panelHeaderBase,
  padding: "0 24px",
});

export const railTitle = style({
  margin: 0,
  font: `500 26px/1.15 ${shellTokens.serif}`,
  color: brightInk,
  letterSpacing: "-0.01em",
});

export const railScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  padding: "12px 14px 16px",
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
});

export const railGroupLabel = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  padding: "14px 4px 6px",
  font: `600 11px/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.color.muted,
  opacity: 0.78,
  whiteSpace: "nowrap",
  selectors: {
    "&:first-child": { paddingTop: "6px" },
    "&::before": {
      content: '""',
      height: "1px",
      width: "18px",
      background: dividerTokens.cutX,
      flexShrink: 0,
    },
    "&::after": {
      content: '""',
      height: "1px",
      flex: 1,
      background: dividerTokens.cutX,
    },
  },
});

export const formatButton = style({
  appearance: "none",
  position: "relative",
  width: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "13px 16px",
  border: "1px solid transparent",
  borderRadius: "10px",
  backgroundColor: "transparent",
  color: "#c8c2b6",
  font: `500 16px/1.25 ${t.font.face}`,
  textAlign: "left",
  cursor: "pointer",
  transition:
    "color 180ms ease, background-color 180ms ease, border-color 180ms ease, box-shadow 180ms ease",
  selectors: {
    "&:hover": {
      backgroundColor: "rgba(255, 255, 255, 0.045)",
      color: brightInk,
    },
    "&:focus-visible": focus,
    '&[aria-selected="true"]': {
      backgroundColor: "rgba(255, 255, 255, 0.09)",
      borderColor: "rgba(255, 255, 255, 0.12)",
      boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.07)",
      color: brightInk,
      fontWeight: 600,
    },
  },
});

export const formatName = style({
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const formatMeta = style({
  flexShrink: 0,
  font: `500 15px/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: muted,
  transition: "color 180ms ease",
  selectors: {
    [`${formatButton}[aria-selected="true"] &`]: {
      color: champagne,
    },
  },
});

/* Compact / mobile format picker (replaces left rail below desktop) */
export const compactBar = style({
  display: "none",
  selectors: {
    [compact]: {
      display: "flex",
      alignItems: "center",
      justifyContent: "space-between",
      gap: "12px",
      flexWrap: "wrap",
    },
  },
});

/* -------------------------------------------------------------------------- */
/* Right Standings Leaderboard Card                                           */
/* -------------------------------------------------------------------------- */

export const boardCard = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  borderRadius: "18px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassSurface,
  backdropFilter: "blur(22px)",
  WebkitBackdropFilter: "blur(22px)",
  boxShadow: "0 20px 48px rgba(0, 0, 0, 0.42)",
  overflow: "hidden",
});

export const boardHeader = style({
  ...panelHeaderBase,
  padding: "0 28px",
  selectors: {
    [phone]: { height: "64px", padding: "0 18px" },
  },
});

export const boardTitle = style({
  margin: 0,
  font: `500 26px/1.15 ${shellTokens.serif}`,
  color: brightInk,
  letterSpacing: "-0.01em",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  selectors: {
    [phone]: { fontSize: "22px" },
  },
});

export const boardScope = style({
  flexShrink: 0,
  font: `500 16px/1.2 ${t.font.face}`,
  color: muted,
});

const tableCols =
  "56px minmax(0, 1.8fr) minmax(156px, 1.15fr) 104px 96px";
const compactCols =
  "38px minmax(0, 1fr) 44px 74px 72px";

export const tableHead = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: tableCols,
  alignItems: "center",
  gap: "14px",
  padding: "13px 28px",
  borderBottom: `1px solid ${rowDivider}`,
  font: `600 12.5px/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: muted,
  "@container": {
    "standings (inline-size < 46rem)": {
      gridTemplateColumns: compactCols,
      gap: "8px",
      padding: "12px 16px",
      fontSize: "11.5px",
    },
  },
});

export const tableBody = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
});
globalStyle(`${tableBody}:focus-visible`, focus);

export const row = style({
  display: "grid",
  gridTemplateColumns: tableCols,
  alignItems: "center",
  gap: "14px",
  minHeight: "72px",
  padding: "10px 28px",
  borderBottom: `1px solid ${rowDivider}`,
  font: `500 16px/1.3 ${t.font.face}`,
  color: brightInk,
  transition: "background-color 120ms ease",
  selectors: {
    "&:last-child": { borderBottom: 0 },
    "&:hover": { backgroundColor: "rgba(255, 255, 255, 0.035)" },
    '&[data-you="true"]': {
      backgroundColor: "rgba(231, 207, 159, 0.10)",
    },
  },
  "@container": {
    "standings (inline-size < 46rem)": {
      gridTemplateColumns: compactCols,
      gap: "8px",
      minHeight: "62px",
      padding: "10px 16px",
      fontSize: "14.5px",
    },
  },
});

export const pinnedRow = style([
  row,
  {
    flexShrink: 0,
    borderBottom: 0,
    borderTop: "1px solid rgba(231, 207, 159, 0.28)",
    backgroundColor: "rgba(231, 207, 159, 0.10)",
    selectors: {
      '&[data-hidden="true"]': { display: "none" },
    },
  },
]);

export const place = style({
  fontVariantNumeric: "tabular-nums",
  fontSize: "17px",
  fontWeight: 600,
  color: muted,
  selectors: {
    '&[data-medal="1"]': { color: "#f3c86a", fontWeight: 700 },
    '&[data-medal="2"]': { color: "#d5dce6", fontWeight: 700 },
    '&[data-medal="3"]': { color: "#d79c6d", fontWeight: 700 },
    '&[data-you="true"]': { color: champagne, fontWeight: 700 },
  },
});

export const playerButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
  maxWidth: "100%",
  padding: "2px 6px 2px 0",
  border: 0,
  borderRadius: "10px",
  background: "none",
  color: "inherit",
  font: "inherit",
  cursor: "pointer",
  textAlign: "left",
  selectors: {
    "&:hover": { color: champagne },
    "&:focus-visible": focus,
  },
});

export const playerName = style({
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const rankCell = style({
  display: "flex",
  alignItems: "center",
  minWidth: 0,
});

export const rankLabel = style({
  fontSize: "15px",
  fontWeight: 500,
  color: "#ded8cb",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const numCol = style({
  textAlign: "right",
  fontVariantNumeric: "tabular-nums",
});

export const ratingCol = style([
  numCol,
  {
    fontSize: "17px",
    fontWeight: 600,
    color: brightInk,
  },
]);

export const recordCol = style([
  numCol,
  {
    color: muted,
    fontSize: "15px",
  },
]);

export const quietState = style({
  flex: 1,
  minHeight: "260px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "24px",
  textAlign: "center",
  font: `400 16px/1.5 ${t.font.face}`,
  color: muted,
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

const pulse = keyframes({
  "0%, 100%": { opacity: 0.35 },
  "50%": { opacity: 0.7 },
});

export const skeletonBar = style({
  display: "inline-block",
  height: "14px",
  borderRadius: "7px",
  backgroundColor: "rgba(255, 255, 255, 0.12)",
  "@media": {
    [standardMotion]: { animation: `${pulse} 1.4s ease-in-out infinite` },
  },
});

export const skeletonAvatar = style([
  skeletonBar,
  { width: "44px", height: "44px", borderRadius: "999px", flexShrink: 0 },
]);

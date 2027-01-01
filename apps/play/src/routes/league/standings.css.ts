import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerBottomUnlessLast,
  dividerTokens,
  dividerTop,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const phone = ':root[data-device="phone"] &';

const glassSurface = t.glass.panel;
const glassEdge = t.glass.border;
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
} as const;

/* -------------------------------------------------------------------------- */
/* Left Format Rail (416px desktop, matches InspectorStage frosted glass)     */
/* -------------------------------------------------------------------------- */

export const formatRail = style({
  display: "flex",
  flexDirection: "column",
  minHeight: 0,
  borderRadius: t.radius.xl,
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassSurface,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
  selectors: {
    [compact]: { display: "none" },
  },
});

export const railHeader = style([
  dividerBottom,
  {
    ...panelHeaderBase,
    padding: "0 24px",
  },
]);

export const railTitle = style({
  margin: 0,
  font: `500 ${t.type.display}/1.15 ${shellTokens.serif}`,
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
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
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
  borderRadius: t.radius.md,
  backgroundColor: "transparent",
  color: t.ink.secondary,
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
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
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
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
  borderRadius: t.radius.xl,
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassSurface,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
});

export const boardHeader = style([
  dividerBottom,
  {
    ...panelHeaderBase,
    padding: "0 28px",
    selectors: {
      [phone]: { height: "64px", padding: "0 18px" },
    },
  },
]);

export const boardTitle = style({
  margin: 0,
  font: `500 ${t.type.display}/1.15 ${shellTokens.serif}`,
  color: brightInk,
  letterSpacing: "-0.01em",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  selectors: {
    [phone]: { fontSize: t.type.xl },
  },
});

export const boardScope = style({
  flexShrink: 0,
  font: `500 ${t.type.md}/1.2 ${t.font.face}`,
  color: muted,
});

const tableCols =
  "56px minmax(0, 1.8fr) minmax(156px, 1.15fr) 104px 96px";
const compactCols =
  "38px minmax(0, 1fr) 44px 74px 72px";

export const tableHead = style([
  dividerBottom,
  {
    flexShrink: 0,
    display: "grid",
    gridTemplateColumns: tableCols,
    alignItems: "center",
    gap: "14px",
    padding: "13px 28px",
    font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
    letterSpacing: "0.08em",
    textTransform: "uppercase",
    color: muted,
    "@container": {
      "standings (inline-size < 46rem)": {
        gridTemplateColumns: compactCols,
        gap: "8px",
        padding: "12px 16px",
        fontSize: t.type.xs,
      },
    },
  },
]);

export const tableBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
});
globalStyle(`${tableBody}:focus-visible`, focus);

export const row = style([
  dividerBottomUnlessLast,
  {
    display: "grid",
    gridTemplateColumns: tableCols,
    alignItems: "center",
    gap: "14px",
    minHeight: "72px",
    padding: "10px 28px",
    font: `500 ${t.type.md}/1.3 ${t.font.face}`,
    color: brightInk,
    transition: "background-color 120ms ease",
    selectors: {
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
        fontSize: t.type.sm,
      },
    },
  },
]);

export const pinnedRow = style([
  row,
  dividerTop,
  {
    flexShrink: 0,
    backgroundColor: "rgba(231, 207, 159, 0.10)",
    selectors: {
      "&::after": { display: "none" },
      '&[data-hidden="true"]': { display: "none" },
    },
  },
]);

export const place = style({
  fontVariantNumeric: "tabular-nums",
  fontSize: t.type.md,
  fontWeight: 600,
  color: muted,
  selectors: {
    '&[data-medal="1"]': { color: "#f3c86a", fontWeight: 700 }, /* token-allow: podium gold medal */
    '&[data-medal="2"]': { color: "#d5dce6", fontWeight: 700 }, /* token-allow: podium silver medal */
    '&[data-medal="3"]': { color: "#d79c6d", fontWeight: 700 }, /* token-allow: podium bronze medal */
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
  borderRadius: t.radius.md,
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
  fontSize: t.type.sm,
  fontWeight: 500,
  color: t.ink.secondary,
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
    fontSize: t.type.md,
    fontWeight: 600,
    color: brightInk,
  },
]);

export const recordCol = style([
  numCol,
  {
    color: muted,
    fontSize: t.type.sm,
  },
]);

export const quietState = style({
  flex: 1,
  minHeight: "100%",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "24px",
  textAlign: "center",
  font: `400 ${t.type.md}/1.5 ${t.font.face}`,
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
  borderRadius: t.radius.sm,
  backgroundColor: "rgba(255, 255, 255, 0.12)",
  "@media": {
    [standardMotion]: { animation: `${pulse} 1.4s ease-in-out infinite` },
  },
});

export const skeletonAvatar = style([
  skeletonBar,
  { width: "44px", height: "44px", borderRadius: t.radius.pill, flexShrink: 0 },
]);

import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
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
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 28px`,
  containerName: "my-listings",
  containerType: "inline-size",
  selectors: {
    [compactPortrait]: { paddingBottom: "110px" },
    [phone]: { padding: "16px 16px 120px" },
  },
});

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
  height: "78px",
  flexShrink: 0,
  display: "flex",
  alignItems: "stretch",
  justifyContent: "space-between",
  gap: "14px",
  padding: "0 20px",
  borderBottom: `1px solid ${rowDivider}`,
  selectors: {
    [phone]: { height: "64px", padding: "0 12px" },
  },
});

export const tabList = style({
  display: "inline-flex",
  alignItems: "stretch",
  gap: "8px",
  minWidth: 0,
  overflowX: "auto",
  overflowY: "visible",
  scrollbarWidth: "none",
  selectors: {
    "&::-webkit-scrollbar": { display: "none" },
  },
});

export const tabButton = style({
  appearance: "none",
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  padding: "0 16px",
  border: 0,
  backgroundColor: "transparent",
  color: muted,
  font: `500 22px/1.15 ${shellTokens.serif}`,
  letterSpacing: "-0.01em",
  whiteSpace: "nowrap",
  cursor: "pointer",
  transition: "color 160ms ease",
  selectors: {
    "&:hover": {
      color: "#dfd9cd",
    },
    "&:focus-visible": focus,
    '&[aria-selected="true"]': {
      color: brightInk,
    },
    [phone]: {
      padding: "0 12px",
      fontSize: "18px",
      gap: "7px",
    },
  },
});

export const tabCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "24px",
  height: "24px",
  padding: "0 7px",
  borderRadius: "999px",
  backgroundColor: "rgba(255, 255, 255, 0.06)",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  font: `600 13px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: muted,
  transition: "color 160ms ease, background-color 160ms ease, border-color 160ms ease",
  selectors: {
    [`${tabButton}[aria-selected="true"] &`]: {
      color: champagne,
      backgroundColor: "rgba(231, 207, 159, 0.14)",
      borderColor: "rgba(231, 207, 159, 0.28)",
    },
  },
});

export const tabIndicator = style({
  position: "absolute",
  insetInline: "10px",
  bottom: "0px",
  height: "2px",
  borderRadius: "999px",
  background:
    "linear-gradient(90deg, rgba(242, 200, 117, 0.35), #f2deb0 50%, rgba(242, 200, 117, 0.35))",
  boxShadow: "0 0 12px rgba(242, 200, 117, 0.55)",
  pointerEvents: "none",
});

export const tabPanel = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});

export const headerFilter = style({
  display: "flex",
  alignItems: "center",
  flexShrink: 0,
  minWidth: "168px",
  selectors: {
    [phone]: { minWidth: "136px" },
  },
});

const sellCols = "minmax(0, 2fr) 88px 140px 140px 104px";
const buyCols = "minmax(0, 2fr) 88px 140px 148px 104px";
const predCols = "minmax(0, 2.2fr) 104px 148px 104px";

const compactSellCols = "minmax(0, 1fr) 56px 96px 88px";
const compactPredCols = "minmax(0, 1fr) 64px 96px 84px";

const tableHeadBase = {
  flexShrink: 0,
  display: "grid",
  alignItems: "center",
  gap: "14px",
  padding: "13px 28px",
  borderBottom: `1px solid ${rowDivider}`,
  font: `600 12.5px/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: muted,
} as const;

export const tableHeadSell = style({
  ...tableHeadBase,
  gridTemplateColumns: sellCols,
  "@container": {
    "my-listings (inline-size < 46rem)": {
      gridTemplateColumns: compactSellCols,
      gap: "10px",
      padding: "12px 16px",
      fontSize: "11.5px",
    },
  },
});

export const tableHeadBuy = style({
  ...tableHeadBase,
  gridTemplateColumns: buyCols,
  "@container": {
    "my-listings (inline-size < 46rem)": {
      gridTemplateColumns: compactSellCols,
      gap: "10px",
      padding: "12px 16px",
      fontSize: "11.5px",
    },
  },
});

export const tableHeadPred = style({
  ...tableHeadBase,
  gridTemplateColumns: predCols,
  "@container": {
    "my-listings (inline-size < 46rem)": {
      gridTemplateColumns: compactPredCols,
      gap: "10px",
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

const rowBase = {
  display: "grid",
  alignItems: "center",
  gap: "14px",
  minHeight: "74px",
  padding: "10px 28px",
  borderBottom: `1px solid ${rowDivider}`,
  font: `500 15.5px/1.3 ${t.font.face}`,
  color: brightInk,
  transition: "background-color 120ms ease",
  selectors: {
    "&:last-child": { borderBottom: 0 },
    "&:hover": { backgroundColor: "rgba(255, 255, 255, 0.035)" },
  },
} as const;

export const rowSell = style({
  ...rowBase,
  gridTemplateColumns: sellCols,
  "@container": {
    "my-listings (inline-size < 46rem)": {
      gridTemplateColumns: compactSellCols,
      gap: "10px",
      minHeight: "64px",
      padding: "10px 16px",
      fontSize: "14px",
    },
  },
});

export const rowBuy = style({
  ...rowBase,
  gridTemplateColumns: buyCols,
  "@container": {
    "my-listings (inline-size < 46rem)": {
      gridTemplateColumns: compactSellCols,
      gap: "10px",
      minHeight: "64px",
      padding: "10px 16px",
      fontSize: "14px",
    },
  },
});

export const rowPred = style({
  ...rowBase,
  gridTemplateColumns: predCols,
  "@container": {
    "my-listings (inline-size < 46rem)": {
      gridTemplateColumns: compactPredCols,
      gap: "10px",
      minHeight: "64px",
      padding: "10px 16px",
      fontSize: "14px",
    },
  },
});

export const hideCompact = style({
  "@container": {
    "my-listings (inline-size < 46rem)": {
      display: "none",
    },
  },
});

export const itemCell = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
});

export const thumb = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "40px",
  height: "54px",
  padding: "2px",
  borderRadius: "6px",
  backgroundColor: "rgba(7, 8, 12, 0.65)",
  border: "1px solid rgba(255, 255, 255, 0.07)",
  overflow: "hidden",
  flexShrink: 0,
});
globalStyle(`${thumb} > *`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  marginInline: "auto",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});
globalStyle(`${thumb} img`, {
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "contain",
});
globalStyle(`${thumb} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
  marginInline: "auto",
});

export const itemMeta = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});

export const itemTitleRow = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
});

export const itemName = style({
  fontWeight: 500,
  color: brightInk,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const itemSub = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontSize: "13px",
  fontWeight: 400,
  color: muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const numCol = style({
  textAlign: "right",
  fontVariantNumeric: "tabular-nums",
  color: "#ded8cb",
});

export const coinCol = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  fontSize: "15px",
  fontWeight: 600,
  color: brightInk,
  fontVariantNumeric: "lining-nums tabular-nums",
});

globalStyle(`${coinCol} > span`, {
  fontSize: "15px",
  gap: "0.34em",
  lineHeight: 1,
});

globalStyle(`${coinCol} img`, {
  width: "1.24em",
  height: "1.24em",
});

export const sideCol = style({
  fontSize: "14.5px",
  fontWeight: 500,
  color: "#ded8cb",
});

export const actionCol = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
});

export const quietState = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  height: "100%",
  minHeight: "220px",
  padding: "24px",
  font: `500 16px/1.4 ${t.font.face}`,
  color: muted,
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
    [compact]: { minHeight: "180px" },
  },
});

export const statusWon = style({
  fontSize: "13px",
  fontWeight: 600,
  color: "#7dd89b",
  whiteSpace: "nowrap",
});

export const statusLost = style({
  fontSize: "13px",
  fontWeight: 500,
  color: "#e28d8d",
  whiteSpace: "nowrap",
});

export const statusMuted = style({
  fontSize: "13px",
  fontWeight: 500,
  color: muted,
  whiteSpace: "nowrap",
});

export const inlineCoin = style({
  display: "inline-flex",
  alignItems: "center",
  verticalAlign: "-0.22em",
  lineHeight: 1,
});

globalStyle(`${inlineCoin} > span`, {
  fontSize: "1em",
  gap: "0.24em",
  lineHeight: 1,
});

globalStyle(`${inlineCoin} img`, {
  width: "1.12em",
  height: "1.12em",
  display: "block",
});

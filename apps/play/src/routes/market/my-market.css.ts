import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerBottomUnlessLast,
} from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const phone = ':root[data-device="phone"] &';

const glassSurface = "rgba(12, 13, 18, 0.78)";
const glassEdge = "rgba(255, 255, 255, 0.11)";
const muted = "#a8a296";
const brightInk = "#f6f2e9";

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

export const boardHeader = style([
  dividerBottom,
  {
    height: "78px",
    flexShrink: 0,
    display: "flex",
    alignItems: "stretch",
    justifyContent: "space-between",
    gap: "14px",
    padding: "0 20px",
    selectors: {
      [phone]: { height: "64px", padding: "0 12px" },
    },
  },
]);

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
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: muted,
} as const;

export const tableHeadSell = style([
  dividerBottom,
  {
    ...tableHeadBase,
    gridTemplateColumns: sellCols,
    "@container": {
      "my-listings (inline-size < 46rem)": {
        gridTemplateColumns: compactSellCols,
        gap: "10px",
        padding: "12px 16px",
        fontSize: t.type.xs,
      },
    },
  },
]);

export const tableHeadBuy = style([
  dividerBottom,
  {
    ...tableHeadBase,
    gridTemplateColumns: buyCols,
    "@container": {
      "my-listings (inline-size < 46rem)": {
        gridTemplateColumns: compactSellCols,
        gap: "10px",
        padding: "12px 16px",
        fontSize: t.type.xs,
      },
    },
  },
]);

export const tableHeadPred = style([
  dividerBottom,
  {
    ...tableHeadBase,
    gridTemplateColumns: predCols,
    "@container": {
      "my-listings (inline-size < 46rem)": {
        gridTemplateColumns: compactPredCols,
        gap: "10px",
        padding: "12px 16px",
        fontSize: t.type.xs,
      },
    },
  },
]);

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
  font: `500 ${t.type.md}/1.3 ${t.font.face}`,
  color: brightInk,
  transition: "background-color 120ms ease",
  selectors: {
    "&:hover": { backgroundColor: "rgba(255, 255, 255, 0.035)" },
  },
} as const;

export const rowSell = style([
  dividerBottomUnlessLast,
  {
    ...rowBase,
    gridTemplateColumns: sellCols,
    "@container": {
      "my-listings (inline-size < 46rem)": {
        gridTemplateColumns: compactSellCols,
        gap: "10px",
        minHeight: "64px",
        padding: "10px 16px",
        fontSize: t.type.sm,
      },
    },
  },
]);

export const rowBuy = style([
  dividerBottomUnlessLast,
  {
    ...rowBase,
    gridTemplateColumns: buyCols,
    "@container": {
      "my-listings (inline-size < 46rem)": {
        gridTemplateColumns: compactSellCols,
        gap: "10px",
        minHeight: "64px",
        padding: "10px 16px",
        fontSize: t.type.sm,
      },
    },
  },
]);

export const rowPred = style([
  dividerBottomUnlessLast,
  {
    ...rowBase,
    gridTemplateColumns: predCols,
    "@container": {
      "my-listings (inline-size < 46rem)": {
        gridTemplateColumns: compactPredCols,
        gap: "10px",
        minHeight: "64px",
        padding: "10px 16px",
        fontSize: t.type.sm,
      },
    },
  },
]);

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
  fontSize: t.type.xs,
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
  fontSize: t.type.sm,
  fontWeight: 600,
  color: brightInk,
  fontVariantNumeric: "lining-nums tabular-nums",
});

globalStyle(`${coinCol} > span`, {
  fontSize: t.type.sm,
  gap: "0.34em",
  lineHeight: 1,
});

globalStyle(`${coinCol} img`, {
  width: "1.24em",
  height: "1.24em",
});

export const sideCol = style({
  fontSize: t.type.sm,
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
  font: `500 ${t.type.md}/1.4 ${t.font.face}`,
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
  fontSize: t.type.sm,
  fontWeight: 600,
  color: "#7dd89b",
  whiteSpace: "nowrap",
  "@container": {
    "my-listings (inline-size < 46rem)": {
      fontSize: t.type.xs,
    },
  },
});

export const statusLost = style({
  fontSize: t.type.sm,
  fontWeight: 500,
  color: "#e28d8d",
  whiteSpace: "nowrap",
  "@container": {
    "my-listings (inline-size < 46rem)": {
      fontSize: t.type.xs,
    },
  },
});

export const statusMuted = style({
  fontSize: t.type.sm,
  fontWeight: 500,
  color: muted,
  whiteSpace: "nowrap",
  "@container": {
    "my-listings (inline-size < 46rem)": {
      fontSize: t.type.xs,
    },
  },
});

export const inlineCoin = style({
  display: "inline-flex",
  alignItems: "center",
  verticalAlign: "middle",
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

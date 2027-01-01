import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerBottomUnlessLast,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

/**
 * My activity: one two-tone board. What to look at sits on the smoked band
 * along the top, and the positions themselves are rows in the dark chamber.
 */
const compact = ':root[data-shell="compact"] &';
const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const phone = ':root[data-device="phone"] &';
const phonePortrait =
  ':root[data-device="phone"][data-orientation="portrait"] &';
const phoneSideways =
  ':root[data-device="phone"][data-orientation="landscape"] &';
const NARROW = "my-listings (inline-size < 46rem)";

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
    [phoneSideways]: { padding: "14px 16px 16px" },
  },
});

export const boardCard = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  borderRadius: stage.shellRadius,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.showcaseBg,
  boxShadow: t.shadow.panel,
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
    backgroundColor: stage.controlsBg,
    selectors: {
      [phone]: { height: "64px", padding: "0 12px" },
      // Every tab stays in sight: the status filter takes the row above them.
      [phonePortrait]: {
        height: "auto",
        flexDirection: "column-reverse",
        gap: "8px",
        padding: "12px 12px 0",
      },
    },
  },
]);
globalStyle(
  `:root[data-device="phone"][data-orientation="portrait"] ${boardHeader} [role="tab"]`,
  { padding: "8px 6px 14px", gap: "6px", fontSize: t.type.lg },
);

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
});
globalStyle(`${headerFilter} > *`, { width: "100%" });

const sellCols = "minmax(0, 2fr) 88px 140px 140px 112px";
const buyCols = "minmax(0, 2fr) 88px 140px 148px 112px";
const predCols = "minmax(0, 2.2fr) 104px 148px 112px";

const compactSellCols = "minmax(0, 1fr) 34px 92px 92px";
const compactPredCols = "minmax(0, 1fr) 40px 80px 92px";

const headStyle = (columns: string, narrowColumns: string) =>
  style([
    dividerBottom,
    {
      flexShrink: 0,
      display: "grid",
      gridTemplateColumns: columns,
      alignItems: "center",
      gap: "14px",
      padding: "13px 28px",
      font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
      color: t.ink.muted,
      "@container": {
        [NARROW]: {
          gridTemplateColumns: narrowColumns,
          gap: "10px",
          padding: "12px 14px",
          fontSize: t.type.xs,
        },
      },
    },
  ]);

export const tableHeadSell = headStyle(sellCols, compactSellCols);
export const tableHeadBuy = headStyle(buyCols, compactSellCols);
export const tableHeadPred = headStyle(predCols, compactPredCols);

export const tableBody = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

const rowStyle = (columns: string, narrowColumns: string) =>
  style([
    dividerBottomUnlessLast,
    {
      display: "grid",
      gridTemplateColumns: columns,
      alignItems: "center",
      gap: "14px",
      minHeight: "82px",
      padding: "10px 28px",
      font: `500 ${t.type.md}/1.3 ${t.font.face}`,
      color: t.ink.primary,
      "@container": {
        [NARROW]: {
          gridTemplateColumns: narrowColumns,
          gap: "10px",
          minHeight: "72px",
          padding: "10px 14px",
          fontSize: t.type.sm,
        },
      },
      "@media": {
        "(hover: hover)": {
          selectors: { "&:hover": { backgroundColor: t.chrome.hover } },
        },
        [standardMotion]: { transition: "background-color 120ms ease" },
      },
    },
  ]);

export const rowSell = rowStyle(sellCols, compactSellCols);
export const rowBuy = rowStyle(buyCols, compactSellCols);
export const rowPred = rowStyle(predCols, compactPredCols);

export const hideCompact = style({
  "@container": {
    [NARROW]: {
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
  width: "44px",
  height: "62px",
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
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  // A question cut to one line on a phone loses the part that matters.
  "@container": {
    [NARROW]: {
      fontSize: t.type.md,
      whiteSpace: "normal",
      display: "-webkit-box",
      WebkitLineClamp: 3,
      WebkitBoxOrient: "vertical",
    },
  },
});

export const itemSub = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontSize: t.type.xs,
  fontWeight: 400,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  "@container": { [NARROW]: { flexWrap: "wrap", gap: "2px 6px" } },
});

// A set badge is set solid, which cuts the descenders off a name it has to clip.
globalStyle(`${itemSub} > span`, { lineHeight: 1.35 });

export const numCol = style({
  textAlign: "right",
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
});

export const coinCol = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  fontSize: t.type.sm,
  fontWeight: 600,
  color: t.ink.primary,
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
  fontWeight: 600,
  color: t.ink.muted,
  selectors: {
    '&[data-side="yes"]': { color: t.status.successInk },
    '&[data-side="no"]': { color: t.status.dangerInk },
  },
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
  color: t.ink.muted,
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
  color: t.status.successInk,
  whiteSpace: "nowrap",
  "@container": {
    [NARROW]: {
      fontSize: t.type.xs,
    },
  },
});

export const statusLost = style({
  fontSize: t.type.sm,
  fontWeight: 500,
  color: t.status.dangerInk,
  whiteSpace: "nowrap",
  "@container": {
    [NARROW]: {
      fontSize: t.type.xs,
    },
  },
});

export const statusMuted = style({
  fontSize: t.type.sm,
  fontWeight: 500,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  "@container": {
    [NARROW]: {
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

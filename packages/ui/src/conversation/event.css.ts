import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const serif = '"Lora", Georgia, serif';
const sans = t.font.face;

export const card = style({
  boxSizing: "border-box",
  width: "100%",
  containerType: "inline-size",
  display: "grid",
  gridTemplateColumns: "auto minmax(0, 1fr)",
  alignItems: "center",
  padding: "12px 14px",
  columnGap: 12,
  rowGap: 6,
  border: `1px solid ${t.color.edge}`,
  borderRadius: 12,
  background: "rgba(13, 17, 25, 0.54)",
  backdropFilter: "blur(18px) saturate(165%)",
  WebkitBackdropFilter: "blur(18px) saturate(165%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 244, 214, 0.14), 0 8px 22px rgba(0, 0, 0, 0.28)",
  font: `500 14.5px/1.3 ${sans}`,
  color: t.color.ink,
  WebkitFontSmoothing: "antialiased",
  selectors: {
    '&[data-kind="friend"], &[data-resolved=true]': {
      padding: "12px 16px",
      columnGap: 14,
      rowGap: 5,
    },
    '&[data-kind="game"][data-resolved=false]': { paddingBlock: 12 },
    "&[data-resolved=true]": { minHeight: 56 },
    '&[data-kind="game"][data-resolved=true]': {
      minHeight: 68,
      rowGap: 4,
      paddingBlock: 10,
    },
    "&[data-blocked=true]": { opacity: 0.65, color: t.color.muted },
  },
});

export const symbol = style({
  width: 24,
  height: 24,
  color: t.color.gold,
  selectors: {
    [`${card}[data-kind="game"] &`]: { width: 28, height: 28 },
    [`${card}[data-kind="friend"] &`]: { width: 26, height: 26 },
    [`${card}[data-kind="game"][data-resolved=true] &`]: {
      gridRow: "1 / span 2",
      height: 26,
    },
  },
});

export const heading = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "2px 8px",
  paddingInlineEnd: 4,
  fontFamily: serif,
  fontSize: 15.5,
  selectors: {
    [`${card}[data-kind="game"][data-resolved=true] &`]: {
      flexDirection: "column-reverse",
      alignItems: "stretch",
    },
  },
});

globalStyle(`${heading} h3`, { all: "unset", overflowWrap: "anywhere" });

export const format = style({
  color: t.color.gold,
  fontFamily: sans,
  fontSize: 12,
  fontWeight: 600,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  textAlign: "end",
  marginInlineStart: "auto",
});

export const detail = style({
  gridColumn: 2,
  margin: 0,
  fontSize: 13,
  color: t.color.muted,
});

export const actions = style({
  gridColumn: "1 / -1",
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "flex-end",
  gap: 8,
  paddingTop: 4,
});

globalStyle(`${actions} button`, {
  font: `500 13px/1 ${sans}`,
  height: 34,
  minWidth: 92,
  padding: "0 14px",
  borderRadius: 9,
  border: `1px solid ${t.color.edge}`,
  background: "rgba(16, 21, 31, 0.56)",
  color: t.color.ink,
  cursor: "pointer",
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.1)",
});

globalStyle(`${actions} button:first-child:enabled`, {
  borderColor: t.color.gold,
  color: "#15120c",
  fontWeight: 600,
  background:
    "linear-gradient(180deg, rgba(246, 224, 170, 0.96), rgba(203, 169, 102, 0.96))",
  boxShadow:
    "inset 0 1px 0 rgba(255, 250, 232, 0.5), 0 4px 14px rgba(0, 0, 0, 0.3)",
});

globalStyle(`${actions} button:disabled`, {
  opacity: 0.45,
  color: t.color.muted,
  cursor: "default",
});

globalStyle(`${card}[data-blocked=true] ${format}`, { color: t.color.muted });

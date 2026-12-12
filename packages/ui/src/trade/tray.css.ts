import { style, globalStyle } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import * as item from "./itemRow.css";

export const tray = style({
  height: "100%",
  width: "100%",
  boxSizing: "border-box",
  minHeight: 0,
  minWidth: 0,
  display: "grid",
  gridTemplateRows: "auto minmax(0, 1fr)",
  padding: "16px 20px",
  border: `1px solid ${t.color.edge}`,
  borderRadius: 16,
  containerType: "size",
  containerName: "trade-tray",
  background: "rgba(12, 16, 24, 0.56)",
  backdropFilter: "blur(20px) saturate(165%)",
  WebkitBackdropFilter: "blur(20px) saturate(165%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 244, 214, 0.14), 0 14px 36px rgba(0, 0, 0, 0.36)",
});

export const header = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: 10,
  minWidth: 0,
  paddingBottom: 12,
  position: "relative",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      bottom: 0,
      left: 0,
      right: 0,
      height: 1,
      background:
        "linear-gradient(90deg, rgba(215, 183, 124, 0.38), rgba(255, 244, 214, 0.12) 70%, transparent)",
    },
  },
  "@container": { "(max-width: 400px)": { flexWrap: "wrap" } },
});

export const scroll = style({
  display: "flex",
  flexDirection: "column",
  minHeight: 0,
  overflowY: "auto",
  overscrollBehaviorY: "contain",
  scrollbarColor: "rgba(215, 183, 124, 0.4) transparent",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: -2,
    },
  },
});

export const items = style({
  flexShrink: 0,
  listStyle: "none",
  margin: 0,
  padding: 0,
});

export const empty = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  selectors: {
    "&[data-space]": { flex: "1 0 auto", minHeight: 54 },
    "&[data-space]::before": {
      content: '""',
      flex: "2 1 0",
    },
    "&[data-space]::after": {
      content: '""',
      flex: "3 1 0",
    },
  },
});

globalStyle(`${tray}:is([data-editable],[data-locked])`, {
  gridTemplateRows: "auto minmax(0, 1fr) auto",
});

export const footer = style({
  display: "grid",
  justifyItems: "center",
  alignContent: "start",
  paddingTop: 14,
  paddingBottom: 2,
});

export const add = style({
  selectors: {
    "&&": {
      width: "min(220px, 100%)",
      height: 40,
      justifyContent: "center",
      fontSize: 14,
      fontWeight: 500,
      borderRadius: 10,
      borderColor: t.color.goldEdge,
      background: "rgba(16, 21, 31, 0.56)",
      color: t.color.ink,
    },
    "&&:enabled:hover": {
      borderColor: t.color.gold,
      background: "rgba(26, 33, 46, 0.72)",
    },
  },
});

globalStyle(`${tray}[data-compact] ${footer}`, {
  paddingTop: 8,
  paddingBottom: 0,
});
globalStyle(`${tray}[data-compact] ${add}`, { height: 36 });
globalStyle(`${tray}[data-compact] ${scroll}`, {
  scrollbarGutter: "stable",
});
globalStyle(`${tray}[data-compact] ${items} ${item.row}`, {
  "@container": {
    "(min-width: 441px)": {
      gridTemplateColumns: "52px minmax(0, 1fr) auto",
      minHeight: 58,
      padding: "6px 2px",
      columnGap: "12px",
    },
  },
});

export const ready = style({
  selectors: {
    "&&": {
      justifyContent: "center",
      width: "min(240px, 100%)",
      height: 42,
      borderRadius: 10,
      borderColor: t.color.gold,
      color: "#15120c",
      background:
        "linear-gradient(180deg, rgba(246, 224, 170, 0.96), rgba(203, 169, 102, 0.96))",
      font: `600 14.5px/1 ${t.font.face}`,
      textShadow: "none",
    },
    "&&:disabled": {
      opacity: 0.45,
      color: t.color.muted,
      background: "rgba(18, 22, 32, 0.5)",
      borderColor: t.color.edge,
      boxShadow: "none",
    },
  },
});

globalStyle(`${tray}[data-ready-action]`, { paddingTop: 12 });
globalStyle(`${tray}[data-ready-action] ${footer}`, {
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  alignItems: "center",
  gap: 10,
  paddingBottom: 0,
});

export const edit = style([
  add,
  { selectors: { "&&": { width: "min(200px, 100%)", height: 40 } } },
]);

globalStyle(`${tray}[data-locked] ${footer}`, {
  paddingBottom: 4,
  paddingTop: 12,
});

globalStyle(`${add}${add}, ${edit}${edit}`, {
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});

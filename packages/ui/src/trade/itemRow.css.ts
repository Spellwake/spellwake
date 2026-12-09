import { style, globalStyle } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const serif = '"Lora", Georgia, serif';

export const container = style({ containerType: "inline-size", width: "100%" });

export const row = style({
  boxSizing: "border-box",
  display: "grid",
  alignItems: "center",
  gridTemplateColumns: "64px minmax(0, 1fr) auto",
  columnGap: "14px",
  padding: "12px 4px",
  minHeight: 74,
  color: t.color.ink,
  borderBottom: "1px solid rgba(255, 244, 214, 0.1)",
  font: `500 15px/1.25 ${serif}`,
  WebkitFontSmoothing: "antialiased",
  selectors: {
    '&[data-kind="pack"]:not([data-editable])': {
      gridTemplateColumns: "72px minmax(0, 1fr) auto",
      paddingBlock: "12px",
      minHeight: 96,
      alignItems: "center",
      borderBottom: 0,
    },
    '&[data-kind="coin"][data-editable]': { minHeight: "auto" },
    '&[data-kind="coin"]:not([data-editable])': {
      gridTemplateColumns: "56px minmax(0, 1fr) auto",
      minHeight: 68,
      paddingBlock: 10,
    },
  },
  "@container": {
    "(max-width: 440px)": {
      gridTemplateColumns: "54px minmax(0, 1fr)",
      gap: 10,
      padding: "10px 0",
    },
  },
});

export const art = style({
  display: "grid",
  placeItems: "center",
  minWidth: 0,
});

globalStyle(`${art} > :is(img,svg)`, {
  display: "block",
  maxWidth: "100%",
  height: "auto",
});

export const identity = style({
  display: "grid",
  alignContent: "center",
  gap: 3,
  minHeight: 44,
  borderLeft: "1px solid rgba(255, 244, 214, 0.12)",
  paddingLeft: "14px",
  overflowWrap: "anywhere",
});

export const detail = style({
  fontFamily: t.font.face,
  fontSize: "12.5px",
  fontWeight: 400,
  color: t.color.muted,
});

export const trailing = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "end",
  "@container": { "(max-width: 440px)": { gridColumn: "1/-1" } },
});

export const count = style({
  whiteSpace: "nowrap",
  paddingRight: 4,
  fontFamily: t.font.face,
  fontVariantNumeric: "lining-nums tabular-nums",
  fontSize: 16,
  fontWeight: 600,
  color: t.color.gold,
});

export const editor = style({
  display: "grid",
  gridTemplateColumns: "auto auto",
  alignItems: "center",
  columnGap: "10px",
});

export const remove = style({
  selectors: {
    "&&": {
      width: 34,
      height: 34,
      minWidth: 0,
      padding: 0,
      justifyContent: "center",
      borderRadius: 9,
      borderColor: t.color.edge,
      background: "rgba(16, 21, 31, 0.56)",
    },
    "&&:enabled:hover": {
      borderColor: "#d96057",
      color: "#f4978e",
    },
  },
});

globalStyle(`${remove}${remove}`, {
  "@media": {
    "(pointer: coarse)": {
      width: "max(34px, 44PX)",
      height: "max(34px, 44PX)",
    },
  },
});

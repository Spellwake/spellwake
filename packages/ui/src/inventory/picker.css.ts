// TODO(legacy-ui): Legacy UI styles — rework onto shared obsidian-glass tokens and BrowseTile/stage primitives.
import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const sans = t.font.face;
const serif = '"Lora", Georgia, serif';

export const srOnly = style({
  position: "absolute",
  width: 1,
  height: 1,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
  margin: -1,
  padding: 0,
  border: 0,
});

export const picker = style({
  containerType: "inline-size",
  display: "block",
  boxSizing: "border-box",
  padding: 0,
  margin: 0,
  border: 0,
  minWidth: 0,
  width: "100%",
  color: t.color.ink,
  font: `400 14px/1.3 ${sans}`,
  WebkitFontSmoothing: "antialiased",
  selectors: {
    "&[data-mode=add]": {
      border: `1px solid ${t.color.edge}`,
      borderRadius: 12,
      background: "rgba(11, 15, 22, 0.48)",
      backdropFilter: "blur(16px) saturate(160%)",
      WebkitBackdropFilter: "blur(16px) saturate(160%)",
    },
  },
});

export const row = style({
  display: "flex",
  alignItems: "center",
  boxSizing: "border-box",
  position: "relative",
  isolation: "isolate",
  minWidth: 0,
  minHeight: 62,
  padding: "8px 14px",
  gap: 0,
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      height: 1,
      inset: "auto 12px 0",
      background:
        "linear-gradient(90deg, transparent, rgba(255, 244, 214, 0.12) 8%, rgba(255, 244, 214, 0.12) 92%, transparent)",
    },
    [`${picker}[data-mode=select] &`]: { cursor: "pointer" },
    [`${picker}[data-mode=add] &:last-child::after`]: { content: "none" },
    "&[data-disabled=true]": { cursor: "default", opacity: 0.55 },
    "&:has(input:focus-visible)": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: -2,
      borderRadius: 10,
    },
  },
});

export const radio = style([srOnly]);

export const highlight = style({
  position: "absolute",
  zIndex: -1,
  inset: "2px 0",
  border: `1px solid ${t.color.gold}`,
  borderRadius: 10,
  background: "rgba(215, 183, 124, 0.12)",
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.14)",
  pointerEvents: "none",
});

export const art = style({
  width: 52,
  height: 52,
  flex: "0 0 52px",
  minWidth: 36,
  display: "grid",
  placeItems: "center",
  overflow: "hidden",
  borderRadius: 6,
});

globalStyle(`${art} > :is(img,svg)`, {
  maxWidth: "100%",
  maxHeight: "100%",
  display: "block",
  objectFit: "contain",
});

export const identity = style({
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  flex: "1 1 0",
  minWidth: 0,
  overflowWrap: "anywhere",
  gap: 2,
  marginInline: "14px 10px",
});

export const name = style({
  fontFamily: serif,
  fontSize: 15.5,
  fontWeight: 500,
  lineHeight: 1.2,
  color: t.color.ink,
});

export const detail = style({
  fontSize: 12.5,
  color: t.color.muted,
});

export const availability = style({
  display: "inline-flex",
  alignItems: "center",
  flex: "none",
  gap: 10,
  whiteSpace: "nowrap",
});

export const stock = style({
  fontSize: 13,
  fontWeight: 500,
  color: t.color.muted,
  selectors: {
    [`${picker}[data-mode=add] &`]: {
      borderInlineStart: `1px solid ${t.color.edge}`,
      padding: "4px 0 4px 12px",
    },
  },
});

export const added = style({
  fontSize: 12,
  fontWeight: 600,
  padding: "3px 10px",
  borderRadius: 999,
  border: `1px solid ${t.color.goldEdge}`,
  color: t.color.gold,
  background: "rgba(215, 183, 124, 0.14)",
});

export const check = style({
  width: 24,
  display: "grid",
  placeItems: "center",
  marginInlineStart: 8,
  color: t.color.gold,
});

export const addButton = style({
  selectors: {
    "&&": {
      flex: "none",
      padding: 0,
      width: 34,
      minWidth: 0,
      height: 34,
      marginInlineStart: 12,
      borderRadius: 9,
      border: `1px solid ${t.color.goldEdge}`,
      background: "rgba(16, 21, 31, 0.56)",
      boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.12)",
      color: t.color.gold,
    },
    "&&:enabled:hover": {
      borderColor: t.color.gold,
      background: "rgba(215, 183, 124, 0.18)",
    },
    "&&:disabled": { borderColor: t.color.edge, opacity: 0.42 },
  },
});

globalStyle(`${addButton} svg`, { width: 18, height: 18 });

const narrow = "(max-width: 420px)";
globalStyle(`${picker} ${row}`, {
  "@container": {
    [narrow]: {
      display: "grid",
      gridTemplateColumns: "48px minmax(0, 1fr) auto",
      gap: "4px 10px",
    },
  },
});
globalStyle(`${row} ${art}`, {
  "@container": {
    [narrow]: { gridColumn: "1", gridRow: "1 / span 2", maxWidth: "100%" },
  },
});
globalStyle(`${picker}[data-mode] ${row}[data-kind] ${identity}`, {
  "@container": {
    [narrow]: { gridColumn: "2", gridRow: "1", margin: 0, top: 0 },
  },
});
globalStyle(`${row} ${availability}`, {
  "@container": {
    [narrow]: { gridColumn: "2", gridRow: "2", flexWrap: "wrap", gap: 6 },
  },
});
globalStyle(`${picker}[data-mode] ${stock}`, {
  "@container": { [narrow]: { border: 0, padding: 0, fontSize: 12.5 } },
});
globalStyle(`${row} :is(${check},${addButton})`, {
  "@container": {
    [narrow]: { gridColumn: "3", gridRow: "1 / span 2", marginInlineStart: 0 },
  },
});
globalStyle(`${addButton}${addButton}`, {
  "@media": { "(pointer: coarse)": { width: "44PX", height: "44PX" } },
});

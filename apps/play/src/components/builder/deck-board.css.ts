import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { touch, TOUCH_TARGET } from "../shell/glass.css";
import * as s from "../../routes/builder/builder.css";

const focus = { outline: `2px solid ${t.color.focus}`, outlineOffset: "-2px" };
export const dragLabel = style({
  position: "fixed",
  zIndex: 1100,
  pointerEvents: "none",
  maxWidth: "18rem",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  font: `600 ${t.type.md}/1.3 ${t.font.face}`,
  color: t.ink.ivory,
  background: t.glass.elevated,
  border: `1px solid ${t.color.goldEdge}`,
  borderRadius: t.radius.md,
  padding: `${t.space.sm} ${t.space.md}`,
  boxShadow: t.shadow.card,
});
export const board = style({ paddingBottom: t.space.md });
export const columns = style({
  display: "grid",
  gridAutoFlow: "column",
  gridAutoColumns: "minmax(0,1fr)",
  gap: t.space.md,
});
export const column = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.md,
  minWidth: 0,
});
export const heading = style({
  display: "flex",
  width: "100%",
  alignItems: "center",
  gap: t.space.xs,
  minHeight: "36px",
  padding: "4px 2px 8px",
  marginBottom: t.space.sm,
  appearance: "none",
  cursor: "pointer",
  background: "none",
  border: 0,
  color: t.ink.ivory,
  font: `600 ${t.type.lg}/1.25 ${t.font.display}`,
  textAlign: "left",
  overflowWrap: "anywhere",
  selectors: {
    "&:hover": { color: t.ink.goldBright },
    "&:focus-visible": focus,
  },
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});
globalStyle(`${heading} svg`, {
  width: t.type.md,
  height: t.type.md,
  flexShrink: 0,
  color: t.ink.muted,
});
globalStyle(`${heading}[aria-expanded=false] svg`, { rotate: "-90deg" });
export const count = style({
  marginLeft: "auto",
  color: t.ink.muted,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});
export const stack = style({ display: "flex", flexDirection: "column" });
export const grid = style({ display: "grid", gap: t.space.md });
export const art = style({
  position: "absolute",
  inset: 0,
  borderRadius: "inherit",
});
export const face = style({
  overflow: "visible",
  isolation: "isolate",
  selectors: {
    [`${grid} &&:not(:first-child)`]: { marginTop: 0 },
    [`${board}[data-density=Compact] ${stack} &&:not(:first-child)`]: {
      marginTop: "-119%",
    },
    [`${board}[data-density=Large] ${stack} &&:not(:first-child)`]: {
      marginTop: "-113%",
    },
    "&&[data-marked]": { boxShadow: `0 0 0 3px ${t.color.gold}` },
    "&:focus-within": { outline: `2px solid ${t.color.focus}` },
  },
});
globalStyle(`${face} ${s.stackInvalid}`, { left: "-9px", top: "7px" });
globalStyle(`${face} ${s.stackInvalid} > button`, {
  width: "18px",
  height: "18px",
  backgroundSize: "16px 16px",
});
globalStyle(`${face} ${s.stackInvalid} svg`, { width: "16px", height: "16px" });
globalStyle(`${face} ${s.stackQtyBadge}`, {
  top: "10.5%",
  right: "2px",
  height: "18px",
  minWidth: "24px",
  paddingInline: "4px",
});
globalStyle(`${face}[data-marked] ${s.stackQtyBadge}`, {
  top: "3px",
  opacity: 1,
  right: "auto",
  left: "3px",
});
export const rows = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
});
export const row = style({
  display: "grid",
  position: "relative",
  gridTemplateColumns: "24px 52px minmax(0,1fr) auto",
  alignItems: "center",
  gap: "8px",
  padding: "4px 6px",
  minHeight: "42px",
  borderRadius: t.radius.sm,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.2 ${t.font.display}`,
  selectors: {
    "&:hover": { background: t.chrome.hover },
    "&[data-selected], &[data-marked]": {
      background: t.chrome.selected,
      boxShadow: `inset 0 0 0 1px ${t.chrome.selectedBorder}`,
      color: t.ink.goldBright,
    },
    [`${board}[data-density=Compact] &`]: {
      minHeight: "34px",
      fontSize: t.type.md,
      gridTemplateColumns: "20px 36px minmax(0,1fr) auto",
      gap: "5px",
    },
    [`${board}[data-density=Large] &`]: {
      minHeight: "54px",
      fontSize: t.type.xl,
    },
  },
});
globalStyle(`${row} > img`, { width: "100%", height: "32px" });
globalStyle(`${board}[data-density=Compact] ${row} > img`, { height: "24px" });
globalStyle(`${row} > :not(button):not(:last-child)`, {
  pointerEvents: "none",
});
export const number = style({
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  color: t.ink.secondary,
  textAlign: "center",
});
export const cost = style({
  display: "flex",
  alignItems: "center",
  gap: t.space.xs,
  maxWidth: "7rem",
  overflow: "hidden",
});
export const quick = style({
  position: "absolute",
  top: "4px",
  right: "4px",
  display: "flex",
  borderRadius: t.radius.sm,
  background: t.glass.elevated,
  color: t.ink.ivory,
  opacity: 0,
  pointerEvents: "none",
  selectors: {
    [`${face}:hover &, ${row}:hover &, &:focus-within, &[data-open]`]: {
      opacity: 1,
      pointerEvents: "auto",
    },
    [`${row} &`]: { top: "50%", transform: "translateY(-50%)" },
  },
});
export const quickButton = style({
  border: 0,
  background: "none",
  color: "inherit",
  display: "grid",
  placeItems: "center",
  borderRadius: t.radius.sm,
  cursor: "pointer",
  padding: 0,
  width: "32px",
  height: "32px",
  selectors: {
    "&:hover": { background: t.chrome.hover, color: t.ink.goldBright },
    "&:focus-visible": focus,
  },
});
globalStyle(
  `${quickButton} svg, ${number} svg, ${face} ${s.stackQtyBadge} svg`,
  { width: t.type.md, height: t.type.md },
);
export const bulk = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: t.space.sm,
  position: "sticky",
  top: 0,
  zIndex: 5,
  padding: t.space.sm,
  marginBottom: t.space.sm,
  background: t.glass.elevated,
  backdropFilter: t.effect.backdrop,
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.3 ${t.font.face}`,
  borderRadius: t.radius.sm,
});
globalStyle(`${bulk} strong`, { marginRight: "auto" });
export const toolbar = style({
  gap: "8px",
  "@container": {
    "deck (inline-size < 31rem)": {
      display: "grid",
      gridTemplateColumns: "minmax(0,1fr) minmax(0,1fr) auto",
    },
  },
});
globalStyle(`${toolbar} ${s.viewToggle}`, {
  "@container": { "deck (inline-size < 31rem)": { gridColumn: "1/3" } },
});
globalStyle(`${toolbar} ${s.sortBox}:nth-of-type(2)`, {
  "@container": { "deck (inline-size < 31rem)": { gridColumn: "2/4" } },
});
globalStyle(`${toolbar} ${s.sortBox}`, {
  width: "168px",
  "@container": {
    "deck (inline-size < 48rem)": { flex: "1 1 0", minWidth: 0 },
    "deck (inline-size < 31rem)": { order: 1, width: "100%" },
  },
});
globalStyle(`${toolbar} ${s.sortBox} > button`, {
  fontSize: t.type.md,
  paddingInline: t.space.sm,
});
globalStyle(`${toolbar} [data-segment-label]`, {
  "@container": { "deck (inline-size < 48rem)": { display: "none" } },
});
export const tags = style({
  display: "flex",
  flexWrap: "wrap",
  gap: t.space.xs,
  marginBlock: t.space.md,
});
export const note = style({
  font: `500 ${t.type.sm}/1.5 ${t.font.face}`,
  color: t.ink.secondary,
});
export const hoverInfo = style({
  textAlign: "center",
  font: `500 ${t.type.lg}/1.5 ${t.font.display}`,
  color: t.ink.ivory,
  overflowWrap: "anywhere",
});
export const searchTools = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.secondary,
});
export const filterRow = style({ gap: t.space.xs });
globalStyle(`${filterRow} ${s.filterBox}`, { maxWidth: "none", flex: "1 1 0" });
globalStyle(`${filterRow} ${s.filterBox}:last-child`, { flex: "0 0 24%" });
globalStyle(`${filterRow} ${s.filterBox} > button`, {
  fontSize: t.type.md,
  paddingInline: t.space.sm,
});
export const tagLabel = style({
  whiteSpace: "nowrap",
  textOverflow: "ellipsis",
  overflow: "hidden",
  minWidth: 0,
  maxWidth: "15rem",
});

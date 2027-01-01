import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { touch, TOUCH_TARGET } from "../shell/glass.css";
import * as s from "../../routes/builder/builder.css";
import * as curve from "./mana-curve.css";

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
  background: stage.controlsBg,
  border: `1px solid ${t.chrome.selectedBorder}`,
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
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
  textAlign: "left",
  overflowWrap: "anywhere",
  selectors: {
    "&:hover": { color: t.ink.ivoryHover },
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
globalStyle(`${heading}[aria-expanded=false] > svg:first-child`, { rotate: "-90deg" });
export const count = style({
  marginLeft: "auto",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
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
  margin: 0,
  backgroundSize: "16px 16px",
});
globalStyle(`${face} ${s.invalid}::before`, { width: "18px", height: "18px" });
globalStyle(`${face} ${s.stackInvalid} svg`, { width: "16px", height: "16px" });
globalStyle(`${face} ${s.stackQtyBadge}`, {
  top: "10.5%",
  right: "2px",
  height: "18px",
  minWidth: "24px",
  paddingInline: "4px",
});
const largeRow = `${board}[data-view=list][data-density=Large] ${s.listRow}`;
const narrowLargeRow = { gridTemplateColumns: "auto 56px minmax(0,1fr) auto" };
globalStyle(largeRow, {
  minHeight: "66px",
  containIntrinsicBlockSize: "auto 66px",
  fontSize: t.type.xl,
  gridTemplateColumns: "auto 84px minmax(0,1.2fr) minmax(0,0.85fr) 136px",
  "@container": {
    "builder (inline-size < 75rem)": narrowLargeRow,
    "deck-list (inline-size < 31rem)": narrowLargeRow,
  },
});
globalStyle(`${largeRow} ${s.thumb}`, { width: "100%", height: "48px" });
export const selectionCount = style({
  display: "flex",
  alignItems: "center",
  width: "82px",
  gap: t.space.md,
  paddingLeft: t.space.sm,
  font: `600 ${t.type.md}/1 ${t.font.face}`,
  color: t.ink.secondary,
});
export const checkbox = style({
  display: "grid",
  placeItems: "center",
  width: "20px",
  height: "20px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.ink.muted}`,
  background: t.glass.elevated,
  pointerEvents: "none",
  selectors: {
    [`[data-marked=true] &`]: {
      color: t.ink.goldBright,
      borderColor: t.color.gold,
    },
    [`${face} &`]: { position: "absolute", left: "4px", top: "4px" },
  },
});
globalStyle(`${checkbox} svg`, { width: t.type.md, height: t.type.md });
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
    },
  },
});
globalStyle(`${row} > img`, { width: "100%", height: "32px" });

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
  alignItems: "center",
  gap: "4px",
  color: t.ink.ivory,
  opacity: 0,
  pointerEvents: "none",
  selectors: {
    [`${s.listRow}:hover &, ${face}:hover &, ${row}:hover &, &:focus-within, &[data-open]`]:
      {
        opacity: 1,
        pointerEvents: "auto",
      },
    [`${s.listRow} &, ${row} &`]: { top: "50%", transform: "translateY(-50%)" },
  },
});
// Only a row that is showing its menu button makes room for it.
globalStyle(
  `${board} ${s.listRow}:has(> ${quick}):is(:hover,:focus-within,:has([data-open])) ${s.rowEnd}`,
  {
    paddingRight: "26px",
    "@container": { "deck-list (inline-size < 31rem)": { paddingRight: 0 } },
  },
);
export const quickButton = style({
  border: `1px solid ${t.color.formEdge}`,
  background: stage.showcaseBg,
  color: "inherit",
  display: "grid",
  placeItems: "center",
  borderRadius: t.radius.pill,
  cursor: "pointer",
  padding: 0,
  width: "28px",
  height: "28px",
  selectors: {
    "&:hover": {
      background: stage.controlsBg,
      borderColor: t.chrome.selectedBorder,
    },
    "&:focus-visible": focus,
  },
});
globalStyle(
  `${quickButton} svg, ${number} svg, ${face} ${s.stackQtyBadge} svg`,
  { width: t.type.md, height: t.type.md },
);
export const displayTools = style({
  display: "flex",
  alignItems: "center",
  gap: t.space.sm,
});
export const bulk = style({
  display: "flex",
  minHeight: "44px",
  "@container": {
    "deck (inline-size < 31rem)": {
      display: "grid",
      gridTemplateColumns: "repeat(2, minmax(0,1fr))",
      gridTemplateRows: "minmax(44px,auto) auto",
    },
  },
  alignItems: "center",
  gap: t.space.sm,
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.3 ${t.font.face}`,
});
globalStyle(`${bulk} strong`, {
  marginRight: "auto",
  display: "flex",
  alignItems: "center",
  gap: t.space.sm,
  color: t.ink.primary,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  "@container": { "deck (inline-size < 31rem)": { gridColumn: 1 } },
});
globalStyle(`${bulk} > :last-child`, {
  "@container": {
    "deck (inline-size < 31rem)": {
      gridColumn: 2,
      gridRow: 1,
      justifySelf: "end",
    },
  },
});
globalStyle(`${bulk} svg`, { width: t.type.lg, height: t.type.lg });
globalStyle(`${bulk} button`, {
  paddingInline: t.space.sm,
  fontSize: t.type.md,
});
globalStyle(`${bulk} button:not(${s.iconOnly})`, {
  "@container": { "deck (inline-size < 31rem)": { width: "100%" } },
});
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
export const note = style({
  font: `500 ${t.type.sm}/1.5 ${t.font.face}`,
  color: t.ink.secondary,
});
export const hoverInfo = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.xs,
  textAlign: "center",
  textWrap: "balance",
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
  overflowWrap: "anywhere",
});
/* The mana curve sits at the foot of the list, in the same plain voice. */
globalStyle(
  `${curve.dock} ${curve.kpiLabel}, ${curve.dock} ${curve.pipsHeader}`,
  { color: t.ink.muted, letterSpacing: "normal", textTransform: "none" },
);
// Room for descenders inside its clipped line.
globalStyle(`${curve.dock} ${curve.summaryStats}`, { paddingBlock: "4px" });
globalStyle(`${curve.dock} ${curve.title}`, {
  color: t.ink.primary,
  fontSize: t.type.md,
  letterSpacing: "-0.005em",
});
export const searchTools = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  minHeight: "38px",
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

import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { glassEdge } from "../../components/shell/glass.css";

const narrow = "(max-width: 820px)";
const phone = "(max-width: 580px)";
const motion = "(prefers-reduced-motion: no-preference)";
const row = { display: "flex", alignItems: "center" } as const;
const textShade = `0 1px 6px ${t.glass.elevated}, 0 0 12px ${t.glass.panel}`;
const button = style({
  ...row,
  justifyContent: "center",
  cursor: "pointer",
  color: t.ink.ivory,
  background: "transparent",
  border: 0,
  padding: 0,
  borderRadius: t.radius.md,
  height: 52,
  minWidth: 46,
  gap: 9,
  flexShrink: 0,
  "@media": {
    [motion]: { transition: "background 150ms, color 150ms, transform 150ms" },
  },
  selectors: {
    "&:hover:not(:disabled), &[aria-expanded=true]": {
      backgroundColor: t.chrome.selected,
      color: t.ink.goldBright,
    },
    "&:focus-visible": { outline: "2px solid " + t.ink.gold, outlineOffset: 2 },
    "&:active:not(:disabled)": { transform: "scale(.96)" },
    "&:disabled": { opacity: 0.35, cursor: "default" },
  },
});
export const heading = style({
  ...row,
  gap: 14,
  color: t.ink.primary,
  textShadow: textShade,
  selectors: {
    '&[data-pod="true"]': {
      position: "absolute",
      left: 0,
      top: "calc(100% + 12px)",
    },
  },
  "@media": {
    "(max-width: 990px) and (orientation: landscape)": {
      position: "absolute",
      left: 0,
      top: "calc(100% + 12px)",
    },
  },
});
globalStyle(
  `:root[data-shell="compact"][data-orientation="portrait"] ${heading}[data-pod="true"]`,
  {
    position: "static",
  },
);
export const format = style({
  "@media": { [phone]: { display: "none" } },
});
export const identity = style({
  display: "flex",
  alignItems: "flex-start",
  justifyContent: "center",
  flexDirection: "column",
  gap: 3,
  padding: "2px 6px",
  maxWidth: 194,
  background: "transparent",
  border: 0,
  color: "inherit",
  textShadow: "inherit",
  borderRadius: t.radius.sm,
  selectors: {
    "button&:hover, button&[aria-expanded=true]": {
      background: t.glass.recessed,
      cursor: "pointer",
    },
  },
  "@media": { [phone]: { maxWidth: 146 } },
});
export const title = style({
  ...row,
  gap: 9,
  color: t.ink.ivory,
  font: `600 ${t.type.xl}/1.15 ${t.font.display}`,
  whiteSpace: "nowrap",
  "@media": { [narrow]: { fontSize: t.type.lg } },
});
export const meta = style({
  ...row,
  gap: 7,
  color: t.ink.secondary,
  font: `550 ${t.type.md}/1.24 ${t.font.face}`,
  maxWidth: "100%",
  "@media": { [narrow]: { fontSize: t.type.sm } },
});
globalStyle(`${meta} > span`, {
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});
export const live = style({
  width: 9,
  height: 9,
  borderRadius: t.radius.pill,
  background: t.status.dangerInk,
});
export const phase = style({
  ...row,
  gap: 16,
  flexShrink: 0,
  width: 172,
  color: t.ink.gold,
  "@media": {
    "(max-width: 1200px)": { width: 150, gap: 10 },
    [narrow]: { width: 118 },
    [phone]: { width: "auto" },
  },
});
globalStyle(`${phase} ${meta}`, { marginTop: 3 });
globalStyle(`${phase} > div`, { minWidth: 0, maxWidth: "min(160px, 42vw)" });
globalStyle(`${heading} svg, ${phase} svg`, {
  color: t.ink.gold,
  flexShrink: 0,
});
globalStyle(`${phase} > svg`, { "@media": { [narrow]: { display: "none" } } });
const bottom = style({
  ...row,
  position: "absolute",
  zIndex: 2,
  insetInline: 0,
  bottom: 0,
  paddingInline:
    "max(30px,env(safe-area-inset-left)) max(30px,env(safe-area-inset-right))",
  paddingBottom: "env(safe-area-inset-bottom)",
  boxSizing: "border-box",
  gap: "clamp(12px,1.65vw,30px)",
  "@media": {
    "(max-width:1200px)": { paddingInline: 18, gap: 13 },
    [narrow]: { gap: 6, paddingInline: 10 },
  },
});
export const dock = style([
  bottom,
  {
    minHeight: "calc(94px + env(safe-area-inset-bottom))",
    background: t.glass.elevated,
    backdropFilter: t.glass.blurPanel,
    borderTop: "1px solid " + glassEdge,
    boxShadow: t.shadow.card,
    selectors: {
      "&[data-idle=true]:not(:hover):not(:focus-visible):not(:has(:focus-visible, [aria-expanded=true]))":
        { opacity: 0, pointerEvents: "none" },
    },
    "@media": {
      [motion]: { transition: "opacity 240ms ease" },
      [narrow]: { minHeight: "calc(70px + env(safe-area-inset-bottom))" },
      [phone]: {
        flexWrap: "wrap",
        justifyContent: "space-between",
        rowGap: 0,
        paddingTop: 4,
      },
    },
  },
]);
export const corners = style([
  bottom,
  {
    justifyContent: "space-between",
    bottom: "8.4%",
    height: 96,
    pointerEvents: "none",
    textShadow: textShade,
    "@media": {
      "(max-width:1100px)": { bottom: "6.8%" },
      [narrow]: { height: 70, bottom: "11%" },
      [phone]: { bottom: "13%" },
    },
  },
]);
export const visibility = style([
  button,
  {
    position: "relative",
    selectors: {
      "&[aria-pressed=true]": { color: t.ink.goldBright },
      "&[aria-pressed=false]::after": {
        content: '""',
        position: "absolute",
        width: 24,
        height: 2,
        background: "currentColor",
        transform: "rotate(45deg)",
        boxShadow: "0 2px 0 " + t.glass.elevated,
      },
    },
  },
]);
export const separator = style({
  height: 44,
  marginBlock: "auto",
  "@media": { [narrow]: { display: "none" } },
});
export const transport = style({ ...row, gap: 3, flexShrink: 0 });
export const control = style([
  button,
  { "@media": { [narrow]: { minWidth: 38 }, [phone]: { minWidth: 35 } } },
]);
const brass = `linear-gradient(155deg, ${t.ink.ivory}, ${t.ink.gold} 60%, ${t.ink.quiet} 125%)`;
export const play = style([
  button,
  {
    borderRadius: t.radius.pill,
    width: 56,
    height: 56,
    marginInline: 6,
    background: brass,
    color: t.ink.inverse,
    selectors: {
      "&:hover:not(:disabled)": {
        color: t.ink.inverse,
        filter: "brightness(1.1)",
      },
    },
    "@media": { [narrow]: { width: 46, height: 46, marginInline: 0 } },
  },
]);
export const speed = style([
  button,
  {
    minWidth: 72,
    font: `650 ${t.type.lg}/1 ${t.font.face}`,
    fontVariantNumeric: "tabular-nums",
  },
]);
export const rail = style({
  position: "relative",
  ...row,
  height: 48,
  flex: 1,
  marginInline: 9,
  "@media": { [phone]: { order: -1, flexBasis: "100%", height: 32 } },
});
export const line = style({
  width: "100%",
  height: 5,
  borderRadius: t.radius.pill,
  background: t.chrome.selectedBorder,
});
export const progress = style({
  height: "100%",
  background: t.ink.gold,
  borderRadius: "inherit",
});
export const marker = style({
  position: "absolute",
  width: 2,
  height: 12,
  transform: "translateX(-50%)",
  background: t.ink.muted,
  boxShadow: "0 0 0 1px " + t.glass.control,
  selectors: { "&[data-past=true]": { background: t.ink.goldBright } },
});
export const thumb = style({
  position: "absolute",
  width: 17,
  height: 17,
  transform: "translateX(-50%)",
  background: brass,
  borderRadius: t.radius.pill,
});
export const seek = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  margin: 0,
  opacity: 0,
  cursor: "pointer",
});
globalStyle(`${rail}:has(:focus-visible) ${line}`, {
  outline: "2px solid " + t.ink.gold,
  outlineOffset: 5,
});
export const tip = style({
  position: "absolute",
  bottom: "calc(100% + 12px)",
  padding: "10px 14px",
  color: t.ink.ivory,
  background: t.glass.elevated,
  whiteSpace: "nowrap",
  borderRadius: t.radius.md,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  transform: "translateX(-50%)",
  opacity: 0,
  pointerEvents: "none",
  border: "1px solid " + glassEdge,
  selectors: {
    [`${rail}:hover &, ${rail}:has(:focus-visible) &`]: { opacity: 1 },
  },
  "@media": { [phone]: { left: "50% !important" } },
});
export const empty = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  padding: 24,
  gap: 16,
});
export const loadingStack = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: 10,
});
export const loadingLabel = style({
  margin: 0,
  color: t.ink.secondary,
  font: `500 ${t.type.md}/1.3 ${t.font.face}`,
});

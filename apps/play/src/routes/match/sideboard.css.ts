import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

const phone = "(max-aspect-ratio: 1/1)";
const short = "(max-height:510px)";

export const builder = style({
  display: "grid",
  gridTemplateRows: "auto minmax(0,1fr) auto",
  gap: "3dvh",
  height: "100dvh",
  padding:
    "max(4dvh,env(safe-area-inset-top)) 3vw max(4dvh,env(safe-area-inset-bottom))",
  boxSizing: "border-box",
  background: t.glass.control,
  "@media": {
    [phone]: {
      gap: "2dvh",
      paddingBlock:
        "max(2dvh,env(safe-area-inset-top)) max(2dvh,env(safe-area-inset-bottom))",
    },
    [short]: { gap: "1dvh", paddingBlock: "2dvh" },
  },
});
export const header = style({
  display: "flex",
  gap: t.space.md,
  alignItems: "center",
  paddingInline: "0.6vw",
});
export const title = style({
  margin: 0,
  font: `500 clamp(${t.type.xl},5dvh,calc(${t.type.hero} * 1.8))/1.1 ${t.font.display}`,
  "@media": { [phone]: { fontSize: t.type.hero } },
});
export const details = style({
  marginLeft: "auto",
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "end",
  alignItems: "center",
  gap: t.space.md,
  color: t.ink.gold,
  font: `500 clamp(${t.type.lg},2.7dvh,${t.type.hero})/1.1 ${t.font.face}`,
  "@media": { [phone]: { fontSize: t.type.md } },
});
export const close = style({
  background: "transparent",
  color: t.ink.ivory,
  border: 0,
  borderRadius: t.radius.pill,
  minWidth: "40PX",
  height: "40PX",
  display: "grid",
  placeItems: "center",
  cursor: "pointer",
  selectors: { "&:enabled:hover": { background: t.chrome.hover } },
});
export const columns = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,1.64fr) minmax(0,1fr)",
  gridTemplateRows: "minmax(0,1fr)",
  gap: "1.4vw",
  "@media": {
    [phone]: {
      gridTemplateColumns: "minmax(0,1fr)",
      gridTemplateRows: "minmax(0,1.35fr) minmax(0,1fr)",
      gap: "1.5dvh",
    },
  },
});
export const column = style({
  display: "grid",
  gridTemplateRows: "auto minmax(0,1fr)",
  gap: "1dvh",
  border: `1px solid ${t.glass.border}`,
  background: t.glass.panel,
  padding: "3dvh 1vw 1dvh",
  borderRadius: t.radius.xl,
  textAlign: "center",
  "@media": {
    [phone]: { padding: "1.5dvh 2vw 1dvh" },
    [short]: { paddingBlock: "1dvh" },
  },
});
export const columnTitle = style({
  margin: 0,
  font: `500 clamp(${t.type.lg},3.5dvh,calc(${t.type.hero} * 1.35))/1.15 ${t.font.display}`,
  fontVariantNumeric: "tabular-nums",
  "@media": { [phone]: { fontSize: t.type.xl } },
});
const scroll = style({
  overflowY: "auto",
  overscrollBehavior: "contain",
  alignContent: "start",
  padding: t.space.sm,
  gap: "1.4dvh",
});
export const grid = style([
  scroll,
  {
    display: "flex",
    flexWrap: "wrap",
    justifyContent: "center",
  },
]);
export const list = style([
  scroll,
  {
    display: "grid",
    gridTemplateColumns: "minmax(0,1fr)",
    paddingInline: "8%",
    "@media": {
      [phone]: { paddingInline: t.space.md },
      [short]: { paddingInline: t.space.sm },
    },
  },
]);
const move = style({
  position: "relative",
  color: t.ink.primary,
  border: 0,
  cursor: "pointer",
  padding: 0,
  background: t.glass.control,
  font: `500 clamp(${t.type.md},2.35dvh,${t.type.display})/1.2 ${t.font.face}`,
  selectors: {
    "&:enabled:hover": {
      background: t.chrome.selected,
      boxShadow: t.shadow.card,
    },
    "&:focus-visible": {
      outline: `3px solid ${t.color.focus}`,
      outlineOffset: "3px",
    },
    "&:disabled": { cursor: "default" },
  },
});
export const card = style([
  move,
  {
    flex: "0 0 min(8.15vw,13.6dvh)",
    minWidth: "64PX",
    display: "grid",
    placeItems: "center",
    aspectRatio: "5 / 7",
    borderRadius: "5% / 3.57%",
    outline: `2px solid ${t.status.infoInk}`,
    selectors: {
      "&:enabled:hover": {
        outlineColor: t.ink.ivory,
        boxShadow: `0 0 10px ${t.status.infoBorder}`,
      },
    },
    "@media": { [phone]: { flexBasis: "21%" } },
  },
]);
export const row = style([
  move,
  {
    display: "flex",
    alignItems: "center",
    gap: t.space.md,
    textAlign: "left",
    border: `1px solid ${t.glass.border}`,
    borderRadius: t.radius.lg,
    background: t.glass.elevated,
    padding: "1dvh",
    "@media": { [phone]: { fontSize: t.type.md, padding: t.space.sm } },
  },
]);
export const image = style({
  display: "block",
  borderRadius: "5% / 3.57%",
  aspectRatio: "5 / 7",
  width: "100%",
  selectors: { [`${row} &`]: { width: "max(28PX, 5dvh)", flexShrink: 0 } },
});
export const scan = style({
  display: "block",
  width: "100%",
  height: "100%",
  borderRadius: "inherit",
});
export const name = style({ overflowWrap: "anywhere", minWidth: 0 });
export const quantity = style({
  marginLeft: "auto",
  fontVariantNumeric: "tabular-nums",
  selectors: {
    [`${card} &`]: {
      position: "absolute",
      bottom: "5%",
      right: "5%",
      color: t.ink.inverse,
      background: t.ink.ivory,
      padding: "0.15em 0.4em",
      borderRadius: t.radius.pill,
      boxShadow: t.shadow.card,
      fontSize: t.type.md,
    },
  },
});
export const footer = style({
  display: "grid",
  gap: "1dvh",
  justifyItems: "center",
});
export const note = style({
  margin: 0,
  fontSize: t.type.md,
  textAlign: "center",
  color: t.ink.goldBright,
});
export const empty = style({
  alignSelf: "center",
  textAlign: "center",
  fontSize: t.type.lg,
  color: t.ink.secondary,
});

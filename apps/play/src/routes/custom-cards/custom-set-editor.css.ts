import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import {
  controls as pane,
  narrow,
  short,
  showcase as chamber,
  split as panes,
  splitShell,
} from "../../components/stage-dialog.css";

export const dialog = style([
  splitShell,
  {
    selectors: {
      '&&[data-presentation="dialog"]': { width: "min(900px, 92vw)" },
    },
  },
]);

export const split = style([
  panes,
  {
    gridTemplateColumns: "minmax(0, 0.78fr) minmax(0, 1fr)",
    minHeight: "560px",
    "@media": {
      [narrow]: {
        gridTemplateColumns: "minmax(0, 1fr)",
        minHeight: "auto",
      },
      [short]: { minHeight: "auto" },
    },
  },
]);

/** The set as it will read on a card: its symbol, name, code and rarities. */
export const showcase = style([
  chamber,
  {
    padding: "36px 28px 30px",
    "@media": {
      [narrow]: { padding: "24px 22px 20px" },
      [short]: { padding: "16px 20px" },
    },
  },
]);

/** Sized by its box and filled with the current ink, as text would be. */
export const symbol = style({
  display: "block",
  flexShrink: 0,
  width: "24px",
  height: "24px",
});
export const symbolMask = style([
  symbol,
  {
    backgroundColor: "currentColor",
    maskRepeat: "no-repeat",
    WebkitMaskRepeat: "no-repeat",
    maskPosition: "center",
    WebkitMaskPosition: "center",
    maskSize: "contain",
    WebkitMaskSize: "contain",
  },
]);

export const hero = style({
  position: "relative",
  zIndex: 2,
  display: "grid",
  placeItems: "center",
  flex: 1,
  minHeight: "210px",
  color: t.ink.gold,
  filter: `drop-shadow(0 12px 24px ${stage.showcaseBg})`,
  "@media": {
    [narrow]: { minHeight: "116px" },
    [short]: { minHeight: "84px" },
  },
});
globalStyle(`${hero} > *`, {
  width: "148px",
  height: "148px",
  "@media": {
    [narrow]: { width: "92px", height: "92px" },
    [short]: { width: "72px", height: "72px" },
  },
});

export const identity = style({
  position: "relative",
  zIndex: 2,
  display: "grid",
  justifyItems: "center",
  gap: "7px",
  maxWidth: "100%",
  textAlign: "center",
});
export const setName = style({
  maxWidth: "100%",
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textWrap: "balance",
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  selectors: { '&[data-empty="true"]': { color: t.ink.quiet } },
});
/** Holds its line while the code is empty, so typing one moves nothing. */
export const setCode = style({ minHeight: "1.2em" });

export const rarities = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  justifyContent: "center",
  gap: "26px",
  marginTop: "24px",
  "@media": {
    [narrow]: { marginTop: "16px" },
    [short]: { marginTop: "12px" },
  },
});
export const rarity = style({
  display: "grid",
  justifyItems: "center",
  gap: "7px",
});
export const rarityLabel = style({
  color: t.ink.muted,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
});

export const controls = style([pane, { gap: "18px" }]);

export const names = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 116px",
  gap: "12px",
});

export const section = style({ display: "grid", gap: "10px", minWidth: 0 });
export const sectionLabel = style({
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
});

/** Upload and the built-in symbols are one row of equal tiles. */
export const symbols = style({
  display: "grid",
  gridTemplateColumns: "repeat(5, minmax(0, 1fr))",
  gap: "8px",
});
globalStyle(`${symbols} > button`, {
  height: "54px",
  borderRadius: t.radius.md,
  borderColor: t.color.edge,
  backgroundColor: t.glass.recessed,
  color: t.ink.secondary,
});
globalStyle(`${symbols} > button:hover`, {
  borderColor: t.color.goldEdge,
  color: t.ink.primary,
});
globalStyle(`${symbols} > button[data-selected="true"]`, {
  borderColor: t.ink.gold,
  backgroundColor: t.status.warningFill,
  color: t.ink.goldBright,
});
globalStyle(`${symbols} > button:focus-visible`, {
  outline: `${t.ring.line} solid ${t.color.focus}`,
  outlineOffset: t.ring.offset,
});

/** Rules the set carries, as ruled lines in one well. */
export const rules = style({
  maxHeight: "172px",
  overflowY: "auto",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  background: t.glass.recessed,
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});
export const rule = style([
  dividerBottom,
  {
    display: "flex",
    alignItems: "flex-start",
    justifyContent: "space-between",
    gap: "8px",
    padding: "8px 8px 8px 14px",
    selectors: { "&:last-child::after": { display: "none" } },
  },
]);
export const ruleText = style({
  flex: 1,
  minWidth: 0,
  paddingBlock: "3px",
  color: t.ink.primary,
  font: `400 ${t.type.xs}/1.45 ${t.font.mono}`,
  overflowWrap: "anywhere",
});
export const ruleKind = style({ marginRight: "10px", color: t.ink.gold });
export const removeRule = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  width: "28px",
  height: "28px",
  padding: 0,
  border: 0,
  borderRadius: t.radius.sm,
  background: "transparent",
  color: t.ink.muted,
  cursor: "pointer",
  "@media": { "(pointer: coarse)": { width: "44PX", height: "44PX" } },
  selectors: {
    "&:hover": { color: t.ink.primary, background: t.chrome.hover },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: "-2px",
    },
  },
});

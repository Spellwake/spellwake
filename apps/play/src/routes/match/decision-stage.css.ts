import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTop,
} from "@spellwake/ui/tokens";
import { dividerTokens } from "@spellwake/ui/dividers";
import { glassEdge, navigationGlass } from "../../components/shell/glass.css";

const narrow = "(max-width: 660px) and (orientation: portrait)";
const short = "(max-height: 520px) and (orientation: landscape)";
const gold = t.ink.gold;
const goldBright = t.ink.goldBright;
const goldTint = `color-mix(in srgb, ${t.ink.gold} 16%, ${t.glass.elevated})`;
const goldHalo = `inset 0 0 0 1PX color-mix(in srgb, ${t.ink.goldBright} 45%, transparent), 0 0 18px color-mix(in srgb, ${t.ink.gold} 22%, transparent)`;
const text = `500 clamp(${t.type.md}, 2.15dvh, ${t.type.lg})/1.35 ${t.font.face}`;

export const stage = style({
  position: "fixed",
  pointerEvents: "auto",
  textAlign: "left",
  inset: 0,
  width: "100%",
  height: "100dvh",
  maxWidth: "none",
  maxHeight: "none",
  border: 0,
  padding: 0,
  margin: 0,
  color: t.ink.ivory,
  background: "transparent",
  overflow: "hidden",
  overscrollBehavior: "contain",
  selectors: {
    "&::backdrop": { background: "transparent" },
    "&[data-decision-stage]::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      zIndex: -1,
      background: `linear-gradient(${t.glass.panel}, ${t.glass.control} 45%, ${t.glass.panel} 95%)`,
    },
    '&[data-physical-cards="true"]::before': {
      background: "transparent",
    },
    '&[data-peeking="true"]': { pointerEvents: "none", zIndex: 40 },
    '&[data-peeking="true"]::before': { opacity: 0 },
  },
});
globalStyle(`${stage}[data-dragging="true"], ${stage}[data-dragging="true"] *`, {
  cursor: "grabbing !important",
});

export const vaultShell = style({
  height: "100%",
  width: "100%",
  boxSizing: "border-box",
  display: "grid",
  placeItems: "center",
  padding: "max(72PX, 8dvh) 3vw max(28PX, 5dvh)",
  selectors: {
    '&[aria-hidden="true"]': { visibility: "hidden", opacity: 0 },
  },
  "@media": {
    [narrow]: {
      padding:
        "calc(96PX + env(safe-area-inset-top)) 3vw max(16PX, env(safe-area-inset-bottom))",
    },
  },
});

export const vaultCard = style({
  ...navigationGlass,
  position: "relative",
  width: "min(92vw, 520PX)",
  maxHeight: "min(80dvh, 640PX)",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "16PX",
  padding: "24PX 24PX 20PX",
  borderRadius: t.radius.xl,
  border: `1PX solid ${glassEdge}`,
  boxShadow: t.shadow.modal,
  color: t.ink.ivory,
  overflow: "hidden",
  "::before": {
    content: '""',
    position: "absolute",
    top: 0,
    left: "18%",
    right: "18%",
    height: "1PX",
    background: dividerTokens.cutAccentX,
    pointerEvents: "none",
  },
  "@media": {
    [narrow]: { padding: "18PX 16PX 16PX", gap: "12PX" },
  },
});

export const vaultHeader = style([
  dividerBottom,
  {
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    gap: "4PX",
    paddingBottom: "14PX",
    textAlign: "center",
    flexShrink: 0,
  },
]);

export const vaultEyebrow = style({
  margin: 0,
  font: `600 ${t.type.xs}/1.2 ${t.font.display}`,
  letterSpacing: "0.14em",
  textTransform: "uppercase",
  color: gold,
});

export const vaultTitle = style({
  margin: 0,
  font: `600 clamp(${t.type.xl}, 3.1dvh, ${t.type.hero})/1.18 ${t.font.display}`,
  color: t.ink.ivory,
  textWrap: "balance",
  overflowWrap: "anywhere",
});

export const vaultBody = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  display: "flex",
  flexDirection: "column",
  gap: "12PX",
  padding: "6PX",
});

export const vaultFooter = style([
  dividerTop,
  {
    display: "flex",
    justifyContent: "center",
    alignItems: "center",
    gap: "10PX",
    paddingTop: "14PX",
    flexShrink: 0,
  },
]);

export const sideShell = style({
  height: "100%",
  width: "100%",
  boxSizing: "border-box",
  display: "grid",
  placeItems: "center",
  padding: "max(72PX, 8dvh) 3vw max(28PX, 5dvh)",
  selectors: {
    '&[aria-hidden="true"]': { visibility: "hidden", opacity: 0 },
  },
});

export const sideGrid = style({
  width: "min(94vw, 1140PX)",
  display: "grid",
  alignItems: "center",
  justifyContent: "center",
  gridTemplateColumns: "minmax(220PX, 36%) minmax(0, 520PX)",
  gap: "clamp(20PX, 4vw, 56PX)",
  "@media": {
    [narrow]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "12PX",
    },
  },
});

export const choicePanel = style([
  vaultCard,
  {
    width: "100%",
    maxHeight: "min(76dvh, 600PX)",
  },
]);

export const content = style({
  height: "100%",
  boxSizing: "border-box",
  display: "grid",
  gridTemplateRows: `auto minmax(0, 1fr) ${t.size.control}`,
  alignItems: "center",
  justifyItems: "center",
  gap: "1.6dvh",
  padding: "max(114PX, 12.5dvh) 3vw max(36PX, 6.5dvh)",
  color: t.ink.ivory,
  font: `500 clamp(${t.type.lg},2.75dvh,${t.type.hero})/1.35 ${t.font.face}`,
  selectors: {
    '&[data-has-toolbar="true"]': {
      gridTemplateRows: `auto auto minmax(0, 1fr) ${t.size.control}`,
    },
    '&[aria-hidden="true"]': { visibility: "hidden", opacity: 0 },
  },
  "@media": {
    [narrow]: {
      padding:
        "calc(116PX + env(safe-area-inset-top)) 3vw max(12PX,env(safe-area-inset-bottom))",
      gap: "1.25dvh",
      gridTemplateRows: "auto minmax(0,1fr) max(44PX, 6dvh)",
      selectors: {
        '&[data-has-toolbar="true"]': {
          gridTemplateRows: "auto auto minmax(0,1fr) max(44PX, 6dvh)",
        },
      },
    },
    [short]: {
      padding: "3dvh 3vw",
      gap: "1dvh",
      gridTemplateRows: "auto minmax(0,1fr) 42PX",
      selectors: {
        '&[data-has-toolbar="true"]': {
          gridTemplateRows: "auto auto minmax(0,1fr) 42PX",
        },
      },
    },
  },
});
export const toolbar = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "center",
  gap: t.space.sm,
  maxWidth: "min(92vw, 720PX)",
  width: "100%",
  zIndex: 2,
});
export const heading = style({
  margin: 0,
  textAlign: "center",
  font: `600 min(calc(${t.type.hero} * 2.1), 5.6dvh, 5.2vw)/1.08 ${t.font.display}`,
  color: t.ink.ivory,
  maxWidth: "65vw",
  textWrap: "balance",
  overflowWrap: "anywhere",
  selectors: {
    "&[data-long=true]": {
      fontSize: `clamp(${t.type.xl},3.6vw,min(4.2dvh,calc(${t.type.hero} * 1.45)))`,
    },
  },
  "@media": {
    [short]: { maxWidth: "56vw" },
    [narrow]: { fontSize: t.type.hero, maxWidth: "94vw" },
  },
});
export const comparison = style({
  width: "min(94vw, 125dvh, 1260PX)",
  height: "100%",
  minHeight: 0,
  display: "grid",
  alignItems: "center",
  justifyContent: "center",
  gridTemplateColumns: "32.5% minmax(0, min(62.5%, 520PX))",
  gap: "5%",
  selectors: {
    "&[data-has-card=false]": {
      width: "min(94vw,76dvh,760PX)",
      gridTemplateColumns: "minmax(0,1fr)",
    },
    "&[data-wide=true]": {
      width: "min(94vw,154dvh,1680PX)",
      display: "flex",
      alignItems: "stretch",
      gap: "2dvh",
    },
  },
  "@media": {
    [short]: {
      width: "min(94vw,175dvh)",
      gridTemplateColumns: "26% minmax(0,1fr)",
      selectors: { "&[data-has-card=false]": { width: "min(94vw,110dvh)" } },
    },
    [narrow]: {
      gridTemplateColumns: "minmax(0,1fr)",
      gap: "1dvh",
      selectors: {
        "&[data-has-card=true]": { gridTemplateRows: "auto minmax(0,1fr)" },
        "&[data-wide=true]": { flexDirection: "column", overflowY: "auto" },
      },
    },
  },
});
export const card = style({
  width: "min(100%,40.3dvh)",
  aspectRatio: "5 / 7",
  justifySelf: "center",
  pointerEvents: "none",
  userSelect: "none",
  "@media": {
    [narrow]: {
      width: "min(43vw,20dvh)",
    },
    [short]: { width: "min(100%,44dvh)" },
  },
});
// Symbols are printed barely taller than the capitals beside them. This size and
// drop center them on the cap height, so they sit in the line of text.
export const mana = style({
  display: "inline-block",
  width: "1.05em",
  height: "1.05em",
  marginInline: "0.04em",
  verticalAlign: "-0.17em",
});
export const numericMana = style({
  display: "inline-grid",
  placeItems: "center",
  // 1.05em of the surrounding text, like the drawn symbols.
  minWidth: "1.46em",
  height: "1.46em",
  marginInline: "0.055em",
  padding: "0 0.2em 0.1em",
  boxSizing: "border-box",
  borderRadius: t.radius.pill,
  color: t.ink.inverse,
  background: t.ink.ivory,
  fontSize: "0.72em",
  fontWeight: 700,
  lineHeight: 1,
  // An inline grid aligns by its numeral. Lift it to share the symbols' center.
  verticalAlign: "0.13em",
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});
export const sourceName = style({
  margin: 0,
  color: t.ink.secondary,
  font: `500 ${t.type.xl}/1.3 ${t.font.display}`,
  textAlign: "center",
});
export const option = style({
  flex: "none",
  display: "flex",
  alignItems: "center",
  borderRadius: t.radius.lg,
  border: `1PX solid ${t.glass.border}`,
  background: t.glass.recessed,
  transition: "border-color 140ms ease, background 140ms ease, box-shadow 140ms ease",
  selectors: {
    '&[data-picked="true"]': {
      background: goldTint,
      borderColor: goldBright,
      boxShadow: goldHalo,
    },
    '&:not([data-picked="true"]):has(button:enabled:hover)': {
      background: t.chrome.hover,
      borderColor: t.chrome.selectedBorder,
    },
    "&:has(:focus-visible)": {
      outline: `2PX solid ${t.color.focus}`,
      outlineOffset: "2PX",
    },
  },
});
export const effect = style({
  appearance: "none",
  border: 0,
  borderRadius: "inherit",
  background: "transparent",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: t.space.sm,
  color: t.ink.primary,
  font: text,
  padding: "13PX 16PX",
  minHeight: "52PX",
  textAlign: "left",
  overflowWrap: "anywhere",
  flex: 1,
  minWidth: 0,
  cursor: "pointer",
  selectors: {
    [`${option}[data-repeat="true"] &`]: { paddingRight: t.space.sm },
    [`${comparison}[data-many="true"] &`]: {
      minHeight: "46PX",
      padding: "10PX 14PX",
      fontSize: `clamp(${t.type.md}, 2dvh, ${t.type.lg})`,
    },
    "&:disabled": { cursor: "default", color: t.ink.muted },
    [`${option}[data-picked="true"] &:disabled`]: { color: t.ink.primary },
    "&:focus-visible": { outline: "none" },
  },
  "@media": {
    [narrow]: {
      padding: t.space.md,
      fontSize: t.type.md,
      minHeight: "48PX",
      selectors: {
        [`${comparison}[data-many="true"] &`]: {
          minHeight: "44PX",
          fontSize: t.type.md,
          padding: t.space.sm,
        },
      },
    },
    [short]: { padding: t.space.sm, minHeight: "38PX" },
  },
});
globalStyle(`${effect} > svg`, { flexShrink: 0, width: "1em", color: goldBright });
globalStyle(`${option}[data-picked="false"] ${effect} > svg`, {
  visibility: "hidden",
});
/** Keeps the dialog's height while typing narrows a long list. */
export const filteredChoices = style({
  display: "flex",
  flexDirection: "column",
  gap: "6PX",
  minHeight: "min(44dvh, 350PX)",
});
globalStyle(`${filteredChoices} ${effect}`, {
  minHeight: "44PX",
  padding: "9PX 14PX",
});
export const filterField = style({ width: "100%" });
export const reason = style({
  display: "block",
  fontSize: "0.82em",
  color: t.ink.muted,
  marginTop: t.space.xs,
});
export const stepperWrap = style({
  marginRight: "12PX",
  flex: "none",
  display: "flex",
  alignItems: "center",
  alignSelf: "center",
});

export const actions = style({
  display: "flex",
  justifyContent: "center",
  height: "44PX",
  alignItems: "stretch",
  gap: "10px",
  selectors: {
    "&[data-reversible]": {
      height: "44PX",
      gap: "8PX",
    },
  },
});
globalStyle(`${actions}[data-reversible] > button:last-child:not(:first-child)`, {
  width: "auto",
  aspectRatio: "1",
  padding: 0,
});
globalStyle(`${actions} > button`, {
  height: "100%",
  paddingInline: "22px",
  fontSize: t.type.md,
});
export const next = style({
  selectors: {
    "&&": {
      minWidth: "148px",
      background: t.ink.ivory,
      color: t.ink.inverse,
      borderRadius: t.radius.pill,
    },
    "&&:enabled:hover": { background: t.ink.ivoryHover },
    "&&:disabled": {
      opacity: 1,
      ...navigationGlass,
      border: `1PX solid ${glassEdge}`,
      color: t.ink.muted,
      boxShadow: t.shadow.card,
      cursor: "default",
    },
  },
});
export const cancel = style({
  selectors: {
    "&&": {
      ...navigationGlass,
      color: t.ink.ivory,
      border: `1PX solid ${glassEdge}`,
      borderRadius: t.radius.pill,
      boxShadow: t.shadow.card,
      minWidth: "120PX",
    },
    "&&:enabled:hover": {
      background: t.chrome.hover,
      borderColor: t.chrome.selectedBorder,
    },
  },
});
export const peek = style({
  selectors: {
    "&&": {
      pointerEvents: "auto",
      position: "absolute",
      top: "calc(max(16px, env(safe-area-inset-top)) + 68px)",
      right: "max(2vw, env(safe-area-inset-right))",
      background: t.glass.elevated,
      fontFamily: t.font.display,
      fontSize: t.type.sm,
      paddingInline: t.space.md,
      height: "36PX",
    },
  },
  "@media": {
    [narrow]: {
      selectors: { "&&": {
        top: "calc(64PX + env(safe-area-inset-top))",
        right: "max(12PX,env(safe-area-inset-right))",
        height: "44PX",
      } },
    },
    [short]: {
      selectors: {
        "&&": {
          top: "calc(56PX + env(safe-area-inset-top))",
          right: "max(12PX,env(safe-area-inset-right))",
          fontSize: t.type.md,
          paddingInline: t.space.md,
        },
      },
    },
  },
});

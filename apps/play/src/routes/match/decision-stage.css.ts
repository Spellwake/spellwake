import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

const narrow = "(max-width: 660px) and (orientation: portrait)";
const short = "(max-height: 520px) and (orientation: landscape)";
const blue = t.status.infoInk;
const halo = `inset 0 0 22px ${t.status.infoBorder}, 0 0 15px ${t.status.infoBorder}`;
const text = `500 clamp(${t.type.lg}, 2.95dvh, calc(${t.type.hero} * 1.1))/1.28 ${t.font.face}`;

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

export const content = style({
  height: "100%",
  boxSizing: "border-box",
  display: "grid",
  gridTemplateRows: "minmax(0, 1fr) minmax(0, 57dvh) max(44PX, 7.65dvh)",
  alignItems: "center",
  justifyItems: "center",
  gap: "2.5dvh",
  padding: "10dvh 3vw 9.5dvh",
  color: t.ink.ivory,
  font: `500 clamp(${t.type.lg},2.75dvh,${t.type.hero})/1.35 ${t.font.face}`,
  selectors: { '&[aria-hidden="true"]': { visibility: "hidden", opacity: 0 } },
  "@media": {
    [narrow]: {
      padding:
        "calc(116PX + env(safe-area-inset-top)) 3vw max(12PX,env(safe-area-inset-bottom))",
      gap: "1.25dvh",
      gridTemplateRows: "auto minmax(0,1fr) max(44PX, 6dvh)",
    },
    [short]: {
      padding: "3dvh 3vw",
      gap: "1dvh",
      gridTemplateRows: "auto minmax(0,1fr) 42PX",
    },
  },
});
export const heading = style({
  margin: 0,
  textAlign: "center",
  font: `600 min(calc(${t.type.hero} * 2.4), 6.7dvh, 6vw)/1.05 ${t.font.display}`,
  color: t.ink.ivory,
  maxWidth: "65vw",
  textWrap: "balance",
  overflowWrap: "anywhere",
  selectors: {
    "&[data-long=true]": {
      fontSize: `clamp(${t.type.xl},4vw,min(4.8dvh,calc(${t.type.hero} * 1.6)))`,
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
  justifySelf: "center",
  filter: "drop-shadow(0 8PX 15PX rgba(0,0,0,.5))",
  pointerEvents: "none",
  userSelect: "none",
  "@media": {
    [narrow]: {
      width: "min(43vw,20dvh)",
      selectors: {
        [`${comparison}[data-many=true] &`]: { width: "min(39vw,16dvh)" },
      },
    },
    [short]: { width: "min(100%,44dvh)" },
  },
});
export const scroll = style({
  minWidth: 0,
  minHeight: 0,
  maxHeight: "100%",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "1.65dvh",
  padding: "1.5dvh",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  overflowWrap: "anywhere",
  selectors: {
    [`${comparison}[data-many=true] &`]: {
      gap: "1.1dvh",
      paddingBlock: "1dvh",
    },
  },
  "@media": { [narrow]: { fontSize: t.type.xl } },
});
globalStyle(`${scroll} > *`, { flexShrink: 0, minWidth: 0 });
export const mana = style({
  display: "inline-block",
  width: "1.14em",
  height: "1.14em",
  verticalAlign: "-0.15em",
});
export const numericMana = style({
  display: "inline-grid",
  placeItems: "center",
  minWidth: "1.55em",
  height: "1.55em",
  paddingInline: "0.2em",
  boxSizing: "border-box",
  borderRadius: t.radius.pill,
  color: t.ink.inverse,
  background: t.ink.ivory,
  fontSize: "0.8em",
  fontWeight: 700,
  lineHeight: 1,
  verticalAlign: "middle",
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
  borderRadius: t.radius.xl,
  border: `1PX solid ${t.chrome.selectedBorder}`,
  background: t.glass.control,
  selectors: {
    '&[data-picked="true"]': {
      background: `linear-gradient(${t.status.infoFill},${t.status.infoFill}),${t.glass.elevated}`,
      borderColor: blue,
      boxShadow: halo,
    },
    '&:not([data-picked="true"]):has(button:enabled:hover)': {
      background: t.chrome.hover,
      borderColor: t.ink.muted,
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
  padding: "1.6dvh 3dvh",
  minHeight: "max(44PX, 9dvh)",
  textAlign: "left",
  overflowWrap: "anywhere",
  flex: 1,
  minWidth: 0,
  cursor: "pointer",
  selectors: {
    [`${option}[data-repeat="true"] &`]: { paddingRight: t.space.sm },
    [`${comparison}[data-many="true"] &`]: {
      minHeight: "max(44PX, 7dvh)",
      padding: "0.85dvh 2.35dvh",
      fontSize: `clamp(${t.type.lg}, 2.4dvh, ${t.type.display})`,
    },
    "&:disabled": { cursor: "default", color: t.ink.muted },
    [`${option}[data-picked="true"] &:disabled`]: { color: t.ink.primary },
    "&:focus-visible": { outline: `2PX solid ${t.color.focus}`, outlineOffset: "-2PX" },
  },
  "@media": {
    [narrow]: {
      padding: t.space.md,
      fontSize: t.type.xl,
      minHeight: "52PX",
      selectors: {
        [`${comparison}[data-many="true"] &`]: {
          minHeight: "44PX",
          fontSize: t.type.xl,
          padding: t.space.sm,
        },
      },
    },
    [short]: { padding: t.space.sm, minHeight: "38PX" },
  },
});
globalStyle(`${effect} > svg`, { flexShrink: 0, width: "1em" });
globalStyle(`${option}[data-picked="false"] ${effect} > svg`, {
  visibility: "hidden",
});
export const reason = style({
  display: "block",
  fontSize: "0.8em",
  marginTop: t.space.xs,
});
export const stepper = style({
  marginRight: "1.8dvh",
  flex: "none",
  display: "flex",
  alignItems: "center",
  alignSelf: "center",
  textAlign: "center",
  borderRadius: t.radius.lg,
  background: t.glass.recessed,
  border: `1PX solid ${t.chrome.selectedBorder}`,
  font: text,
  fontVariantNumeric: "tabular-nums",
});
globalStyle(`${stepper} > span`, {
  minWidth: "1.8em",
  lineHeight: "1.55",
  borderInline: `1PX solid ${t.chrome.selectedBorder}`,
});
globalStyle(`${stepper} button`, {
  display: "grid",
  placeItems: "center",
  width: "max(32PX, 1.65em)",
  height: "max(32PX, 1.65em)",
  border: 0,
  background: "transparent",
  borderRadius: t.radius.md,
  color: t.ink.primary,
  cursor: "pointer",
  font: "inherit",
});
globalStyle(`${stepper} button:disabled`, { opacity: 0.38, cursor: "default" });
globalStyle(
  `${stepper} button:focus-visible, ${stepper} button:enabled:hover`,
  { background: t.status.infoFill, outline: `1PX solid ${blue}` },
);
globalStyle(`${stepper} svg`, { width: "0.9em", height: "0.9em" });

export const actions = style({
  display: "flex",
  justifyContent: "center",
  height: "100%",
  alignItems: "stretch",
  gap: "3dvh",
  selectors: {
    "&[data-reversible]": {
      height: "min(100%,54PX)",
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
  fontSize: `clamp(${t.type.lg},2.96dvh,${t.type.hero})`,
});
export const next = style({
  selectors: {
    "&&": {
      width: "min(42vw, max(144PX,28dvh))",
      background: t.ink.ivory,
      color: t.ink.inverse,
      borderRadius: t.radius.pill,
    },
    "&&:enabled:hover": { background: t.ink.ivoryHover },
    "&&:disabled": {
      opacity: 1,
      background: t.ink.muted,
      color: t.ink.inverse,
      cursor: "default",
    },
  },
});
export const cancel = style({
  selectors: {
    "&&": {
      background: "transparent",
      color: t.ink.ivory,
      borderColor: "transparent",
      boxShadow: "none",
      minWidth: "min(28vw,17dvh)",
    },
    "&&:enabled:hover": { background: t.chrome.hover },
  },
});
export const peek = style({
  selectors: {
    "&&": {
      pointerEvents: "auto",
      position: "absolute",
      top: "max(16px, env(safe-area-inset-top))",
      right: "calc(max(2vw, env(safe-area-inset-right)) + 152px)",
      background: t.glass.elevated,
      fontFamily: t.font.display,
      fontSize: t.type.lg,
      paddingInline: t.space.xl,
      height: "max(36PX, 4.6dvh)",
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

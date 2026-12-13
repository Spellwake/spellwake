import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

const narrow = "(max-width: 660px) and (orientation: portrait)";
const short = "(max-height: 520px) and (orientation: landscape)";
const blue = t.status.infoInk;
const halo = `inset 0 0 22px ${t.status.infoBorder}, 0 0 15px ${t.status.infoBorder}`;
const text = `500 clamp(${t.type.lg}, 3.15dvh, calc(${t.type.hero} * 1.1))/1.28 ${t.font.face}`;

export const stage = style({
  position: "fixed",
  inset: 0,
  width: "100%",
  height: "100dvh",
  maxWidth: "none",
  maxHeight: "none",
  border: 0,
  padding: 0,
  margin: 0,
  color: t.ink.ivory,
  background: `linear-gradient(transparent 0%, ${t.glass.recessed} 9%, ${t.glass.panel} 19%, ${t.glass.panel} 100%)`,
  overflow: "hidden",
  overscrollBehavior: "contain",
  selectors: {
    "&::backdrop": { background: "transparent" },
    '&[data-peeking="true"]': { background: "transparent" },
  },
});

export const content = style({
  height: "100%",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "4dvh",
  padding: "12dvh 4vw 6dvh",
  selectors: { '&[aria-hidden="true"]': { visibility: "hidden" } },
  "@media": {
    [short]: { padding: "12dvh 4vw 3dvh", gap: "2dvh" },
    [narrow]: {
      padding: "calc(232px + env(safe-area-inset-top)) 3vw 3dvh",
      gap: "2dvh",
    },
  },
});

export const heading = style({
  margin: 0,
  textAlign: "center",
  font: `600 min(calc(${t.type.hero} * 2.5), 7.6dvh, 6vw)/1.1 ${t.font.display}`,
  color: t.ink.ivory,
  maxWidth: "75vw",
  textWrap: "balance",
  "@media": {
    [short]: { maxWidth: "56vw" },
    [narrow]: { fontSize: t.type.hero, maxWidth: "95vw" },
  },
});

export const comparison = style({
  minHeight: 0,
  width: "min(92vw, 112dvh, 1160PX)",
  display: "grid",
  gridTemplateColumns: "37% minmax(0, 1fr)",
  gap: "3.5%",
  alignItems: "center",
  selectors: {
    '&[data-has-card="false"]': {
      gridTemplateColumns: "minmax(0, 1fr)",
      width: "min(92vw, 74dvh, 720PX)",
    },
  },
  "@media": {
    [short]: {
      width: "min(92vw, 167dvh)",
      gridTemplateColumns: "26% minmax(0, 1fr)",
    },
    [narrow]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "1.5dvh",
      selectors: {
        '&[data-has-card="true"]': { gridTemplateRows: "auto minmax(0, 1fr)" },
        '&[data-has-card="true"][data-multi="true"]': { flex: 1 },
      },
    },
  },
});

export const card = style({
  width: "100%",
  justifySelf: "center",
  filter: "drop-shadow(0 8PX 15PX rgba(0,0,0,.5))",
  pointerEvents: "none",
  userSelect: "none",
  "@media": {
    [narrow]: {
      width: "min(45vw, 21dvh)",
      selectors: {
        [`${comparison}[data-many="true"] &`]: { width: "min(41vw, 16dvh)" },
      },
    },
    [short]: { width: "min(100%, 37dvh)" },
  },
});

export const right = style({
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  minHeight: 0,
  maxHeight: "min(100%, 57dvh)",
  selectors: {
    [`${comparison}[data-multi="true"] &`]: { height: "57dvh" },
  },
  "@media": {
    [narrow]: {
      maxHeight: "100%",
      selectors: {
        [`${comparison}[data-multi="true"][data-has-card="true"] &`]: {
          height: "100%",
        },
      },
    },
    [short]: {
      maxHeight: "72dvh",
      selectors: {
        [`${comparison}[data-multi="true"] &`]: { height: "72dvh" },
      },
    },
  },
});
export const scroll = style({
  display: "flex",
  flexDirection: "column",
  gap: "clamp(8PX, 2dvh, 22PX)",
  padding: "1.6dvh",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  selectors: {
    [`${comparison}[data-multi="true"] &`]: { flex: 1 },
    [`${comparison}[data-many="true"] &`]: {
      gap: "1dvh",
      paddingBlock: "1dvh",
    },
  },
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
      background: `linear-gradient(${t.chrome.selected},${t.chrome.selected}),${t.glass.elevated}`,
      borderColor: t.ink.ivory,
    },
    "&:has(button:enabled:hover), &:has(button:focus-visible)": {
      background: `linear-gradient(${t.status.infoFill},${t.status.infoFill}),${t.glass.elevated}`,
      borderColor: blue,
      boxShadow: halo,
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
  padding: "1.8dvh 3.8dvh",
  minHeight: "max(44PX, 11.9dvh)",
  textAlign: "left",
  overflowWrap: "anywhere",
  flex: 1,
  minWidth: 0,
  cursor: "pointer",
  selectors: {
    [`${comparison}[data-multi="true"] &`]: { minHeight: "max(44PX, 9dvh)" },
    [`${option}[data-repeat="true"] &`]: { paddingRight: t.space.sm },
    [`${comparison}[data-many="true"] &`]: {
      minHeight: "max(44PX, 7dvh)",
      padding: "0.85dvh 2.35dvh",
      fontSize: `clamp(${t.type.lg}, 2.4dvh, ${t.type.display})`,
    },
    "&:disabled": { cursor: "default", color: t.ink.muted },
    [`${option}[data-picked="true"] &:disabled`]: { color: t.ink.primary },
    "&:focus-visible": { outline: `1PX solid ${blue}`, outlineOffset: "-2PX" },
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
export const order = style({
  listStyle: "none",
  display: "grid",
  gap: t.space.xs,
  margin: "1dvh 0 0",
  padding: "0 0 0 0.35em",
  font: `500 clamp(${t.type.md}, 2.8dvh, ${t.type.hero})/1.4 ${t.font.display}`,
  overflowWrap: "anywhere",
  selectors: {
    [`${comparison}[data-many="true"] &`]: {
      marginTop: 0,
      fontSize: `clamp(${t.type.md}, 2dvh, ${t.type.xl})`,
    },
  },
  "@media": { [narrow]: { fontSize: t.type.lg } },
});
globalStyle(`${order} li`, {
  display: "flex",
  gap: t.space.md,
  alignItems: "baseline",
});
globalStyle(`${order} span`, {
  flex: "none",
  borderRadius: t.radius.pill,
  textAlign: "center",
  width: "1.45em",
  lineHeight: "1.45",
  background: t.ink.ivory,
  color: t.ink.inverse,
  fontSize: "0.85em",
});
export const actions = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: t.space.md,
  paddingInline: "1.6dvh",
  selectors: {
    "&:empty": { display: "none" },
    [`${right} &`]: { marginTop: "2dvh" },
  },
});
globalStyle(`${actions} > button`, {
  flex: "1 1 auto",
  minWidth: "min(29dvh, 25vw)",
  height: "max(40PX, 5.8dvh)",
  fontSize: `clamp(${t.type.lg}, 2.8dvh, ${t.type.hero})`,
});
export const next = style({
  selectors: {
    "&&:enabled": {
      borderColor: blue,
      background: t.glass.elevated,
      boxShadow: halo,
    },
    "&&:enabled:hover": { background: t.status.infoFill },
  },
});
export const peek = style({
  selectors: {
    "&&": {
      position: "absolute",
      top: "11.5dvh",
      right: "max(2vw, env(safe-area-inset-right))",
      background: t.glass.elevated,
      fontFamily: t.font.display,
      fontSize: t.type.lg,
      paddingInline: t.space.xl,
      height: "max(36PX, 4.6dvh)",
    },
  },
  "@media": {
    [narrow]: {
      selectors: { "&&": { top: "calc(174px + env(safe-area-inset-top))" } },
    },
    [short]: {
      selectors: {
        "&&": {
          top: t.space.sm,
          fontSize: t.type.md,
          paddingInline: t.space.md,
        },
      },
    },
  },
});

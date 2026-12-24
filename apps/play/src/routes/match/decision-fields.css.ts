import { style, globalStyle } from "@vanilla-extract/css";
import * as opening from "./opening.css";
import * as stage from "./decision-stage.css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { navigationGlass, glassEdge } from "../../components/shell/glass.css";
const phone = "(max-width:660px) and (orientation:portrait)";
const line = `1PX solid ${t.glass.border}`;
const blue = t.status.infoInk;
const panel = {
  background: t.glass.panel,
  border: line,
  borderRadius: t.radius.xl,
};
export const zone = style({
  ...panel,
  selectors: {
    "&[aria-pressed]": { cursor: "pointer" },
    "&[aria-pressed]:enabled:hover": { borderColor: blue },
    "&[aria-pressed]:focus-visible": { outline: `2PX solid ${blue}`, outlineOffset: "3PX" },
    "&[aria-pressed=true]": {
      borderColor: t.ink.goldBright,
      boxShadow: `inset 0 0 0 2PX ${t.ink.goldBright}`,
    },
    '&[data-physical-zone="true"]': {
      background: "transparent",
      backdropFilter: "none",
      borderColor: `color-mix(in srgb, ${t.glass.border} 65%, transparent)`,
      position: "fixed",
      justifyContent: "space-between",
      overflow: "visible",
      boxSizing: "border-box",
    },
  },
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  padding: "1.5dvh 1vw",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "safe center",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  "@media": { [phone]: { minHeight: "min(210PX,34dvh)" } },
});
export const stackZone = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  padding: "0 20PX 20PX",
  borderRadius: t.radius.lg,
  border: `1PX solid ${glassEdge}`,
  ...navigationGlass,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-start",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  selectors: {
    '&[data-physical-zone="true"]': {
      background: "transparent",
      backdropFilter: "none",
      position: "fixed",
      justifyContent: "space-between",
      overflow: "visible",
      boxSizing: "border-box",
    },
  },
});
export const stackHeader = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  width: "100%",
  padding: "14PX 4PX 4PX",
  gap: "6PX",
  boxSizing: "border-box",
});
export const stackImprint = style({
  display: "flex",
  alignItems: "center",
  gap: "12PX",
  width: "100%",
  paddingLeft: "0.24em",
  boxSizing: "border-box",
  font: `600 ${t.type.lg}/1 ${t.font.display}`,
  letterSpacing: "0.24em",
  textTransform: "uppercase",
  color: t.ink.muted,
  "::before": { content: '""', flex: 1, height: "1PX", background: t.glass.divider },
  "::after": { content: '""', flex: 1, height: "1PX", background: t.glass.divider },
  /* token-allow: subtle debossed letterpress imprint */
  textShadow:
    "0 -1px 1px rgba(0, 0, 0, 0.8), 0 1px 0 rgba(255, 255, 255, 0.06)",
});
export const stackOrderSub = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7PX",
  paddingLeft: "0.18em",
  font: `600 ${t.type.xs}/1 ${t.font.display}`,
  letterSpacing: "0.18em",
  textTransform: "uppercase",
  color: t.ink.muted,
  opacity: 0.86,
  /* token-allow: subtle debossed letterpress imprint matching stack label */
  textShadow:
    "0 -1px 1px rgba(0, 0, 0, 0.8), 0 1px 0 rgba(255, 255, 255, 0.06)",
});
export const stackOrderIcon = style({
  width: "11PX",
  height: "11PX",
  flexShrink: 0,
  color: t.ink.gold,
  opacity: 0.78,
  transform: "translateY(-0.5PX)",
  /* token-allow: subtle debossed imprint matching engraved stack label */
  filter: "drop-shadow(0 -1px 1px rgba(0, 0, 0, 0.8))",
});
export const handZone = style({
  width: "100%",
  minHeight: 0,
  overflowY: "auto",
  overflowX: "hidden",
  display: "flex",
  flexDirection: "column",
  justifyContent: "safe center",
  alignItems: "center",
  gap: "3.8dvh",
  boxSizing: "border-box",
  paddingInline: "1%",
  scrollbarWidth: "thin",
});
globalStyle(`${handZone} > ${opening.hand}`, {
  flexShrink: 0,
  maxWidth: "100%",
  paddingBlock: "1.5dvh 2dvh",
  flexWrap: "wrap",
  "@media": { "(min-aspect-ratio:1/1)": { height: "min(25vw,41dvh)" } },
});
globalStyle(`${handZone} ${opening.face}`, {
  cursor: "pointer",
  overflowWrap: "anywhere",
  minWidth: 0,
  touchAction: "pan-y",
  "@media": {
    "(min-aspect-ratio:1/1)": {
      flexBasis: `max(60PX, min(${opening.spread}, 22dvh, 13.5%))`,
    },
  },
});
globalStyle(`${handZone} ${opening.face}:disabled`, {
  opacity: 0.65,
  cursor: "default",
});
globalStyle(`${handZone} ${opening.face}[aria-pressed=true]`, {
  translate: "0 -6%",
});
export const zoneTitle = style({
  font: `500 clamp(${t.type.lg},3.4dvh,${t.type.hero})/1.25 ${t.font.display}`,
  color: t.ink.ivory,
  textAlign: "center",
  maxWidth: "100%",
});
export const cards = style({
  width: "100%",
  padding: "min(3dvh,4vw) min(1.4dvh,2vw)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "min(1.8dvh,3vw)",
  flexWrap: "wrap",
  boxSizing: "border-box",
});
globalStyle(`${stackZone} > ${cards}`, { marginBlock: "auto" });
export const controls = style({
  display: "flex",
  flexWrap: "wrap",
  gap: t.space.sm,
  justifyContent: "center",
  alignItems: "center",
  maxWidth: "100%",
});
export const orderText = style({
  display: "block",
  textAlign: "left",
  whiteSpace: "pre-line",
  paddingInlineEnd: t.space.lg,
});
export const piece = style({
  ...panel,
  position: "relative",
  appearance: "none",
  boxSizing: "border-box",
  color: t.ink.ivory,
  cursor: "pointer",
  font: `500 clamp(${t.type.lg},2.4dvh,${t.type.xl})/1.24 ${t.font.face}`,
  minHeight: "44PX",
  overflowWrap: "anywhere",
  padding: t.space.md,
  outline: `2PX solid ${blue}`,
  boxShadow: t.shadow.card,
  selectors: {
    "&[data-print=true]": {
      borderRadius: "4.6%",
      width: "min(22dvh,28vw)",
      border: 0,
      padding: 0,
      background: "transparent",
    },
    "&[data-trigger-card=true]": {
      width: "min(27dvh,30vw)",
      outline: `2PX solid ${t.glass.border}`,
      boxShadow: t.shadow.modal,
    },
    "&[aria-pressed=true]": {
      outline: `3PX solid ${t.ink.goldBright}`,
      boxShadow: `0 0 12PX ${t.ink.gold}`,
    },
    "&[data-physical-decision-card]": {
      background: "transparent",
      borderColor: "transparent",
      boxShadow: "none",
      outline: "none",
      padding: 0,
    },
    '&[data-physical-slot="true"]': {
      position: "fixed",
      margin: 0,
      minHeight: 0,
      transformOrigin: "center center",
      transform: "none",
    },
    '&[data-card-cursor="grab"]': { cursor: "grab" },
    '&[data-card-cursor="grabbing"]': { cursor: "grabbing" },
    '&[data-card-cursor="default"]': { cursor: "default" },
    "&:disabled": { opacity: 0.64, cursor: "default", outline: "none" },
    "&:not([data-physical-slot='true']):focus-visible, &:not([data-physical-slot='true']):enabled:hover": {
      transform: "translateY(-1.1dvh) scale(1.055)",
      zIndex: 1,
    },
    "&:focus-visible": { outline: `2PX solid ${t.color.focus}`, outlineOffset: "4PX" },
  },
  "@media": {
    [phone]: {
      selectors: { "&[data-print=true]": { width: "min(12dvh,22vw)" } },
    },
    "(prefers-reduced-motion:no-preference)": {
      transition: "transform 120ms ease-out",
    },
  },
});
globalStyle(`${cards}:has(> :nth-child(7))`, {
  "@media": { "(min-width:661px)": { maxWidth: "84dvh" } },
});
// Fit two rows of a large hand or three cards in a half-width pile.
globalStyle(`${cards}:has(> :nth-child(7)) > ${piece}[data-print=true]`, {
  "@media": { "(min-width:661px)": { width: "min(14.4dvh,12vw)" } },
});
globalStyle(
  `${zone}:is(:has(+ ${zone}), ${zone} + ${zone}) ${cards}:has(> :nth-child(3)) > ${piece}[data-print=true]`,
  {
    "@media": { "(min-width:661px)": { width: "min(19dvh,11.5vw)" } },
  },
);
export const srOnlyName = style({
  position: "absolute",
  width: "1PX",
  height: "1PX",
  overflow: "hidden",
  clip: "rect(0 0 0 0)",
  whiteSpace: "nowrap",
});

export const badge = style({
  "::before": { content: "var(--preview-order, attr(data-position))" },
  position: "absolute",
  left: "-0.6em",
  top: "-0.6em",
  minWidth: "1.65em",
  lineHeight: "1.65",
  fontSize: t.type.lg,
  fontWeight: 700,
  borderRadius: t.radius.pill,
  color: t.ink.inverse,
  background: t.ink.ivory,
});
export const colors = style({
  position: "relative",
  display: "flex",
  justifyContent: "center",
  flexWrap: "wrap",
  alignSelf: "center",
  alignItems: "center",
  maxWidth: "100%",
  background: t.glass.elevated,
  border: line,
  borderRadius: t.radius.pill,
  padding: t.space.sm,
  gap: t.space.sm,
  selectors: {
    "&[data-wheel=true]": {
      width: "min(46dvh,60vw)",
      aspectRatio: "1",
      border: "none",
      background: "transparent",
      padding: 0,
    },
    "&[data-wheel=true]:not(:last-child)": { width: "min(40dvh,60vw)" },
    "&[data-wheel=true]::before": {
      content: "''",
      position: "absolute",
      inset: 0,
      background: t.glass.elevated,
      border: line,
      borderRadius: "50%",
      maskImage: "radial-gradient(circle, transparent 29%, black 30%)",
    },
  },
});
globalStyle(`${colors} button`, {
  display: "grid",
  placeItems: "center",
  width: "min(12dvh,17vw)",
  aspectRatio: "1",
  padding: 0,
  borderRadius: "50%",
  border: 0,
  background: "transparent",
  cursor: "pointer",
  color: "inherit",
  font: "inherit",
});
globalStyle(`${colors}[data-wheel=true] button`, {
  position: "absolute",
  width: "26%",
  transform: "translate(-50%,-50%)",
});
globalStyle(`${colors} button img`, {
  width: "74%",
  height: "auto",
  borderRadius: "50%",
});
globalStyle(`${colors} button[aria-pressed=true] img`, {
  outline: `3PX solid ${blue}`,
  outlineOffset: "3PX",
});
globalStyle(`${colors} button:enabled:hover img`, {
  filter: "brightness(1.16)",
});
export const quantity = style([
  stage.option,
  {
    width: "100%",
    boxSizing: "border-box",
    alignItems: "center",
    justifyContent: "space-between",
    gap: t.space.sm,
    padding: "1.3dvh 2.35dvh",
    minHeight: "max(54PX,9dvh)",
    fontSize: `clamp(${t.type.lg},2.95dvh,${t.type.hero})`,
    "@media": { [phone]: { padding: t.space.sm, fontSize: t.type.lg } },
  },
]);
globalStyle(`${quantity} > [role=group]`, { marginInlineStart: "auto" });
globalStyle(`${quantity} > [role=group] > button`, {
  width: "44PX",
  height: "44PX",
});
globalStyle(`${quantity} > [role=group] > span`, {
  width: "auto",
  minWidth: "3em",
  maxWidth: "24vw",
  overflowWrap: "anywhere",
  height: "auto",
});
globalStyle(`${quantity}:has(input)`, { flexWrap: "wrap" });
export const symbol = style({ width: "max(30PX,5.5dvh)", height: "auto" });
export const total = style({
  display: "flex",
  alignItems: "center",
  gap: t.space.md,
  justifyContent: "center",
  color: t.ink.goldBright,
  fontVariantNumeric: "tabular-nums",
  fontSize: t.type.xl,
  flexWrap: "wrap",
});
globalStyle(`${total} img`, { width: "1.2em", verticalAlign: "middle" });
export const adjust = style({
  display: "flex",
  alignItems: "center",
  fontVariantNumeric: "tabular-nums",
  gap: t.space.sm,
  maxWidth: "100%",
  marginInlineStart: "auto",
});
globalStyle(`${adjust} >button`, {
  width: "max(40PX,6dvh)",
  height: "max(40PX,6dvh)",
  padding: 0,
  borderRadius: t.radius.md,
});
globalStyle(`${adjust} >span`, { textAlign: "center", minWidth: "1.6em" });
globalStyle(`${adjust} > :has(input)`, { width: "min(22vw,15dvh)" });
globalStyle(`${adjust} input`, { textAlign: "center", fontSize: t.type.xl });

globalStyle(`${piece}[data-movable]`, {
  cursor: "grab",
  touchAction: "none",
  userSelect: "none",
});
globalStyle(`${piece}[data-movable] *`, { pointerEvents: "none" });
globalStyle(`${piece}[data-lifted]`, { opacity: 0 });
globalStyle(`${piece}[data-movable][data-shifting]`, {
  transform: "none",
  "@media": {
    "(prefers-reduced-motion:no-preference)": {
      transition: "translate 135ms ease-out",
    },
  },
});
globalStyle(`${zone}[data-drop-target], ${piece}[data-drop-target]`, {
  outline: `3PX solid ${t.ink.goldBright}`,
  outlineOffset: "-3PX",
  boxShadow: t.shadow.panel,
});

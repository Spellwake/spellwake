import { style, globalStyle } from "@vanilla-extract/css";
import { CARD_CURSOR_SELECTORS } from "../cards/card-cursor-selectors";
import * as opening from "./opening.css";
import * as stage from "./decision-stage.css";
import { dividerTokens } from "@spellwake/ui/dividers";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { navigationGlass, glassEdge } from "../../components/shell/glass.css";
const phone = "(max-width:660px) and (orientation:portrait)";
const line = `1PX solid ${t.glass.border}`;
const panel = {
  background: t.glass.panel,
  border: line,
  borderRadius: t.radius.xl,
};
export const zone = style({
  ...panel,
  selectors: {
    '&[data-physical-zone="true"]': {
      background: "transparent",
      backdropFilter: "none",
      borderColor: "transparent",
      boxShadow: "none",
      position: "fixed",
      justifyContent: "space-between",
      overflow: "visible",
      boxSizing: "border-box",
      padding: "12PX 14PX 10PX",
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
      borderColor: "transparent",
      boxShadow: "none",
      position: "fixed",
      justifyContent: "space-between",
      overflow: "visible",
      boxSizing: "border-box",
      padding: "0 16PX 12PX",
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
  "::before": { content: '""', flex: 1, height: "1PX", background: dividerTokens.cutX },
  "::after": { content: '""', flex: 1, height: "1PX", background: dividerTokens.cutX },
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
  outline: `1PX solid ${glassEdge}`,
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
    '&[data-physical-slot="true"]': {
      position: "fixed",
      margin: 0,
      minHeight: 0,
      transformOrigin: "center center",
      transform: "none",
    },
    ...CARD_CURSOR_SELECTORS,
    "&:disabled": { opacity: 0.64, cursor: "default", outline: "none" },
    "&:not([data-physical-slot='true']):focus-visible, &:not([data-physical-slot='true']):enabled:hover": {
      transform: "translateY(-1.1dvh) scale(1.055)",
      zIndex: 1,
    },
    "&:focus-visible": { outline: `2PX solid ${t.color.focus}`, outlineOffset: "4PX" },
    "&[data-physical-decision-card], &[data-physical-decision-card][aria-pressed=true], &[data-physical-decision-card][data-drop-target]": {
      background: "transparent",
      borderColor: "transparent",
      boxShadow: "none",
      outline: "none",
      padding: 0,
    },
    "&[data-physical-decision-card]:focus-visible": {
      background: "transparent",
      borderColor: "transparent",
      boxShadow: "none",
      outline: `2PX solid ${t.color.focus}`,
      outlineOffset: "4PX",
      padding: 0,
    },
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
  display: "flex",
  flexDirection: "column",
  width: "100%",
});
globalStyle(`${colors} button`, {
  position: "relative",
  appearance: "none",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: t.space.sm,
  width: "100%",
  padding: "12PX 14PX",
  border: 0,
  borderRadius: "8PX",
  background: "transparent",
  color: t.ink.ivory,
  fontFamily: t.font.face,
  fontSize: t.type.lg,
  fontWeight: 500,
  textAlign: "left",
  cursor: "pointer",
  transition: "background-color 120ms ease-out",
});
globalStyle(`${colors} button + button::before`, {
  content: '""',
  position: "absolute",
  top: 0,
  left: "10PX",
  right: "10PX",
  height: "1PX",
  background:
    "linear-gradient(90deg, transparent 0%, rgba(248, 234, 204, 0.14) 22%, rgba(248, 234, 204, 0.14) 78%, transparent 100%)",
  pointerEvents: "none",
});
globalStyle(`${colors} button:enabled:hover`, {
  background: "rgba(255, 248, 232, 0.06)",
});
globalStyle(`${colors} button[data-picked="true"]`, {
  background: "rgba(232, 196, 122, 0.14)",
  boxShadow: `inset 0 0 0 1PX ${t.ink.goldBright}`,
});
globalStyle(`${colors} button:focus-visible`, {
  outline: `2PX solid ${t.ink.goldBright}`,
  outlineOffset: "-2PX",
});
export const colorRowLeft = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "12PX",
});
export const colorRowSymbol = style({
  width: "26PX",
  height: "26PX",
  borderRadius: "50%",
  flexShrink: 0,
});
export const colorRowCheck = style({
  color: t.ink.goldBright,
  flexShrink: 0,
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
globalStyle(`${zone}:not([data-physical-zone="true"])[data-drop-target], ${piece}:not([data-physical-decision-card])[data-drop-target]`, {
  outline: `3PX solid ${t.ink.goldBright}`,
  outlineOffset: "-3PX",
  boxShadow: t.shadow.panel,
});
export const zoneScrollBtn = style({
  appearance: "none",
  position: "absolute",
  top: "50%",
  transform: "translateY(-50%)",
  zIndex: 6,
  width: "34PX",
  height: "34PX",
  borderRadius: t.radius.pill,
  border: `1PX solid ${t.glass.border}`,
  background: t.glass.elevated,
  color: t.ink.ivory,
  display: "grid",
  placeItems: "center",
  cursor: "pointer",
  selectors: {
    '&[data-dir="prev"]': { left: "8PX" },
    '&[data-dir="next"]': { right: "8PX" },
    "&:enabled:hover": { borderColor: t.ink.gold, background: t.chrome.hover },
    "&:disabled": { opacity: 0.3, cursor: "default" },
    "&:focus-visible": { outline: `2PX solid ${t.color.focus}`, outlineOffset: "2PX" },
  },
});

import { createVar, globalStyle, keyframes, style } from "@vanilla-extract/css";
import { CARD_CURSOR_SELECTORS } from "../cards/card-cursor-selectors";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { controlMotion, standardMotion } from "@spellwake/ui/motion";
import { glassEdge, navigationGlass } from "../../components/shell/glass.css";
import * as stage from "./decision-stage.css";

const portrait = "(max-aspect-ratio: 1/1)";
const short = "(max-height: 510px)";
const rise = keyframes({ from: { opacity: 0, translate: "0 16px" } });
const hint = keyframes({ from: { opacity: 0, translate: "0 5px" } });
const ease = `cubic-bezier(${controlMotion.ease.join(",")})`;
export const presentation = style([
  stage.stage,
  {
    zIndex: 6,
    pointerEvents: "auto",
    selectors: {
      "&::before": {
        content: '""',
        position: "absolute",
        inset: 0,
        zIndex: -1,
        background: "transparent",
      },
      '&[data-peeking="true"]': {
        pointerEvents: "none",
      },
    },
  },
]);
globalStyle(
  `${presentation}[data-dragging="true"], ${presentation}[data-dragging="true"] *`,
  { cursor: "grabbing !important" },
);
export const focus = style({
  display: "grid",
  gridTemplateRows: "1fr minmax(38dvh, 41dvh) 1fr",
  justifyItems: "center",
  alignItems: "center",
  height: "100%",
  paddingBlock: "0",
  boxSizing: "border-box",
  selectors: {
    '&[aria-hidden="true"]': { visibility: "hidden", opacity: 0 },
    [`${presentation}[data-motion=true] &`]: { transition: "opacity 160ms ease-out, visibility 160ms" },
  },
  "@media": {
    [portrait]: { gridTemplateRows: "1fr 48dvh 1fr" },
    [short]: { gridTemplateRows: "1fr 46dvh 1fr" },
  },
});
export const handSpacer = style({
  width: "100%",
  height: "100%",
  pointerEvents: "none",
});
export const openingHandActions = style({
  position: "relative",
  zIndex: 2,
  alignSelf: "start",
  marginTop: "12px",
  display: "inline-flex",
  flexWrap: "wrap",
  justifyContent: "center",
  alignItems: "center",
  gap: "12px",
  pointerEvents: "auto",
});
globalStyle(`${openingHandActions}[data-over="true"] button`, {
  outline: `3px solid ${t.status.infoInk}`,
  outlineOffset: "3px",
});
const matchDecisionBtn = {
  minWidth: "148px",
  paddingInline: "22px",
  fontSize: t.type.md,
} as const;
export const openingHandBtn = style(matchDecisionBtn);
export const heading = style([
  stage.heading,
  {
    maxWidth: "62vw",
    fontSize: `min(calc(${t.type.hero} * 2.2),6.4dvh,4.7vw)`,
    "@media": {
      [portrait]: { fontSize: t.type.hero, maxWidth: "93vw" },
      [short]: { maxWidth: "52vw", fontSize: `min(5dvh, ${t.type.hero})` },
    },
  },
]);
export const tilt = createVar();
export const sag = createVar();
export const spread = createVar();
const width = `min(${spread}, 25dvh)`;
export const hand = style({
  display: "flex",
  justifyContent: "center",
  width: "100%",
  height: "min(24vw,44dvh)",
  alignItems: "start",
  "@media": {
    [portrait]: {
      width: "min(98vw,64dvh)",
      height: "auto",
      flexWrap: "wrap",
      gap: "1.2dvh 1vw",
    },
  },
});
export const face = style({
  position: "relative",
  top: sag,
  transform: `rotate(${tilt})`,
  transformStyle: "preserve-3d",
  display: "grid",
  placeItems: "center",
  appearance: "none",
  padding: 0,
  border: 0,
  borderRadius: "5% / 3.57%",
  flex: `0 0 ${width}`,
  marginInline: "max(-0.5vw,-0.9dvh)",
  aspectRatio: "5 / 7",
  boxShadow: t.shadow.panel,
  background: t.glass.elevated,
  font: `500 ${t.type.sm}/1.3 ${t.font.display}`,
  color: t.ink.primary,
  pointerEvents: "auto",
  cursor: "pointer",
  userSelect: "none",
  selectors: {
    "&[data-selectable]": {
      cursor: "grab",
      touchAction: "none",
      outline: `3px solid ${t.status.infoInk}`,
    },
    '&[aria-pressed="true"]': {
      outline: `4px solid ${t.ink.goldBright}`,
      boxShadow: `0 0 18px ${t.ink.gold}`,
      zIndex: 1,
    },
    "&:focus-visible": {
      outline: `3px solid ${t.color.focus}`,
      outlineOffset: "3px",
      transform: "translateY(-6%) scale(1.14)",
      zIndex: 2,
    },
    "&[data-physical-decision-card], &[data-physical-decision-card][aria-pressed='true'], &[data-physical-decision-card]:focus-visible, &[data-physical-decision-card][data-selectable]": {
      background: "transparent",
      boxShadow: "none",
      outline: "none",
    },
    ...CARD_CURSOR_SELECTORS,
    "&:disabled": { cursor: "default" },
  },
  "@media": {
    [standardMotion]: { transition: "transform 150ms ease" },
    "(hover: hover) and (pointer: fine)": {
      selectors: {
        "&:hover:not(:disabled)": {
          transform: "translateY(-6%) scale(1.14)",
          zIndex: 3,
        },
      },
    },
    [portrait]: {
      flexBasis: "23%",
      marginInline: 0,
      top: 0,
      transform: "none",
    },
  },
});
globalStyle(`${presentation} > button`, {
  pointerEvents: "auto",
  zIndex: 2,
});
// Keep the actual deal anchored to the library. Let the title follow
// the first card and the buttons settle as the last few cards arrive.
const activeHand = `${presentation}[data-motion=true]`;
globalStyle(`${activeHand} ${heading}`, { animation: `${rise} 300ms ${ease} backwards` });
globalStyle(`${activeHand} :is(${openingHandActions}, ${stage.peek})`, {
  animation: `${rise} 280ms ${ease} 60ms backwards`,
});
globalStyle(`${activeHand}[data-deal=true] ${heading}`, { animationDelay: "260ms" });
globalStyle(`${activeHand}[data-deal=true] :is(${openingHandActions}, ${stage.peek})`, {
  animationDelay: "480ms",
});
export const physicalHandLayer = style({
  position: "fixed",
  inset: 0,
  pointerEvents: "none",
  zIndex: 1,
  selectors: {
    '&[aria-hidden="true"]': {
      visibility: "hidden",
      pointerEvents: "none",
    },
  },
});

export const physicalHitSlot = style({
  position: "absolute",
  appearance: "none",
  padding: 0,
  margin: 0,
  border: 0,
  borderRadius: "5% / 3.57%",
  background: "transparent",
  pointerEvents: "auto",
  transformOrigin: "center center",
  userSelect: "none",
  touchAction: "none",
  cursor: "grab",
  selectors: {
    "&:focus-visible": {
      outline: `3px solid ${t.color.focus}`,
      outlineOffset: "3px",
    },
    ...CARD_CURSOR_SELECTORS,
    "&:disabled": {
      cursor: "default",
    },
  },
});

export const number = style({
  position: "absolute",
  inset: "auto auto 8% 50%",
  translate: "-50% 0",
  display: "grid",
  placeItems: "center",
  width: "36px",
  aspectRatio: "1",
  borderRadius: t.radius.pill,
  background: t.ink.ivory,
  color: t.ink.inverse,
  fontSize: t.type.lg,
  boxShadow: t.shadow.card,
});

export const waiting = style({
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.3 ${t.font.display}`,
  paddingInline: "12px",
  display: "grid",
  alignItems: "center",
  minHeight: "2.6em",
});
export const liveTable = style({ display: "contents" });
export const concealHud = style([liveTable, { visibility: "hidden" }]);
globalStyle(`${concealHud} [data-opening]`, { visibility: "visible" });
globalStyle(`${concealHud} [data-match-table] canvas`, {
  visibility: "visible",
});
export const rollStage = style({
  position: "fixed",
  inset: 0,
  overflow: "clip",
});
export const grabDie = style({
  position: "absolute",
  left: "50%",
  translate: "-50% -50%",
  width: "max(56PX, min(18dvh, 28vw))",
  aspectRatio: "1",
  borderRadius: "50%",
  border: 0,
  padding: 0,
  background: "transparent",
  touchAction: "none",
  cursor: "grab",
  zIndex: 3,
  ":active": { cursor: "grabbing" },
  ":focus-visible": { outline: `2px solid ${t.color.focus}` },
});
// Pointer capture keeps the drag events on the button, but the platform
// can still choose its cursor from whatever is under the moving pointer.
globalStyle(`${rollStage}:has(${grabDie}:active), ${rollStage}:has(${grabDie}:active) *`, {
  cursor: "grabbing",
});
export const throwHint = style({
  font: `500 ${t.type.xs}/1.25 ${t.font.face}`,
  color: t.ink.secondary,
  whiteSpace: "nowrap",
});
export const rollPanel = style({
  position: "absolute",
  inset: "auto 0 max(24px, env(safe-area-inset-bottom))",
  display: "flex",
  justifyContent: "center",
  paddingInline: "16px",
  pointerEvents: "none",
  zIndex: 2,
});
export const rollCard = style({
  pointerEvents: "auto",
  width: "min(480px, 100%)",
  maxWidth: "min(480px, 100%)",
  boxSizing: "border-box",
  padding: "18px 20px",
  borderRadius: t.radius.xl,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  boxShadow: t.shadow.panel,
  color: t.ink.ivory,
  textAlign: "center",
  selectors: {
    '&:has([data-layout="pod"])': {
      width: "min(720px, 100%)",
      maxWidth: "min(720px, 100%)",
    },
  },
});
export const rollPill = style({
  pointerEvents: "auto",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  padding: "14px 20px",
  borderRadius: t.radius.xl,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  boxShadow: t.shadow.panel,
  color: t.ink.ivory,
});
export const rollPromptStack = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "10px",
});
export const rollActionBtn = style(matchDecisionBtn);
export const rollTitle = style({
  margin: 0,
  font: `600 ${t.type.lg}/1.25 ${t.font.display}`,
  color: t.ink.ivory,
  textWrap: "balance",
});
export const rollFocus = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "14px",
});

export const rollWait = style({
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.sm,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
});

export const rollActions = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  alignItems: "stretch",
  gap: "10px",
  width: "100%",
  selectors: {
    '&[data-layout="pod"]': {
      gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
    },
  },
  "@media": {
    "(max-width: 560px)": {
      selectors: {
        '&[data-layout="pod"]': {
          gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
        },
      },
    },
  },
});
export const rollChoiceBtn = style({
  width: "100%",
  minWidth: 0,
  height: "auto",
  minHeight: t.size.control,
  paddingBlock: "8px",
  paddingInline: "14px",
  fontSize: t.type.sm,
  justifyContent: "stretch",
});
export const rollSeatTile = style({
  display: "flex",
  alignItems: "center",
  width: "100%",
  minWidth: 0,
  minHeight: t.size.control,
  boxSizing: "border-box",
  paddingBlock: "8px",
  paddingInline: "14px",
  borderRadius: t.radius.md,
  border: `1px solid ${glassEdge}`,
  background: t.glass.recessed,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  selectors: {
    '&[data-winner="true"]': {
      borderColor: t.ink.gold,
      color: t.ink.goldBright,
    },
    '&[data-chosen="true"]': {
      borderColor: t.ink.ivory,
      color: t.ink.ivory,
    },
  },
});
export const choiceContent = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  width: "100%",
  minWidth: 0,
});
export const choiceLead = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
  flex: "1 1 auto",
  textAlign: "left",
});
export const choiceName = style({
  overflow: "hidden",
  whiteSpace: "normal",
  lineHeight: 1.15,
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
});
export const choiceScore = style({
  fontVariantNumeric: "tabular-nums",
  fontWeight: 700,
  fontSize: t.type.sm,
  opacity: 0.85,
  flexShrink: 0,
  whiteSpace: "nowrap",
});
const rolling = `${rollStage}[data-motion=true]`;
globalStyle(`${rolling} ${throwHint}`, { animation: `${hint} 180ms ${ease} backwards` });
globalStyle(`${rolling} ${rollTitle}`, { animation: `${rise} 240ms ${ease} backwards` });
globalStyle(`${rolling} ${rollActions}`, { animation: `${rise} 240ms ${ease} 60ms backwards` });

export const openingTitle = style({
  position: "relative",
  zIndex: 2,
  alignSelf: "end",
  marginBottom: "12px",
  display: "grid",
  justifyItems: "center",
  gap: "10px",
});
export const reveals = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  maxWidth: "86vw",
  columnGap: "1.5em",
  maxHeight: "10dvh",
  overflowY: "auto",
  pointerEvents: "auto",
});
export const reveal = style({
  border: 0,
  background: "none",
  color: t.ink.secondary,
  font: `500 ${t.type.md}/1.5 ${t.font.display}`,
  cursor: "pointer",
  ":hover": { color: t.ink.primary },
});
globalStyle(`${reveal} strong`, { color: t.ink.goldBright, fontWeight: 500 });

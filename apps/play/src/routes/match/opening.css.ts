import { createVar, globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { controlMotion, standardMotion } from "@spellwake/ui/motion";
import * as stage from "./decision-stage.css";
import * as progress from "./match-progress.css";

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
  gridTemplateRows: "1fr max-content 1fr",
  justifyItems: "center",
  alignItems: "center",
  height: "100%",
  paddingBlock: "3dvh 8dvh",
  boxSizing: "border-box",
  selectors: {
    '&[aria-hidden="true"]': { visibility: "hidden", opacity: 0 },
    [`${presentation}[data-motion=true] &`]: { transition: "opacity 160ms ease-out, visibility 160ms" },
  },
  "@media": {
    [portrait]: { paddingBlock: "22dvh 5dvh" },
    [short]: { paddingBlock: "0 2dvh" },
  },
});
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
export const title = style({
  margin: 0,
  font: `500 ${t.type.hero}/1.15 ${t.font.display}`,
  textWrap: "balance",
  "@media": {
    "(max-width: 700px), (max-height: 510px)": { fontSize: t.type.xl },
  },
});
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
    "&[data-physical-decision-card]": {
      background: "transparent",
      boxShadow: "none",
    },
    '&[data-card-cursor="grab"]': { cursor: "grab" },
    '&[data-card-cursor="grabbing"]': { cursor: "grabbing" },
    '&[data-card-cursor="default"]': { cursor: "default" },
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
globalStyle(`${activeHand} :is(${progress.actions}, ${stage.peek})`, {
  animation: `${rise} 280ms ${ease} 60ms backwards`,
});
globalStyle(`${activeHand}[data-deal=true] ${heading}`, { animationDelay: "260ms" });
globalStyle(`${activeHand}[data-deal=true] :is(${progress.actions}, ${stage.peek})`, {
  animationDelay: "480ms",
});
globalStyle(`${focus} ${progress.actions}`, {
  position: "relative",
  zIndex: 2,
});
globalStyle(`${focus} ${progress.actions} > button`, {
  height: "auto",
  minHeight: "max(44PX,7dvh)",
  whiteSpace: "normal",
});
globalStyle(`${focus} ${progress.actions}[data-over=true] button`, {
  outline: `3px solid ${t.status.infoInk}`,
  outlineOffset: "3px",
});
export const physicalHandLayer = style({
  position: "fixed",
  inset: 0,
  pointerEvents: "none",
  zIndex: 1,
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
    '&[data-card-cursor="grab"]': {
      cursor: "grab",
    },
    '&[data-card-cursor="grabbing"]': {
      cursor: "grabbing",
    },
    '&[data-card-cursor="default"]': {
      cursor: "default",
    },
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
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.primary,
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
  width: "min(400px, 100%)",
  padding: "18px 20px",
  borderRadius: t.radius.xl,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.opaque,
  boxShadow: t.shadow.panel,
  color: t.ink.ivory,
  textAlign: "center",
});
export const rollPill = style({
  pointerEvents: "auto",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  padding: "10px 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.opaque,
  boxShadow: t.shadow.panel,
  color: t.ink.ivory,
});
export const rollPromptRow = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "14px",
});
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
export const results = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "8px",
  width: "100%",
});
export const roll = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  padding: "4px 10px 4px 5px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.recessed,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.secondary,
  overflowWrap: "anywhere",
  selectors: {
    '&[data-winner="true"]': {
      color: t.ink.goldBright,
      borderColor: t.chrome.selectedBorder,
    },
  },
});
export const rollScore = style({
  fontVariantNumeric: "tabular-nums",
  opacity: 0.85,
});

export const rollWait = style({
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.sm,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
});

export const rollActions = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  alignItems: "center",
  gap: "10px",
  width: "100%",
});
export const rollChoiceBtn = style({
  flex: "1 1 0",
  minWidth: "120px",
  selectors: {
    [`${rollActions}[data-pod="true"] &`]: {
      flex: "1 1 calc(50% - 5px)",
      minWidth: "130px",
    },
  },
});
const rolling = `${rollStage}[data-motion=true]`;
globalStyle(`${rolling} ${throwHint}`, { animation: `${hint} 180ms ${ease} backwards` });
globalStyle(`${rolling} ${rollTitle}`, { animation: `${rise} 240ms ${ease} backwards` });
globalStyle(`${rolling} ${results}`, { animation: `${rise} 240ms ${ease} 40ms backwards` });
globalStyle(`${rolling} ${rollActions}`, { animation: `${rise} 240ms ${ease} 70ms backwards` });
export const choiceName = style({
  overflow: "hidden",
  whiteSpace: "normal",
  lineHeight: 1.15,
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
});

export const openingTitle = style({
  position: "relative",
  zIndex: 2,
  display: "grid",
  justifyItems: "center",
  gap: "1.6dvh",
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

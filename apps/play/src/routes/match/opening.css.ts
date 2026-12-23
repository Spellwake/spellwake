import { createVar, globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { controlMotion, standardMotion } from "@spellwake/ui/motion";
import * as stage from "./decision-stage.css";
import * as progress from "./match-progress.css";

const portrait = "(max-aspect-ratio: 1/1)";
const short = "(max-height: 510px)";
const appear = keyframes({ from: { opacity: 0 }, to: { opacity: 1 } });
const rise = keyframes({ from: { opacity: 0, translate: "0 16px" } });
const hint = keyframes({ from: { opacity: 0, translate: "0 5px" } });
const ease = `cubic-bezier(${controlMotion.ease.join(",")})`;
export const presentation = style([
  stage.stage,
  {
    zIndex: 6,
    pointerEvents: "none",
    selectors: {
      "&::before": {
        content: '""',
        position: "absolute",
        inset: 0,
        zIndex: -1,
        background: `linear-gradient(${t.glass.panel}, ${t.glass.control}, ${t.glass.panel}), ${t.glass.recessed}`,
      },
      '&[data-motion="true"]::before': {
        animation: `${appear} 240ms ease-out`,
        transition: "opacity 160ms ease-out",
      },
      '&[data-deal="true"]::before': {
        animationDuration: "560ms",
      },
    },
  },
]);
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
    "&[data-dragging]": {
      cursor: "grabbing",
      zIndex: 4,
      transform: "scale(0.8)",
    },
  },
  "@media": {
    [standardMotion]: { transition: "transform 150ms ease" },
    "(hover: hover) and (pointer: fine)": {
      selectors: {
        "&:hover:not([data-dragging])": {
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
globalStyle(`${presentation} > button`, { pointerEvents: "auto" });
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
globalStyle(`${activeHand}[data-deal=false] ${hand}`, {
  animation: `${rise} 260ms ${ease} 30ms backwards`,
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
export const image = style({
  display: "block",
  width: "100%",
  height: "100%",
  borderRadius: "inherit",
  pointerEvents: "none",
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
  width: "max(48PX, min(16dvh, 26vw))",
  aspectRatio: "1",
  borderRadius: "50%",
  border: 0,
  padding: 0,
  background: "transparent",
  touchAction: "none",
  cursor: "grab",
  zIndex: 1,
  ":active": { cursor: "grabbing" },
  ":focus-visible": { outline: `2px solid ${t.color.focus}` },
});
// Pointer capture keeps the drag events on the button, but the platform
// can still choose its cursor from whatever is under the moving pointer.
globalStyle(`${rollStage}:has(${grabDie}:active), ${rollStage}:has(${grabDie}:active) *`, {
  cursor: "grabbing",
});
export const throwHint = style({
  font: `500 ${t.type.lg}/1.3 ${t.font.face}`,
  color: t.ink.ivory,
});
export const throwButton = style({});
globalStyle(`${throwButton}${throwButton} svg`, {
  width: "30PX",
  height: "30PX",
  flexShrink: 0,
});
export const rollPanel = style({
  position: "absolute",
  inset: "auto 0 0",
  textAlign: "center",
  color: t.ink.ivory,
  background: `linear-gradient(transparent, ${t.glass.panel} 40%)`,
  padding: "7dvh 2vw max(4dvh, env(safe-area-inset-bottom))",
  maxHeight: "48dvh",
  overflowY: "auto",
  "@media": {
    "(max-height: 510px)": { paddingBlock: "3dvh 2dvh" },
  },
});
export const rollFocus = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "min(2dvh, 18px)",
});
export const results = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "4px clamp(12px, 2vw, 40px)",
  font: `500 ${t.type.md}/1.2 ${t.font.display}`,
  "@media": {
    "(max-width: 640px), (max-height: 510px)": { fontSize: t.type.sm },
  },
});
export const roll = style({
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.sm,
  overflowWrap: "anywhere",
  color: t.ink.secondary,
  selectors: {
    '&[data-winner="true"]': { color: t.ink.goldBright },
  },
});

export const rollWait = style({
  display: "inline-flex",
  alignItems: "center",
  gap: t.space.sm,
  color: t.ink.secondary,
  font: `500 ${t.type.md}/1.3 ${t.font.face}`,
});

export const rollActions = style([
  progress.actions,
  {
    minHeight: "max(44PX, 7dvh)",
    alignItems: "center",
    "@media": {
      [portrait]: {
        selectors: {
          '&[data-pod="true"]': {
            minHeight: "calc(max(88PX,14dvh) + 1.25dvh)",
          },
        },
      },
    },
  },
]);
const rolling = `${rollStage}[data-motion=true]`;
globalStyle(`${rolling} ${throwHint}`, { animation: `${hint} 180ms ${ease} backwards` });
globalStyle(`${rolling} ${title}`, { animation: `${rise} 320ms ${ease} backwards` });
globalStyle(`${rolling} ${results}`, { animation: `${rise} 300ms ${ease} 45ms backwards` });
globalStyle(`${rolling} ${rollActions}`, { animation: `${rise} 280ms ${ease} 80ms backwards` });
globalStyle(`${rollActions}[data-pod=true] > button`, {
  width: "min(21.5vw, 36dvh)",
  paddingInline: t.space.sm,
  fontSize: `min(2.5dvh,1.6vw,${t.type.hero})`,
  "@media": {
    [portrait]: { width: "44vw", fontSize: t.type.md },
    [short]: { width: "22vw", fontSize: "1.7vw" },
  },
});
export const choiceName = style({
  overflow: "hidden",
  whiteSpace: "normal",
  lineHeight: 1.12,
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
});

export const openingTitle = style({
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
globalStyle(`${hand}[data-companion] ${face}`, {
  flexBasis: "min(29vw, 26dvh)",
  marginInline: "1vw",
  "@media": { [portrait]: { flexBasis: "44%" } },
});
globalStyle(`${hand}[data-companion] ${face}:only-child`, {
  flexBasis: "min(55vw, 31dvh)",
});

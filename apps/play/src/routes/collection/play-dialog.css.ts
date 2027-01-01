import {
  createVar,
  globalStyle,
  keyframes,
  style,
} from "@vanilla-extract/css";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import {
  controlTokens as t,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

const narrow = "(max-width: 600px)";
const short = "(min-width: 601px) and (max-height: 470px)";
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

export const dialog = style({
  selectors: {
    "&&": {
      background: stage.shellBg,
      backgroundColor: stage.shellBg,
      borderColor: stage.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&[data-presentation="dialog"]': {
      width: "min(840px, 92vw)",
      minWidth: 0,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
  },
});
globalStyle(`${dialog} > [data-dialog-body]`, {
  padding: 0,
  overflow: "hidden",
  "@media": {
    [narrow]: { overflowY: "auto" },
    [short]: { overflowY: "auto" },
  },
});

export const split = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)",
  minHeight: "520px",
  "@media": {
    [narrow]: { gridTemplateColumns: "minmax(0, 1fr)", minHeight: "auto" },
    [short]: { minHeight: "auto" },
  },
});

/** The deck's own chamber: its box over its artwork, named at the foot. */
export const showcase = style({
  position: "relative",
  isolation: "isolate",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "24px 24px 30px",
  minWidth: 0,
  overflow: "hidden",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      zIndex: 4,
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    [short]: { padding: "10px 16px 14px" },
    [narrow]: {
      padding: "14px 20px 20px",
      selectors: {
        "&::after": {
          top: "auto",
          bottom: 0,
          left: "4px",
          right: "4px",
          width: "auto",
          height: "1px",
          background: dividerTokens.cutX,
        },
      },
    },
  },
});
export const showcaseGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: "0 0 18%",
  background: `radial-gradient(ellipse 58% 52% at 50% 52%, ${tint(t.ink.gold, 19)}, ${tint(t.ink.gold, 6)} 52%, transparent)`,
  pointerEvents: "none",
});

const revealBox = keyframes({
  from: { transform: "translateY(12px) scale(.9) rotate(-3deg)" },
  to: { transform: "none" },
});
const boxSize = createVar();
export const boxStage = style({
  vars: { [boxSize]: "392px" },
  position: "relative",
  zIndex: 2,
  flex: "1 0 auto",
  width: "100%",
  minHeight: `calc(${boxSize} * .86)`,
  cursor: "grab",
  selectors: {
    "&:active": { cursor: "grabbing" },
    [`${split}[data-motion="true"] &`]: {
      animation: `${revealBox} ${m.duration.scene}s ${cssEase(m.ease.arrive)}`,
    },
  },
  "@media": {
    [narrow]: {
      vars: { [boxSize]: "min(36dvh, 336px)" },
      minHeight: `calc(${boxSize} * .76)`,
    },
    [short]: {
      vars: { [boxSize]: "min(58dvh, 268px)" },
      minHeight: `calc(${boxSize} * .74)`,
    },
  },
});

const crossfade = `${m.duration.settle}s ${cssEase(m.ease.arrive)}`;
/** Square, so the ranked handoff scales the same picture to the same picture. */
export const boxStill = style({
  position: "absolute",
  top: "50%",
  left: "50%",
  width: boxSize,
  height: boxSize,
  transform: "translate(-50%, -50%)",
  maxWidth: "none",
  objectFit: "contain",
  pointerEvents: "none",
  "@media": {
    [standardMotion]: { transition: `opacity ${crossfade}` },
  },
});
// An uncached still has no picture yet, and its stand-in tile isn't a box.
globalStyle(`${boxStill}[data-box-still="loading"]`, { visibility: "hidden" });

/**
 * The orbiting camera stands further back than the still's and aims 0.2 units
 * higher. This width draws the box at the still's size, and the lift lines the
 * two up, so they can trade places. The chamber clips the transparent overhang,
 * which also lets a zoomed or open box use the whole pane.
 */
export const boxLive = style({
  position: "absolute",
  top: "50%",
  left: "50%",
  width: `calc(${boxSize} * 1.5625)`,
  aspectRatio: "1.35",
  transform: `translate(-50%, calc(-50% - ${boxSize} * .062))`,
  opacity: 0,
  pointerEvents: "none",
  cursor: "grab",
  selectors: {
    "&:active": { cursor: "grabbing" },
    [`${boxStage}[data-live="true"] &`]: { opacity: 1, pointerEvents: "auto" },
  },
  // Whichever box is arriving fades in first, and the other leaves from under it.
  "@media": {
    [standardMotion]: {
      transition: `opacity ${crossfade} ${m.duration.feedback}s`,
      selectors: {
        [`${boxStage}[data-live="true"] &`]: { transitionDelay: "0s" },
      },
    },
  },
});
globalStyle(`${boxStage}[data-live="true"] > ${boxStill}`, {
  opacity: 0,
  "@media": {
    [standardMotion]: { transitionDelay: `${m.duration.settle}s` },
  },
});
// Without a still to fall back to, the live box holds the stage by itself.
globalStyle(`${boxStill}[data-box-still="loading"] + ${boxLive}:has(canvas)`, {
  opacity: 1,
  pointerEvents: "auto",
});
// These layouts scroll. A vertical swipe scrolls them and a sideways one turns the box.
globalStyle(`${boxLive} > canvas`, {
  "@media": {
    [narrow]: { touchAction: "pan-y !important" },
    [short]: { touchAction: "pan-y !important" },
  },
});

export const identity = style({
  position: "relative",
  zIndex: 3,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "7px",
  maxWidth: "100%",
  textAlign: "center",
  "@media": { [short]: { gap: "3px" } },
});
export const title = style({
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
  textWrap: "balance",
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  "@media": {
    [narrow]: { fontSize: t.type.xl },
    [short]: { fontSize: t.type.xl, WebkitLineClamp: 1 },
  },
});
export const format = style({
  color: t.ink.gold,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
});

/** The match: what rank is at stake, how long it runs, and the way in. */
export const controls = style({
  backgroundColor: stage.controlsBg,
  display: "flex",
  flexDirection: "column",
  gap: "22px",
  padding: "30px 32px 30px",
  minWidth: 0,
  "@media": {
    [narrow]: { padding: "20px 22px 22px", gap: "18px" },
    [short]: { padding: "14px 24px", gap: "14px", justifyContent: "center" },
  },
});
export const rank = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  // Seal artwork carries its own margin, so the name sits close beneath it.
  gap: "6px",
  minWidth: 0,
  textAlign: "center",
  "@media": {
    [narrow]: {
      flexDirection: "row",
      justifyContent: "flex-start",
      textAlign: "start",
    },
    [short]: {
      flex: "none",
      flexDirection: "row",
      justifyContent: "flex-start",
      textAlign: "start",
      // The row now reaches the corner that holds the close button.
      paddingInlineEnd: "36px",
    },
  },
});
export const seal = style({
  position: "relative",
  isolation: "isolate",
  flexShrink: 0,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      zIndex: -1,
      inset: "-22%",
      background: `radial-gradient(closest-side, ${tint(t.ink.gold, 20)}, ${tint(t.ink.gold, 5)} 58%, transparent)`,
      pointerEvents: "none",
    },
  },
});
globalStyle(`${seal} > [data-seal]`, {
  "@media": {
    [narrow]: { width: "100px", height: "100px" },
    [short]: { width: "78px", height: "78px" },
  },
});
export const rankMeta = style({
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minWidth: 0,
});
export const rankName = style({
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
});
export const rankDetail = style({
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  color: t.ink.muted,
  textWrap: "balance",
});

export const actions = style([
  dividerTop,
  {
    display: "flex",
    flexDirection: "column",
    gap: "10px",
    paddingTop: "22px",
    "@media": {
      [narrow]: { paddingTop: "18px" },
      [short]: { flexDirection: "row-reverse", paddingTop: "14px" },
    },
  },
]);
export const action = style({
  width: "100%",
  "@media": { [short]: { flex: 1, width: "auto" } },
});

import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import {
  controlTokens as t,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { TOUCH_TARGET } from "../../components/shell/glass.css";

const narrow = "(max-width: 600px)";
const short = "(min-width: 601px) and (max-height: 470px)";
const focus = { outline: `2px solid ${t.color.focus}`, outlineOffset: "2px" };

export const dialog = style({
  selectors: {
    "&&": { background: stage.shellBg, borderColor: stage.shellBorder },
    '&&[data-presentation="dialog"]': {
      width: "min(900px, 92vw)",
      minWidth: 0,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
  },
});
globalStyle(`${dialog} > [data-dialog-body]`, {
  padding: 0,
  overflowY: "auto",
});
export const split = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 41fr) minmax(0, 59fr)",
  "@media": { [narrow]: { gridTemplateColumns: "minmax(0, 1fr)" } },
});
export const showcase = style({
  position: "relative",
  isolation: "isolate",
  background: stage.showcaseFallbackBg,
  borderRight: `1px solid ${stage.paneDivider}`,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  padding: "20px 12px",
  overflow: "hidden",
  "@media": {
    [short]: { padding: "12px 16px" },
    [narrow]: {
      padding: "16px",
      borderRight: 0,
      borderBottom: `1px solid ${stage.paneDivider}`,
    },
  },
});
const revealBox = keyframes({
  from: { transform: "translateY(14px) scale(.88) rotate(-4deg)" },
  to: { transform: "none" },
});
export const box = style({
  position: "relative",
  width: "100%",
  height: "306px",
  objectFit: "contain",
  selectors: {
    [`${split}[data-motion="true"] &`]: {
      animation: `${revealBox} ${m.duration.scene}s ${cssEase(m.ease.arrive)}`,
    },
  },
  "@media": {
    [narrow]: { height: "min(22dvh, 194px)" },
    [short]: { height: "min(58dvh, 220px)" },
  },
});
export const heading = style({
  paddingInlineEnd: "36px",
  "@media": { [narrow]: { paddingInlineEnd: 0 } },
});
export const title = style({
  color: t.ink.primary,
  font: `600 ${t.type.hero}/1.2 ${t.font.display}`,
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  "@media": {
    [narrow]: { fontSize: t.type.display },
    [short]: { fontSize: t.type.xl, WebkitLineClamp: 1 },
  },
});
export const detail = style({
  color: t.ink.secondary,
  marginTop: "6px",
  font: `400 ${t.type.md}/1.35 ${t.font.face}`,
});
export const controls = style({
  background: stage.controlsBg,
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "24px",
  padding: "32px 36px 22px",
  minWidth: 0,
  "@media": {
    [narrow]: { padding: "20px 22px", gap: "18px" },
    [short]: { padding: "8px 24px", gap: "8px" },
  },
});
export const rankName = style({
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  color: t.ink.primary,
});
export const rank = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  marginInlineStart: "-10px",
});
export const actions = style({ display: "grid", gap: "8px" });
export const primary = style({
  selectors: {
    "&&": {
      width: "100%",
      height: "56px",
      borderRadius: t.radius.pill,
      font: `600 ${t.type.xl}/1.2 ${t.font.display}`,
    },
  },
});
export const create = style({
  appearance: "none",
  justifySelf: "center",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  background: "transparent",
  border: 0,
  borderRadius: t.radius.pill,
  minHeight: TOUCH_TARGET,
  padding: "0 18px",
  font: `500 ${t.type.lg}/1.2 ${t.font.display}`,
  color: t.ink.primary,
  cursor: "pointer",
  selectors: {
    "&:focus-visible": focus,
    "&:enabled:hover": { background: t.chrome.hover },
    "&:disabled": { cursor: "default", color: t.ink.muted },
  },
});
export const plus = style({ width: "1em", height: "1em" });

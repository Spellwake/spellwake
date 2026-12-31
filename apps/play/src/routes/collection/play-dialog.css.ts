import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

const narrow = "(max-width: 600px)";
const short = "(min-width: 601px) and (max-height: 470px)";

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
      width: "min(760px, 90vw)",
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
  gridTemplateColumns: "minmax(0, 44%) minmax(0, 56%)",
  minHeight: "424px",
  "@media": {
    [narrow]: { gridTemplateColumns: "minmax(0, 1fr)", minHeight: "auto" },
    [short]: { minHeight: "auto" },
  },
});
export const showcase = style({
  position: "relative",
  isolation: "isolate",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  padding: "28px 20px",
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
    [short]: { padding: "12px 16px" },
    [narrow]: {
      padding: "20px 16px",
      minHeight: "208px",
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
  width: "260px",
  height: "310px",
  borderRadius: "50%",
  background:
    "radial-gradient(ellipse at center, rgba(215, 183, 124, 0.16) 0%, rgba(168, 86, 62, 0.06) 44%, transparent 76%)",
  pointerEvents: "none",
});
const revealBox = keyframes({
  from: { transform: "translateY(12px) scale(.9) rotate(-3deg)" },
  to: { transform: "none" },
});
export const box = style({
  position: "relative",
  zIndex: 2,
  width: "100%",
  height: "256px",
  objectFit: "contain",
  selectors: {
    [`${split}[data-motion="true"] &`]: {
      animation: `${revealBox} ${m.duration.scene}s ${cssEase(m.ease.arrive)}`,
    },
  },
  "@media": {
    [narrow]: { height: "min(22dvh, 184px)" },
    [short]: { height: "min(54dvh, 200px)" },
  },
});
export const heading = style([
  dividerBottom,
  {
    display: "flex",
    flexDirection: "column",
    gap: "4px",
    paddingInlineEnd: "36px",
    paddingBottom: "14px",
    "@media": { [narrow]: { paddingInlineEnd: 0, paddingBottom: "12px" } },
  },
]);
export const formatEyebrow = style({
  color: t.ink.gold,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
});
export const title = style({
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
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
export const controls = style({
  backgroundColor: stage.controlsBg,
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  padding: "26px 28px 24px",
  minWidth: 0,
  "@media": {
    [narrow]: { padding: "20px 22px", gap: "16px" },
    [short]: { padding: "12px 24px", gap: "10px" },
  },
});
export const rankCard = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  padding: "12px 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
});
export const rankMeta = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  minWidth: 0,
});
export const rankName = style({
  font: `600 ${t.type.md}/1.25 ${t.font.face}`,
  color: t.ink.primary,
});
export const rankDetail = style({
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
  color: t.ink.muted,
});
export const lengthSection = style({
  display: "flex",
  flexDirection: "column",
});
export const actions = style({
  marginTop: "auto",
  paddingTop: "6px",
  display: "flex",
  flexDirection: "column",
  gap: "10px",
});
export const primary = style({
  selectors: {
    "&&": {
      width: "100%",
      height: "48px",
      borderRadius: t.radius.pill,
      font: `600 ${t.type.md}/1.2 ${t.font.face}`,
    },
  },
});
export const secondary = style({
  selectors: {
    "&&": {
      width: "100%",
      height: "44px",
      borderRadius: t.radius.pill,
      font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
    },
  },
});
export const plus = style({ width: "16px", height: "16px", flexShrink: 0 });

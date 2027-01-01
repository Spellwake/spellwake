import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import { shell } from "../../components/utility-dialog.css";

const narrow = "(max-width: 600px)";
const short = "(min-width: 601px) and (max-height: 470px)";
const feedback = `${m.duration.feedback}s ${cssEase(m.ease.arrive)}`;
const surfaceTransition = `border-color ${feedback}, background-color ${feedback}, color ${feedback}`;
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const dialog = style([
  shell,
  {
    selectors: {
      '&&&[data-presentation="dialog"]': { width: "min(840px, 92vw)" },
      // Side by side, both panes run up to the drawer's top edge.
      '&&&[data-presentation="drawer"]': {
        "@media": {
          "(min-width: 601px)": {
            background: `linear-gradient(90deg, ${stage.showcaseBg} calc(500% / 11), ${stage.controlsBg} 0)`,
          },
        },
      },
    },
  },
]);
globalStyle(`${dialog}${dialog} > [data-dialog-body]`, { padding: 0 });

export const split = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 5fr) minmax(0, 6fr)",
  minHeight: "520px",
  "@media": {
    [narrow]: { gridTemplateColumns: "minmax(0, 1fr)", minHeight: "auto" },
    [short]: { minHeight: "auto" },
  },
});

/** The evidence: what this report is, and the pictures that go with it. */
export const evidence = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  gap: "24px",
  minWidth: 0,
  padding: "30px 28px",
  background: stage.showcaseFallbackBg,
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    [short]: {
      padding: "16px 20px",
      gap: "14px",
      background: stage.showcaseBg,
    },
    [narrow]: {
      padding: "14px 22px 20px",
      gap: "18px",
      background: stage.showcaseBg,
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
export const heading = style({
  display: "grid",
  gap: "8px",
  // One column puts the close button over this corner.
  "@media": { [narrow]: { paddingInlineEnd: "44PX" } },
});
export const title = style({
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
  letterSpacing: "-0.01em",
  "@media": {
    [narrow]: { fontSize: t.type.xl },
    [short]: { fontSize: t.type.xl },
  },
});

export const images = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  minWidth: 0,
});
export const imagesHead = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "12px",
});
export const count = style({
  color: t.ink.muted,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

/** One large picture with the rest beneath it. One column lays them in a row. */
export const gallery = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "10px",
  selectors: { '&[data-empty="true"]': { flex: 1 } },
  "@media": {
    [narrow]: {
      selectors: {
        '&:not([data-empty="true"])': {
          display: "flex",
          overflowX: "auto",
          // Room for focus rings inside the scroller.
          margin: "-4px",
          padding: "4px",
          scrollbarWidth: "none",
        },
      },
    },
  },
});
export const thumb = style({
  position: "relative",
  aspectRatio: "16 / 10",
  minWidth: 0,
  overflow: "hidden",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  selectors: {
    "&:first-child": { gridColumn: "1 / -1", borderRadius: t.radius.md },
  },
  "@media": {
    [narrow]: { flex: "0 0 128px" },
    // No height to spare for a large picture.
    [short]: { selectors: { "&:first-child": { gridColumn: "auto" } } },
  },
});
export const thumbImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  selectors: { [`${thumb}:first-child > &`]: { objectFit: "contain" } },
});
export const thumbRemove = style({
  appearance: "none",
  position: "absolute",
  top: "5px",
  right: "5px",
  display: "grid",
  placeItems: "center",
  width: "28px",
  height: "28px",
  padding: 0,
  borderRadius: t.radius.pill,
  border: `1px solid ${t.color.formEdge}`,
  backgroundColor: t.color.menu,
  color: t.ink.primary,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: stage.controlsBg,
      borderColor: t.status.dangerBorder,
      color: t.status.dangerInk,
    },
    "&:focus-visible": { ...focus, outlineOffset: "-2px" },
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
  "@media": {
    "(pointer: coarse)": { width: "36PX", height: "36PX" },
    [standardMotion]: { transition: surfaceTransition },
  },
});
export const thumbRemoveIcon = style({ width: "13px", height: "13px" });

/** Fills the chamber until there is a picture, then becomes the next tile. */
export const attach = style({
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "12px",
  minWidth: 0,
  aspectRatio: "16 / 10",
  padding: "8px",
  borderRadius: t.radius.sm,
  border: `1px dashed ${tint(t.ink.ivory, 26)}`,
  backgroundColor: t.glass.recessed,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  textAlign: "center",
  cursor: "pointer",
  selectors: {
    [`${gallery}[data-empty="true"] > &`]: {
      gridColumn: "1 / -1",
      aspectRatio: "auto",
      minHeight: "180px",
      borderRadius: t.radius.md,
    },
    "&:hover:not(:disabled)": {
      borderColor: tint(t.ink.gold, 56),
      color: t.ink.primary,
    },
    [`${evidence}[data-dragging="true"] &`]: {
      borderColor: t.ink.gold,
      backgroundColor: tint(t.ink.gold, 10),
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
  "@media": {
    [standardMotion]: { transition: surfaceTransition },
    [narrow]: {
      flex: "0 0 128px",
      selectors: {
        [`${gallery}[data-empty="true"] > &`]: {
          flexDirection: "row",
          minHeight: "64px",
        },
      },
    },
    [short]: {
      selectors: {
        [`${gallery}[data-empty="true"] > &`]: { minHeight: "96px" },
      },
    },
  },
});
export const attachIcon = style({
  flexShrink: 0,
  width: "22px",
  height: "22px",
  color: t.ink.gold,
  selectors: {
    [`${gallery}[data-empty="true"] &`]: { width: "28px", height: "28px" },
  },
});

/** The report itself. */
export const form = style({
  display: "flex",
  flexDirection: "column",
  gap: "24px",
  minWidth: 0,
  padding: "30px 32px",
  backgroundColor: stage.controlsBg,
  "@media": {
    [narrow]: { padding: "20px 22px 22px", gap: "20px" },
    [short]: { padding: "16px 24px", gap: "16px" },
  },
});
export const description = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "9px",
  minWidth: 0,
});
globalStyle(`${description} > textarea`, {
  flex: "1 0 auto",
  minHeight: "148px",
  "@media": { [short]: { minHeight: "92px" } },
});

export const chips = style({ display: "flex", flexWrap: "wrap", gap: "8px" });
export const chip = style({
  appearance: "none",
  height: t.size.compactAction,
  padding: "0 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.color.surface,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled):not([aria-pressed='true'])": {
      backgroundColor: t.color.hover,
      color: t.ink.primary,
    },
    '&[aria-pressed="true"]': {
      borderColor: t.ink.gold,
      backgroundColor: tint(t.ink.gold, 14),
      color: t.ink.goldBright,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
  "@media": {
    "(pointer: coarse)": { minHeight: "44PX" },
    [standardMotion]: { transition: surfaceTransition },
  },
});

export const actions = style([
  dividerTop,
  {
    display: "flex",
    gap: "10px",
    paddingTop: "22px",
    "@media": {
      [narrow]: { paddingTop: "18px" },
      [short]: { paddingTop: "14px" },
    },
  },
]);

import { keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';

const breathe = keyframes({
  "0%, 100%": { opacity: 0.48 },
  "50%": { opacity: 0.82 },
});

export const splitGrid = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 416px",
  gap: "24px",
  alignItems: "stretch",
  selectors: {
    [compact]: { gridTemplateColumns: "minmax(0, 1fr)" },
  },
});

export const scroll = style({
  flex: 1,
  minHeight: 0,
  overflow: "hidden",
  padding: "2px 6px 28px 2px",
});

export const gridWide = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(336px, 1fr))",
  gap: "16px",
  listStyle: "none",
  margin: 0,
  padding: 0,
  selectors: {
    [phone]: {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      gap: "12px",
    },
  },
});

export const gridWideSingle = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(336px, 1fr))",
  gap: "16px",
  listStyle: "none",
  margin: 0,
  padding: 0,
  "@media": {
    "(max-width: 640px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "12px",
    },
  },
  selectors: {
    [phone]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "12px",
    },
  },
});

export const gridDense = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(244px, 1fr))",
  gap: "16px",
  listStyle: "none",
  margin: 0,
  padding: 0,
  selectors: {
    [phone]: {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      gap: "12px",
    },
  },
});

export const gridCards = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(232px, 1fr))",
  gap: "26px 22px",
  padding: "10px 8px 48px",
  listStyle: "none",
  margin: 0,
  selectors: {
    [compact]: {
      gridTemplateColumns: "repeat(auto-fill, minmax(196px, 1fr))",
    },
    [phone]: {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      gap: "20px 14px",
    },
  },
});

export const tileCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "14px",
  borderRadius: t.radius.xl,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.controlsBg,
  boxShadow: t.shadow.card,
  "@media": {
    [standardMotion]: {
      animation: `${breathe} 1.8s ease-in-out infinite`,
    },
  },
});

export const tileArt = style({
  width: "100%",
  aspectRatio: "4 / 4.35",
  borderRadius: t.radius.lg,
  backgroundColor: stage.showcaseFallbackBg,
  border: `1px solid ${t.glass.divider}`,
});

export const tileArtWide = style({
  width: "100%",
  aspectRatio: "4 / 3.05",
  borderRadius: t.radius.lg,
  backgroundColor: stage.showcaseFallbackBg,
  border: `1px solid ${t.glass.divider}`,
});

export const cardFaceTile = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  "@media": {
    [standardMotion]: {
      animation: `${breathe} 1.8s ease-in-out infinite`,
    },
  },
});

export const cardFaceArt = style({
  width: "100%",
  aspectRatio: "63 / 88",
  borderRadius: t.radius.lg,
  backgroundColor: stage.controlsBg,
  border: `1px solid ${stage.shellBorder}`,
  boxShadow: t.shadow.card,
});

export const linePrimary = style({
  height: "16px",
  width: "72%",
  borderRadius: t.radius.sm,
  backgroundColor: t.chrome.hover,
});

export const lineSecondary = style({
  height: "12px",
  width: "46%",
  borderRadius: t.radius.sm,
  backgroundColor: t.glass.divider,
});

export const inspectorPane = style({
  alignSelf: "start",
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  padding: "24px",
  borderRadius: stage.shellRadius,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.shellBg,
  boxShadow: stage.shellShadow,
  selectors: {
    [compact]: { display: "none" },
  },
  "@media": {
    [standardMotion]: {
      animation: `${breathe} 1.8s ease-in-out infinite`,
    },
  },
});

export const inspectorArt = style({
  width: "76%",
  aspectRatio: "63 / 88",
  marginInline: "auto",
  borderRadius: t.radius.lg,
  backgroundColor: stage.showcaseFallbackBg,
  border: `1px solid ${t.glass.divider}`,
});

export const inspectorCardBox = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "16px",
  borderRadius: t.radius.lg,
  backgroundColor: stage.controlsBg,
  border: `1px solid ${t.glass.divider}`,
});

export const inspectorButton = style({
  height: "48px",
  width: "100%",
  borderRadius: t.radius.pill,
  backgroundColor: t.chrome.hover,
});

export const srOnly = style({
  position: "absolute",
  width: "1px",
  height: "1px",
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
});

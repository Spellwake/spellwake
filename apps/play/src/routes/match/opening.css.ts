import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { navigationGlass, glassEdge } from "../../components/shell/glass.css";

export const presentation = style({
  position: "absolute",
  inset: 0,
  zIndex: 1,
  display: "grid",
  alignItems: "center",
  pointerEvents: "none",
  color: t.ink.ivory,
  background: `linear-gradient(180deg, transparent, ${t.glass.panel} 28%, ${t.glass.panel} 73%, transparent)`,
});
export const focus = style({
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "min(12dvh, 108px) 2vw min(5dvh, 44px)",
  gap: "min(4dvh, 36px)",
  "@media": {
    "(max-height: 510px)": { gap: "2dvh", paddingBlock: "16dvh 2dvh" },
  },
});
export const heading = style({
  textAlign: "center",
  display: "grid",
  gap: "6px",
  justifyItems: "center",
});
export const title = style({
  margin: 0,
  font: `500 ${t.type.hero}/1.15 ${t.font.display}`,
  textWrap: "balance",
  "@media": {
    "(max-width: 700px), (max-height: 510px)": { fontSize: t.type.xl },
  },
});
export const hand = style({
  display: "flex",
  justifyContent: "center",
  flexWrap: "wrap",
  gap: "min(0.7vw, 12px)",
  width: "100%",
});
export const face = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  appearance: "none",
  padding: 0,
  border: 0,
  borderRadius: "5% / 3.57%",
  width: "min(13%, 29dvh, 340px)",
  aspectRatio: "5 / 7",
  boxShadow: t.shadow.panel,
  background: t.glass.elevated,
  font: `500 ${t.type.sm}/1.3 ${t.font.display}`,
  color: t.ink.primary,
  pointerEvents: "auto",
  cursor: "zoom-in",
  userSelect: "none",
  selectors: {
    "&[data-selectable]": { cursor: "grab", touchAction: "none" },
    '&[aria-pressed="true"]': {
      outline: `2px solid ${t.ink.goldBright}`,
      transform: "translateY(4%)",
    },
    "&:focus-visible": {
      outline: `3px solid ${t.color.focus}`,
      outlineOffset: "3px",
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
          transform: "translateY(-5%) scale(1.08)",
          zIndex: 3,
        },
      },
    },
    "(max-aspect-ratio: 1/1)": { width: "min(24%, 16dvh)" },
    "(max-height: 510px)": { width: "min(13%, 23dvh)" },
  },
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
export const actions = style({
  display: "flex",
  flexWrap: "wrap",
  maxWidth: "94vw",
  justifyContent: "center",
  gap: "10px",
  padding: "8px",
  borderRadius: t.radius.pill,
  alignItems: "center",
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  boxShadow: t.shadow.panel,
  pointerEvents: "auto",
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
globalStyle(`${concealHud} [data-match-table] canvas`, {
  visibility: "visible",
});
export const rollStage = style({
  position: "fixed",
  inset: 0,
  overflow: "clip",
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
  overflowWrap: "anywhere",
  color: t.ink.secondary,
  selectors: {
    '&[data-winner="true"]': { color: t.ink.goldBright },
  },
});
export const drop = style({
  padding: "14px 20px",
  borderRadius: t.radius.pill,
  border: `1px dashed ${t.chrome.selectedBorder}`,
  color: t.ink.secondary,
  fontSize: t.type.md,
  selectors: {
    '&[data-over="true"]': {
      background: t.chrome.selected,
      color: t.ink.goldBright,
    },
  },
});

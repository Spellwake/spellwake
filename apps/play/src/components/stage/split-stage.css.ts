import { globalStyle, style } from "@vanilla-extract/css";
import {
  buttonSpotlight,
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { shellTokens } from "../shell/shell.css";
import { stageEmpty } from "../stage-empty.css";

const compact = ':root[data-shell="compact"] &';
const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const phone = ':root[data-device="phone"] &';

const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

/** Canonical tapered hairline cut re-exported from @spellwake/ui/tokens. */
export const HAIRLINE_CUT_X = dividerTokens.cutX;

/**
 * Canonical Obsidian Split-Stage page frame shared across Collection
 * Cards, Collection Packs, Market Listings, Predictions, Supply, and Ranking.
 */
export const page = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 28px`,
  containerName: "stage",
  containerType: "inline-size",
  selectors: {
    [phone]: { padding: "18px 18px 24px", gap: "14px" },
  },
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

export const splitGridSolo = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  gap: "24px",
  alignItems: "stretch",
});

/** Cancel `page`'s flex gap + bottom padding on empty stages without overflowing scroll containers so empty states match ObjectShelfLayout (Decks / Cubes / Formats) with zero stray scrollbars. */
globalStyle(`${page}:has(${stageEmpty})`, {
  paddingBottom: 0,
});
globalStyle(`${splitGridSolo}:has(${stageEmpty})`, {
  marginTop: "-20px",
});
globalStyle(`:root[data-device="phone"] ${splitGridSolo}:has(${stageEmpty})`, {
  marginTop: "-14px",
});

export const scroll = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  scrollbarGutter: "stable",
  overscrollBehavior: "contain",
  padding: "2px 6px 28px 2px",
  vars: {
    "--scrollbar-thumb": "#6f695c",
    "--scrollbar-track": "transparent",
  },
  scrollbarWidth: "thin",
  scrollbarColor: "var(--scrollbar-thumb) var(--scrollbar-track)",
  selectors: { [compactPortrait]: { paddingBottom: "130px" } },
  "@supports": {
    "not (scrollbar-color: auto)": {
      scrollbarWidth: "auto",
    },
  },
});
globalStyle(`${scroll}::-webkit-scrollbar`, {
  width: "8px",
  height: "8px",
});
globalStyle(`${scroll}::-webkit-scrollbar-thumb`, {
  background: "var(--scrollbar-thumb)",
  borderRadius: t.radius.pill,
});
globalStyle(`${scroll}::-webkit-scrollbar-track`, {
  background: "var(--scrollbar-track)",
});
globalStyle(`${scroll}:has(> ${stageEmpty})`, {
  padding: 0,
  overflowY: "hidden",
});

export const grid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(336px, 1fr))",
  gap: "18px",
  alignItems: "stretch",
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

/**
 * Canonical browse tile: obsidian surface, subtle lift and warm outline
 * on hover, crisp ivory outline and elevation when selected.
 */
export const tile = style({
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  width: "100%",
  padding: "14px",
  gap: "12px",
  borderRadius: t.radius.xl,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.controlsBg,
  boxShadow: t.shadow.card,
  color: t.ink.primary,
  textAlign: "left",
  cursor: "pointer",
  fontFamily: t.font.face,
  selectors: {
    '&[aria-pressed="true"]': {
      borderColor: tint(t.ink.ivory, 72),
      backgroundColor: stage.shellBg,
      boxShadow: t.shadow.panel,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        '&:hover:not([aria-pressed="true"])': {
          borderColor: tint(t.ink.primary, 24),
          backgroundColor: stage.shellBg,
        },
      },
    },
    "(prefers-reduced-motion: no-preference)": {
      transition:
        "border-color 140ms ease, background-color 140ms ease, box-shadow 140ms ease",
    },
  },
});

export const tileArtBox = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  aspectRatio: "4 / 4.35",
  padding: "10px",
  borderRadius: t.radius.md,
  backgroundColor: stage.showcaseFallbackBg,
  border: `1px solid ${t.glass.divider}`,
  overflow: "hidden",
});

export const tileArtInner = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  height: "100%",
  minHeight: 0,
  minWidth: 0,
  transform:
    "perspective(780px) rotateX(var(--sw-tilt-x, 0deg)) rotateY(var(--sw-tilt-y, 0deg)) scale(var(--sw-tilt-scale, 1))",
  "@media": {
    "(prefers-reduced-motion: no-preference)": {
      transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
    },
  },
  selectors: {
    [`${tile}:hover &, ${tile}:focus-visible &`]: {
      willChange: "transform",
    },
  },
});
globalStyle(`${tileArtInner} > *`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  maxHeight: "100%",
  marginInline: "auto",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});
globalStyle(`${tileArtInner} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
  marginInline: "auto",
});

export const tileBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minInlineSize: 0,
});

export const tileTitle = style({
  fontSize: t.type.md,
  fontWeight: 500,
  lineHeight: 1.25,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const tileMeta = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  fontSize: t.type.sm,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

/** Right-side obsidian hero inspection pane with atmospheric SplitStageBackdrop. */
export const inspectorCard = style({
  position: "relative",
  isolation: "isolate",
  alignSelf: "start",
  maxHeight: "100%",
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  borderRadius: stage.shellRadius,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.shellBg,
  boxShadow: stage.shellShadow,
  overflow: "hidden",
  selectors: {
    [compact]: { display: "none" },
    '&[data-covered="true"]': { opacity: 0.25, pointerEvents: "none" },
  },
});

export const inspectorSettle = style({
  position: "relative",
  zIndex: 1,
  minHeight: 0,
  flex: 1,
  display: "flex",
  flexDirection: "column",
  padding: "24px",
  overflowY: "auto",
  overscrollBehavior: "contain",
});

export const inspectorBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  minHeight: 0,
  flex: 1,
});

export const inspectorArtStage = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  minHeight: "348px",
  padding: "8px",
  overflow: "visible",
});

export const inspectorArtFrame = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  height: "100%",
  minHeight: 0,
  minWidth: 0,
});
globalStyle(`${inspectorArtFrame} > *`, {
  height: "100%",
  width: "100%",
  maxWidth: "100%",
  maxHeight: "100%",
  marginInline: "auto",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});
globalStyle(`${inspectorArtFrame} [data-card-face]`, {
  overflow: "visible",
});

export const inspectorHeader = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const inspectorEyebrow = style({
  margin: 0,
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  color: t.ink.muted,
});

export const inspectorTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: t.type.xl,
  fontWeight: 500,
  lineHeight: 1.18,
  color: t.ink.primary,
});

export const primaryPillAction = style([
  buttonSpotlight,
  {
    appearance: "none",
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    gap: "7px",
    marginTop: "6px",
    width: "100%",
    minBlockSize: "52px",
    padding: "0 20px",
    borderRadius: t.radius.pill,
    border: `1px solid ${t.ink.ivory}`,
    backgroundColor: t.ink.ivory,
    color: t.ink.inverse,
    fontFamily: t.font.face,
    fontSize: t.type.md,
    fontWeight: 600,
    lineHeight: 1,
    cursor: "pointer",
    boxShadow: t.shadow.card,
    selectors: {
      "&:focus-visible": {
        outline: `2px solid ${t.color.focus}`,
        outlineOffset: "2px",
      },
      "&:disabled": { opacity: 0.45, cursor: "default" },
      '&[data-tone="danger"]': {
        backgroundColor: t.status.dangerFill,
        borderColor: t.status.dangerBorder,
        color: t.status.dangerInk,
      },
    },
    "@media": {
      "(hover: hover)": {
        selectors: {
          '&:hover:not(:disabled):not([data-tone="danger"])': {
            backgroundColor: t.ink.ivoryHover,
            borderColor: t.ink.ivoryHover,
            boxShadow: t.shadow.panel,
          },
          '&:hover:not(:disabled)[data-tone="danger"]': {
            backgroundColor: tint(t.status.dangerInk, 24),
            borderColor: t.status.dangerInk,
          },
        },
      },
      "(prefers-reduced-motion: no-preference)": {
        transition:
          "background-color 140ms ease, border-color 140ms ease, box-shadow 140ms ease, transform 120ms ease",
        selectors: {
          "&:enabled:active": { transform: "scale(.98)" },
        },
      },
      "(pointer: coarse)": { minBlockSize: "44px" },
    },
  },
]);

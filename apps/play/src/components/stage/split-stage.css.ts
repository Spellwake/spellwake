import { globalStyle, style } from "@vanilla-extract/css";
import {
  buttonSpotlight,
  controlTokens as t,
  dividerTokens,
} from "@spellwake/ui/tokens";
import { shellTokens } from "../shell/shell.css";
import { stageEmpty } from "../stage-empty.css";

const compact = ':root[data-shell="compact"] &';
const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const phone = ':root[data-device="phone"] &';

const glassSurface = t.glass.panel;
const glassEdge = t.glass.border;
const glassEdgeHover = "rgba(255, 255, 255, 0.24)";
const ivory = "#efe9d8";
const ivoryHover = "#f7f2e6";
const ivoryInk = "#111113";
const ivoryEdge = "rgba(239, 233, 216, 0.72)";
const eyebrowInk = "#9a958a";
const danger = "#e98a7a";

/** Canonical tapered hairline cuts re-exported from @spellwake/ui/tokens. */
export const HAIRLINE_CUT_X = dividerTokens.cutX;
export const HAIRLINE_CUT_Y = dividerTokens.cutY;

/**
 * Canonical Frosted Glass Split-Stage page frame shared across Collection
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
  borderRadius: "999px",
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

export const gridDense = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(244px, 1fr))",
  gap: "16px",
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
 * Canonical browse tile: smoked obsidian glass, subtle lift and warm outline
 * on hover, crisp ivory-brass outline and elevation when selected.
 */
export const tile = style({
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  width: "100%",
  padding: "14px",
  gap: "12px",
  borderRadius: "16px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassSurface,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: "0 14px 36px rgba(0, 0, 0, 0.42)",
  color: "#f2ede2",
  textAlign: "left",
  cursor: "pointer",
  fontFamily: t.font.face,
  selectors: {
    '&[aria-pressed="true"]': {
      borderColor: ivoryEdge,
      backgroundColor: "rgba(24, 24, 30, 0.86)",
      boxShadow:
        "0 18px 42px rgba(0, 0, 0, 0.54), inset 0 0 0 1px rgba(239, 233, 216, 0.16)",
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
          borderColor: glassEdgeHover,
          backgroundColor: "rgba(18, 19, 26, 0.84)",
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
  borderRadius: "12px",
  backgroundColor: "rgba(7, 8, 12, 0.62)",
  border: "1px solid rgba(255, 255, 255, 0.06)",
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
  fontSize: "18px",
  fontWeight: 500,
  lineHeight: 1.25,
  color: "#f2ede2",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const tileMeta = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  fontSize: t.type.sm,
  color: eyebrowInk,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

/** Right-side frosted hero inspection pane with atmospheric SplitStageBackdrop. */
export const inspectorCard = style({
  position: "relative",
  isolation: "isolate",
  alignSelf: "start",
  maxHeight: "100%",
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  borderRadius: "18px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: t.glass.panel,
  backgroundImage:
    "radial-gradient(120% 85% at 50% 34%, rgba(255, 255, 255, 0.045) 0%, transparent 68%)",
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: "0 22px 58px rgba(0, 0, 0, 0.54)",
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
  fontWeight: 600,
  letterSpacing: "0.12em",
  textTransform: "uppercase",
  color: eyebrowInk,
});

export const inspectorTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "28px",
  fontWeight: 500,
  lineHeight: 1.18,
  color: "#f6f2e8",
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
    borderRadius: "999px",
    border: `1px solid ${ivory}`,
    backgroundColor: ivory,
    color: ivoryInk,
    fontFamily: t.font.face,
    fontSize: "18px",
    fontWeight: 600,
    lineHeight: 1,
    cursor: "pointer",
    boxShadow: "0 10px 26px rgba(0, 0, 0, 0.38)",
    selectors: {
      "&:focus-visible": {
        outline: `2px solid ${t.color.focus}`,
        outlineOffset: "2px",
      },
      "&:disabled": { opacity: 0.45, cursor: "default" },
      '&[data-tone="danger"]': {
        backgroundColor: "rgba(183, 88, 74, 0.18)",
        borderColor: "rgba(233, 138, 122, 0.55)",
        color: danger,
      },
    },
    "@media": {
      "(hover: hover)": {
        selectors: {
          '&:hover:not(:disabled):not([data-tone="danger"])': {
            backgroundColor: ivoryHover,
            borderColor: ivoryHover,
            boxShadow: t.shadow.panel,
          },
          '&:hover:not(:disabled)[data-tone="danger"]': {
            backgroundColor: "rgba(183, 88, 74, 0.28)",
            borderColor: danger,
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

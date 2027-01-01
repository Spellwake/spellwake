import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  buttonSpotlight,
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";
import { stageEmpty } from "../../components/stage-empty.css";

/**
 * Market: a gallery of two-tone tiles beside a two-tone inspector. An item
 * always stands in the dark chamber, and its name, price and actions always sit
 * on the lighter smoked pane, as they do in the Market dialogs further down.
 */
const TOOLBAR_STACKED = "cards (inline-size < 52rem)";
const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';
const sideways = ':root[data-shell="compact"][data-orientation="landscape"] &';
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;
const edgeHover = tint(t.ink.ivory, 26);
const edgeSelected = tint(t.ink.ivory, 72);
/** A hairline cut along the foot of a chamber, above the pane it opens onto. */
const slitBelow = {
  content: '""',
  position: "absolute",
  zIndex: 4,
  bottom: 0,
  left: "4px",
  right: "4px",
  height: "1px",
  background: dividerTokens.cutX,
  pointerEvents: "none",
} as const;

export const ledgerPage = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 28px`,
  containerName: "cards",
  containerType: "inline-size",
  selectors: {
    [phone]: { padding: "18px 18px 24px", gap: "14px" },
  },
});

export const toolbar = style({
  position: "relative",
  zIndex: 2,
  flexShrink: 0,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
});

/** On a narrow page search keeps Filters beside it, and the actions take the next row. */
export const search = style({
  flex: "1 1 280px",
  minWidth: "220px",
  maxWidth: "440px",
  "@container": {
    [TOOLBAR_STACKED]: { flex: "1 1 0", minWidth: "160px", maxWidth: "none" },
  },
});
globalStyle(`${search} > div > div`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: t.radius.md,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  borderColor: t.glass.border,
  boxShadow: "none",
});
globalStyle(`${search} input`, {
  height: "100%",
  border: 0,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  boxShadow: "none",
});

export const capsule = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minInlineSize: "24PX",
  minBlockSize: "48px",
  padding: "0 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 500,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": focus,
    '&[aria-pressed="true"], &[aria-expanded="true"]': {
      borderColor: t.chrome.selectedBorder,
      color: t.ink.primary,
    },
    '&[aria-disabled="true"], &:disabled': {
      opacity: 0.45,
      cursor: "default",
    },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover:not(:disabled):not([aria-disabled='true'])": {
          borderColor: edgeHover,
          color: t.ink.primary,
        },
      },
    },
    [standardMotion]: {
      transition: "border-color 140ms ease, color 140ms ease",
    },
    "(pointer: coarse)": { minBlockSize: "44PX" },
    "(forced-colors: active)": {
      borderColor: "ButtonText",
      selectors: {
        '&[aria-pressed="true"]': {
          borderColor: "Highlight",
          color: "Highlight",
        },
      },
    },
  },
});

export const capsuleCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "26px",
  height: "26px",
  padding: "0 8px",
  borderRadius: t.radius.pill,
  backgroundColor: tint(t.ink.gold, 16),
  color: t.ink.goldBright,
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
});

export const toolbarSpacer = style({
  flex: "1 1 0",
  minWidth: "4px",
  "@container": { [TOOLBAR_STACKED]: { display: "none" } },
});

export const toolbarActions = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
  "@container": { [TOOLBAR_STACKED]: { flex: "1 1 100%" } },
});

export const sortWrap = style({
  width: t.size.toolbarSelectMd,
  flexShrink: 0,
  "@container": {
    [TOOLBAR_STACKED]: { flex: "2 1 170px", width: "auto", minWidth: 0 },
  },
});
globalStyle(`${sortWrap} [role="option"]`, {
  whiteSpace: "nowrap",
});

const ivoryPill = {
  appearance: "none",
  boxSizing: "border-box",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  padding: "0 20px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.ink.ivory}`,
  backgroundColor: t.ink.ivory,
  color: t.ink.inverse,
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover:not(:disabled)": {
          backgroundColor: t.ink.ivoryHover,
          borderColor: t.ink.ivoryHover,
        },
      },
    },
    [standardMotion]: {
      transition:
        "background-color 140ms ease, border-color 140ms ease, transform 120ms ease",
      selectors: {
        "&:enabled:active": { transform: "scale(.98)" },
      },
    },
    "(pointer: coarse)": { minBlockSize: "44PX" },
  },
} as const;

export const primaryPill = style([
  buttonSpotlight,
  { ...ivoryPill, minWidth: t.size.toolbarAction, minBlockSize: "48px" },
]);
globalStyle(`${toolbarActions} > ${primaryPill}`, {
  "@container": {
    [TOOLBAR_STACKED]: { flex: "1 1 190px", minWidth: 0 },
  },
});

export const chevronIcon = style({
  width: "16px",
  height: "16px",
  flexShrink: 0,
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
/** Cancel `ledgerPage`'s flex gap + bottom padding and `productScroll`'s padding on empty stages with zero negative child margins so no stray scrollbar ever appears. */
globalStyle(`${ledgerPage}:has(${stageEmpty})`, {
  paddingBottom: 0,
});
globalStyle(`${splitGridSolo}:has(${stageEmpty})`, {
  marginTop: "-20px",
});
globalStyle(`:root[data-device="phone"] ${splitGridSolo}:has(${stageEmpty})`, {
  marginTop: "-14px",
});

export const productScroll = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  padding: "2px 6px 28px 2px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  selectors: { [phone]: { paddingBottom: "130px" } },
  "@supports": {
    "not (scrollbar-color: auto)": {
      scrollbarWidth: "auto",
    },
  },
});
globalStyle(`${productScroll}:has(> ${stageEmpty})`, {
  padding: 0,
  overflowY: "hidden",
});
globalStyle(`${productScroll}::-webkit-scrollbar`, {
  width: "8px",
  height: "8px",
});
globalStyle(`${productScroll}::-webkit-scrollbar-thumb`, {
  background: t.chrome.scrollbar,
  borderRadius: t.radius.pill,
});
globalStyle(`${productScroll}::-webkit-scrollbar-track`, {
  background: "transparent",
});

export const productGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(244px, 1fr))",
  gap: "16px",
  alignItems: "stretch",
  selectors: {
    [phone]: {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      gap: "12px",
    },
  },
});

/* -------------------------------------------------------------------------- */
/* Tile: the item in its chamber, its terms on the pane below                 */
/* -------------------------------------------------------------------------- */

export const productCard = style({
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  width: "100%",
  height: "100%",
  padding: 0,
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.controlsBg,
  boxShadow: t.shadow.card,
  color: t.ink.primary,
  textAlign: "left",
  cursor: "pointer",
  fontFamily: t.font.face,
  overflow: "hidden",
  selectors: {
    '&[aria-pressed="true"]': {
      borderColor: edgeSelected,
      boxShadow: `inset 0 0 0 1px ${tint(t.ink.ivory, 24)}, ${t.shadow.card}`,
    },
    "&:focus-visible": focus,
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        'button&:hover:not([aria-pressed="true"])': { borderColor: edgeHover },
      },
    },
    [standardMotion]: {
      transition: "border-color 140ms ease, box-shadow 140ms ease",
    },
  },
});

export const productArtBox = style({
  position: "relative",
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  aspectRatio: "4 / 4.35",
  padding: "18px 14px",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  overflow: "hidden",
  selectors: {
    "&::after": slitBelow,
    [phone]: { padding: "14px 10px" },
  },
});

export const productArtInner = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  height: "100%",
  minHeight: 0,
  minWidth: 0,
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    "&:hover": { willChange: "transform" },
  },
});
globalStyle(`${productArtInner} > *`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  maxHeight: "100%",
  marginInline: "auto",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});
globalStyle(`${productArtInner} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
  marginInline: "auto",
});

export const productBody = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minInlineSize: 0,
  padding: "13px 16px 15px",
  selectors: { [phone]: { padding: "11px 12px 13px" } },
});

export const productPriceRow = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "4px 8px",
  marginTop: "auto",
  paddingTop: "8px",
});

export const productPrice = style({
  display: "inline-flex",
  alignItems: "center",
  lineHeight: 1,
});

export const productTitle = style({
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: { [phone]: { fontSize: t.type.md } },
});

export const productMeta = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  fontSize: t.type.xs,
  lineHeight: 1.3,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

/** Quiet highest-bid hint on product cards when open buy orders exist. */
export const productBidHint = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const srOnly = style({
  position: "absolute",
  width: "1px",
  height: "1px",
  overflow: "hidden",
  clip: "rect(0 0 0 0)",
  whiteSpace: "nowrap",
});

/* -------------------------------------------------------------------------- */
/* Inspector: the chosen item over its own artwork, then what it costs        */
/* -------------------------------------------------------------------------- */

/** The shared inspector frame, made opaque. Its panes reach its edges. */
export const inspectorStage = style({
  selectors: {
    "&&": {
      borderColor: stage.shellBorder,
      borderRadius: stage.shellRadius,
      background: stage.controlsBg,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      boxShadow: t.shadow.panel,
    },
  },
});
globalStyle(`${inspectorStage} > div:last-child`, {
  padding: 0,
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});
// The chamber draws its own artwork, which scrolls away with the item.
globalStyle(`${inspectorStage} > [aria-hidden="true"]:first-child`, {
  display: "none",
});

/** The same inspector, opened from the bottom edge where there is no side pane. */
export const inspectorSheet = style({
  selectors: {
    "&&": {
      background: stage.controlsBg,
      borderColor: stage.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      overflow: "hidden",
    },
    '&&[data-presentation="dialog"]': {
      width: "min(540px, calc(100% - 24px))",
      minWidth: 0,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
  },
});
globalStyle(`${inspectorSheet} > [data-dialog-body]`, {
  padding: 0,
  fontSize: "inherit",
});
/** The drag handle lies over the chamber, so the artwork reaches the top edge. */
globalStyle(
  `${inspectorSheet}[data-presentation="drawer"] > [aria-hidden="true"]`,
  { position: "absolute", top: 0, zIndex: 5 },
);

export const inspectorBody = style({
  position: "relative",
  isolation: "isolate",
  flex: "1 0 auto",
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  overflow: "hidden",
  background: stage.showcaseFallbackBg,
  selectors: {
    [sideways]: {
      display: "grid",
      gridTemplateColumns: "minmax(0, 44%) minmax(0, 56%)",
    },
  },
});

export const inspectorChamber = style({
  position: "relative",
  zIndex: 2,
  flexShrink: 0,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  padding: "8px 22px 18px",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    // Clears the sheet's drag handle.
    [compact]: { paddingTop: "18px" },
    // On its side a phone scrolls the controls past an item that stays put.
    [sideways]: {
      position: "sticky",
      top: 0,
      alignSelf: "start",
      height: "calc(100dvh - 29PX - env(safe-area-inset-bottom, 0px))",
      padding: "8px 16px 14px",
    },
    [`${sideways}::after`]: {
      top: "4px",
      bottom: "4px",
      left: "auto",
      right: 0,
      width: "1px",
      height: "auto",
      background: dividerTokens.cutY,
    },
  },
});

export const inspectorGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: "0 0 18%",
  background: `radial-gradient(ellipse 58% 52% at 50% 46%, ${tint(t.ink.gold, 15)}, ${tint(t.ink.gold, 4)} 52%, transparent)`,
  pointerEvents: "none",
});

export const inspectorArt = style({
  position: "relative",
  zIndex: 2,
  width: "100%",
  selectors: {
    [sideways]: {
      flex: "1 1 0",
      minHeight: 0,
      display: "grid",
      placeItems: "center",
    },
  },
});
// A card is sized by its width, so a short window narrows it to fit its height.
globalStyle(
  `:root[data-shell="compact"][data-orientation="landscape"] ${inspectorArt} > *`,
  { width: "min(100%, 54dvh)", minHeight: 0 },
);

export const inspectorArtStage = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  minHeight: "348px",
  paddingInline: "8px",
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
globalStyle(`${inspectorArtFrame} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
  marginInline: "auto",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
});

/** The item's name and printing, at the chamber's foot. */
export const inspectorHeader = style({
  position: "relative",
  zIndex: 3,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  maxWidth: "100%",
  minWidth: 0,
  marginTop: "4px",
  textAlign: "center",
});

export const inspectorTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
  textWrap: "balance",
  overflowWrap: "anywhere",
  selectors: {
    // A question or a long product name reads better a step down.
    '&[data-long="true"]': { fontSize: t.type.xl },
    [compact]: { fontSize: t.type.xl },
    [sideways]: { fontSize: t.type.lg },
  },
});

export const inspectorMeta = style({
  margin: 0,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "center",
  gap: "4px 6px",
  maxWidth: "100%",
  minWidth: 0,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.35 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});
// A set badge is set solid, which cuts the descenders off a name it has to clip.
globalStyle(`${inspectorMeta} > span, ${productMeta} > span`, {
  lineHeight: 1.35,
});

/** The lighter pane below the chamber. Each section is parted by a hairline. */
export const inspectorControls = style([
  dividerTop,
  {
    position: "relative",
    zIndex: 2,
    flex: "1 0 auto",
    minWidth: 0,
    display: "flex",
    flexDirection: "column",
    padding: "2px 22px 4px",
    fontFamily: t.font.face,
    selectors: {
      // Clears the sheet's close button, which sits in this pane's corner.
      [sideways]: {
        backgroundColor: stage.controlsBg,
        paddingTop: "34px",
        paddingBottom: "12px",
      },
    },
  },
]);

export const tradeSection = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "13px",
  paddingBlock: "17px",
  selectors: {
    "& + &::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

/** What is on offer and how much of it, with its price at the end. */
export const tradeHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
});

export const tradeCopy = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  minWidth: 0,
});

export const tradeLabel = style({
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1.2,
  color: t.ink.primary,
});

export const tradeSub = style({
  margin: 0,
  fontSize: t.type.sm,
  lineHeight: 1.3,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
});

export const tradePrice = style({
  display: "inline-flex",
  alignItems: "center",
  flexShrink: 0,
  lineHeight: 1,
});
globalStyle(`${tradePrice} > span`, { fontSize: t.type.xl });

export const tradeActions = style({
  display: "grid",
  gridAutoFlow: "column",
  gridAutoColumns: "minmax(0, 1fr)",
  gap: "10px",
});

export const inspectorAction = style([
  buttonSpotlight,
  { ...ivoryPill, width: "100%", minBlockSize: t.size.control },
]);

export const inspectorActionSecondary = style([
  buttonSpotlight,
  {
    appearance: "none",
    boxSizing: "border-box",
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    gap: "6px",
    width: "100%",
    minBlockSize: "46px",
    padding: "0 14px",
    borderRadius: t.radius.pill,
    border: `1px solid ${t.color.formEdge}`,
    backgroundColor: t.color.surface,
    color: t.ink.primary,
    fontFamily: t.font.face,
    fontSize: t.type.sm,
    fontWeight: 500,
    lineHeight: 1,
    whiteSpace: "nowrap",
    cursor: "pointer",
    selectors: {
      "&:focus-visible": focus,
      "&:disabled": { opacity: 0.45, cursor: "default" },
    },
    "@media": {
      "(hover: hover)": {
        selectors: {
          "&:hover:not(:disabled)": {
            borderColor: edgeHover,
            backgroundColor: t.color.hover,
          },
        },
      },
      [standardMotion]: {
        transition:
          "border-color 140ms ease, background-color 140ms ease, transform 120ms ease",
        selectors: {
          "&:enabled:active": { transform: "scale(.98)" },
        },
      },
      "(pointer: coarse)": { minBlockSize: "44PX" },
    },
  },
]);

/** A pack's drawn wrapper inside a listing's artwork box. */
export const packArt = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  height: "100%",
  maxWidth: "100%",
  maxHeight: "100%",
});
globalStyle(`${productArtInner} > ${packArt}`, {
  width: "100%",
  height: "100%",
});

export const pickerQuiet = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  minHeight: "240px",
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
  color: t.ink.primary,
});
const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  width: "26px",
  height: "26px",
  borderRadius: "50%",
  border: `3px solid ${t.color.formEdge}`,
  borderTopColor: t.ink.ivory,
  "@media": { [standardMotion]: { animation: `${spin} 1s linear infinite` } },
});

export const buttonSpinner = style({
  width: "16px",
  height: "16px",
  flexShrink: 0,
  "@media": { [standardMotion]: { animation: `${spin} 0.9s linear infinite` } },
});

export const inlineCoin = style({
  width: "16px",
  height: "16px",
  display: "block",
  objectFit: "contain",
  flexShrink: 0,
});

export const inlineCoinBtn = style({
  width: "18px",
  height: "18px",
  display: "block",
  objectFit: "contain",
  flexShrink: 0,
});

export const myMarketRowBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  minWidth: 0,
});

export const myMarketRowTitleLine = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
});

export const myMarketRowName = style({
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const myMarketRowMeta = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const myMarketEmpty = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "16px 12px",
  fontSize: t.type.xs,
  selectors: {
    "&::before": {
      content: '""',
      flex: "2 1 0",
    },
    "&::after": {
      content: '""',
      flex: "3 1 0",
    },
  },
});

const rowPill = {
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minBlockSize: t.size.compactAction,
  padding: "0 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.color.formEdge}`,
  backgroundColor: t.color.surface,
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1,
  textDecoration: "none",
  whiteSpace: "nowrap",
  cursor: "pointer",
  selectors: {
    "&:disabled": { opacity: 0.45, cursor: "default" },
    "&:focus-visible": focus,
  },
} as const;
const rowPillMotion = {
  transition:
    "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
} as const;

/** Repeated down a whole table, so it stays quiet until it is aimed at. */
export const dangerPillSmall = style({
  ...rowPill,
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover:not(:disabled)": {
          borderColor: t.status.dangerBorder,
          backgroundColor: t.status.dangerFill,
          color: t.status.dangerInk,
        },
      },
    },
    [standardMotion]: rowPillMotion,
    "(pointer: coarse)": { minBlockSize: "44PX" },
  },
});

export const secondaryPillSmall = style({
  ...rowPill,
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover": {
          borderColor: edgeHover,
          backgroundColor: t.color.hover,
          color: t.ink.primary,
        },
      },
    },
    [standardMotion]: rowPillMotion,
    "(pointer: coarse)": { minBlockSize: "44PX" },
  },
});

/* -------------------------------------------------------------------------- */
/* Item picker rows inside Market dialogs                                     */
/* -------------------------------------------------------------------------- */

export const modalPickerSearch = style({
  width: "100%",
});

export const modalPickerRow = style({
  appearance: "none",
  display: "grid",
  gridTemplateColumns: "44px minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "14px",
  flexShrink: 0,
  width: "100%",
  padding: "8px 12px 8px 8px",
  borderRadius: t.radius.md,
  border: "1px solid transparent",
  backgroundColor: "transparent",
  color: t.ink.primary,
  textAlign: "left",
  fontFamily: t.font.face,
  cursor: "pointer",
  selectors: {
    '&[aria-selected="true"]': {
      borderColor: tint(t.ink.goldBright, 46),
      background: `linear-gradient(90deg, ${tint(t.ink.gold, 15)}, ${tint(t.ink.gold, 5)})`,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-2px",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: "background-color 140ms ease, border-color 140ms ease",
    },
    "(hover: hover)": {
      selectors: {
        '&:hover:not([aria-selected="true"])': {
          backgroundColor: t.color.surface,
        },
      },
    },
  },
});

export const modalPickerThumb = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "44px",
  height: "60px",
  overflow: "hidden",
});
globalStyle(`${modalPickerThumb} > *`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  marginInline: "auto",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});
globalStyle(`${modalPickerThumb} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
  marginInline: "auto",
});

export const modalPickerEnd = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontSize: t.type.sm,
  fontWeight: 600,
  color: t.ink.gold,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const pickerQtyBadge = style({
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1,
  color: t.ink.secondary,
  flexShrink: 0,
});

/* -------------------------------------------------------------------------- */
/* Market dialogs: one Obsidian Glass split stage                             */
/*                                                                            */
/* The item's own chamber on the left, named at its foot, and the decision on */
/* the right. Every step of a flow shares one frame, so it never changes size */
/* between choosing an item and setting its price.                            */
/* -------------------------------------------------------------------------- */

const splitShell = {
  "&&": {
    background: stage.shellBg,
    backgroundColor: stage.shellBg,
    borderColor: stage.shellBorder,
    backdropFilter: "none",
    WebkitBackdropFilter: "none",
  },
} as const;

export const splitDialog = style({
  selectors: {
    ...splitShell,
    '&&[data-presentation="dialog"]': {
      width: "min(840px, 92vw)",
      minWidth: 0,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
    ':root[data-shell="compact"] &&&[data-presentation="dialog"]': {
      width: "min(540px, calc(100% - 24px))",
    },
  },
});

export const intentDialog = style({
  selectors: {
    ...splitShell,
    '&&[data-presentation="dialog"]': {
      width: "min(700px, 92vw)",
      minWidth: 0,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
    ':root[data-shell="compact"] &&&[data-presentation="dialog"]': {
      width: "min(540px, calc(100% - 24px))",
    },
  },
});

globalStyle(
  `${splitDialog} > [data-dialog-body], ${intentDialog} > [data-dialog-body]`,
  { padding: 0, overflow: "hidden" },
);
globalStyle(
  `:root[data-shell="compact"] ${splitDialog} > [data-dialog-body], :root[data-shell="compact"] ${intentDialog} > [data-dialog-body]`,
  { overflowY: "auto", overscrollBehavior: "contain" },
);

export const splitStageGrid = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)",
  // A short window keeps the frame on screen and scrolls the controls instead.
  height: "min(608px, calc(100dvh - 32PX))",
  selectors: {
    [compact]: { gridTemplateColumns: "minmax(0, 1fr)", height: "auto" },
    [sideways]: {
      gridTemplateColumns: "minmax(0, 42%) minmax(0, 58%)",
    },
  },
});

/** Holds the showcase and the item's name laid over its foot. */
export const splitPane = style({
  position: "relative",
  display: "grid",
  minWidth: 0,
  minHeight: 0,
  selectors: {
    // On its side a phone scrolls the controls past an item that stays put.
    [sideways]: {
      position: "sticky",
      top: 0,
      alignSelf: "start",
      height: "calc(100dvh - 48PX - env(safe-area-inset-bottom, 0px))",
    },
  },
});

export const splitShowcase = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  minWidth: 0,
  minHeight: 0,
  padding: "28px 22px",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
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
    [`${splitPane} > &`]: { padding: "26px 24px 122px" },
    [compact]: { minHeight: "220px" },
    [`:root[data-shell="compact"] ${splitPane} > &`]: {
      padding: "20px 20px 94px",
    },
    [`${compact}::after`]: {
      top: "auto",
      bottom: 0,
      left: "4px",
      right: "4px",
      width: "auto",
      height: "1px",
      background: dividerTokens.cutX,
    },
    [`${sideways}::after`]: {
      top: "4px",
      bottom: "4px",
      left: "auto",
      right: 0,
      width: "1px",
      height: "auto",
      background: dividerTokens.cutY,
    },
  },
});

export const splitShowcaseGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: "0 0 18%",
  background: `radial-gradient(ellipse 58% 52% at 50% 52%, ${tint(t.ink.gold, 17)}, ${tint(t.ink.gold, 5)} 52%, transparent)`,
  pointerEvents: "none",
});

export const splitShowcaseArt = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  height: "332px",
  selectors: {
    [`${splitPane} &`]: { flexShrink: 1, minHeight: 0, height: "384px" },
    [compact]: { height: "216px" },
    [`:root[data-shell="compact"] ${splitPane} &`]: { height: "224px" },
  },
});

globalStyle(`${splitShowcaseArt} > *`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  maxHeight: "100%",
  marginInline: "auto",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});
globalStyle(`${splitShowcaseArt} > ${packArt}`, {
  width: "100%",
  height: "100%",
});
globalStyle(`${splitShowcaseArt} [data-card-face]`, {
  overflow: "visible",
});
globalStyle(`${splitShowcaseArt} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
  marginInline: "auto",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
});

export const splitShowcaseCaption = style({
  position: "relative",
  zIndex: 2,
  margin: 0,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  color: t.ink.muted,
  textAlign: "center",
  maxWidth: "100%",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

/** The item's name and printing, as Collection Play names its deck. */
export const splitIdentity = style({
  position: "absolute",
  zIndex: 3,
  insetInline: "24px",
  bottom: "26px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
  textAlign: "center",
  pointerEvents: "none",
  selectors: {
    [compact]: { insetInline: "20px", bottom: "20px", gap: "6px" },
  },
});
export const splitIdentityTitle = style({
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.18 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
  textWrap: "balance",
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  // The clamp clips at the box, so it has to leave room for descenders.
  paddingBottom: "0.14em",
  marginBottom: "-0.14em",
  overflow: "hidden",
  selectors: { [compact]: { fontSize: t.type.lg, WebkitLineClamp: 1 } },
});
export const splitIdentityMeta = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  maxWidth: "100%",
  minWidth: 0,
  color: t.ink.gold,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  whiteSpace: "nowrap",
});

export const splitControls = style({
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  padding: "28px 32px 26px",
  backgroundColor: stage.controlsBg,
  minWidth: 0,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  fontFamily: t.font.face,
  selectors: {
    [compact]: { padding: "22px 22px 20px", gap: "18px", overflowY: "visible" },
  },
});

/** Back, then what this step is. The end is kept clear for the close button. */
export const splitHeaderRow = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
});

export const splitBackBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  width: "38px",
  height: "38px",
  padding: 0,
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.color.surface,
  color: t.ink.secondary,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: t.color.hover,
      color: t.ink.primary,
    },
    "&:disabled": { opacity: 0.45, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": {
    "(pointer: coarse)": { width: "44PX", height: "44PX", marginTop: 0 },
  },
});
globalStyle(`${splitBackBtn} svg`, { width: "18px", height: "18px" });

export const splitHeader = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  minWidth: 0,
  flex: "0 1 auto",
  paddingRight: "36px",
});

export const splitTitle = style({
  margin: 0,
  font: `500 ${t.type.display}/1.15 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textWrap: "balance",
  overflowWrap: "anywhere",
  color: t.ink.primary,
  selectors: { [compact]: { fontSize: t.type.xl } },
});

export const splitSubtitle = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  lineHeight: 1.3,
  color: t.ink.muted,
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  fontVariantNumeric: "tabular-nums",
});

/** Centres a step's fields between its heading and its actions. */
export const splitFields = style({
  flex: "1 0 auto",
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "20px",
  minWidth: 0,
});

export const splitPriceGroup = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "stretch",
  gap: "10px",
});

export const splitPriceField = style({ gap: "8px" });
export const splitFieldLabel = style({
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.25,
  color: t.ink.muted,
});
globalStyle(`${splitPriceField} > label`, {
  fontSize: t.type.sm,
  color: t.ink.muted,
});
globalStyle(`${splitPriceField} input`, {
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
});
globalStyle(`${splitPriceField} > div:has(input[aria-invalid="true"])`, {
  borderColor: t.status.dangerInk,
});

/** Quotes to take and what the price will do, in one row that holds its place. */
export const splitPriceAside = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "8px",
  minHeight: "20px",
});
export const splitPriceQuotes = style({ minHeight: "34px" });

export const splitQuickChip = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  height: "34px",
  padding: "0 14px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.color.surface,
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: tint(t.ink.goldBright, 46),
      backgroundColor: tint(t.ink.gold, 10),
      color: t.ink.goldBright,
    },
    "&:disabled": { opacity: 0.4, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": { "(pointer: coarse)": { height: "44PX" } },
});

export const splitAutoCross = style({
  display: "inline-flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "5px",
  color: t.ink.gold,
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1.3,
  fontVariantNumeric: "tabular-nums",
});

/** What the terms come to, set into the pane as its own recessed glass. */
export const splitLedger = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  padding: "15px 18px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
});

export const splitLedgerRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  fontSize: t.type.sm,
  lineHeight: 1.3,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
});

export const splitLedgerVal = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  color: t.ink.secondary,
  fontWeight: 500,
  textAlign: "end",
});

export const splitLedgerDivider = style({
  height: "1px",
  width: "100%",
  background: dividerTokens.cutX,
  marginBlock: "2px",
});

export const splitTotalRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1.2,
  color: t.ink.primary,
  fontVariantNumeric: "tabular-nums",
});

export const splitTotalVal = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontSize: t.type.lg,
  fontWeight: 600,
  color: t.ink.gold,
});
export const splitTotalCoins = style({ fontSize: t.type.xl });

export const splitFooter = style([
  dividerTop,
  {
    flexShrink: 0,
    marginTop: "auto",
    paddingTop: "20px",
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    gap: "8px",
  },
]);

export const splitAction = style({
  width: "100%",
  fontVariantNumeric: "tabular-nums",
});

export const splitPrimaryBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  width: "100%",
  minBlockSize: t.size.control,
  padding: "0 18px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.ink.ivory}`,
  backgroundColor: t.ink.ivory,
  color: t.ink.inverse,
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1,
  cursor: "pointer",
  selectors: {
    "&:disabled": { opacity: 0.42, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover:not(:disabled)": {
          backgroundColor: t.ink.ivoryHover,
          borderColor: t.ink.ivoryHover,
        },
      },
    },
  },
});

/** The same action when it takes something away. */
export const splitDangerBtn = style([
  splitPrimaryBtn,
  {
    selectors: {
      "&&": {
        borderColor: t.status.dangerBorder,
        backgroundColor: t.status.dangerFill,
        color: t.status.dangerInk,
      },
    },
    "@media": {
      "(hover: hover)": {
        selectors: {
          "&&:hover:not(:disabled)": {
            borderColor: t.status.dangerInk,
            backgroundColor: tint(t.status.dangerInk, 24),
          },
        },
      },
    },
  },
]);

export const splitCancelLink = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  color: t.ink.muted,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  padding: "8px 20px",
  marginBottom: "-10px",
  cursor: "pointer",
  textDecoration: "none",
  selectors: {
    "&:hover:not(:disabled)": { color: t.ink.primary },
    "&:disabled": { opacity: 0.4, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
      borderRadius: t.radius.sm,
    },
  },
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});

/* Create listing opens on two full-height chambers: Buy beside Sell. */
export const intentBody = style({
  display: "flex",
  flexDirection: "column",
  backgroundColor: stage.controlsBg,
  fontFamily: t.font.face,
});

export const intentHeader = style([
  dividerBottom,
  {
    padding: "24px 32px 22px",
    selectors: { [compact]: { padding: "20px 22px 18px" } },
  },
]);

export const intentGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
});

export const intentCard = style({
  position: "relative",
  isolation: "isolate",
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  minWidth: 0,
  minHeight: "372px",
  padding: "28px 20px 32px",
  border: 0,
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  color: t.ink.primary,
  textAlign: "center",
  fontFamily: t.font.face,
  overflow: "hidden",
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:first-child::after": {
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
    "&:disabled": { cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-4px",
      borderRadius: t.radius.lg,
    },
    [compact]: { minHeight: "284px", padding: "18px 12px 24px" },
    [sideways]: { minHeight: "236px", padding: "10px 12px 18px" },
  },
});

export const intentStage = style({
  position: "relative",
  zIndex: 2,
  flex: 1,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  minHeight: "152px",
  pointerEvents: "none",
  selectors: {
    [`${intentCard}:disabled &`]: { opacity: 0.35 },
    [compact]: { scale: "0.8" },
  },
});

export const intentGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: 0,
  background: `radial-gradient(ellipse 62% 48% at 50% 40%, ${tint(t.ink.gold, 22)}, ${tint(t.ink.gold, 6)} 54%, transparent)`,
  opacity: 0.6,
  pointerEvents: "none",
  selectors: {
    [`${intentCard}:hover:not(:disabled) &`]: { opacity: 1 },
    [`${intentCard}:focus-visible &`]: { opacity: 1 },
    [`${intentCard}:disabled &`]: { opacity: 0 },
  },
  "@media": { [standardMotion]: { transition: "opacity 220ms ease" } },
});

const fan = "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)";

/** Buy: an unnamed card and the coins offered for it. */
export const intentBuyCardSilhouette = style({
  position: "relative",
  zIndex: 1,
  width: "118px",
  height: "164px",
  borderRadius: t.radius.sm,
  border: `1px solid ${tint(t.ink.ivory, 20)}`,
  background:
    "linear-gradient(155deg, rgba(36, 40, 52, 0.96) 0%, rgba(16, 18, 25, 0.98) 100%)",
  boxShadow: t.shadow.card,
  transform: "rotate(-6deg)",
  display: "flex",
  flexDirection: "column",
  padding: "10px",
  gap: "8px",
  selectors: {
    [`${intentCard}:hover:not(:disabled) &`]: {
      transform: "rotate(-9deg) translateY(-4px)",
    },
  },
  "@media": { [standardMotion]: { transition: fan } },
});

export const intentSilhouetteArt = style({
  width: "100%",
  height: "78px",
  borderRadius: t.radius.sm,
  background: `linear-gradient(180deg, ${tint(t.ink.gold, 18)} 0%, rgba(8, 10, 14, 0.72) 100%)`,
  border: `1px solid ${t.glass.divider}`,
});

export const intentSilhouetteLines = style({
  width: "100%",
  flex: 1,
  borderRadius: t.radius.sm,
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  border: `1px solid ${t.glass.divider}`,
});

export const intentBuyCoinPrimary = style({
  position: "absolute",
  zIndex: 2,
  right: "calc(50% - 86px)",
  top: "calc(50% + 22px)",
  width: "60px",
  height: "60px",
  filter: "drop-shadow(0 8px 16px rgba(0, 0, 0, 0.6))",
  transform: "rotate(10deg)",
  selectors: {
    [`${intentCard}:hover:not(:disabled) &`]: {
      transform: "rotate(16deg) translate(4px, -5px) scale(1.06)",
    },
  },
  "@media": { [standardMotion]: { transition: fan } },
});

export const intentBuyCoinEcho = style({
  position: "absolute",
  zIndex: 0,
  left: "calc(50% - 94px)",
  top: "calc(50% - 92px)",
  width: "38px",
  height: "38px",
  opacity: 0.42,
  filter: "blur(1.2px) drop-shadow(0 6px 12px rgba(0, 0, 0, 0.5))",
  transform: "rotate(-14deg)",
});

/** Sell: a real card and pack from the seller's own collection. */
export const intentSellBackCard = style({
  position: "absolute",
  zIndex: 1,
  width: "116px",
  height: "162px",
  borderRadius: t.radius.sm,
  overflow: "hidden",
  boxShadow: t.shadow.card,
  transform: "rotate(-6deg)",
  selectors: {
    "&:not(:last-child)": { transform: "translateX(-34px) rotate(-11deg)" },
    [`${intentCard}:hover:not(:disabled) &`]: {
      transform: "translateY(-4px) rotate(-9deg)",
    },
    [`${intentCard}:hover:not(:disabled) &:not(:last-child)`]: {
      transform: "translateX(-41px) translateY(-4px) rotate(-14deg)",
    },
  },
  "@media": { [standardMotion]: { transition: fan } },
});

export const intentSellFrontPack = style({
  position: "relative",
  zIndex: 2,
  // The pack's picture carries its own margin.
  width: "150px",
  height: "264px",
  marginBlock: "-44px",
  transform: "translateX(24px) rotate(7deg)",
  filter: "drop-shadow(0 14px 26px rgba(0, 0, 0, 0.62))",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  selectors: {
    [`${intentCard}:hover:not(:disabled) &`]: {
      transform: "translateX(31px) translateY(-5px) rotate(10deg)",
    },
  },
  "@media": { [standardMotion]: { transition: fan } },
});

globalStyle(`${intentSellFrontPack} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
});

export const intentCardCopy = style({
  position: "relative",
  zIndex: 3,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "7px",
  selectors: { [`${intentCard}:disabled &`]: { opacity: 0.5 } },
});

export const intentCardTitle = style({
  font: `500 ${t.type.display}/1.15 ${t.font.display}`,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
});

export const intentCardSub = style({
  fontSize: t.type.sm,
  lineHeight: 1.35,
  color: t.ink.secondary,
});

/** Prevent accidental text selection across all Market buttons and steppers. */
globalStyle(
  `${ledgerPage} button, ${splitDialog} button, ${intentDialog} button`,
  {
    userSelect: "none",
    WebkitUserSelect: "none",
  },
);

export const splitPickerList = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  flex: "1 1 0",
  minHeight: 0,
  // Rows line their artwork up with the heading and reach past it on hover.
  marginInline: "-8px",
  paddingBlock: "2px 18px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  contain: "content",
  maskImage: "linear-gradient(180deg, #000 calc(100% - 22px), transparent)",
  WebkitMaskImage:
    "linear-gradient(180deg, #000 calc(100% - 22px), transparent)",
  marginBottom: "-20px",
  selectors: {
    [compact]: { height: "320px", flex: "none" },
    [sideways]: { height: "220px" },
  },
});

export const pickerThumbImg = style({
  width: "100%",
  height: "100%",
  objectFit: "contain",
  display: "block",
  borderRadius: t.radius.sm,
});

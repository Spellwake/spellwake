import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  buttonSpotlight,
  controlTokens as t,
  dividerBottom,
  dividerBottomUnlessLast,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";
import { stageEmpty } from "../../components/stage-empty.css";

/**
 * Market Listings, as approved (ML-01 to ML-11). The page frame, filter panel
 * and inspector column are shared with Collection Cards; these are the
 * toolbar's two rows, the listing rows, the inspector's price and action and
 * the dialogs' parts. Lengths are in the approved references' pixel scale.
 */
const TOOLBAR_STACKED = "cards (inline-size < 52rem)";
const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';
const rule = "#a698774c";
const danger = "#e98a7a";
const glassSurface = t.glass.panel;
const glassControl = t.glass.control;
const glassEdge = t.glass.border;
const glassEdgeHover = "rgba(255, 255, 255, 0.24)";
const ivory = "#efe9d8";
const ivoryHover = "#f7f2e6";
const ivoryInk = "#111113";
const ivoryEdge = "rgba(239, 233, 216, 0.72)";
const eyebrowInk = "#9a958a";
const mutedInk = "#b8b3a6";
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

/**
 * Frosted Glass Ledger page shell: preserves the app's top + side glassmorphic
 * nav while housing Market Listings inside structured smoked-obsidian panes.
 */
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

export const search = style({
  flex: "1 1 280px",
  minWidth: "220px",
  maxWidth: "440px",
  "@container": {
    [TOOLBAR_STACKED]: { flex: "1 1 100%", maxWidth: "none" },
  },
});
globalStyle(`${search} > div > div`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: "12px",
  backgroundColor: glassControl,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  borderColor: glassEdge,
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
  borderRadius: "999px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassControl,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: mutedInk,
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 500,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    '&[aria-pressed="true"]': {
      borderColor: ivoryEdge,
      backgroundColor: "rgba(239, 233, 216, 0.13)",
      color: "#f8f4ea",
      boxShadow: "inset 0 0 0 1px rgba(239, 233, 216, 0.18)",
    },
    '&[aria-expanded="true"]': {
      borderColor: ivoryEdge,
      color: "#f8f4ea",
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
          borderColor: glassEdgeHover,
          color: "#f5f1e6",
        },
      },
    },
    "(prefers-reduced-motion: no-preference)": {
      transition:
        "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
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
  borderRadius: "999px",
  backgroundColor: "rgba(255, 255, 255, 0.08)",
  color: "#c8c2b4",
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    [`${capsule}[aria-pressed="true"] &`]: {
      backgroundColor: "rgba(239, 233, 216, 0.2)",
      color: "#fbf8f0",
    },
  },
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
});

export const sortWrap = style({
  width: t.size.toolbarSelectMd,
  flexShrink: 0,
});
globalStyle(`${sortWrap} [role="option"]`, {
  whiteSpace: "nowrap",
});

export const primaryPill = style([
  buttonSpotlight,
  {
    appearance: "none",
    boxSizing: "border-box",
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    gap: "8px",
    minWidth: t.size.toolbarAction,
    minBlockSize: "48px",
    padding: "0 20px",
    borderRadius: "999px",
    border: `1px solid ${ivory}`,
    backgroundColor: ivory,
    color: ivoryInk,
    fontFamily: t.font.face,
    fontSize: t.type.md,
    fontWeight: 600,
    lineHeight: 1,
    whiteSpace: "nowrap",
    cursor: "pointer",
    boxShadow: "0 6px 20px rgba(0, 0, 0, 0.32)",
    selectors: {
      "&:focus-visible": {
        outline: `2px solid ${t.color.focus}`,
        outlineOffset: "2px",
      },
      "&:disabled": { opacity: 0.45, cursor: "default" },
    },
    "@media": {
      "(hover: hover)": {
        selectors: {
          "&:hover:not(:disabled)": {
            backgroundColor: ivoryHover,
            borderColor: ivoryHover,
            boxShadow: t.shadow.panel,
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
      "(pointer: coarse)": { minBlockSize: "44PX" },
    },
  },
]);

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
  vars: {
    "--scrollbar-thumb": "#6f695c",
    "--scrollbar-track": "transparent",
  },
  scrollbarWidth: "thin",
  scrollbarColor: "var(--scrollbar-thumb) var(--scrollbar-track)",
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
  background: "var(--scrollbar-thumb)",
  borderRadius: "999px",
});
globalStyle(`${productScroll}::-webkit-scrollbar-track`, {
  background: "var(--scrollbar-track)",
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

export const productCard = style({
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

export const productArtBox = style({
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

export const cardBadgeRow = style({
  position: "absolute",
  zIndex: 3,
  bottom: "10px",
  left: "10px",
  display: "flex",
  alignItems: "center",
  gap: "6px",
  pointerEvents: "none",
});

export const productBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minInlineSize: 0,
});

export const productPriceRow = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "8px",
});

export const productPrice = style({
  display: "inline-flex",
  alignItems: "center",
  fontSize: "21px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: "#f7f3e8",
  lineHeight: 1,
});

export const productTitle = style({
  fontSize: "18px",
  fontWeight: 500,
  lineHeight: 1.25,
  color: "#f2ede2",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const productMeta = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  fontSize: t.type.xs,
  color: eyebrowInk,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const srOnly = style({
  position: "absolute",
  width: "1px",
  height: "1px",
  overflow: "hidden",
  clip: "rect(0 0 0 0)",
  whiteSpace: "nowrap",
});

/** Right-side frosted Manafold-style hero inspection pane. */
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

export const inspectorBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  minHeight: 0,
  flex: 1,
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
globalStyle(`${inspectorArtFrame} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
  marginInline: "auto",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
});

export const inspectorHeader = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const inspectorEyebrow = style({
  margin: 0,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  columnGap: "6px",
  rowGap: "4px",
  minWidth: 0,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1.35,
  letterSpacing: "0.08em",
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

export const inspectorAction = style([
  buttonSpotlight,
  {
    appearance: "none",
    boxSizing: "border-box",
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

export const total = style([
  dividerTop,
  dividerBottom,
  {
    display: "flex",
    justifyContent: "space-between",
    alignItems: "center",
    gap: "16px",
    padding: "12px 4px",
    font: `32px/1.2 ${shellTokens.serif}`,
    color: shellTokens.ink,
  },
]);
/** Why a held-open command cannot go on, or that its outcome is unknown. */
export const stageLine = style({
  margin: "14px 0 0",
  textAlign: "center",
  font: `500 20px/1.3 ${t.font.face}`,
  selectors: {
    '&[data-tone="unknown"]': { color: "#e2c27f" },
    '&[data-tone="known"]': { color: shellTokens.ink },
  },
});

/** Create listing keeps one fixed shell for both stages. */
export const pickerQuiet = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  minHeight: "240px",
  font: `500 20px/1.25 ${t.font.face}`,
  color: shellTokens.ink,
});
const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  width: "26px",
  height: "26px",
  borderRadius: "50%",
  border: "3px solid #ffffff26",
  borderTopColor: "#e9dcc4",
  "@media": { [standardMotion]: { animation: `${spin} 1s linear infinite` } },
});

export const buttonSpinner = style({
  width: "16px",
  height: "16px",
  flexShrink: 0,
  "@media": { [standardMotion]: { animation: `${spin} 0.9s linear infinite` } },
});

export const terms = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  paddingTop: "6px",
});
export const field = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,190px) minmax(0,1fr)",
  alignItems: "center",
  gap: "12px 20px",
  padding: "14px 20px",
  border: `1px solid ${rule}`,
  borderRadius: "12px",
  selectors: { [phone]: { gridTemplateColumns: "minmax(0,1fr)" } },
});
export const fieldLabel = style({
  font: `500 20px/1.2 ${t.font.face}`,
  color: shellTokens.ink,
});
/** The stepper keeps its own width rather than stretching across the field. */
export const fieldError = style({
  margin: 0,
  font: `500 18px/1.25 ${t.font.face}`,
  color: "#ff9d7a",
});
/** An empty or quiet list keeps its message and action clear of a phone's dock. */
export const quiet = style({
  // The library's empty state sizes its words from here: a 28px title, as ML-10 shows it.
  fontSize: t.type.xs,
  selectors: { [phone]: { paddingBottom: "130px" } },
});
/** Quiet highest-bid hint on product cards when open buy orders exist. */
export const productBidHint = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  fontSize: t.type.xs,
  fontWeight: 500,
  color: "#c8b489",
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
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

/** Unified Bid/Ask section cards inside the right-hand Market inspector. */
export const bidAskCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "16px",
  borderRadius: "14px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  backgroundColor: "rgba(255, 255, 255, 0.03)",
});

export const bidAskHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const bidAskLabel = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  letterSpacing: "0.1em",
  textTransform: "uppercase",
  color: eyebrowInk,
});

export const bidAskSub = style({
  fontSize: t.type.sm,
  color: mutedInk,
  fontVariantNumeric: "tabular-nums",
});

export const bidAskSubStack = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
});

export const bidAskMore = style({
  position: "absolute",
  top: "calc(100% + 2px)",
  right: 0,
  fontSize: t.type.xs,
  lineHeight: 1.2,
  color: mutedInk,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  pointerEvents: "none",
});

export const bidAskPrice = style({
  display: "inline-flex",
  alignItems: "center",
  fontSize: "21px",
  fontWeight: 600,
  color: "#f7f3e8",
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1,
});

export const bidAskActions = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "10px",
});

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
    borderRadius: "999px",
    border: `1px solid ${glassEdge}`,
    backgroundColor: "rgba(255, 255, 255, 0.05)",
    color: "#f2ede2",
    fontFamily: t.font.face,
    fontSize: t.type.sm,
    fontWeight: 500,
    lineHeight: 1,
    whiteSpace: "nowrap",
    cursor: "pointer",
    selectors: {
      "&:focus-visible": {
        outline: `2px solid ${t.color.focus}`,
        outlineOffset: "2px",
      },
      "&:disabled": { opacity: 0.42, cursor: "default" },
    },
    "@media": {
      "(hover: hover)": {
        selectors: {
          "&:hover:not(:disabled)": {
            borderColor: glassEdgeHover,
            backgroundColor: "rgba(255, 255, 255, 0.1)",
          },
        },
      },
      "(prefers-reduced-motion: no-preference)": {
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

/** Dedicated "My listings" quiet stacked-section styles. */
export const myMarketSections = style({
  display: "flex",
  flexDirection: "column",
  gap: "28px",
  width: "100%",
  paddingTop: "4px",
});

export const myMarketSection = style({
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
});

export const myMarketPanelHead = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  paddingBottom: "10px",
});

export const myMarketPanelTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "21px",
  fontWeight: 500,
  color: "#f5f1e6",
});

export const myMarketList = style({
  display: "flex",
  flexDirection: "column",
  borderRadius: "12px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  backgroundColor: "rgba(12, 15, 22, 0.56)",
  backdropFilter: "blur(12px)",
  WebkitBackdropFilter: "blur(12px)",
  overflow: "hidden",
});

export const myMarketRow = style([
  dividerBottomUnlessLast,
  {
    display: "grid",
    gridTemplateColumns: "46px minmax(0, 1fr) auto",
    alignItems: "center",
    gap: "14px",
    padding: "12px 16px",
    transition: "background-color 140ms ease",
    minWidth: 0,
    selectors: {
      "&:hover": {
        backgroundColor: "rgba(255, 255, 255, 0.03)",
      },
    },
  },
]);

export const myMarketRowPlain = style([
  dividerBottomUnlessLast,
  {
    display: "grid",
    gridTemplateColumns: "minmax(0, 1fr) auto",
    alignItems: "center",
    gap: "14px",
    padding: "12px 16px",
    transition: "background-color 140ms ease",
    minWidth: 0,
    selectors: {
      "&:hover": {
        backgroundColor: "rgba(255, 255, 255, 0.03)",
      },
    },
  },
]);

export const myMarketEmptyLine = style({
  margin: 0,
  padding: "14px 16px",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  color: mutedInk,
});

export const myMarketThumb = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "46px",
  height: "62px",
  padding: "3px",
  borderRadius: "7px",
  backgroundColor: "rgba(7, 8, 12, 0.65)",
  border: "1px solid rgba(255, 255, 255, 0.06)",
  overflow: "hidden",
});
globalStyle(`${myMarketThumb} > *`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  marginInline: "auto",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});
globalStyle(`${myMarketThumb} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
  marginInline: "auto",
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
  fontSize: "17px",
  fontWeight: 500,
  color: "#f4efe4",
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
  color: eyebrowInk,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const myMarketRowEnd = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  flexShrink: 0,
});

export const myMarketRowPrice = style({
  display: "inline-flex",
  alignItems: "center",
  fontFamily: t.font.face,
  fontSize: "21px",
  fontWeight: 600,
  color: "#f6f2e8",
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1,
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

export const dangerPillSmall = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minBlockSize: t.size.compactAction,
  padding: "0 16px",
  borderRadius: "999px",
  border: "1px solid rgba(233, 138, 122, 0.45)",
  backgroundColor: "rgba(183, 88, 74, 0.16)",
  color: danger,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  selectors: {
    "&:disabled": { opacity: 0.45, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover:not(:disabled)": {
          backgroundColor: "rgba(183, 88, 74, 0.28)",
          borderColor: danger,
        },
      },
    },
    "(pointer: coarse)": { minBlockSize: "44PX" },
  },
});

export const secondaryPillSmall = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minBlockSize: t.size.compactAction,
  padding: "0 16px",
  borderRadius: "999px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.05)",
  color: "#ece7dc",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1,
  textDecoration: "none",
  whiteSpace: "nowrap",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover": {
          borderColor: glassEdgeHover,
          backgroundColor: "rgba(255, 255, 255, 0.1)",
        },
      },
    },
    "(pointer: coarse)": { minBlockSize: "44PX" },
  },
});

/** Unified frosted-obsidian modal content styles for Buy, Sell, Buy Order, Cancel. */
export const modalBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  paddingTop: "6px",
  fontFamily: t.font.face,
});

export const modalItem = style({
  display: "grid",
  gridTemplateColumns: "68px minmax(0, 1fr)",
  alignItems: "center",
  gap: "16px",
  padding: "12px",
  borderRadius: "12px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  backgroundColor: "rgba(255, 255, 255, 0.03)",
});

export const modalThumb = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "68px",
  height: "92px",
  padding: "4px",
  borderRadius: "8px",
  backgroundColor: "rgba(7, 8, 12, 0.72)",
  border: "1px solid rgba(255, 255, 255, 0.06)",
  overflow: "hidden",
});
globalStyle(`${modalThumb} > *`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  marginInline: "auto",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});
globalStyle(`${modalThumb} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
  marginInline: "auto",
});

export const modalItemBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minWidth: 0,
});

export const modalItemTitleRow = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
});

export const modalItemName = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "22px",
  fontWeight: 500,
  lineHeight: 1.2,
  color: "#f6f2e8",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const modalItemMeta = style({
  margin: 0,
  fontSize: t.type.sm,
  color: mutedInk,
  display: "flex",
  alignItems: "center",
  gap: "6px",
  fontVariantNumeric: "tabular-nums",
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

export const modalHint = style({
  margin: 0,
  fontSize: t.type.xs,
  lineHeight: 1.45,
  color: eyebrowInk,
});

/** Redesigned My activity scrollable page and KPI summary strip. */
export const activityScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  paddingRight: "4px",
  paddingBottom: "24px",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
});

/* -------------------------------------------------------------------------- */
/* Market dialogs: one Obsidian Glass split stage                             */
/*                                                                            */
/* The item's own chamber on the left, named at its foot, and the decision on */
/* the right. Every step of a flow shares one frame, so it never changes size */
/* between choosing an item and setting its price.                            */
/* -------------------------------------------------------------------------- */

const sideways =
  ':root[data-shell="compact"][data-orientation="landscape"] &';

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
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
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
  alignItems: "flex-start",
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
  marginTop: "4px",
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

export const splitEyebrow = style({
  color: t.ink.gold,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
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
  border: `1px solid ${ivory}`,
  backgroundColor: ivory,
  color: ivoryInk,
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
          backgroundColor: ivoryHover,
          borderColor: ivoryHover,
        },
      },
    },
  },
});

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
  borderRadius: "4px",
  background: `linear-gradient(180deg, ${tint(t.ink.gold, 18)} 0%, rgba(8, 10, 14, 0.72) 100%)`,
  border: `1px solid ${t.glass.divider}`,
});

export const intentSilhouetteLines = style({
  width: "100%",
  flex: 1,
  borderRadius: "4px",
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
  borderRadius: "4px",
});

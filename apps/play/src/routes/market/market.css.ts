import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t, splitStageTokens as stage } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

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
const glassSurface = "rgba(12, 13, 18, 0.78)";
const glassControl = "rgba(14, 15, 20, 0.74)";
const glassEdge = "rgba(255, 255, 255, 0.11)";
const glassEdgeHover = "rgba(255, 255, 255, 0.24)";
const ivory = "#efe9d8";
const ivoryHover = "#f7f2e6";
const ivoryInk = "#111113";
const ivoryEdge = "rgba(239, 233, 216, 0.72)";
const eyebrowInk = "#9a958a";
const mutedInk = "#b8b3a6";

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
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  borderColor: glassEdge,
  boxShadow: "none",
});
globalStyle(`${search} input`, {
  height: "100%",
  border: 0,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: "16px",
  boxShadow: "none",
});

export const filterGroup = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "8px",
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
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  color: mutedInk,
  fontFamily: t.font.face,
  fontSize: "16px",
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
  minWidth: "24px",
  height: "22px",
  padding: "0 7px",
  borderRadius: "999px",
  backgroundColor: "rgba(255, 255, 255, 0.08)",
  color: "#c8c2b4",
  fontSize: "13px",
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
  width: "268px",
});
globalStyle(`${sortWrap} button`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: "999px",
  backgroundColor: glassControl,
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  borderColor: glassEdge,
  fontFamily: t.font.face,
  fontSize: "16px",
  paddingInline: "18px",
  whiteSpace: "nowrap",
});
globalStyle(`${sortWrap} [role="option"]`, {
  whiteSpace: "nowrap",
});

export const secondaryPill = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minBlockSize: "48px",
  padding: "0 18px",
  borderRadius: "999px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassControl,
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  color: "#ece7dc",
  fontFamily: t.font.face,
  fontSize: "16px",
  fontWeight: 500,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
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
          borderColor: glassEdgeHover,
          backgroundColor: "rgba(24, 26, 33, 0.84)",
        },
      },
    },
    "(prefers-reduced-motion: no-preference)": {
      transition: "border-color 140ms ease, background-color 140ms ease",
    },
    "(pointer: coarse)": { minBlockSize: "44PX" },
  },
});

export const primaryPill = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minBlockSize: "48px",
  padding: "0 20px",
  borderRadius: "999px",
  border: `1px solid ${ivory}`,
  backgroundColor: ivory,
  color: ivoryInk,
  fontFamily: t.font.face,
  fontSize: "16px",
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
        },
      },
    },
    "(prefers-reduced-motion: no-preference)": {
      transition:
        "background-color 140ms ease, border-color 140ms ease, transform 120ms ease",
    },
    "(pointer: coarse)": { minBlockSize: "44PX" },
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

export const foilPill = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "3px 9px",
  borderRadius: "999px",
  border: "1px solid rgba(215, 183, 124, 0.45)",
  backgroundColor: "rgba(215, 183, 124, 0.12)",
  color: "#ebd09c",
  fontSize: "13px",
  fontWeight: 600,
  lineHeight: 1,
  flexShrink: 0,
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
  gridTemplateColumns: "repeat(auto-fill, minmax(238px, 1fr))",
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
  backdropFilter: "blur(18px) saturate(130%)",
  WebkitBackdropFilter: "blur(18px) saturate(130%)",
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
          transform: "translateY(-2px)",
        },
      },
    },
    "(prefers-reduced-motion: no-preference)": {
      transition:
        "border-color 140ms ease, background-color 140ms ease, transform 140ms ease, box-shadow 140ms ease",
    },
  },
});

export const productArtBox = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  aspectRatio: "4 / 4.2",
  padding: "16px",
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
  transform:
    "perspective(780px) rotateX(var(--sw-tilt-x, 0deg)) rotateY(var(--sw-tilt-y, 0deg)) scale(var(--sw-tilt-scale, 1))",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
  willChange: "transform",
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
  top: "10px",
  left: "10px",
  right: "10px",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "6px",
  pointerEvents: "none",
});

export const mineBadge = style({
  padding: "3px 9px",
  borderRadius: "999px",
  border: "1px solid rgba(239, 233, 216, 0.32)",
  backgroundColor: "rgba(12, 13, 18, 0.86)",
  color: ivory,
  fontSize: "12px",
  fontWeight: 600,
  lineHeight: 1.1,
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
  gap: "6px",
  fontSize: "21px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: "#f7f3e8",
  lineHeight: 1.1,
});

export const productPriceUnit = style({
  fontSize: "13px",
  fontWeight: 500,
  color: eyebrowInk,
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
  fontSize: "14px",
  color: eyebrowInk,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const qtyStepper = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  padding: "8px 12px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  backgroundColor: "rgba(255, 255, 255, 0.035)",
  fontFamily: t.font.face,
  fontSize: "16px",
});

export const qtyControls = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
});

export const qtyBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "32px",
  height: "32px",
  borderRadius: "8px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.05)",
  color: "#f4efe4",
  fontSize: "18px",
  fontWeight: 600,
  lineHeight: 1,
  cursor: "pointer",
  selectors: {
    "&:disabled": { opacity: 0.35, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover:not(:disabled)": {
          borderColor: glassEdgeHover,
          backgroundColor: "rgba(255, 255, 255, 0.10)",
        },
      },
    },
  },
});

export const qtyValue = style({
  minWidth: "28px",
  textAlign: "center",
  fontSize: "17px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: "#f6f2e8",
});

export const qtyMaxBtn = style({
  appearance: "none",
  border: 0,
  background: "none",
  padding: "4px 6px",
  color: "#d7b77c",
  fontFamily: t.font.face,
  fontSize: "13px",
  fontWeight: 600,
  cursor: "pointer",
  selectors: {
    "&:disabled": { opacity: 0.4, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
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
  background:
    "radial-gradient(120% 85% at 50% 34%, rgba(28, 35, 50, 0.78) 0%, rgba(16, 19, 26, 0.92) 68%, rgba(11, 13, 19, 0.96) 100%)",
  backdropFilter: "blur(20px) saturate(135%)",
  WebkitBackdropFilter: "blur(20px) saturate(135%)",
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
  willChange: "transform",
});

export const inspectorHeader = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const inspectorEyebrow = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: "12px",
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

export const specList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  margin: 0,
});

export const specRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  minHeight: "46px",
  padding: "9px 14px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  backgroundColor: "rgba(255, 255, 255, 0.03)",
  fontFamily: t.font.face,
  fontSize: "16px",
});

export const specLabel = style({
  color: eyebrowInk,
  fontWeight: 500,
  flexShrink: 0,
});

export const specValue = style({
  color: "#f2ede2",
  fontWeight: 500,
  textAlign: "right",
  minInlineSize: 0,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  fontVariantNumeric: "tabular-nums",
});

export const inspectorAction = style({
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
        },
        '&:hover:not(:disabled)[data-tone="danger"]': {
          backgroundColor: "rgba(183, 88, 74, 0.28)",
          borderColor: danger,
        },
      },
    },
    "(prefers-reduced-motion: no-preference)": {
      transition: "background-color 140ms ease, border-color 140ms ease",
    },
    "(pointer: coarse)": { minBlockSize: "44PX" },
  },
});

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

export const dialogItem = style({ padding: "8px 0 4px" });
export const total = style({
  display: "flex",
  justifyContent: "space-between",
  alignItems: "center",
  gap: "16px",
  padding: "12px 4px",
  borderBlock: `1px solid ${rule}`,
  font: `32px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const dialogText = style({
  margin: "18px 0 0",
  font: `24px/1.35 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
/** Why a held-open command cannot go on, or that its outcome is unknown. */
export const stageLine = style({
  margin: "14px 0 0",
  textAlign: "center",
  font: `23px/1.3 ${shellTokens.serif}`,
  selectors: {
    '&[data-tone="unknown"]': { color: "#e2c27f" },
    '&[data-tone="known"]': { color: shellTokens.ink },
  },
});

/** Create listing keeps one fixed shell for both stages. */
export const createDialog = style({
  // A phone's drawer fits its content instead; a fixed height would hide the terms.
  selectors: {
    [`:root:not([data-device="phone"]) &&`]: { height: "min(706px, 100dvh)" },
  },
});
export const pickerBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  minHeight: 0,
  paddingTop: "16px",
});
export const pickerList = style({
  minHeight: "260px",
  maxHeight: "430px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  border: `1px solid ${rule}`,
  borderRadius: "12px",
  padding: "6px",
  selectors: { [phone]: { maxHeight: "none" } },
});
export const pickerQuiet = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  minHeight: "240px",
  font: `24px/1.2 ${shellTokens.serif}`,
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

export const terms = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  paddingTop: "6px",
});
export const backLink = style({
  appearance: "none",
  alignSelf: "flex-start",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  minHeight: "40px",
  padding: "0 6px 0 0",
  border: 0,
  background: "transparent",
  color: shellTokens.ink,
  font: `24px/1 ${shellTokens.serif}`,
  cursor: "pointer",
  selectors: {
    "&:disabled": { opacity: 0.5, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});
globalStyle(`${backLink} svg`, { width: "22px", height: "22px" });
export const termsItem = style({
  display: "grid",
  gridTemplateColumns: "170px minmax(0,1fr)",
  gap: "28px",
  alignItems: "start",
  selectors: {
    [phone]: { gridTemplateColumns: "110px minmax(0,1fr)", gap: "18px" },
  },
});
export const termsArt = style({ display: "block" });
export const termsCopy = style({
  display: "grid",
  gap: "8px",
  paddingTop: "10px",
  font: `25px/1.25 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
globalStyle(`${termsCopy} p`, { margin: 0 });
export const termsName = style({
  margin: 0,
  font: `34px/1.15 ${shellTokens.serif}`,
  fontWeight: 400,
  color: shellTokens.ink,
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
  font: `25px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const fieldControl = style({ display: "grid", gap: "6px", minWidth: 0 });
/** The stepper keeps its own width rather than stretching across the field. */
globalStyle(`${fieldControl} > [role="group"]`, {
  justifySelf: "start",
  width: "min(100%, 280px)",
});
export const fieldError = style({
  margin: 0,
  font: `21px/1.25 ${shellTokens.serif}`,
  color: "#ff9d7a",
});
export const priceField = style({
  position: "relative",
  display: "block",
});
export const priceCoin = style({
  position: "absolute",
  zIndex: 1,
  left: "14px",
  // Centred on the input row, not on the field with its message below.
  top: `calc(${t.size.compact} / 2)`,
  width: "26px",
  height: "26px",
  transform: "translateY(-50%)",
  pointerEvents: "none",
});
globalStyle(`${priceField} input`, { paddingLeft: "50px" });
/** An empty or quiet list keeps its message and action clear of a phone's dock. */
export const quiet = style({
  // The library's empty state sizes its words from here: a 28px title, as ML-10 shows it.
  fontSize: "12px",
  selectors: { [phone]: { paddingBottom: "130px" } },
});
export const feeSummary = style({
  margin: 0,
  padding: "10px 14px",
  borderRadius: "10px",
  border: `1px solid ${rule}`,
  background: "rgba(26, 22, 16, 0.72)",
  font: `14px/1.45 ${t.font.face}`,
  color: shellTokens.ink,
});
export const feeMuted = style({
  color: "#b9ae99",
  fontSize: "13px",
});
export const secondRowStart = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "12px 18px",
});
export const orderList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});
export const orderRow = style({
  appearance: "none",
  display: "grid",
  gridTemplateColumns: "48px minmax(0,1fr) auto",
  alignItems: "center",
  gap: "14px",
  width: "100%",
  padding: "10px 14px",
  borderRadius: "10px",
  border: `1px solid ${rule}`,
  background: "rgba(15, 19, 28, 0.72)",
  color: shellTokens.ink,
  textAlign: "left",
  cursor: "pointer",
  transition: "border-color 140ms ease, background 140ms ease",
  selectors: {
    "&:hover": {
      borderColor: "#d9b878",
      background: "rgba(32, 28, 19, 0.85)",
    },
    '&[aria-selected="true"]': {
      borderColor: "#e7cf9f",
      background: "rgba(56, 46, 26, 0.88)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});
export const orderRowArt = style({
  display: "block",
  width: "48px",
});
export const orderRowCopy = style({
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "2px",
});
export const orderRowName = style({
  font: `20px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});
export const orderRowMeta = style({
  fontSize: "13px",
  color: "#b9ae99",
});
export const orderRowPrice = style({
  fontSize: "13px",
  fontWeight: 500,
  color: "#e7cf9f",
  whiteSpace: "nowrap",
});

/** Quiet highest-bid hint on product cards when open buy orders exist. */
export const productBidHint = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  fontSize: "13px",
  fontWeight: 500,
  color: "#c8b489",
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const inlineCoin = style({
  width: "15px",
  height: "15px",
  display: "block",
  flexShrink: 0,
  transform: "translateY(-0.5px)",
});

export const inlineCoinBtn = style({
  width: "18px",
  height: "18px",
  display: "block",
  flexShrink: 0,
  transform: "translateY(-1px)",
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
  fontSize: "12px",
  fontWeight: 600,
  letterSpacing: "0.1em",
  textTransform: "uppercase",
  color: eyebrowInk,
});

export const bidAskSub = style({
  fontSize: "13px",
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
  fontSize: "12px",
  lineHeight: 1.2,
  color: mutedInk,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  pointerEvents: "none",
});

export const bidAskPrice = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontSize: "24px",
  fontWeight: 600,
  color: "#f7f3e8",
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1.1,
});

export const buyAlert = style({
  margin: 0,
  fontSize: "13px",
  lineHeight: 1.35,
  color: "#e98a7a",
  textAlign: "center",
});

export const bidAskActions = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "10px",
});

export const inspectorActionSecondary = style({
  appearance: "none",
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
  fontSize: "15px",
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
      transition: "border-color 140ms ease, background-color 140ms ease",
    },
    "(pointer: coarse)": { minBlockSize: "44PX" },
  },
});

/** Dedicated "My market" hub styles. */
export const myMarketHeader = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-end",
  justifyContent: "space-between",
  gap: "14px 20px",
});

export const myMarketTitleGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  minWidth: 0,
});

export const myMarketTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "34px",
  fontWeight: 500,
  lineHeight: 1.1,
  color: "#f6f2e8",
});

export const myMarketSummary = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: "15px",
  color: mutedInk,
  fontVariantNumeric: "tabular-nums",
});

export const myMarketGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "20px",
  alignItems: "start",
  selectors: {
    [compact]: { gridTemplateColumns: "minmax(0, 1fr)" },
  },
});

export const myMarketPanel = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  padding: "20px",
  borderRadius: "18px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassSurface,
  backdropFilter: "blur(18px) saturate(130%)",
  WebkitBackdropFilter: "blur(18px) saturate(130%)",
  boxShadow: "0 18px 46px rgba(0, 0, 0, 0.44)",
  minWidth: 0,
});

export const myMarketPanelHead = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
});

export const myMarketPanelTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "22px",
  fontWeight: 500,
  color: "#f5f1e6",
});

export const myMarketLink = style({
  marginLeft: "auto",
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  fontFamily: t.font.face,
  fontSize: "14px",
  fontWeight: 500,
  color: "#d7b77c",
  textDecoration: "none",
  selectors: {
    "&:hover": { textDecoration: "underline" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
      borderRadius: "6px",
    },
  },
});

export const myMarketList = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
});

export const myMarketRow = style({
  display: "grid",
  gridTemplateColumns: "56px minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "14px",
  padding: "12px 14px",
  borderRadius: "12px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  backgroundColor: "rgba(255, 255, 255, 0.03)",
  minWidth: 0,
});

export const myMarketRowPlain = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "14px",
  padding: "12px 14px",
  borderRadius: "12px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  backgroundColor: "rgba(255, 255, 255, 0.03)",
  minWidth: 0,
});

export const myMarketThumb = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "56px",
  height: "74px",
  padding: "4px",
  borderRadius: "8px",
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
  fontFamily: t.font.face,
  fontSize: "13px",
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
  alignItems: "baseline",
  gap: "5px",
  fontFamily: t.font.face,
  fontSize: "17px",
  fontWeight: 600,
  color: "#f6f2e8",
  fontVariantNumeric: "tabular-nums",
});

export const myMarketEmpty = style({
  padding: "28px 12px",
  fontSize: "12px",
});

export const dangerPillSmall = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minBlockSize: "36px",
  padding: "0 14px",
  borderRadius: "999px",
  border: "1px solid rgba(233, 138, 122, 0.45)",
  backgroundColor: "rgba(183, 88, 74, 0.16)",
  color: danger,
  fontFamily: t.font.face,
  fontSize: "14px",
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
  minBlockSize: "36px",
  padding: "0 14px",
  borderRadius: "999px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.05)",
  color: "#ece7dc",
  fontFamily: t.font.face,
  fontSize: "14px",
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
  fontSize: "14px",
  color: mutedInk,
  display: "flex",
  alignItems: "center",
  gap: "6px",
  fontVariantNumeric: "tabular-nums",
});

export const modalFieldRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  padding: "12px 14px",
  borderRadius: "12px",
  border: "1px solid rgba(255, 255, 255, 0.09)",
  backgroundColor: "rgba(255, 255, 255, 0.03)",
});

export const modalFieldLabel = style({
  fontSize: "15px",
  fontWeight: 500,
  color: "#ded9cc",
  flexShrink: 0,
});

export const modalPriceInputWrap = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  width: "160px",
  height: "40px",
  borderRadius: "10px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: "rgba(8, 10, 15, 0.72)",
  paddingInline: "12px",
  gap: "8px",
  selectors: {
    "&:focus-within": {
      borderColor: ivoryEdge,
    },
    '&[data-invalid="true"]': {
      borderColor: danger,
      boxShadow: "0 0 0 1px rgba(233, 138, 122, 0.4)",
    },
  },
});

export const modalPickerSearch = style({
  width: "100%",
});
globalStyle(`${modalPickerSearch} > div > div`, {
  height: "44px",
  minHeight: "44px",
  borderRadius: "10px",
  backgroundColor: "rgba(8, 10, 15, 0.72)",
  borderColor: glassEdge,
  boxShadow: "none",
});
globalStyle(`${modalPickerSearch} input`, {
  height: "100%",
  border: 0,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: "15px",
  boxShadow: "none",
});

export const modalPickerList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  maxHeight: "340px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  paddingRight: "4px",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
});

export const modalPickerRow = style({
  appearance: "none",
  display: "grid",
  gridTemplateColumns: "48px minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "12px",
  width: "100%",
  padding: "10px 12px",
  borderRadius: "12px",
  border: `1px solid rgba(255, 255, 255, 0.08)`,
  backgroundColor: "rgba(255, 255, 255, 0.03)",
  color: "#f2ede2",
  textAlign: "left",
  fontFamily: t.font.face,
  cursor: "pointer",
  selectors: {
    '&[aria-selected="true"]': {
      borderColor: ivoryEdge,
      backgroundColor: "rgba(239, 233, 216, 0.1)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": {
    "(hover: hover)": {
      selectors: {
        '&:hover:not([aria-selected="true"])': {
          borderColor: glassEdgeHover,
          backgroundColor: "rgba(255, 255, 255, 0.06)",
        },
      },
    },
  },
});

export const modalPickerThumb = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "48px",
  height: "64px",
  padding: "3px",
  borderRadius: "7px",
  backgroundColor: "rgba(7, 8, 12, 0.72)",
  border: "1px solid rgba(255, 255, 255, 0.06)",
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
  gap: "5px",
  fontSize: "13px",
  fontWeight: 500,
  color: mutedInk,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const modalPriceInput = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  color: "#f7f3e8",
  fontFamily: t.font.face,
  fontSize: "16px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  width: "100%",
  minWidth: 0,
  outline: "none",
});

export const modalTotalRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "14px 16px",
  borderRadius: "12px",
  border: "1px solid rgba(239, 233, 216, 0.16)",
  backgroundColor: "rgba(239, 233, 216, 0.05)",
});

export const modalTotalLabel = style({
  fontSize: "15px",
  fontWeight: 500,
  color: mutedInk,
});

export const modalTotalValue = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontSize: "20px",
  fontWeight: 600,
  color: "#f7f3e8",
  fontVariantNumeric: "tabular-nums",
});

export const modalHint = style({
  margin: 0,
  fontSize: "13px",
  lineHeight: 1.45,
  color: eyebrowInk,
});

export const modalError = style({
  margin: 0,
  fontSize: "14px",
  color: danger,
});

export const modalActions = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "10px",
  width: "100%",
});

export const modalBtnSecondary = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minBlockSize: "42px",
  padding: "0 18px",
  borderRadius: "999px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.05)",
  color: "#ece7dc",
  fontFamily: t.font.face,
  fontSize: "15px",
  fontWeight: 500,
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
          borderColor: glassEdgeHover,
          backgroundColor: "rgba(255, 255, 255, 0.1)",
        },
      },
    },
  },
});

export const modalBtnPrimary = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  minBlockSize: "42px",
  padding: "0 20px",
  borderRadius: "999px",
  border: `1px solid ${ivory}`,
  backgroundColor: ivory,
  color: ivoryInk,
  fontFamily: t.font.face,
  fontSize: "15px",
  fontWeight: 600,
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
          backgroundColor: ivoryHover,
          borderColor: ivoryHover,
        },
      },
    },
  },
});

export const modalBtnDanger = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minBlockSize: "42px",
  padding: "0 20px",
  borderRadius: "999px",
  border: "1px solid rgba(233, 138, 122, 0.55)",
  backgroundColor: "rgba(183, 88, 74, 0.22)",
  color: danger,
  fontFamily: t.font.face,
  fontSize: "15px",
  fontWeight: 600,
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
          backgroundColor: "rgba(183, 88, 74, 0.34)",
          borderColor: danger,
        },
      },
    },
  },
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

export const activityStats = style({
  display: "grid",
  gridTemplateColumns: "repeat(4, minmax(0, 1fr))",
  gap: "14px",
  selectors: {
    [compact]: { gridTemplateColumns: "repeat(2, minmax(0, 1fr))" },
  },
});

export const activityStatCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "16px 18px",
  borderRadius: "14px",
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassSurface,
  backdropFilter: "blur(16px)",
  WebkitBackdropFilter: "blur(16px)",
});

export const activityStatLabel = style({
  fontFamily: t.font.face,
  fontSize: "12px",
  fontWeight: 600,
  letterSpacing: "0.09em",
  textTransform: "uppercase",
  color: eyebrowInk,
});

export const activityStatValue = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  fontFamily: t.font.face,
  fontSize: "24px",
  fontWeight: 600,
  color: "#f6f2e8",
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1.1,
});

/**
 * Cohesive Two-Tone Split Stage modal system:
 * - Deep charcoal-gray left showcase chamber (#10131a) with warm ambient glow
 * - Lighter smoked-obsidian right controls pane (#191d27) separated by 1px hairline
 * - Proportional sizing on large screens and locked identical width/height across
 *   Step 2 (Select product) and Step 3 (Set price & confirm) so modals never shrink.
 */
export const splitDialog = style({
  width: "min(760px, 90vw)",
  minWidth: "680px",
  backgroundColor: stage.shellBg,
  background: stage.shellBg,
  border: `1px solid ${stage.shellBorder}`,
  borderRadius: stage.shellRadius,
  boxShadow: stage.shellShadow,
  padding: 0,
  selectors: {
    [compact]: { width: "min(460px, calc(100% - 24px))", minWidth: 0 },
  },
});

export const splitDialogWide = splitDialog;

export const intentDialog = style({
  width: "min(560px, 90vw)",
  minWidth: "500px",
  backgroundColor: stage.shellBg,
  background: stage.shellBg,
  border: `1px solid ${stage.shellBorder}`,
  borderRadius: stage.shellRadius,
  boxShadow: stage.shellShadow,
  padding: 0,
  selectors: {
    [compact]: { width: "min(440px, calc(100% - 24px))", minWidth: 0 },
  },
});

globalStyle(
  `${splitDialog} [data-dialog-body], ${splitDialogWide} [data-dialog-body], ${intentDialog} [data-dialog-body]`,
  {
    padding: 0,
    overflow: "hidden",
  },
);

/** Hide the floating X on modals that have a quiet Cancel link at the bottom,
 * while keeping the sr-only [data-dialog-title] focusable so initial focus
 * never lands with a visible ring on the first interactive button. */
export const splitDialogNoClose = style({});
globalStyle(`${splitDialogNoClose} > header > button`, {
  display: "none",
});

export const splitStageGrid = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 44%) minmax(0, 56%)",
  height: "548px",
  minHeight: "548px",
  selectors: {
    [compact]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      height: "auto",
      minHeight: "auto",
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
  padding: "28px 22px",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  borderRight: `1px solid ${stage.paneDivider}`,
  overflow: "hidden",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    [compact]: {
      borderRight: 0,
      borderBottom: `1px solid ${stage.paneDivider}`,
      padding: "20px",
      minHeight: "220px",
    },
  },
});

export const splitShowcaseGlow = style({
  position: "absolute",
  zIndex: 1,
  width: "210px",
  height: "270px",
  borderRadius: "28px",
  background:
    "radial-gradient(circle, rgba(215, 183, 124, 0.18) 0%, rgba(168, 86, 62, 0.08) 48%, transparent 74%)",
  filter: "blur(24px)",
  pointerEvents: "none",
});

export const splitShowcaseFoil = style({
  position: "absolute",
  top: "14px",
  right: "14px",
  zIndex: 4,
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
    [compact]: { height: "216px" },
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
  willChange: "transform",
});

export const splitShowcaseCaption = style({
  position: "relative",
  zIndex: 2,
  margin: 0,
  fontFamily: t.font.face,
  fontSize: "12.5px",
  color: mutedInk,
  textAlign: "center",
  maxWidth: "100%",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const splitControls = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  padding: "26px 26px 20px",
  backgroundColor: "#191d27",
  minWidth: 0,
  minHeight: 0,
  fontFamily: t.font.face,
});

export const splitTopNav = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  marginBottom: "-6px",
});

export const splitBackBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "4px 2px",
  border: 0,
  background: "transparent",
  color: mutedInk,
  fontFamily: t.font.face,
  fontSize: "15px",
  fontWeight: 500,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { color: "#f6f2e8" },
    "&:disabled": { opacity: 0.45, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
      borderRadius: "4px",
    },
  },
});
globalStyle(`${splitBackBtn} svg`, { width: "17px", height: "17px" });

export const splitHeader = style({
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minWidth: 0,
});

export const splitTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "28px",
  fontWeight: 500,
  lineHeight: 1.15,
  color: "#f6f2e8",
});

export const splitSubtitle = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: "15px",
  color: mutedInk,
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  fontVariantNumeric: "tabular-nums",
});

export const splitStepperLine = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const splitStepperSolo = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
});

export const splitStepperPill = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "6px",
  minWidth: "126px",
  height: "40px",
  padding: "0 6px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  backgroundColor: "rgba(255, 255, 255, 0.04)",
});

export const splitStepBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "28px",
  height: "28px",
  borderRadius: "999px",
  border: 0,
  backgroundColor: "transparent",
  color: "#ece7dc",
  fontSize: "17px",
  lineHeight: 1,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: "rgba(255, 255, 255, 0.1)" },
    "&:disabled": { opacity: 0.32, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "1px",
    },
  },
});

export const splitStepValue = style({
  minWidth: "24px",
  textAlign: "center",
  fontSize: "15px",
  fontWeight: 600,
  color: "#f6f2e8",
  fontVariantNumeric: "tabular-nums",
});

export const splitMaxPill = style({
  appearance: "none",
  height: "40px",
  padding: "0 16px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  color: "#e6e0d4",
  fontFamily: t.font.face,
  fontSize: "13.5px",
  fontWeight: 500,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: glassEdgeHover,
      backgroundColor: "rgba(255, 255, 255, 0.09)",
    },
    "&:disabled": { opacity: 0.38, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const splitPriceField = style({
  display: "flex",
  flexDirection: "column",
  gap: "7px",
});

export const splitFieldLabel = style({
  fontSize: "13.5px",
  fontWeight: 500,
  color: "#d4cfc2",
});

export const splitPriceInputWrap = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  width: "100%",
  height: "44px",
  paddingInline: "14px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.13)",
  backgroundColor: "rgba(7, 8, 12, 0.72)",
  selectors: {
    "&:focus-within": { borderColor: ivoryEdge },
    '&[data-invalid="true"]': {
      borderColor: danger,
      boxShadow: "0 0 0 1px rgba(233, 138, 122, 0.42)",
    },
  },
});

export const splitQuickChips = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
});

export const splitQuickChip = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  height: "28px",
  padding: "0 10px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  color: "#cdc6b6",
  fontFamily: t.font.face,
  fontSize: "12px",
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: glassEdgeHover,
      backgroundColor: "rgba(255, 255, 255, 0.09)",
      color: "#f6f2e8",
    },
    "&:disabled": { opacity: 0.4, cursor: "default" },
  },
});

export const splitAutoCrossPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "6px 10px",
  borderRadius: "8px",
  border: "1px solid rgba(215, 183, 124, 0.28)",
  backgroundColor: "rgba(215, 183, 124, 0.09)",
  color: "#e6c98e",
  fontSize: "12.5px",
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
});

export const splitLedger = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  paddingTop: "4px",
});

export const splitLedgerRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  fontSize: "14px",
  color: mutedInk,
  fontVariantNumeric: "tabular-nums",
});

export const splitLedgerVal = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  color: "#e8e3d8",
  fontWeight: 500,
});

export const splitLedgerDivider = style({
  height: "1px",
  width: "100%",
  backgroundColor: "rgba(255, 255, 255, 0.08)",
  marginBlock: "4px",
});

export const splitTotalRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  fontSize: "15.5px",
  fontWeight: 600,
  color: "#f6f2e8",
  fontVariantNumeric: "tabular-nums",
});

export const splitTotalVal = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  fontSize: "17px",
  fontWeight: 600,
  color: "#f6f2e8",
});

export const splitFooter = style({
  marginTop: "auto",
  paddingTop: "8px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "8px",
});

export const splitPrimaryBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  width: "100%",
  minBlockSize: "46px",
  padding: "0 18px",
  borderRadius: "999px",
  border: `1px solid ${ivory}`,
  backgroundColor: ivory,
  color: ivoryInk,
  fontFamily: t.font.face,
  fontSize: "15.5px",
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
  color: mutedInk,
  fontFamily: t.font.face,
  fontSize: "15.5px",
  fontWeight: 500,
  padding: "7px 16px",
  cursor: "pointer",
  textDecoration: "none",
  selectors: {
    "&:hover:not(:disabled)": { color: "#f6f2e8" },
    "&:disabled": { opacity: 0.4, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
      borderRadius: "6px",
    },
  },
});

/** Step 1 of + New listing: B · Atmospheric Cards (Buy | Sell) using real Spellwake assets. */
export const intentBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "22px",
  padding: "28px 28px 28px",
  backgroundColor: "#191d27",
  fontFamily: t.font.face,
});

export const intentGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "16px",
});

export const intentCard = style({
  position: "relative",
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  minHeight: "268px",
  padding: "20px 18px 24px",
  borderRadius: "14px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  backgroundColor: "#10131a",
  color: "#f6f2e8",
  textAlign: "center",
  fontFamily: t.font.face,
  overflow: "hidden",
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  transition:
    "border-color 160ms ease, background-color 160ms ease, transform 160ms ease, box-shadow 160ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: ivoryEdge,
      backgroundColor: "#131720",
      transform: "translateY(-2px)",
      boxShadow: "0 16px 36px rgba(0, 0, 0, 0.48)",
    },
    "&:disabled": { opacity: 0.4, cursor: "default" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const intentStage = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  height: "146px",
  pointerEvents: "none",
});

export const intentGlow = style({
  position: "absolute",
  width: "170px",
  height: "140px",
  borderRadius: "999px",
  background:
    "radial-gradient(circle, rgba(215, 183, 124, 0.24) 0%, rgba(182, 134, 72, 0.08) 52%, transparent 74%)",
  filter: "blur(18px)",
  pointerEvents: "none",
});

/** Buy card silhouette + real Spellwake coins composition. */
export const intentBuyCardSilhouette = style({
  position: "relative",
  zIndex: 1,
  width: "78px",
  height: "108px",
  borderRadius: "7px",
  border: "1px solid rgba(255, 255, 255, 0.16)",
  background:
    "linear-gradient(155deg, rgba(36, 40, 52, 0.92) 0%, rgba(16, 18, 25, 0.96) 100%)",
  boxShadow: "0 14px 28px rgba(0, 0, 0, 0.58)",
  transform: "rotate(-6deg)",
  display: "flex",
  flexDirection: "column",
  padding: "7px",
  gap: "6px",
  transition: "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${intentCard}:hover &`]: {
      transform: "rotate(-9deg) translateY(-3px)",
    },
  },
});

export const intentSilhouetteArt = style({
  width: "100%",
  height: "52px",
  borderRadius: "4px",
  background:
    "linear-gradient(180deg, rgba(215, 183, 124, 0.14) 0%, rgba(8, 10, 14, 0.72) 100%)",
  border: "1px solid rgba(255, 255, 255, 0.08)",
});

export const intentSilhouetteLines = style({
  width: "100%",
  flex: 1,
  borderRadius: "4px",
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  border: "1px solid rgba(255, 255, 255, 0.05)",
});

export const intentBuyCoinPrimary = style({
  position: "absolute",
  zIndex: 2,
  right: "calc(50% - 56px)",
  bottom: "12px",
  width: "40px",
  height: "40px",
  filter: "drop-shadow(0 8px 16px rgba(0, 0, 0, 0.6))",
  transform: "rotate(10deg)",
  transition: "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${intentCard}:hover &`]: {
      transform: "rotate(16deg) translate(3px, -4px) scale(1.06)",
    },
  },
});

export const intentBuyCoinEcho = style({
  position: "absolute",
  zIndex: 0,
  left: "calc(50% - 62px)",
  top: "14px",
  width: "26px",
  height: "26px",
  opacity: 0.42,
  filter: "blur(1.2px) drop-shadow(0 6px 12px rgba(0, 0, 0, 0.5))",
  transform: "rotate(-14deg)",
});

/** Sell card real-collection fan (real card + real pack wrapper). */
export const intentSellBackCard = style({
  position: "absolute",
  zIndex: 1,
  width: "76px",
  height: "106px",
  borderRadius: "6px",
  overflow: "hidden",
  border: "1px solid rgba(255, 255, 255, 0.16)",
  boxShadow: "0 12px 26px rgba(0, 0, 0, 0.56)",
  transform: "translateX(-22px) rotate(-11deg)",
  transition: "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    [`${intentCard}:hover &`]: {
      transform: "translateX(-27px) translateY(-3px) rotate(-14deg)",
    },
  },
});

export const intentSellFrontPack = style({
  position: "relative",
  zIndex: 2,
  width: "66px",
  height: "116px",
  transform: "translateX(14px) rotate(7deg)",
  filter: "drop-shadow(0 14px 26px rgba(0, 0, 0, 0.62))",
  transition: "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  selectors: {
    [`${intentCard}:hover &`]: {
      transform: "translateX(19px) translateY(-4px) rotate(10deg)",
    },
  },
});

globalStyle(`${intentSellFrontPack} [data-pack-wrapper]`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "238 / 420",
});

export const intentCardCopy = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
});

export const intentCardTitle = style({
  fontFamily: shellTokens.serif,
  fontSize: "26px",
  fontWeight: 500,
  lineHeight: 1.1,
  color: "#f6f2e8",
});

export const intentCardSub = style({
  fontSize: "13.5px",
  lineHeight: 1.35,
  color: mutedInk,
  maxWidth: "170px",
});

/** Prevent accidental text selection across all Market buttons and steppers. */
globalStyle(
  `${ledgerPage} button, ${splitDialog} button, ${splitDialogWide} button, ${intentDialog} button, ${splitStepperPill}, ${splitStepValue}, ${qtyControls}, ${qtyValue}`,
  {
    userSelect: "none",
    WebkitUserSelect: "none",
  },
);

export const splitPickerList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  flex: "1 1 0",
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  paddingRight: "4px",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
  contain: "content",
  selectors: {
    [compact]: { height: "280px", flex: "none" },
  },
});

export const pickerThumbImg = style({
  width: "100%",
  height: "100%",
  objectFit: "contain",
  display: "block",
  borderRadius: "4px",
});

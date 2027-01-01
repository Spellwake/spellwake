import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

/**
 * The trade room is one split stage. Both offers lie in the dark chamber with
 * the deal drawn between them, and the lighter pane beside it holds the
 * conversation and your collection.
 */
const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const page = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  height: "100%",
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  padding: "24px 32px 28px",
  color: t.ink.primary,
  fontFamily: t.font.face,
  selectors: {
    [compact]: {
      padding: "18px 20px 24px",
      overflowY: "auto",
      overscrollBehavior: "contain",
    },
    [phone]: { padding: "14px 16px 20px", gap: "14px" },
  },
});

/* -------------------------------------------------------------------------- */
/* Top Focus Header                                                           */
/* -------------------------------------------------------------------------- */

export const header = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  minHeight: "52px",
  selectors: {
    [phone]: { gap: "10px" },
  },
});

export const headerLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
  selectors: {
    [phone]: { gap: "10px" },
  },
});

export const backButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  height: "38px",
  padding: "0 14px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  flexShrink: 0,
  transition:
    "background-color 160ms ease, border-color 160ms ease, color 160ms ease",
  selectors: {
    "&:hover": {
      backgroundColor: t.chrome.hover,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
  },
});
globalStyle(`${backButton} svg`, { width: "16px", height: "16px" });

export const headerIdentity = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
});

export const headerPortraits = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  flexShrink: 0,
  selectors: {
    [phone]: { display: "none" },
  },
});

export const headerHandshake = style({
  display: "inline-grid",
  placeItems: "center",
  color: t.ink.primary,
  flexShrink: 0,
});
globalStyle(`${headerHandshake} svg`, { width: "20px", height: "20px" });

export const title = style({
  margin: 0,
  font: `500 ${t.type.display}/1.15 ${t.font.display}`,
  color: t.ink.primary,
  letterSpacing: "-0.01em",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: {
    [phone]: { fontSize: t.type.xl },
  },
});

export const headerRight = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  flexShrink: 0,
});

export const cancelButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "38px",
  padding: "0 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  transition:
    "background-color 160ms ease, border-color 160ms ease, color 160ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: t.status.dangerFill,
      borderColor: t.status.dangerBorder,
      color: t.status.dangerInk,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

/* -------------------------------------------------------------------------- */
/* Split stage: both offers beside the conversation                           */
/* -------------------------------------------------------------------------- */

export const split = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 424px",
  alignItems: "stretch",
  borderRadius: stage.shellRadius,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.controlsBg,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
  selectors: {
    // Stacked, the room is as tall as what is in it and the page scrolls.
    [compact]: {
      flex: "none",
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const leftColumn = style({
  position: "relative",
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  backgroundColor: stage.showcaseBg,
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      zIndex: 2,
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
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
  },
});

/* -------------------------------------------------------------------------- */
/* Offers (You Receive / You Give)                                            */
/* -------------------------------------------------------------------------- */

export const offerPanel = style({
  flex: "1 1 0",
  minHeight: "200px",
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  selectors: {
    [compact]: { flex: "none" },
  },
});

export const panelHeader = style({
  height: "68px",
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "8px 24px 0",
  selectors: {
    [phone]: { height: "60px", padding: "6px 16px 0" },
  },
});

export const panelHeaderLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minWidth: 0,
});

export const panelTitle = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
});

export const statusPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  height: "28px",
  padding: "0 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.color.surface,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-ready="true"]': {
      borderColor: t.status.liveBorder,
      backgroundColor: t.status.liveFill,
      color: t.status.liveInk,
    },
  },
});

export const statusDot = style({
  width: "7px",
  height: "7px",
  borderRadius: t.radius.pill,
  backgroundColor: t.ink.quiet,
  selectors: {
    [`${statusPill}[data-ready="true"] &`]: {
      backgroundColor: t.status.liveInk,
    },
  },
});

export const stripScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  padding: "12px 24px 22px",
  display: "flex",
  flexWrap: "wrap",
  alignItems: "stretch",
  alignContent: "flex-start",
  gap: "14px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  selectors: {
    // Stacked, each offer is a strip swiped sideways, so no card is cut short.
    [compact]: {
      flexWrap: "nowrap",
      overflowX: "auto",
      overflowY: "hidden",
      overscrollBehaviorX: "contain",
      scrollSnapType: "x proximity",
      scrollPaddingInline: "16px",
    },
    [phone]: { padding: "10px 16px 18px", gap: "12px" },
  },
});

export const stripEmptyCenter = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "12px 20px",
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

/* The same tile Market sells from, without a price ------------------------- */

export const offerCardWrap = style({
  width: "212px",
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  scrollSnapAlign: "start",
  selectors: { [phone]: { width: "188px" } },
});

export const offerCardSurface = style({
  flex: 1,
  height: "100%",
  cursor: "default",
});

/** A trade tile is narrower than a Market one, and names are all it has to say. */
export const offerName = style({
  selectors: { "&&": { fontSize: t.type.md } },
});

export const offerArtButton = style({
  appearance: "none",
  width: "100%",
  padding: 0,
  border: 0,
  backgroundColor: "transparent",
  cursor: "pointer",
  display: "block",
  textAlign: "left",
  selectors: {
    "&:focus-visible": focus,
    '&[data-lifted="true"]': {
      pointerEvents: "none",
    },
  },
});

export const offerArtLiftedTarget = style({
  selectors: {
    '&[data-lifted="true"]': {
      opacity: 0,
      visibility: "hidden",
      pointerEvents: "none",
    },
  },
});

export const zoomPackStage = style({
  width: "100%",
  aspectRatio: "1 / 1",
  display: "grid",
  placeItems: "center",
});

export const offerPrintingLine = style({
  display: "flex",
  flexWrap: "nowrap",
  alignItems: "center",
  gap: "4px",
  font: `500 ${t.type.xs}/1.3 ${t.font.face}`,
  color: t.ink.muted,
  minWidth: 0,
  overflow: "hidden",
  whiteSpace: "nowrap",
});

// A set badge is set solid, which cuts the descenders off a name it has to clip.
globalStyle(`${offerPrintingLine} > span`, { lineHeight: 1.35 });

export const offerTreatmentText = style({
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  minWidth: 0,
});

export const deliveryStatusBar = style([
  dividerTop,
  {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "12px",
    padding: "8px 14px",
    font: `500 ${t.type.xs}/1.3 ${t.font.face}`,
    color: t.ink.muted,
  },
]);

export const offerQuantityWrap = style({
  marginTop: "auto",
  paddingTop: "10px",
  display: "flex",
  justifyContent: "center",
});

export const offerQtyPill = style({
  position: "absolute",
  top: "10px",
  right: "10px",
  zIndex: 2,
  padding: "4px 10px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: stage.controlsBg,
  color: t.ink.primary,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

export const tileCoin = style({
  width: "68px",
  height: "68px",
  objectFit: "contain",
});

export const tilePack = style({
  width: "68px",
  height: "84px",
  display: "grid",
  placeItems: "center",
});

export const packStillBox = style({
  width: "100%",
  height: "100%",
  display: "grid",
  placeItems: "center",
  overflow: "hidden",
});

export const tileArt = style({
  width: "100%",
  height: "100%",
  objectFit: "cover",
  display: "block",
});

export const addTile = style({
  appearance: "none",
  width: "212px",
  minHeight: "318px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  borderRadius: t.radius.lg,
  border: `1px dashed ${tint(t.ink.ivory, 22)}`,
  backgroundColor: "transparent",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  cursor: "pointer",
  flexShrink: 0,
  scrollSnapAlign: "start",
  transition:
    "border-color 160ms ease, background-color 160ms ease, color 160ms ease",
  selectors: {
    "&:hover": {
      borderColor: t.chrome.selectedBorder,
      backgroundColor: t.chrome.hover,
      color: t.ink.primary,
    },
    '&[data-active="true"]': {
      borderColor: t.chrome.selectedBorder,
      color: t.ink.primary,
    },
    "&:focus-visible": { ...focus, outlineOffset: "-3px" },
    [phone]: { width: "188px", minHeight: "0" },
  },
});
globalStyle(`${addTile} svg`, { width: "18px", height: "18px" });

/* -------------------------------------------------------------------------- */
/* The deal: what is wanted next, and Ready. Its height never shifts.         */
/* -------------------------------------------------------------------------- */

/** The smoked band that parts the two offers, edged by tapered hairlines. */
export const exchangeBar = style({
  position: "relative",
  overflow: "hidden",
  flexShrink: 0,
  height: "94px",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "18px",
  padding: "0 24px",
  backgroundColor: stage.controlsBg,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      background: `${dividerTokens.cutX} top / 100% 1px no-repeat, ${dividerTokens.cutX} bottom / 100% 1px no-repeat`,
      pointerEvents: "none",
    },
    '&[data-counting="true"]': {
      backgroundImage: `linear-gradient(90deg, ${tint(t.status.warningInk, 14)}, transparent 62%)`,
    },
    '&[data-uneven="true"]': {
      backgroundImage: `linear-gradient(90deg, ${tint(t.status.dangerInk, 14)}, transparent 62%)`,
    },
    '&[data-complete="true"]': {
      backgroundImage: `linear-gradient(90deg, ${tint(t.status.successInk, 14)}, transparent 62%)`,
    },
    [phone]: { gap: "12px", padding: "0 16px" },
  },
});

export const exchangeLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "16px",
  minWidth: 0,
  flex: 1,
});

export const exchangeIcon = style({
  width: "48px",
  height: "48px",
  borderRadius: t.radius.pill,
  border: `1px solid ${tint(t.ink.gold, 34)}`,
  backgroundColor: stage.showcaseBg,
  color: t.ink.gold,
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  selectors: {
    [`${exchangeBar}[data-uneven="true"] &`]: {
      borderColor: t.status.dangerBorder,
      color: t.status.dangerInk,
    },
    [`${exchangeBar}[data-complete="true"] &`]: {
      borderColor: t.status.successBorder,
      color: t.status.successInk,
    },
    [phone]: { display: "none" },
  },
});
globalStyle(`${exchangeIcon} svg`, { width: "22px", height: "22px" });

export const exchangeText = style({
  margin: 0,
  minWidth: 0,
  font: `500 ${t.type.xl}/1.25 ${t.font.display}`,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
  fontVariantNumeric: "lining-nums",
  textWrap: "balance",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  selectors: {
    [phone]: { fontSize: t.type.md, WebkitLineClamp: 3 },
  },
});

/** Pinned flush to the bottom edge of the fixed bar so its height never shifts. */
export const countdownTrack = style({
  position: "absolute",
  left: 0,
  right: 0,
  bottom: 0,
  height: "4px",
  backgroundColor: t.glass.recessed,
  overflow: "hidden",
  pointerEvents: "none",
});

export const countdownFill = style({
  height: "100%",
  backgroundColor: t.ink.gold,
  transition: "width 120ms linear",
});

export const exchangeActions = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexShrink: 0,
});

export const readyButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  height: "46px",
  minWidth: "136px",
  padding: "0 22px",
  borderRadius: t.radius.pill,
  border: 0,
  backgroundColor: t.ink.ivory,
  color: t.ink.inverse,
  font: `600 ${t.type.md}/1 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  transition: "background-color 160ms ease, opacity 160ms ease",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: t.ink.ivoryHover },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.42, cursor: "default" },
  },
});

/** Stands where Ready does, in the same shape, while the offers are uneven. */
export const unevenButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "46px",
  minWidth: "136px",
  padding: "0 22px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.status.dangerBorder}`,
  backgroundColor: t.status.dangerFill,
  color: t.status.dangerInk,
  font: `600 ${t.type.md}/1 ${t.font.face}`,
  cursor: "default",
  whiteSpace: "nowrap",
});

export const unreadyButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  height: "46px",
  minWidth: "136px",
  padding: "0 22px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.chrome.selectedBorder}`,
  backgroundColor: t.glass.control,
  color: t.ink.primary,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  transition: "background-color 160ms ease, border-color 160ms ease",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: t.chrome.hover },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

/* -------------------------------------------------------------------------- */
/* The pane beside the offers (Conversation | Add Items)                      */
/* -------------------------------------------------------------------------- */

export const sidePanel = style({
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  backgroundColor: stage.controlsBg,
  overflow: "hidden",
  selectors: {
    // Long enough to read in, short enough that its own list still scrolls.
    [compact]: { height: "min(620px, calc(100dvh - 24PX))" },
  },
});

export const sideTabHeader = style([
  dividerBottom,
  {
    height: "68px",
    flexShrink: 0,
    display: "flex",
    alignItems: "stretch",
    padding: "0 14px",
  },
]);
globalStyle(`${sideTabHeader} [role="tablist"]`, {
  height: "100%",
  alignItems: "stretch",
});
globalStyle(`${sideTabHeader} [role="tab"]`, {
  height: "100%",
  minHeight: "68px",
  padding: "0 12px",
});
globalStyle(
  `${sideTabHeader} [role="tab"][aria-selected="true"] > span:last-child`,
  {
    bottom: "0px",
  },
);

export const sideTabPanel = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});

/* Add Items Drawer --------------------------------------------------------- */

export const pickerBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});

export const pickerControls = style([
  dividerBottom,
  {
    flexShrink: 0,
    display: "flex",
    flexDirection: "column",
    gap: "10px",
    padding: "14px 16px",
  },
]);

export const inventoryList = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  padding: "10px 12px 14px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const inventoryRow = style({
  display: "flex",
  alignItems: "center",
  gap: "11px",
  minHeight: "66px",
  padding: "8px 10px 8px 8px",
  borderRadius: t.radius.md,
  border: "1px solid transparent",
  transition: "background-color 150ms ease, border-color 150ms ease",
  selectors: {
    "&:hover": { backgroundColor: t.chrome.hover },
    '&[data-added="true"]': {
      borderColor: tint(t.ink.goldBright, 40),
      backgroundColor: tint(t.ink.gold, 9),
    },
  },
});

export const rowThumb = style({
  width: "56px",
  height: "46px",
  borderRadius: t.radius.sm,
  overflow: "hidden",
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: stage.showcaseBg,
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
});

export const rowThumbPack = style([
  rowThumb,
  {
    padding: "3px",
  },
]);

export const rowThumbImg = style({
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: "center 22%",
  display: "block",
});

export const rowInfo = style({
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "3px",
});

export const rowName = style({
  font: `500 ${t.type.md}/1.2 ${t.font.display}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const rowSub = style({
  display: "flex",
  alignItems: "center",
  gap: "4px",
  minWidth: 0,
  font: `400 ${t.type.xs}/1.25 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

globalStyle(`${rowSub} > span`, { lineHeight: 1.35 });

export const rowTrailing = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  flexShrink: 0,
});

export const rowAvail = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.quiet,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const rowAddBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "36px",
  height: "36px",
  padding: 0,
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.color.surface,
  color: t.ink.secondary,
  cursor: "pointer",
  flexShrink: 0,
  transition:
    "color 150ms ease, border-color 150ms ease, background-color 150ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivory,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.38, cursor: "default" },
  },
  "@media": { "(pointer: coarse)": { width: "44PX", height: "44PX" } },
});
globalStyle(`${rowAddBtn} svg`, { width: "18px", height: "18px" });

export const coinFooter = style([
  dividerTop,
  {
    flexShrink: 0,
    display: "flex",
    flexDirection: "column",
    gap: "8px",
    padding: "14px 20px 18px",
  },
]);

export const coinFooterHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});

export const coinFooterTitle = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  color: t.ink.primary,
});

export const coinFooterIcon = style({
  width: "18px",
  height: "18px",
  flexShrink: 0,
  display: "block",
});

export const coinBalance = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const coinFooterControls = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
});

export const coinInputWrap = style({
  flex: 1,
  minWidth: 0,
  display: "flex",
  alignItems: "center",
  gap: "8px",
  height: "44px",
  padding: "0 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.color.field,
  transition: "border-color 150ms ease",
  selectors: {
    "&:focus-within": { borderColor: t.chrome.selectedBorder },
  },
});

export const coinInput = style({
  flex: 1,
  minWidth: 0,
  border: 0,
  backgroundColor: "transparent",
  color: t.ink.primary,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  outline: "none",
  selectors: {
    "&::placeholder": { color: t.ink.quiet },
    "&:disabled": { opacity: 0.45 },
  },
});

export const coinActionBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "96px",
  height: "44px",
  padding: "0 10px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.chrome.selectedBorder}`,
  backgroundColor: t.chrome.selected,
  color: t.ink.ivory,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  flexShrink: 0,
  transition:
    "background-color 150ms ease, border-color 150ms ease, opacity 150ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: t.chrome.hover,
      borderColor: t.ink.gold,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.4, cursor: "default" },
  },
});

export const emptyStateWrap = style({
  flex: 1,
  minHeight: "200px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "16px 12px",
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

/* Loading / Terminal States ------------------------------------------------ */

export const centerState = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "24px",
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

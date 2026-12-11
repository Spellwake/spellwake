import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTop,
} from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';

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
    [compact]: { padding: "18px 20px 24px" },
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
});

export const headerLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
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
  font: `500 ${t.type.display}/1.15 ${shellTokens.serif}`,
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
/* Concept C Split-Stage Grid (Left Offers + Right 416px Dual-Mode Panel)     */
/* -------------------------------------------------------------------------- */

export const split = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 416px",
  gap: "24px",
  alignItems: "stretch",
  selectors: {
    [compact]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "16px",
    },
  },
});

export const leftColumn = style({
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "16px",
});

/* -------------------------------------------------------------------------- */
/* Offer Panels (You Receive / You Give)                                      */
/* -------------------------------------------------------------------------- */

export const offerPanel = style({
  flex: "1 1 0",
  minHeight: "200px",
  display: "flex",
  flexDirection: "column",
  borderRadius: t.radius.xl,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
});

export const panelHeader = style([
  dividerBottom,
  {
    height: "56px",
    flexShrink: 0,
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "12px",
    padding: "0 20px",
  },
]);

export const panelHeaderLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minWidth: 0,
});

export const panelTitle = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.2 ${shellTokens.serif}`,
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
  backgroundColor: t.glass.control,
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
  padding: "16px 20px",
  display: "flex",
  flexWrap: "wrap",
  alignItems: "stretch",
  alignContent: "flex-start",
  gap: "14px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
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

/* Market-identical Offer Card wrapper -------------------------------------- */

export const offerCardWrap = style({
  width: "212px",
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
});

export const offerCardSurface = style({
  flex: 1,
  height: "100%",
  cursor: "default",
});

export const offerBody = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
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

export const offerTreatmentText = style({
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  minWidth: 0,
});

export const offerQuantityWrap = style({
  marginTop: "auto",
  paddingTop: "8px",
  display: "flex",
  justifyContent: "center",
});
globalStyle(`${offerQuantityWrap} > div`, {
  width: "100%",
  transition: "border-color 150ms ease",
});
globalStyle(`${offerQuantityWrap} > div:focus-within`, {
  borderColor: t.chrome.selectedBorder,
});
globalStyle(`${offerQuantityWrap} input`, {
  flex: 1,
  minWidth: 0,
  width: "auto",
  outline: "none",
});
globalStyle(`${offerQuantityWrap} input:focus-visible`, {
  outline: "none",
});

export const offerQtyPill = style({
  position: "absolute",
  top: "8px",
  right: "8px",
  zIndex: 2,
  padding: "2px 8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.elevated,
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

export const tileStepper = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "2px",
  height: "36px",
  padding: "0 4px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.chrome.selectedBorder}`,
  backgroundColor: t.glass.control,
});

export const stepperBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "28px",
  height: "28px",
  borderRadius: t.radius.sm,
  border: 0,
  backgroundColor: "transparent",
  color: t.ink.secondary,
  cursor: "pointer",
  transition: "background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: t.chrome.hover,
      color: t.ink.ivory,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.35, cursor: "default" },
  },
});
globalStyle(`${stepperBtn} svg`, { width: "14px", height: "14px" });

export const stepperCount = style({
  minWidth: "22px",
  textAlign: "center",
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  color: t.ink.primary,
  fontVariantNumeric: "tabular-nums",
});

export const addTile = style({
  appearance: "none",
  width: "212px",
  minHeight: "310px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  borderRadius: t.radius.xl,
  border: `1px dashed ${t.glass.border}`,
  backgroundColor: "transparent",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  cursor: "pointer",
  flexShrink: 0,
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
      backgroundColor: t.chrome.selected,
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
  },
});
globalStyle(`${addTile} svg`, { width: "18px", height: "18px" });

/* -------------------------------------------------------------------------- */
/* Middle Exchange & 5-Second Countdown Bar (STRICT FIXED 94px HEIGHT)        */
/* -------------------------------------------------------------------------- */

export const exchangeBar = style({
  position: "relative",
  overflow: "hidden",
  flexShrink: 0,
  height: "94px",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "18px",
  padding: "0 22px",
  borderRadius: t.radius.xl,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  selectors: {
    '&[data-counting="true"]': {
      borderColor: t.status.warningBorder,
    },
    '&[data-uneven="true"]': {
      borderColor: t.status.dangerBorder,
    },
    '&[data-complete="true"]': {
      borderColor: t.status.successBorder,
    },
  },
});

export const exchangeLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
  flex: 1,
});

export const exchangeIcon = style({
  width: "52px",
  height: "52px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  color: t.ink.gold,
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  selectors: {
    [`${exchangeBar}[data-counting="true"] &`]: {
      borderColor: t.status.warningBorder,
      backgroundColor: t.status.warningFill,
    },
    [`${exchangeBar}[data-uneven="true"] &`]: {
      borderColor: t.status.dangerBorder,
      backgroundColor: t.status.dangerFill,
      color: t.status.dangerInk,
    },
    [`${exchangeBar}[data-complete="true"] &`]: {
      borderColor: t.status.successBorder,
      backgroundColor: t.status.successFill,
      color: t.status.successInk,
    },
  },
});
globalStyle(`${exchangeIcon} svg`, { width: "24px", height: "24px" });

export const exchangeCopy = style({
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "3px",
  minWidth: 0,
  flex: 1,
});

export const exchangeText = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const exchangeSub = style({
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

/** Pinned flush to the bottom edge of the fixed 84px bar so height never shifts. */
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
  height: "42px",
  minWidth: "136px",
  padding: "0 22px",
  borderRadius: t.radius.pill,
  border: 0,
  backgroundColor: t.ink.ivory,
  color: t.ink.inverse,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  transition: "background-color 160ms ease, opacity 160ms ease",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: t.ink.ivoryHover },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.42, cursor: "default" },
  },
});

/** Solid red pill matching the Ready button's exact shape, fill weight, and typography. */
export const unevenButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  height: "42px",
  minWidth: "136px",
  padding: "0 22px",
  borderRadius: t.radius.pill,
  border: 0,
  backgroundColor: "#c84644" /* token-allow: solid destructive primary pill matching ivory Ready CTA */,
  color: t.ink.primary,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "not-allowed",
  whiteSpace: "nowrap",
});

export const unreadyButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  height: "42px",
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
/* Right 416px Dual-Mode Panel (Conversation | Add Items)                     */
/* -------------------------------------------------------------------------- */

export const sidePanel = style({
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  borderRadius: t.radius.xl,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
  selectors: {
    [compact]: { minHeight: "460px" },
  },
});

export const sideTabHeader = style([
  dividerBottom,
  {
    height: "56px",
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
  minHeight: "56px",
  padding: "0 12px",
});
globalStyle(`${sideTabHeader} [role="tab"][aria-selected="true"] > span:last-child`, {
  bottom: "0px",
});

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

export const segmentedTrack = style({
  display: "grid",
  gridTemplateColumns: "1fr 1fr",
  gap: "2px",
  padding: "3px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
});

export const segmentedBtn = style({
  position: "relative",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "34px",
  padding: "0 12px",
  border: 0,
  borderRadius: t.radius.sm,
  backgroundColor: "transparent",
  color: t.ink.muted,
  font: `500 ${t.type.md}/1 ${shellTokens.serif}`,
  cursor: "pointer",
  transition: "color 160ms ease",
  selectors: {
    "&:hover:not([aria-pressed='true'])": { color: t.ink.goldBright },
    '&[aria-pressed="true"]': { color: t.ink.ivory },
    "&:focus-visible": focus,
  },
});

export const segmentedPill = style({
  position: "absolute",
  inset: 0,
  borderRadius: t.radius.sm,
  backgroundColor: t.chrome.selected,
  border: `1px solid ${t.chrome.selectedBorder}`,
  pointerEvents: "none",
});

export const segmentedLabel = style({
  position: "relative",
  zIndex: 1,
});

export const inventoryList = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  padding: "10px 14px 14px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const inventoryRow = style({
  display: "flex",
  alignItems: "center",
  gap: "11px",
  minHeight: "62px",
  padding: "7px 10px 7px 7px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
  transition: "background-color 150ms ease, border-color 150ms ease",
  selectors: {
    "&:hover": {
      backgroundColor: t.chrome.hover,
      borderColor: t.glass.border,
    },
    '&[data-added="true"]': {
      backgroundColor: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
    },
  },
});

export const rowThumb = style({
  width: "56px",
  height: "46px",
  borderRadius: t.radius.sm,
  overflow: "hidden",
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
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
  font: `500 ${t.type.md}/1.2 ${shellTokens.serif}`,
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
  backgroundColor: t.glass.control,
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
});
globalStyle(`${rowAddBtn} svg`, { width: "18px", height: "18px" });

export const coinFooter = style([
  dividerTop,
  {
    flexShrink: 0,
    display: "flex",
    flexDirection: "column",
    gap: "8px",
    padding: "12px 16px 14px",
    backgroundColor: t.glass.recessed,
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
  height: "38px",
  padding: "0 12px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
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
  width: "92px",
  height: "38px",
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

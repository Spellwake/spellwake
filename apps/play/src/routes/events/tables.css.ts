import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/* ── Top Filter & Host Toolbar ── */
export const toolbar = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  flexWrap: "wrap",
  minHeight: "48px",
  selectors: {
    [phone]: { gap: "8px" },
  },
});

export const searchField = style({
  flex: "1 1 260px",
  maxWidth: "420px",
  minWidth: "200px",
  selectors: {
    [phone]: { flex: "1 1 100%", maxWidth: "none" },
  },
});

export const filterSelect = style({
  flex: "0 0 auto",
  width: t.size.toolbarSelectSm,
  selectors: {
    [phone]: { flex: "1 1 148px", width: "auto", minWidth: "140px" },
  },
});

export const toolbarSpacer = style({
  flex: "1 1 auto",
  selectors: {
    [phone]: { display: "none" },
  },
});

/* ── Quiet Board Card (matches League Standings boardCard) ── */
const boardCols = "minmax(0, 1fr) 156px 140px";
const boardColsCompact = "minmax(0, 1fr) 116px";

export const boardCard = style({
  flex: 1,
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
});

export const boardHead = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: boardCols,
  alignItems: "center",
  gap: "16px",
  padding: "13px 28px",
  borderBottom: `1px solid ${t.glass.divider}`,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
  selectors: {
    [phone]: {
      gridTemplateColumns: boardColsCompact,
      gap: "10px",
      padding: "12px 16px",
    },
  },
});

export const boardHeadEnd = style({
  textAlign: "right",
});

export const boardHeadDesktopOnly = style({
  textAlign: "right",
  selectors: {
    [phone]: { display: "none" },
  },
});

export const boardBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});
globalStyle(`${boardBody}:focus-visible`, focus);

/** Quiet hairline-flanked group divider (mirrors Standings railGroupLabel). */
export const groupDivider = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  padding: "14px 28px 8px",
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
  selectors: {
    "&:first-child": { paddingTop: "12px" },
    "&::before": {
      content: '""',
      height: "1px",
      width: "16px",
      background: dividerTokens.cutX,
      flexShrink: 0,
    },
    "&::after": {
      content: '""',
      height: "1px",
      flex: 1,
      background: dividerTokens.cutX,
    },
    [phone]: { padding: "12px 16px 6px" },
  },
});

export const tableRow = style({
  display: "grid",
  gridTemplateColumns: boardCols,
  alignItems: "center",
  gap: "16px",
  minHeight: "74px",
  padding: "10px 28px",
  borderBottom: `1px solid ${t.glass.divider}`,
  backgroundColor: "transparent",
  color: t.ink.primary,
  textAlign: "left",
  cursor: "pointer",
  transition: "background-color 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:last-child": { borderBottom: "none" },
    "&:hover": {
      backgroundColor: t.chrome.hover,
    },
    '&[aria-selected="true"]': {
      backgroundColor: t.chrome.selected,
      boxShadow: `inset 0 1px 0 ${t.chrome.selectedBorder}, inset 0 -1px 0 ${t.chrome.selectedBorder}`,
    },
    '&[data-active="true"]': {
      backgroundColor: "rgba(231, 207, 159, 0.08)" /* token-allow: active row tint matching Standings own-row */,
    },
    '&[data-active="true"][aria-selected="true"]': {
      backgroundColor: "rgba(231, 207, 159, 0.13)" /* token-allow: selected active row tint */,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-2px",
    },
    [phone]: {
      gridTemplateColumns: boardColsCompact,
      gap: "10px",
      minHeight: "66px",
      padding: "10px 16px",
    },
  },
});

export const tableCellMain = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
});

export const portraitWrap = style({
  flexShrink: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
});

/** Official Spellwake emblem medallion for system-scheduled events. */
export const eventEmblem = style({
  width: "50px",
  height: "50px",
  borderRadius: t.radius.pill,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  backgroundColor: t.glass.recessed,
  border: `1px solid ${t.glass.border}`,
  boxShadow: t.shadow.card,
});

export const eventEmblemImg = style({
  width: "24px",
  height: "24px",
  objectFit: "contain",
});

export const rowMain = style({
  minWidth: 0,
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "3px",
});

export const rowTitleLine = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
});

export const liveDot = style({
  width: "7px",
  height: "7px",
  borderRadius: t.radius.pill,
  backgroundColor: t.status.liveInk,
  flexShrink: 0,
});

export const rowTitle = style({
  margin: 0,
  font: `500 ${t.type.md}/1.28 ${t.font.face}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const rowMeta = style({
  display: "block",
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const metaDot = style({
  opacity: 0.45,
  marginInline: "6px",
});

export const inlineCoin = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  fontVariantNumeric: "tabular-nums",
  fontWeight: 600,
  color: t.ink.primary,
  whiteSpace: "nowrap",
});

export const inlineCoinImg = style({
  width: "16px",
  height: "16px",
  objectFit: "contain",
  display: "block",
  flexShrink: 0,
});

export const seatsCell = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "10px",
  flexShrink: 0,
});

export const seatPips = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  selectors: {
    [phone]: { display: "none" },
  },
});

export const seatPip = style({
  width: "6px",
  height: "6px",
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.border,
  selectors: {
    '&[data-filled="true"]': {
      backgroundColor: t.ink.gold,
    },
  },
});

export const seatCount = style({
  font: `500 ${t.type.md}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  minWidth: "34px",
  textAlign: "right",
});

export const trailCell = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  minWidth: 0,
  selectors: {
    [phone]: { display: "none" },
  },
});

export const entryText = style({
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  maxWidth: "100%",
  selectors: {
    '&[data-paid="true"]': {
      color: t.ink.primary,
    },
  },
});

/* ── Right-Hand Inspector (matches Market & Collection SplitStage) ── */
export const inspectorBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  minHeight: 0,
});

export const inspectorTopRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  minWidth: 0,
});

export const inspectorCountdown = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  flexShrink: 0,
  padding: "4px 10px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  font: `500 ${t.type.xs}/1.1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-urgent="true"]': {
      color: t.status.warningInk,
      borderColor: t.status.warningBorder,
    },
  },
});

export const inspectorCountdownNums = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "1px",
  fontWeight: 600,
  color: t.ink.primary,
  selectors: {
    [`${inspectorCountdown}[data-urgent="true"] &`]: {
      color: t.status.warningInk,
    },
  },
});

export const inspectorDivider = style({
  height: "1px",
  width: "100%",
  background: dividerTokens.cutX,
  flexShrink: 0,
});

export const inspectorSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const sectionLabelRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
});

export const sectionLabelValue = style({
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  textTransform: "none",
  letterSpacing: 0,
  fontWeight: 500,
});

/** Two-column seated player roster so full usernames fit cleanly in 416px. */
export const rosterList = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "10px 14px",
});

export const rosterItem = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minWidth: 0,
});

export const seatBotCircle = style({
  width: "34px",
  height: "34px",
  borderRadius: t.radius.pill,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  backgroundColor: t.glass.recessed,
  border: `1px solid ${t.glass.border}`,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.secondary,
});

export const seatOpenCircle = style({
  width: "34px",
  height: "34px",
  borderRadius: t.radius.pill,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  border: `1px dashed ${t.glass.border}`,
  color: t.ink.quiet,
  font: `400 ${t.type.sm}/1 ${t.font.face}`,
});

export const seatName = style({
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  selectors: {
    '&[data-open="true"]': {
      color: t.ink.quiet,
      fontWeight: 400,
    },
    '&[data-self="true"]': {
      color: t.ink.gold,
    },
  },
});

export const ledger = style({
  margin: 0,
  display: "flex",
  flexDirection: "column",
});

export const ledgerRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  minHeight: "42px",
  padding: "9px 0",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      insetInline: 0,
      insetBlockEnd: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
    "&:first-child": { paddingTop: 0, minHeight: "34px" },
    "&:last-child": { paddingBottom: 0, minHeight: "34px" },
    "&:last-child::after": { display: "none" },
  },
});

export const ledgerKey = style({
  margin: 0,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.secondary,
});

export const ledgerVal = style({
  margin: 0,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  textAlign: "right",
  selectors: {
    '&[data-urgent="true"]': {
      color: t.status.warningInk,
    },
  },
});

export const inspectorActions = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  marginTop: "4px",
});

export const ctaButton = style({
  gap: "9px",
});

export const ctaArrow = style({
  width: "17px",
  height: "17px",
  flexShrink: 0,
  "@media": {
    [standardMotion]: {
      transition: "transform 200ms cubic-bezier(0.22, 1, 0.36, 1)",
    },
  },
});

globalStyle(`${ctaButton}:hover:not(:disabled) ${ctaArrow}`, {
  transform: "translate3d(4px, 0, 0)",
});

export const fullWidthAction = style({
  width: "100%",
  justifyContent: "center",
});

/* ── Host Table Dialog Form ── */
export const dialogForm = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
});

export const formRowTwo = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "12px",
  selectors: {
    [phone]: { gridTemplateColumns: "1fr" },
  },
});

export const formFooter = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "10px",
  paddingTop: "8px",
  borderTop: `1px solid ${t.glass.divider}`,
});

/* ── Focused Table Lobby View (/events/:eventId) ── */
export const lobbyHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  flexWrap: "wrap",
});

export const lobbyHeaderLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
});

export const lobbyTitleGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  minWidth: 0,
});

export const lobbyTitle = style({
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

export const lobbyMetaRight = style({
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
  selectors: {
    '&[data-urgent="true"]': {
      color: t.status.warningInk,
    },
  },
});

export const lobbySeatsHeader = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "16px 24px",
  borderBottom: `1px solid ${t.glass.divider}`,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
});

export const lobbySeatsHeaderRight = style({
  font: `400 ${t.type.sm}/1.2 ${t.font.face}`,
  letterSpacing: 0,
  textTransform: "none",
  color: t.ink.muted,
});

export const lobbySeatsGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "12px",
  padding: "20px 24px",
  selectors: {
    [compact]: { gridTemplateColumns: "1fr", padding: "16px" },
  },
});

export const lobbySeatCard = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  padding: "12px 16px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
  selectors: {
    '&[data-open="true"]': {
      borderStyle: "dashed",
      borderColor: t.glass.border,
      backgroundColor: "transparent",
    },
    '&[data-self="true"]': {
      borderColor: t.chrome.selectedBorder,
      backgroundColor: "rgba(231, 207, 159, 0.08)" /* token-allow: self seat tint */,
    },
  },
});

export const lobbySeatInfo = style({
  minWidth: 0,
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "2px",
});

export const lobbySeatName = style({
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const lobbySeatSub = style({
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.muted,
});

export const roomChatSlot = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  paddingTop: "4px",
});

export const roomChatPlaceholder = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  color: t.ink.quiet,
});

export const compactLobbyPanel = style({
  display: "none",
  selectors: {
    [compact]: {
      display: "flex",
      flexDirection: "column",
      gap: "14px",
      padding: "18px",
      borderRadius: t.radius.xl,
      border: `1px solid ${t.glass.border}`,
      backgroundColor: t.glass.panel,
      backdropFilter: t.glass.blurPanel,
      WebkitBackdropFilter: t.glass.blurPanel,
    },
  },
});

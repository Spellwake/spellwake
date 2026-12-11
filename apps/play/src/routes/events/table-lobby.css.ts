import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/* -------------------------------------------------------------------------- */
/* Host Table Creation Modal                                                  */
/* -------------------------------------------------------------------------- */

export const hostModalBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  paddingTop: "4px",
});

export const modalFormGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "14px",
  selectors: {
    [phone]: { gridTemplateColumns: "1fr" },
  },
});

export const modalField = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  minWidth: 0,
});

export const modalFieldLabel = style({
  font: `600 ${t.type.xs}/1.15 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
});

export const switchLabel = style({
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.secondary,
});

export const hostModalActions = style({
  width: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
});

export const modalFooter = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  paddingTop: "14px",
  borderTop: `1px solid ${t.glass.divider}`,
});

export const modalHint = style({
  font: `400 ${t.type.xs}/1.3 ${t.font.face}`,
  color: t.ink.muted,
});

/* -------------------------------------------------------------------------- */
/* Focused Live Table Lobby Page (Mirrors TradePage 416px Split-Stage)        */
/* -------------------------------------------------------------------------- */

export const page = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  height: "100%",
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 28px`,
  color: t.ink.primary,
  fontFamily: t.font.face,
  containerName: "table-lobby",
  containerType: "inline-size",
  selectors: {
    [compact]: {
      padding: "18px 20px 24px",
      gap: "14px",
      height: "auto",
      overflowY: "auto",
    },
    [phone]: { padding: "14px 16px 20px", gap: "12px" },
  },
});

export const header = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  minHeight: "52px",
  flexWrap: "wrap",
});

export const headerLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  flex: "1 1 260px",
});

export const headerTitle = style({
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

export const headerTitleGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  minWidth: 0,
});

export const headerTitleRow = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
});

export const headerSubtitle = style({
  font: `400 ${t.type.xs}/1.3 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const headerRight = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexShrink: 0,
  selectors: {
    [phone]: { flexWrap: "wrap", gap: "8px" },
  },
});

export const visibilitySegmentedTrack = style({
  display: "inline-grid",
  gridAutoFlow: "column",
  gridAutoColumns: "minmax(0, 1fr)",
  gap: "2px",
  padding: "3px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  flexShrink: 0,
  selectors: {
    '&[data-disabled="true"]': {
      opacity: 0.72,
    },
  },
});

export const visibilitySegmentedBtn = style({
  position: "relative",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "30px",
  padding: "0 12px",
  border: 0,
  borderRadius: t.radius.sm,
  backgroundColor: "transparent",
  color: t.ink.muted,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  "@media": {
    [standardMotion]: {
      transition: "color 150ms ease",
    },
  },
  selectors: {
    "&:hover:not(:disabled):not([aria-checked='true'])": {
      color: t.ink.primary,
    },
    '&[aria-checked="true"]': {
      color: t.ink.ivory,
    },
    "&:disabled": {
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

export const visibilitySegmentedPill = style({
  position: "absolute",
  inset: 0,
  borderRadius: t.radius.sm,
  backgroundColor: t.chrome.selected,
  border: `1px solid ${t.chrome.selectedBorder}`,
  pointerEvents: "none",
});

export const visibilitySegmentedLabel = style({
  position: "relative",
  zIndex: 1,
});

/* Split Grid: Left Stacked Column + Right 416px Utility Card (Trade pattern) */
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
  gap: "14px",
});

/* Slim Single-Row Loadout Bar (Constructed Deck Picker or Limited Summary) */
export const loadoutLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  flex: 1,
});

export const deckBoxSlot = style({
  width: "34px",
  height: "42px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  overflow: "hidden",
});

export const loadoutLabel = style({
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
  flexShrink: 0,
});

export const deckSelectWrap = style({
  flex: 1,
  minWidth: "160px",
  maxWidth: "340px",
});

export const limitedSummaryText = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  minWidth: 0,
});

export const limitedTitle = style({
  font: `500 ${t.type.md}/1.25 ${shellTokens.serif}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const limitedSub = style({
  font: `400 ${t.type.xs}/1.25 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

/* Seats Board Card (Mirrors League Standings boardCard with Fixed Grid Cols) */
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

export const boardHeader = style({
  height: "64px",
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  padding: "0 22px",
  borderBottom: `1px solid ${t.glass.divider}`,
  selectors: {
    [phone]: { padding: "0 14px", gap: "10px" },
  },
});

export const boardTitleGroup = style({
  display: "flex",
  alignItems: "baseline",
  gap: "10px",
  minWidth: 0,
});

export const boardTitle = style({
  font: `500 ${t.type.lg}/1.2 ${shellTokens.serif}`,
  color: t.ink.primary,
});

export const boardCount = style({
  font: `600 ${t.type.sm}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
});

export const rosterSearchWrap = style({
  width: "210px",
  flexShrink: 0,
  selectors: {
    [phone]: { width: "148px" },
  },
});

const seatCols = "26px minmax(0, 1fr) 92px 36px";
const seatColsTeam = "26px minmax(0, 1fr) 92px 92px 36px";
const seatColsCompact = "22px minmax(0, 1fr) 84px 36px";

export const seatRow = style({
  display: "grid",
  gridTemplateColumns: seatCols,
  alignItems: "center",
  gap: "12px",
  minHeight: "60px",
  padding: "8px 22px",
  borderBottom: `1px solid ${t.glass.divider}`,
  transition: "background-color 120ms ease",
  selectors: {
    "&:last-child": { borderBottom: "none" },
    "&:hover": { backgroundColor: t.chrome.hover },
    '&[data-self="true"]': {
      backgroundColor:
        "rgba(231, 207, 159, 0.08)" /* token-allow: own-row tint matching Standings */,
    },
    '&[data-teams="true"]': {
      gridTemplateColumns: seatColsTeam,
    },
    [phone]: {
      gridTemplateColumns: seatColsCompact,
      gap: "8px",
      padding: "8px 14px",
      minHeight: "56px",
    },
  },
});

export const seatIndex = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.quiet,
  textAlign: "right",
});

export const seatName = style({
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const seatOpenLabel = style({
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const seatOpenCircle = style({
  width: "36px",
  height: "36px",
  borderRadius: t.radius.pill,
  border: `1px dashed ${t.glass.border}`,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  color: t.ink.quiet,
  flexShrink: 0,
});

export const hostTag = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "3px 8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.chrome.selectedBorder}`,
  backgroundColor: t.chrome.selected,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.gold,
  flexShrink: 0,
});

export const lentTag = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "3px 8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.secondary,
  flexShrink: 0,
});

export const statusPill = style({
  minWidth: "90px",
  height: "28px",
  padding: "0 12px",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "5px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-ready="true"]': {
      color: t.status.successInk,
      backgroundColor: t.status.successFill,
      borderColor: t.status.successBorder,
      /* token-allow: subtle top specular highlight matching TradeReadinessBadge */
      boxShadow: "inset 0 1px 0 rgba(212, 245, 219, 0.16)",
    },
    [phone]: { minWidth: "82px", padding: "0 10px" },
  },
});

export const readyCheckIcon = style({
  display: "block",
  flexShrink: 0,
  transform: "translateY(0.5px)",
});

export const readyButtonContent = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  lineHeight: 1,
});

export const iconActionButton = style({
  width: "36px",
  minWidth: "36px",
  height: "36px",
  padding: "0 !important",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
});

export const seatMenuTrigger = style({
  appearance: "none",
  width: "32px",
  height: "32px",
  padding: 0,
  margin: 0,
  borderRadius: t.radius.pill,
  border: "1px solid transparent",
  backgroundColor: "transparent",
  color: t.ink.muted,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition:
        "background-color 140ms ease, border-color 140ms ease, color 140ms ease",
    },
  },
  selectors: {
    "&:hover": {
      backgroundColor: t.chrome.hover,
      borderColor: t.glass.border,
      color: t.ink.primary,
    },
    '&[aria-expanded="true"]': {
      backgroundColor: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivory,
    },
    "&:focus-visible": focus,
  },
});

/* Fixed-Height Footer Bar (Zero-Shift 5-Second Countdown, Trade exchangeBar pattern) */
export const footerBar = style({
  position: "relative",
  flexShrink: 0,
  minHeight: "72px",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  padding: "12px 22px",
  borderTop: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
  overflow: "hidden",
  selectors: {
    [phone]: { padding: "12px 14px", flexWrap: "wrap" },
  },
});

export const footerSummary = style({
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.muted,
  minWidth: 0,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: {
    '&[data-counting="true"]': {
      color: t.ink.gold,
      fontWeight: 500,
    },
  },
});

export const footerActions = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexShrink: 0,
});

export const countdownTrack = style({
  position: "absolute",
  insetInline: 0,
  insetBlockEnd: 0,
  height: "3px",
  backgroundColor: t.glass.divider,
  pointerEvents: "none",
});

export const countdownFill = style({
  height: "100%",
  backgroundColor: t.ink.gold,
  "@media": {
    [standardMotion]: {
      transition: "width 120ms linear",
    },
  },
});

/* -------------------------------------------------------------------------- */
/* Right 416px Dual-Mode Card: Chat | Rules (Exact TradePage sidePanel)       */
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
    [compact]: { minHeight: "420px" },
  },
});

export const sideTabHeader = style({
  height: "64px",
  flexShrink: 0,
  display: "flex",
  alignItems: "stretch",
  padding: "0 14px",
  borderBottom: `1px solid ${t.glass.divider}`,
});
globalStyle(`${sideTabHeader} > *`, {
  flex: 1,
});

export const chatPanel = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});

export const chatAvatarBtn = style({
  appearance: "none",
  padding: 0,
  margin: 0,
  border: 0,
  background: "transparent",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  borderRadius: t.radius.pill,
  cursor: "pointer",
  flexShrink: 0,
  "@media": {
    [standardMotion]: {
      transition: "transform 140ms ease",
    },
  },
  selectors: {
    "&:hover": { transform: "scale(1.06)" },
    "&:focus-visible": focus,
  },
});

export const rulesBody = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  padding: "18px 22px 20px",
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const rulesSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const rulesSectionTitle = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
});

export const lobbyPrizeList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const lobbyPrizeRow = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  padding: "8px 10px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
});

export const lobbyPrizeRank = style({
  minWidth: "34px",
  padding: "3px 6px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  textAlign: "center",
  flexShrink: 0,
  selectors: {
    '&[data-rank="1"]': {
      borderColor: t.chrome.selectedBorder,
      backgroundColor: t.chrome.selected,
      color: t.ink.goldBright,
    },
  },
});

export const lobbyPrizeThumbBtn = style({
  width: "32px",
  height: "42px",
  padding: 0,
  border: "none",
  background: "transparent",
  borderRadius: t.radius.sm,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  cursor: "zoom-in",
  overflow: "hidden",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.chrome.selectedBorder}`,
      outlineOffset: "2px",
    },
  },
});

export const lobbyPrizeThumbImg = style({
  width: "100%",
  height: "100%",
  objectFit: "cover",
  display: "block",
  borderRadius: t.radius.sm,
});

export const lobbyPrizeInfo = style({
  minWidth: 0,
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "3px",
});

export const lobbyPrizeName = style({
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const lobbyPrizeCoinValue = style({
  marginLeft: "auto",
  selectors: {
    "&&": {
      fontSize: t.type.sm,
      fontWeight: 600,
    },
  },
});

const qtyBadgeBase = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  padding: "3px 6px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.chrome.selectedBorder}`,
  backgroundColor: stage.showcaseBg,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.ivory,
  whiteSpace: "nowrap",
  flexShrink: 0,
});

export const lobbyPrizeQty = qtyBadgeBase;

/* Direction A: Spatial Seat Medallions (2–64 seats) & Team Containers */
export const medallionStage = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  padding: "24px 26px",
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "16px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  selectors: {
    '&[data-large="true"]': { justifyContent: "flex-start" },
    [phone]: { padding: "14px", justifyContent: "flex-start" },
  },
});

export const medallionGrid = style({
  width: "100%",
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "repeat(4, minmax(0, 1fr))",
  gridAutoRows: "minmax(188px, 1fr)",
  gap: "16px",
  selectors: {
    '&[data-cols="2"]': {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      gap: "18px",
    },
    '&[data-cols="3"]': {
      gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
      gap: "16px",
    },
    [`${medallionStage}[data-large="true"] &`]: {
      flex: "none",
      gridAutoRows: "160px",
    },
    [compact]: {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      gridAutoRows: "minmax(160px, auto)",
      gap: "12px",
    },
  },
});

const seatJoinEnter = keyframes({
  from: {
    opacity: 0,
    transform: "translateY(8px) scale(0.96)",
  },
  to: {
    opacity: 1,
    transform: "translateY(0) scale(1)",
  },
});

export const seatMedallion = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  minHeight: "188px",
  padding: "22px 16px 18px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  textAlign: "center",
  "@media": {
    [standardMotion]: {
      animation: `${seatJoinEnter} 280ms cubic-bezier(0.22, 1, 0.36, 1) both`,
      transition: "border-color 140ms ease, background-color 140ms ease",
    },
  },
  selectors: {
    '&[data-density="roomy"]': {
      minHeight: "224px",
      padding: "28px 20px 22px",
      gap: "12px",
    },
    '&[data-density="compact"]': {
      minHeight: "156px",
      padding: "16px 12px 14px",
      gap: "8px",
    },
    '&[data-self="true"]': {
      borderColor: t.chrome.selectedBorder,
      backgroundColor: t.chrome.selected,
    },
  },
});

export const seatMedallionOpen = style({
  position: "relative",
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  minHeight: "188px",
  padding: "22px 16px 18px",
  borderRadius: t.radius.lg,
  border: `1px dashed ${t.glass.border}`,
  backgroundColor: "transparent",
  color: t.ink.muted,
  textAlign: "center",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
    },
  },
  selectors: {
    '&[data-density="roomy"]': {
      minHeight: "224px",
      padding: "28px 20px 22px",
      gap: "12px",
    },
    '&[data-density="compact"]': {
      minHeight: "156px",
      padding: "16px 12px 14px",
      gap: "8px",
    },
    "&:hover:not(:disabled)": {
      borderColor: t.chrome.selectedBorder,
      backgroundColor: t.chrome.hover,
      color: t.ink.primary,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.chrome.selectedBorder}`,
      outlineOffset: "2px",
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
  },
});

export const seatMedallionOpenStatic = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  minHeight: "188px",
  padding: "22px 16px 18px",
  borderRadius: t.radius.lg,
  border: `1px dashed ${t.glass.border}`,
  backgroundColor: "transparent",
  color: t.ink.muted,
  textAlign: "center",
  opacity: 0.72,
  selectors: {
    '&[data-density="roomy"]': {
      minHeight: "224px",
      padding: "28px 20px 22px",
      gap: "12px",
    },
    '&[data-density="compact"]': {
      minHeight: "156px",
      padding: "16px 12px 14px",
      gap: "8px",
    },
  },
});

export const boxOptionStill = style({
  width: "30px",
  height: "30px",
  objectFit: "contain",
  flexShrink: 0,
  display: "block",
});

export const cubeDockStill = style({
  width: "46px",
  height: "46px",
  objectFit: "contain",
  flexShrink: 0,
  display: "block",
});

export const cubeShowcaseStill = style({
  width: "66px",
  height: "66px",
  objectFit: "contain",
  display: "block",
});

export const deckOptionIssue = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "2px 6px",
  borderRadius: t.radius.sm,
  backgroundColor: t.status.dangerFill,
  border: `1px solid ${t.status.dangerBorder}`,
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  color: t.status.dangerInk,
  whiteSpace: "nowrap",
});

export const seatCornerTopRight = style({
  position: "absolute",
  top: "12px",
  right: "12px",
  zIndex: 2,
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
});

export const seatMedallionMenu = style({
  margin: "-4px 0",
  flexShrink: 0,
});

export const seatHostCorner = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  height: "24px",
  padding: "0 9px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.chrome.selectedBorder}`,
  backgroundColor: t.chrome.selected,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.gold,
  pointerEvents: "none",
});

export const seatLentCorner = style({
  display: "inline-flex",
  alignItems: "center",
  height: "24px",
  padding: "0 9px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.secondary,
  pointerEvents: "none",
});

export const seatProfileAvatarBtn = style({
  appearance: "none",
  padding: 0,
  margin: 0,
  border: 0,
  background: "transparent",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  borderRadius: t.radius.pill,
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: "transform 150ms ease",
    },
  },
  selectors: {
    "&:hover": { transform: "scale(1.04)" },
    "&:active": { transform: "scale(0.98)" },
    "&:focus-visible": focus,
  },
});

export const seatProfileNameBtn = style({
  appearance: "none",
  padding: "2px 6px",
  margin: "-14px -6px -2px",
  border: 0,
  borderRadius: t.radius.sm,
  background: "transparent",
  maxWidth: "100%",
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: "color 140ms ease, background-color 140ms ease",
    },
  },
  selectors: {
    [`${seatMedallion}[data-density="roomy"] &`]: {
      marginTop: "-18px",
    },
    [`${seatMedallion}[data-density="compact"] &`]: {
      marginTop: "-10px",
    },
    "&:hover": {
      color: t.ink.ivoryHover,
      backgroundColor: t.chrome.hover,
    },
    "&:focus-visible": focus,
  },
});

export const seatReadyIndicator = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-ready="true"]': {
      color: t.status.successInk,
    },
  },
});

export const seatOpenMedallionIcon = style({
  width: "64px",
  height: "64px",
  borderRadius: t.radius.pill,
  border: `1px dashed ${t.glass.border}`,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  color: t.ink.muted,
});

export const seatMedallionName = style({
  marginTop: "-12px",
  maxWidth: "100%",
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: {
    [`${seatMedallion}[data-density="roomy"] &`]: {
      marginTop: "-16px",
    },
    [`${seatMedallion}[data-density="compact"] &`]: {
      marginTop: "-8px",
    },
  },
});

export const seatMedallionBadges = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  flexWrap: "wrap",
});

export const seatWarningTag = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "2px 7px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.status.warningBorder}`,
  backgroundColor: t.status.warningFill,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.status.warningInk,
  flexShrink: 0,
});

export const teamsGrid = style({
  width: "100%",
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "18px",
  selectors: {
    [compact]: { gridTemplateColumns: "minmax(0, 1fr)" },
  },
});

export const teamContainer = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  padding: "18px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
});

export const teamContainerHeader = style({
  minHeight: "34px",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  flexShrink: 0,
});

export const teamContainerTitle = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.gold,
});

export const teamMedallionGrid = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "repeat(auto-fit, minmax(150px, 1fr))",
  gridAutoRows: "minmax(180px, 1fr)",
  gap: "12px",
  selectors: {
    '&[data-stack="true"]': {
      gridTemplateColumns: "1fr",
    },
  },
});

/* Limited Pack Strip in Footer Dock + Visual Pack Grid in Rules & Prizes */
export const dockPackStrip = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  padding: "2px 6px 4px 2px",
  minWidth: 0,
  overflowX: "auto",
  scrollbarWidth: "none",
});

export const dockPackThumbBtn = style({
  position: "relative",
  width: "40px",
  height: "50px",
  padding: 0,
  border: "none",
  background: "transparent",
  borderRadius: t.radius.sm,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  cursor: "zoom-in",
  "@media": {
    [standardMotion]: {
      transition: "transform 150ms ease",
    },
  },
  selectors: {
    "&:hover": { transform: "scale(1.06)" },
    "&:focus-visible": focus,
  },
});

export const dockPackQtyBadge = style([
  qtyBadgeBase,
  {
    position: "absolute",
    right: "-4px",
    bottom: "-2px",
    padding: "2px 5px",
    pointerEvents: "none",
  },
]);

export const dockPackMoreBadge = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "28px",
  padding: "0 8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  flexShrink: 0,
});

export const dockPackDivider = style({
  width: "1px",
  height: "28px",
  backgroundColor: t.glass.divider,
  flexShrink: 0,
});

export const lobbyPackGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "8px",
});

export const lobbyPackCard = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  padding: "12px 8px 10px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  textAlign: "center",
  minWidth: 0,
});

export const lobbyPackQtyCorner = style([
  qtyBadgeBase,
  {
    position: "absolute",
    top: "6px",
    right: "6px",
  },
]);

export const seatOpenSub = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.quiet,
});

export const rulesLedger = style({
  margin: 0,
  display: "flex",
  flexDirection: "column",
});

export const rulesRow = style({
  position: "relative",
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "14px",
  minHeight: "42px",
  padding: "10px 0",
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
    "&:last-child::after": { display: "none" },
  },
});

export const rulesKey = style({
  margin: 0,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.muted,
});

export const rulesVal = style({
  margin: 0,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  textAlign: "right",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
});

/* Lend Deck & Invite Dialog Lists */
export const checklist = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  maxHeight: "320px",
  overflowY: "auto",
});

export const checkRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 12px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
});

export const checkRowTitle = style({
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.primary,
});

export const checkRowSub = style({
  font: `400 ${t.type.xs}/1.25 ${t.font.face}`,
  color: t.ink.muted,
});

export const hostModalDialog = style({
  selectors: {
    "&&": {
      maxHeight: "min(820px, calc(100dvh - 48px))",
      backgroundColor: stage.shellBg,
      background: stage.shellBg,
      border: `1px solid ${stage.shellBorder}`,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
    "&&::backdrop": {
      background: t.glass.recessed,
      backdropFilter: t.glass.blurControl,
    },
  },
});

export const coinFieldIcon = style({
  width: "24px",
  height: "24px",
  objectFit: "contain",
  display: "block",
  flexShrink: 0,
  pointerEvents: "none",
  /* token-allow: canonical CoinAmount coin drop-shadow */
  filter: "drop-shadow(0 2px 6px rgba(0, 0, 0, 0.5))",
});

export const packOptionPrice = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  font: `600 ${t.type.xs}/1 ${t.font.mono}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.goldBright,
  whiteSpace: "nowrap",
});

export const packOwnedTag = style([qtyBadgeBase, { padding: "2px 6px" }]);

export const optionCardThumb = style({
  width: "18px",
  height: "25px",
  borderRadius: t.radius.sm,
  objectFit: "cover",
  display: "block",
  flexShrink: 0,
});

export const prizeCardArtImg = style({
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  borderRadius: t.radius.sm,
  objectFit: "contain",
  display: "block",
  pointerEvents: "none",
  userSelect: "none",
});

export const packCostSummary = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  paddingTop: "12px",
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.secondary,
  selectors: {
    "&::before": {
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

export const entryFeePlus = style({
  font: `600 ${t.type.md}/1 ${t.font.mono}`,
  color: t.ink.muted,
  userSelect: "none",
  flexShrink: 0,
});

export const sectionCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "14px 16px",
  borderRadius: t.radius.md,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
});

export const sectionHeaderBtn = style({
  position: "relative",
  width: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  padding: 0,
  border: "none",
  backgroundColor: "transparent",
  color: t.ink.secondary,
  cursor: "pointer",
  textAlign: "left",
  selectors: {
    '&[data-open="true"]': {
      paddingBottom: "10px",
    },
    '&[data-open="true"]::after': {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
    "&:hover": {
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
  },
});

export const sectionChevronOpen = style({
  color: t.ink.muted,
  flexShrink: 0,
  transform: "rotate(0deg)",
  "@media": {
    [standardMotion]: {
      transition: "transform 160ms ease, color 120ms ease",
    },
  },
});

export const sectionChevronClosed = style([
  sectionChevronOpen,
  {
    transform: "rotate(-90deg)",
  },
]);

export const collapsibleBody = style({
  overflow: "hidden",
});

export const collapsibleInner = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const nameVisibilityRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1.55fr) minmax(0, 1fr)",
  gap: "10px",
  "@media": {
    "(max-width: 520px)": {
      gridTemplateColumns: "1fr",
    },
  },
});

export const sectionTitle = style({
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.secondary,
});

export const bottomMiscGroup = style({
  display: "flex",
  flexDirection: "column",
  borderRadius: t.radius.md,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
});

export const bottomMiscRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 14px",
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

export const lockedEntryField = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  minHeight: "38px",
  padding: "8px 12px",
  borderRadius: t.radius.sm,
  border: `1px dashed ${t.glass.border}`,
  backgroundColor: stage.shellBg,
  color: t.ink.muted,
  cursor: "default",
  userSelect: "none",
  opacity: 0.78,
});

export const lockedEntryLeft = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.secondary,
});

export const lockedEntryBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "2px 7px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
});

export const compactCoinAmount = style({
  fontSize: t.type.xs,
});

export const entryEstimateCoin = style({
  selectors: {
    "&&": {
      fontSize: t.type.md,
    },
  },
});

export const entryFeeValueGroup = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
  flexWrap: "wrap",
  gap: "4px 6px",
});

export const entryBreakdownInline = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "2px",
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const entryBreakdownPart = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "3px",
});

export const entryBreakdownSetWrap = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  lineHeight: 0,
  transform: "translateY(-0.5px)",
});

globalStyle(`${entryBreakdownSetWrap} img`, {
  height: "18px",
  width: "auto",
  maxWidth: "26px",
  objectFit: "contain",
});

export const entryBreakdownOp = style({
  marginInline: "3px",
});

export const entryBreakdownCoinIcon = style({
  width: "17px",
  height: "17px",
  objectFit: "contain",
  display: "block",
  flexShrink: 0,
  transform: "translateY(-0.5px)",
});

export const entryFeeTrailing = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
});

const prizeRankBase = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "36px",
  padding: "2px 7px",
  borderRadius: t.radius.sm,
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:hover": {
      filter: "brightness(1.12)",
    },
    "&:focus-visible": focus,
  },
});

export const prizeRankGold = style([
  prizeRankBase,
  {
    backgroundColor: "rgba(232, 189, 98, 0.20)" /* token-allow: rank-tier gold medal fill */,
    border: "1px solid rgba(238, 198, 112, 0.52)" /* token-allow: rank-tier gold medal border */,
    color: "#f6dc96" /* token-allow: rank-tier gold medal ink */,
  },
]);

export const prizeRankSilver = style([
  prizeRankBase,
  {
    backgroundColor: "rgba(194, 206, 224, 0.16)" /* token-allow: rank-tier silver medal fill */,
    border: "1px solid rgba(206, 218, 236, 0.44)" /* token-allow: rank-tier silver medal border */,
    color: "#e2eaf5" /* token-allow: rank-tier silver medal ink */,
  },
]);

export const prizeRankBronze = style([
  prizeRankBase,
  {
    backgroundColor: "rgba(196, 122, 74, 0.18)" /* token-allow: rank-tier bronze medal fill */,
    border: "1px solid rgba(208, 136, 88, 0.44)" /* token-allow: rank-tier bronze medal border */,
    color: "#e4a67a" /* token-allow: rank-tier bronze medal ink */,
  },
]);

export const prizeRankNeutral = style([
  prizeRankBase,
  {
    backgroundColor: t.glass.recessed,
    border: `1px solid ${t.glass.divider}`,
    color: t.ink.muted,
  },
]);

export const prizeSortBtn = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "3px 8px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: stage.shellBg,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.secondary,
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:hover": {
      color: t.ink.primary,
      borderColor: t.glass.border,
      backgroundColor: t.chrome.hover,
    },
    "&:focus-visible": focus,
  },
});

export const packTrayWell = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  padding: "12px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.elevated,
  boxShadow: "inset 0 2px 6px rgba(0, 0, 0, 0.34)" /* token-allow: recessed imprinted tray shadow */,
});

export const packTrayHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const packTrayTitle = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.primary,
});

export const packTrayMuted = style({
  fontWeight: 400,
  color: t.ink.muted,
});

export const packTrayQuota = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
});

export const packTrayQuotaDone = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.status.successInk,
});

export const packTrayProgressTrack = style({
  width: "100%",
  height: "3px",
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.divider,
  overflow: "hidden",
});

export const packTrayProgressFill = style({
  height: "100%",
  borderRadius: t.radius.pill,
  backgroundColor: t.ink.gold,
  "@media": {
    [standardMotion]: {
      transition: "width 160ms ease",
    },
  },
});

export const packTrayProgressFillDone = style({
  height: "100%",
  borderRadius: t.radius.pill,
  backgroundColor: t.status.successInk,
  "@media": {
    [standardMotion]: {
      transition: "width 160ms ease",
    },
  },
});

const BOOSTER_TRAY_MIN_H = "168px";
const PRIZE_TRAY_MIN_H = "194px";

export const packTrayEmptyBooster = style({
  minHeight: BOOSTER_TRAY_MIN_H,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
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

export const packTrayEmptyPrize = style({
  minHeight: PRIZE_TRAY_MIN_H,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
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

export const packTrayGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "8px",
  alignContent: "start",
  "@media": {
    "(max-width: 520px)": {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
    },
  },
});

export const packTrayGridBooster = style([
  packTrayGrid,
  { minHeight: BOOSTER_TRAY_MIN_H },
]);

export const packTrayGridPrize = style([
  packTrayGrid,
  { minHeight: PRIZE_TRAY_MIN_H },
]);

export const packMiniCard = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  padding: "26px 8px 8px",
  borderRadius: t.radius.sm,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: stage.shellBg,
  textAlign: "center",
  minWidth: 0,
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const packMiniRemove = style({
  position: "absolute",
  top: "4px",
  right: "4px",
  width: "20px",
  height: "20px",
  padding: 0,
  border: "none",
  borderRadius: t.radius.sm,
  backgroundColor: "transparent",
  color: t.ink.muted,
  cursor: "pointer",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  selectors: {
    "&:hover": {
      color: t.ink.primary,
      backgroundColor: t.chrome.hover,
    },
  },
});

export const packStillFrame = style({
  width: "66px",
  height: "80px",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
});

export const packStillButton = style({
  width: "66px",
  height: "80px",
  padding: 0,
  border: "none",
  background: "transparent",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  borderRadius: t.radius.sm,
  cursor: "zoom-in",
  "@media": {
    [standardMotion]: {
      transition: "transform 160ms ease",
    },
  },
  selectors: {
    "&:hover": {
      transform: "scale(1.05)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.chrome.selectedBorder}`,
      outlineOffset: "2px",
    },
  },
});

export const packStillBox = style({
  width: "100%",
  height: "100%",
  objectFit: "contain",
  display: "block",
  pointerEvents: "none",
  userSelect: "none",
});

export const packMiniName = style({
  maxWidth: "100%",
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const packSourceOwned = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "2px 6px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.status.successBorder}`,
  backgroundColor: t.status.successFill,
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  color: t.status.successInk,
});

export const packSourceSupply = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "2px 6px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.chrome.selectedBorder}`,
  backgroundColor: t.chrome.selected,
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  color: t.ink.goldBright,
});

export const packSourceCornerOwned = style([
  packSourceOwned,
  {
    position: "absolute",
    top: "5px",
    left: "5px",
    padding: "1px 5px",
  },
]);

export const packSourceCornerSupply = style([
  packSourceSupply,
  {
    position: "absolute",
    top: "5px",
    left: "5px",
    padding: "1px 5px",
  },
]);

export const cubeOptionCount = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
});

export const cubeShowcaseSlot = style({
  minHeight: "176px",
  display: "flex",
  alignItems: "stretch",
  paddingTop: "4px",
});

export const cubeShowcaseCard = style({
  position: "relative",
  flex: 1,
  minWidth: 0,
  display: "flex",
  alignItems: "center",
  gap: "16px",
  padding: "18px 40px 18px 18px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
});

export const cubeShowcaseArt = style({
  width: "68px",
  height: "68px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  color: t.ink.gold,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
});

export const cubeShowcaseInfo = style({
  minWidth: 0,
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const cubeShowcaseName = style({
  font: `600 ${t.type.md}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

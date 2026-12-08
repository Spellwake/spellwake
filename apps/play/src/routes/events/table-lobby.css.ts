import { globalStyle, style } from "@vanilla-extract/css";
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

export const disclosureBox = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "12px 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
});

export const disclosureTrigger = style({
  appearance: "none",
  width: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  padding: 0,
  border: "none",
  backgroundColor: "transparent",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  cursor: "pointer",
  selectors: {
    "&:hover": { color: t.ink.primary },
    "&:focus-visible": focus,
  },
});

export const switchRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  minHeight: "34px",
});

export const switchLabel = style({
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.secondary,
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
  padding: "22px 32px 26px",
  color: t.ink.primary,
  fontFamily: t.font.face,
  containerName: "table-lobby",
  containerType: "inline-size",
  selectors: {
    [compact]: { padding: "18px 20px 24px", gap: "14px" },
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

export const headerRight = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexShrink: 0,
});

export const visibilitySelectWrap = style({
  width: "132px",
  flexShrink: 0,
});

export const visibilityPill = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "6px 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.control,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.secondary,
  whiteSpace: "nowrap",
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
export const loadoutCard = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  minHeight: "64px",
  padding: "10px 18px",
  borderRadius: t.radius.xl,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  selectors: {
    [phone]: { padding: "10px 14px", gap: "10px", flexWrap: "wrap" },
  },
});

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

export const deckBoxLogo = style({
  width: "18px",
  height: "18px",
  objectFit: "contain",
  opacity: 0.9,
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

export const loadoutRight = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexShrink: 0,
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

export const boardHeading = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const rosterSearchWrap = style({
  width: "210px",
  flexShrink: 0,
  selectors: {
    [phone]: { width: "148px" },
  },
});

export const rosterScroll = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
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

export const seatIdentity = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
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

export const teamCell = style({
  display: "flex",
  justifyContent: "center",
});

export const statusCell = style({
  display: "flex",
  justifyContent: "flex-end",
});

export const statusPill = style({
  width: "92px",
  height: "28px",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-ready="true"]': {
      color: t.status.successInk,
      backgroundColor: t.status.successFill,
      borderColor: t.status.successBorder,
    },
    [phone]: { width: "84px" },
  },
});

export const menuCell = style({
  display: "flex",
  justifyContent: "flex-end",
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

export const chatScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  padding: "16px 18px 12px",
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const rulesBody = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  padding: "18px 22px 20px",
  display: "flex",
  flexDirection: "column",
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

export const rulesFootnote = style({
  marginTop: "auto",
  paddingTop: "16px",
  font: `400 ${t.type.xs}/1.4 ${t.font.face}`,
  color: t.ink.quiet,
  textAlign: "center",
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

export const packOptionCoin = style({
  width: "18px",
  height: "18px",
  objectFit: "contain",
  display: "block",
  flexShrink: 0,
});

export const packOwnedTag = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.status.successInk,
  marginRight: "4px",
  whiteSpace: "nowrap",
});

export const packCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  padding: "12px 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
});

export const packCardHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
});

export const packMixToggle = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.secondary,
});

export const packSlotsList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const packSlotRow = style({
  display: "grid",
  gridTemplateColumns: "56px minmax(0, 1fr)",
  alignItems: "center",
  gap: "8px",
});

export const packSlotLabel = style({
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
});

export const packCostSummary = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  paddingTop: "8px",
  borderTop: `1px solid ${t.glass.divider}`,
  font: `500 ${t.type.xs}/1.3 ${t.font.face}`,
  color: t.ink.secondary,
});

export const packCostValue = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  font: `600 ${t.type.xs}/1 ${t.font.mono}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.goldBright,
  whiteSpace: "nowrap",
});

export const entryFeePlus = style({
  font: `600 ${t.type.md}/1 ${t.font.mono}`,
  color: t.ink.muted,
  userSelect: "none",
  flexShrink: 0,
});

export const structureCaption = style({
  margin: "2px 0 0",
  font: `400 ${t.type.xs}/1.35 ${t.font.face}`,
  color: t.ink.muted,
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

export const sectionHeader = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  paddingBottom: "10px",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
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

export const modalFormGrid3 = style({
  display: "grid",
  gridTemplateColumns: "1.25fr 1fr 0.95fr",
  gap: "10px",
  "@media": {
    "(max-width: 520px)": {
      gridTemplateColumns: "1fr",
    },
  },
});

export const scaleSpecRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "9px 12px",
  borderRadius: t.radius.sm,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: stage.shellBg,
  font: `400 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.secondary,
});

export const scaleSpecValue = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.primary,
});

export const rulesSlitDivider = style({
  display: "block",
  width: "100%",
  height: "1px",
  border: 0,
  margin: "2px 0",
  background: dividerTokens.cutX,
});

export const readOnlyFacts = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const readOnlySpecGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fit, minmax(120px, 1fr))",
  gap: "8px",
});

export const readOnlySpecTile = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  padding: "8px 11px",
  borderRadius: t.radius.sm,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: stage.shellBg,
});

export const readOnlySpecLabel = style({
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: t.ink.muted,
});

export const readOnlySpecValue = style({
  font: `500 ${t.type.xs}/1.25 ${t.font.face}`,
  color: t.ink.primary,
});

export const readOnlyNote = style({
  margin: 0,
  font: `400 ${t.type.xs}/1.35 ${t.font.face}`,
  color: t.ink.muted,
});

export const prizePoolRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  padding: "9px 12px",
  borderRadius: t.radius.sm,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: stage.shellBg,
  font: `400 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.secondary,
});

export const bottomMiscRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
});

export const feeLockedHint = style({
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.muted,
});

export const prizePoolSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const prizePoolHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const prizeSlotList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const prizeSlotCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "10px 11px",
  borderRadius: t.radius.sm,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: stage.shellBg,
});

export const prizeSlotTopRow = style({
  display: "grid",
  gridTemplateColumns: "82px minmax(0, 1fr) 74px 32px",
  gap: "6px",
  alignItems: "center",
});

export const prizeRemoveBtn = style({
  width: "32px",
  height: "32px",
  padding: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  borderRadius: t.radius.sm,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: "transparent",
  color: t.ink.muted,
  cursor: "pointer",
  selectors: {
    "&:hover": {
      color: t.ink.primary,
      backgroundColor: t.chrome.hover,
    },
  },
});

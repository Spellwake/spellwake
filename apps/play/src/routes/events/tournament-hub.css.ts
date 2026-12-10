import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';
const ONE_PANE = "builder (inline-size < 75rem)";
const TOUCH = "(pointer: coarse)";

const scroll = style({
  minHeight: 0,
  overflow: "auto",
  overscrollBehavior: "contain",
  scrollbarGutter: "stable",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

/* Split-Stage Layout (Exact 416px rail mirror of TableLobbyView & Standings) */

export const hubPanes = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 416px",
  gap: "24px",
  alignItems: "stretch",
  "@container": {
    [ONE_PANE]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "14px",
    },
  },
});

export const hubMainCol = style({
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  "@container": {
    [ONE_PANE]: {
      selectors: {
        '[data-hub-pane="info"] &': { display: "none" },
      },
    },
  },
});

export const hubSideCol = style({
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  "@container": {
    [ONE_PANE]: {
      selectors: {
        '[data-hub-pane="event"] &': { display: "none" },
      },
    },
  },
});

/* Header helpers ----------------------------------------------------------- */

export const roundSubtitle = style({
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.2 ${shellTokens.sans}`,
  whiteSpace: "nowrap",
  "@media": {
    "(max-width: 52rem)": { display: "none" },
  },
});

export const demoBar = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  padding: "4px 6px 4px 10px",
  borderRadius: t.radius.md,
  border: `1px dashed ${t.glass.border}`,
  background: t.glass.recessed,
  "@media": {
    "(max-width: 72rem)": { display: "none" },
  },
});

export const demoLabel = style({
  color: t.ink.quiet,
  font: `600 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  whiteSpace: "nowrap",
});

export const demoSelectWrap = style({
  width: "176px",
});

/* Round Matchup Card (Spacious, warm portraits matching TableLobbyView) ---- */

export const heroPane = style({
  flexShrink: 0,
});

export const heroHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  flexWrap: "wrap",
  padding: "18px 28px 14px",
  borderBottom: `1px solid ${t.glass.divider}`,
  selectors: {
    [phone]: { padding: "14px 16px 12px" },
  },
});

export const heroTitleGroup = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "12px",
  flexWrap: "wrap",
  minWidth: 0,
});

export const heroTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.15 ${shellTokens.serif}`,
  letterSpacing: "-0.01em",
  selectors: {
    [phone]: { fontSize: t.type.xl },
  },
});

export const statusPill = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  height: "28px",
  padding: "0 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1 ${shellTokens.sans}`,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-tone="ready"]': {
      borderColor: t.status.successBorder,
      background: t.status.successFill,
      color: t.status.successInk,
    },
    '&[data-tone="warn"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
      color: t.ink.goldBright,
    },
    '&[data-tone="danger"]': {
      borderColor: t.status.dangerBorder,
      background: t.status.dangerFill,
      color: t.status.dangerInk,
    },
  },
});

export const heroBody = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "20px",
  flexWrap: "wrap",
  padding: "20px 28px 22px",
  selectors: {
    [phone]: { padding: "16px" },
  },
});

export const heroMatchup = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  minWidth: 0,
  flex: "1 1 340px",
});

export const versusRow = style({
  display: "flex",
  alignItems: "center",
  gap: "18px",
  flexWrap: "wrap",
});

export const seatItem = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
});

export const seatMeta = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});

export const seatName = style({
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.15 ${shellTokens.serif}`,
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
});

export const seatSub = style({
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.2 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
});

export const vsDivider = style({
  color: t.ink.muted,
  font: `600 ${t.type.md}/1 ${shellTokens.sans}`,
  letterSpacing: "0.04em",
  textAlign: "center",
  flexShrink: 0,
});

export const podSeatGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "10px",
  width: "100%",
  maxWidth: "560px",
  selectors: {
    [phone]: { gridTemplateColumns: "1fr" },
  },
});

export const podSeatCard = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  padding: "10px 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  minWidth: 0,
  selectors: {
    '&[data-self="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
    },
  },
});

export const checkDot = style({
  width: "8px",
  height: "8px",
  borderRadius: t.radius.pill,
  background: t.ink.quiet,
  flexShrink: 0,
  selectors: {
    '&[data-checked="true"]': {
      background: t.status.successInk,
    },
  },
});

export const heroHint = style({
  margin: 0,
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.4 ${shellTokens.sans}`,
});

export const heroActions = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexShrink: 0,
});

export const progressTrack = style({
  width: "100%",
  maxWidth: "380px",
  height: "6px",
  borderRadius: t.radius.pill,
  background: t.glass.recessed,
  overflow: "hidden",
});

export const progressFill = style({
  height: "100%",
  borderRadius: t.radius.pill,
  background: t.ink.gold,
  transition: "width 240ms ease",
});

export const completeRow = style({
  display: "flex",
  alignItems: "center",
  gap: "18px",
  flexWrap: "wrap",
});

export const placementMedallion = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "52px",
  height: "52px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.chrome.selectedBorder}`,
  background: t.chrome.selected,
  color: t.ink.goldBright,
  flexShrink: 0,
});

/* Standings / Pairings Board (Matches TablesBrowserPage & StandingsPage) --- */

export const mainBoardPane = style({
  flex: 1,
  minHeight: 0,
});

export const paneTabHead = style({
  flexShrink: 0,
  padding: "16px 24px 0",
  selectors: {
    [phone]: { padding: "12px 16px 0" },
  },
});

export const boardHead = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "48px minmax(0, 1fr) 110px 104px",
  alignItems: "center",
  gap: "16px",
  padding: "13px 28px",
  borderBottom: `1px solid ${t.glass.divider}`,
  font: `600 ${t.type.xs}/1.2 ${shellTokens.sans}`,
  color: t.ink.muted,
  selectors: {
    [phone]: {
      gridTemplateColumns: "36px minmax(0, 1fr) 86px",
      gap: "10px",
      padding: "12px 16px",
    },
  },
});

export const boardHeadLabel = style({
  letterSpacing: "0.08em",
  textTransform: "uppercase",
});

export const boardHeadTrigger = style({
  appearance: "none",
  background: "transparent",
  border: 0,
  padding: 0,
  color: "inherit",
  font: "inherit",
  justifySelf: "end",
  textAlign: "right",
  cursor: "help",
});

export const tiebreakHeader = style({
  appearance: "none",
  background: "transparent",
  border: 0,
  padding: 0,
  color: "inherit",
  font: "inherit",
  justifySelf: "end",
  textAlign: "right",
  cursor: "help",
  selectors: {
    [phone]: { display: "none" },
  },
});

export const boardBody = style([
  scroll,
  {
    flex: 1,
    display: "flex",
    flexDirection: "column",
  },
]);

export const standingRow = style({
  display: "grid",
  gridTemplateColumns: "48px minmax(0, 1fr) 110px 104px",
  alignItems: "center",
  gap: "16px",
  minHeight: "68px",
  padding: "10px 28px",
  borderBottom: `1px solid ${t.glass.divider}`,
  backgroundColor: "transparent",
  transition: "background-color 140ms ease",
  selectors: {
    "&:last-child": { borderBottom: "none" },
    "&:hover": { backgroundColor: t.chrome.hover },
    '&[data-self="true"]': {
      backgroundColor: t.chrome.selected,
    },
    '&[data-dropped="true"]': {
      opacity: 0.54,
    },
    [phone]: {
      gridTemplateColumns: "36px minmax(0, 1fr) 86px",
      gap: "10px",
      minHeight: "62px",
      padding: "10px 16px",
    },
  },
});

export const rankNum = style({
  color: t.ink.muted,
  font: `600 ${t.type.lg}/1 ${shellTokens.serif}`,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    '&[data-medal="gold"]': { color: t.ink.goldBright },
    '&[data-medal="silver"]': { color: t.ink.primary },
    '&[data-medal="bronze"]': { color: t.ink.gold },
  },
});

export const playerCell = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
});

export const playerName = style({
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.2 ${shellTokens.serif}`,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: {
    '&[data-winner="true"]': { color: t.ink.goldBright },
    '&[data-loser="true"]': { opacity: 0.6 },
    [phone]: { fontSize: t.type.md },
  },
});

export const quietTag = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  height: "22px",
  padding: "0 8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.recessed,
  color: t.ink.muted,
  font: `500 ${t.type.xs}/1 ${shellTokens.sans}`,
  flexShrink: 0,
  selectors: {
    '&[data-tone="self"]': {
      borderColor: t.chrome.selectedBorder,
      color: t.ink.goldBright,
    },
    '&[data-tone="danger"]': {
      borderColor: t.status.dangerBorder,
      background: t.status.dangerFill,
      color: t.status.dangerInk,
    },
  },
});

export const recordCell = style({
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.2 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "right",
});

export const tiebreakCell = style({
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.2 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "right",
  selectors: {
    [phone]: { display: "none" },
  },
});

/* Pairings & Bracket views ------------------------------------------------- */

export const roundFilterRow = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  padding: "14px 28px 12px",
  borderBottom: `1px solid ${t.glass.divider}`,
  flexWrap: "wrap",
  selectors: {
    [phone]: { padding: "12px 16px" },
  },
});

export const roundPill = style({
  appearance: "none",
  minHeight: "34px",
  padding: "0 14px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1 ${shellTokens.sans}`,
  cursor: "pointer",
  "@media": {
    [TOUCH]: { minHeight: "44px", padding: "0 16px" },
  },
  selectors: {
    [phone]: { minHeight: "44px", padding: "0 16px" },
    '&[aria-pressed="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
      color: t.ink.goldBright,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const pairingRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 64px minmax(0, 1fr) 168px",
  alignItems: "center",
  gap: "20px",
  minHeight: "86px",
  padding: "16px 28px",
  borderBottom: `1px solid ${t.glass.divider}`,
  selectors: {
    "&:last-child": { borderBottom: "none" },
    '&[data-self="true"]': {
      backgroundColor: t.chrome.selected,
    },
    '&[data-pod="true"]': {
      display: "grid",
      gridTemplateColumns: "minmax(0, 1fr) 152px",
      alignItems: "center",
      gap: "24px",
      padding: "20px 28px",
    },
    [phone]: {
      gridTemplateColumns: "minmax(0, 1fr) 36px minmax(0, 1fr)",
      gap: "10px",
      minHeight: "72px",
      padding: "14px 16px",
    },
  },
});

export const pairingPlayerLeft = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "16px",
  minWidth: 0,
});

export const pairingPlayerRight = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-start",
  gap: "16px",
  minWidth: 0,
});

export const pairingPlayerName = style({
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${shellTokens.serif}`,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: {
    '&[data-winner="true"]': { color: t.ink.goldBright },
    '&[data-loser="true"]': { opacity: 0.6 },
    [phone]: { fontSize: t.type.md },
  },
});

export const pairingPodGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "12px",
  minWidth: 0,
  selectors: {
    [phone]: {
      gridTemplateColumns: "1fr",
      gridColumn: "1 / -1",
    },
  },
});

export const pairingPodSeat = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  padding: "12px 16px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  minWidth: 0,
  selectors: {
    '&[data-self="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
    },
  },
});

export const pairingStatusWrap = style({
  display: "flex",
  justifyContent: "flex-end",
  paddingLeft: "12px",
  selectors: {
    [phone]: {
      gridColumn: "1 / -1",
      justifyContent: "flex-start",
      paddingLeft: 0,
    },
  },
});

export const bracketWrap = style([
  scroll,
  {
    flex: 1,
    overflowX: "auto",
    padding: "20px 28px 24px",
    selectors: {
      '&[data-pannable="true"]': {
        cursor: "grab",
      },
      '&[data-dragging="true"]': {
        cursor: "grabbing",
        userSelect: "none",
      },
      [phone]: { padding: "16px" },
    },
  },
]);

export const bracketGrid = style({
  display: "grid",
  alignItems: "stretch",
  width: "max-content",
});

export const bracketConnectorCol = style({
  position: "relative",
});

export const bracketConnectorSvg = style({
  position: "absolute",
  top: "24px",
  left: 0,
  right: 0,
  bottom: 0,
  width: "100%",
  height: "calc(100% - 24px)",
  overflow: "visible",
});

export const bracketSlotPlayer = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
  overflow: "hidden",
});

export const bracketTbdDot = style({
  width: "24px",
  height: "24px",
  borderRadius: t.radius.pill,
  border: `1px dashed ${t.glass.border}`,
  background: t.glass.recessed,
  flexShrink: 0,
});

export const bracketRoundCol = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const bracketRoundTitle = style({
  color: t.ink.muted,
  font: `600 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  paddingBottom: "4px",
});

export const bracketMatchStack = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-around",
  gap: "12px",
});

export const bracketMatch = style({
  display: "flex",
  flexDirection: "column",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  overflow: "hidden",
  selectors: {
    '&[data-self="true"]': {
      borderColor: t.chrome.selectedBorder,
    },
  },
});

export const bracketSlot = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  padding: "10px 14px",
  color: t.ink.secondary,
  font: `500 ${t.type.md}/1.2 ${shellTokens.serif}`,
  selectors: {
    "& + &": {
      borderTop: `1px solid ${t.glass.divider}`,
    },
    '&[data-winner="true"]': {
      color: t.ink.goldBright,
      background: t.chrome.selected,
    },
    '&[data-self="true"]': {
      color: t.ink.primary,
    },
  },
});

export const bracketScore = style({
  font: `600 ${t.type.sm}/1 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
});

/* Right Side Rail: Prizes / Chat / Deck (416px matching TableLobbyView) ---- */

export const sideTabBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});

export const prizesWrap = style([
  scroll,
  {
    flex: 1,
    padding: "20px 24px 24px",
    display: "flex",
    flexDirection: "column",
    gap: "14px",
    selectors: {
      [compact]: { padding: "16px" },
    },
  },
]);

export const deckTabFooter = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  padding: "12px 18px 16px",
  borderTop: `1px solid ${t.glass.divider}`,
});

export const deckTabPane = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  background: "transparent",
  border: 0,
  borderRadius: 0,
});

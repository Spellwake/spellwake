import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const ONE_PANE = "builder (inline-size < 75rem)";
const TOUCH = "(pointer: coarse)";

const scroll = style({
  minHeight: 0,
  overflow: "auto",
  scrollbarGutter: "stable",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

/* Two-pane Option A workbench layout (outer padding owned by b.workbench) -- */

export const hubPanes = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 1.85fr) minmax(350px, 1fr)",
  gap: "14px",
  "@container": {
    [ONE_PANE]: {
      gridTemplateColumns: "1fr",
    },
  },
});

export const hubMainCol = style({
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "14px",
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

export const demoSelectors = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  "@media": {
    "(max-width: 68rem)": { display: "none" },
  },
});

export const demoSelectWrap = style({
  width: "176px",
});

export const wideOnlyPill = style({
  "@media": {
    "(max-width: 42rem)": { display: "none" },
  },
});

/* Round Hero Card ---------------------------------------------------------- */

export const heroPane = style({
  flexShrink: 0,
});

export const heroHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  flexWrap: "wrap",
  margin: "0 18px",
  padding: "14px 0 12px",
  borderBottom: `1px solid ${t.glass.divider}`,
});

export const heroTitleGroup = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  flexWrap: "wrap",
  minWidth: 0,
});

export const heroTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.15 ${shellTokens.serif}`,
});

export const statusPill = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  height: "26px",
  padding: "0 11px",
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
  gap: "16px",
  flexWrap: "wrap",
  padding: "16px 18px 18px",
});

export const heroMatchup = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  minWidth: 0,
  flex: "1 1 320px",
});

export const versusRow = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  flexWrap: "wrap",
});

export const seatChip = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  padding: "8px 14px 8px 10px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  selectors: {
    '&[data-self="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
    },
  },
});

export const seatMeta = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  minWidth: 0,
});

export const seatName = style({
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.15 ${shellTokens.serif}`,
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
});

export const seatSub = style({
  color: t.ink.muted,
  font: `400 ${t.type.xs}/1.15 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
});

export const vsDivider = style({
  color: t.ink.quiet,
  font: `600 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
});

export const podSeatGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(185px, 1fr))",
  gap: "8px",
  width: "100%",
});

export const checkDot = style({
  width: "7px",
  height: "7px",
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
  font: `400 ${t.type.xs}/1.4 ${shellTokens.sans}`,
});

export const heroActions = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-end",
  gap: "8px",
  flexShrink: 0,
});

export const progressTrack = style({
  width: "100%",
  maxWidth: "360px",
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
  gap: "16px",
  flexWrap: "wrap",
});

export const placementMedallion = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "48px",
  height: "48px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.chrome.selectedBorder}`,
  background: t.chrome.selected,
  color: t.ink.goldBright,
  font: `600 ${t.type.xl}/1 ${shellTokens.serif}`,
  fontVariantNumeric: "tabular-nums",
  flexShrink: 0,
});

/* Standings / Pairings / Bracket Pane -------------------------------------- */

export const mainBoardPane = style({
  flex: 1,
  minHeight: 0,
});

export const paneTabHead = style({
  flexShrink: 0,
  padding: "14px 18px 0",
});

export const paneScroll = style([
  scroll,
  {
    flex: 1,
    padding: "14px 18px 18px",
    display: "flex",
    flexDirection: "column",
    gap: "6px",
  },
]);

/* Standings rows (matching BuilderListPane row cadence) -------------------- */

export const standingsHeaderRow = style({
  display: "grid",
  gridTemplateColumns: "40px minmax(0, 1fr) 118px 104px",
  alignItems: "center",
  gap: "12px",
  padding: "4px 12px 6px",
  color: t.ink.quiet,
  font: `500 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.02em",
  "@media": {
    "(max-width: 42rem)": {
      gridTemplateColumns: "34px minmax(0, 1fr) 92px",
    },
  },
});

export const standingRow = style({
  display: "grid",
  gridTemplateColumns: "40px minmax(0, 1fr) 118px 104px",
  alignItems: "center",
  gap: "12px",
  minHeight: "48px",
  padding: "6px 12px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  transition: "background-color 140ms ease, border-color 140ms ease",
  "@media": {
    "(max-width: 42rem)": {
      gridTemplateColumns: "34px minmax(0, 1fr) 92px",
    },
  },
  selectors: {
    "&:hover": {
      background: t.chrome.hover,
    },
    '&[data-self="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
    },
    '&[data-dropped="true"]': {
      opacity: 0.56,
    },
  },
});

export const rankPill = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "28px",
  height: "28px",
  borderRadius: t.radius.pill,
  background: t.glass.recessed,
  border: `1px solid ${t.glass.border}`,
  color: t.ink.secondary,
  font: `600 ${t.type.xs}/1 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    '&[data-medal="gold"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
      color: t.ink.goldBright,
    },
    '&[data-medal="silver"]': {
      borderColor: t.glass.border,
      color: t.ink.primary,
    },
    '&[data-medal="bronze"]': {
      borderColor: t.glass.border,
      color: t.ink.gold,
    },
  },
});

export const playerCell = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minWidth: 0,
});

export const playerName = style({
  color: t.ink.primary,
  font: `500 ${t.type.sm}/1.2 ${shellTokens.serif}`,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const quietTag = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  height: "20px",
  padding: "0 7px",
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
  font: `600 ${t.type.sm}/1.15 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "right",
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-end",
  gap: "2px",
});

export const recordSub = style({
  color: t.ink.muted,
  font: `400 ${t.type.xs}/1 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
});

export const tiebreakCell = style({
  color: t.ink.muted,
  font: `400 ${t.type.xs}/1 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "right",
  "@media": {
    "(max-width: 42rem)": { display: "none" },
  },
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
  "@media": {
    "(max-width: 42rem)": { display: "none" },
  },
});

/* Pairings & Bracket views ------------------------------------------------- */

export const roundFilterRow = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  marginBottom: "6px",
  flexWrap: "wrap",
});

export const roundPill = style({
  appearance: "none",
  minHeight: "32px",
  padding: "0 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1 ${shellTokens.sans}`,
  cursor: "pointer",
  "@media": {
    [TOUCH]: { minHeight: "44px", padding: "0 16px" },
    "(max-width: 42rem)": { minHeight: "44px", padding: "0 16px" },
  },
  selectors: {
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

export const pairingCard = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  flexWrap: "wrap",
  padding: "10px 14px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  selectors: {
    '&[data-self="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
    },
  },
});

export const pairingTableLabel = style({
  color: t.ink.quiet,
  font: `600 ${t.type.xs}/1 ${shellTokens.sans}`,
  minWidth: "60px",
});

export const pairingPlayers = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flex: "1 1 220px",
  minWidth: 0,
  flexWrap: "wrap",
});

export const bracketGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(180px, 1fr))",
  gap: "14px",
  minWidth: "580px",
  alignItems: "stretch",
});

export const bracketRoundCol = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
});

export const bracketRoundTitle = style({
  color: t.ink.quiet,
  font: `600 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  paddingBottom: "4px",
});

export const bracketMatchStack = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-around",
  gap: "10px",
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
  gap: "8px",
  padding: "8px 10px",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.2 ${shellTokens.serif}`,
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
  font: `600 ${t.type.xs}/1 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
});

/* Right Side Pane: Prizes / Chat / Deck ------------------------------------ */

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
    padding: "16px 18px 18px",
    display: "flex",
    flexDirection: "column",
    gap: "14px",
  },
]);

export const chatList = style([
  scroll,
  {
    flex: 1,
    padding: "14px 18px",
    display: "flex",
    flexDirection: "column",
    gap: "8px",
  },
]);

export const chatComposerWrap = style({
  flexShrink: 0,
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

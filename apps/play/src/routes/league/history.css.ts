import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerBottomUnlessLast,
  dividerRight,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

const compact = ':root[data-shell="compact"] &';
const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const phone = ':root[data-device="phone"] &';

const glassSurface = t.glass.panel;
const glassEdge = t.glass.border;
const champagne = t.ink.gold;
const muted = t.ink.muted;
const brightInk = t.ink.primary;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const page = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 28px`,
  containerName: "history",
  containerType: "inline-size",
  selectors: {
    [compact]: { overflowY: "auto" },
    [compactPortrait]: { paddingBottom: "110px" },
    [phone]: { padding: "16px 16px 120px", gap: "14px" },
  },
});

/* -------------------------------------------------------------------------- */
/* Right Column: Toolbar + 3-Metric Ledger Strip + Match Table                */
/* -------------------------------------------------------------------------- */

export const mainColumn = style({
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "16px",
});

// Leave room to scroll the table even on short landscape screens.
globalStyle(`:root[data-shell="compact"] ${mainColumn} > [role="table"]`, {
  minHeight: "240px",
});

export const topBar = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  gap: "12px",
  flexWrap: "wrap",
});

export const searchField = style({
  flex: "1 1 240px",
  maxWidth: "380px",
  minWidth: "200px",
  selectors: {
    [phone]: { flex: "1 1 100%", maxWidth: "none", minWidth: 0 },
  },
});

globalStyle(`${searchField} > div > div`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: t.radius.lg,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  borderColor: t.glass.border,
  boxShadow: "none",
});

globalStyle(`${searchField} input`, {
  height: "100%",
  border: 0,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  boxShadow: "none",
});

export const topBarActions = style({
  marginLeft: "auto",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexWrap: "wrap",
  selectors: {
    [phone]: { marginLeft: 0 },
  },
});

/* -------------------------------------------------------------------------- */
/* 3-Metric Ledger Strip                                                      */
/* -------------------------------------------------------------------------- */

export const ledgerStrip = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  borderRadius: t.radius.xl,
  border: `1px solid ${glassEdge}`,
  backgroundColor: glassSurface,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
});

export const ledgerCell = style([
  dividerRight,
  {
    display: "flex",
    flexDirection: "column",
    gap: "6px",
    padding: "16px 24px",
    selectors: {
      "&:last-child::after": { display: "none" },
      [phone]: {
        padding: "12px",
      },
    },
  },
]);

export const ledgerLabel = style({
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  letterSpacing: "0.09em",
  textTransform: "uppercase",
  color: muted,
});

export const ledgerValue = style({
  selectors: { [phone]: { flexWrap: "wrap", fontSize: t.type.lg, gap: "4px" } },
  font: `500 ${t.type.display}/1.15 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: brightInk,
  letterSpacing: "-0.015em",
  display: "flex",
  alignItems: "baseline",
  gap: "8px",
});

export const ledgerLossAccent = style({
  color: t.status.dangerInk,
});

export const ledgerWinAccent = style({
  color: t.status.successInk,
});

export const ledgerQuietAccent = style({
  color: t.ink.quiet,
});

export const ledgerSubSlot = style({
  height: "18px",
  display: "flex",
  alignItems: "center",
});

export const ledgerSub = style({
  font: `400 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: muted,
});

export const winRateTrack = style({
  width: "100%",
  maxWidth: "180px",
  height: "3px",
  borderRadius: t.radius.pill,
  backgroundColor: "rgba(255, 255, 255, 0.1)",
  overflow: "hidden",
});

export const winRateFill = style({
  height: "100%",
  borderRadius: t.radius.pill,
  backgroundColor: champagne,
  transition: "width 240ms ease",
});

/* -------------------------------------------------------------------------- */
/* Match Log Columns & Rows (inside standingsCss.boardCard)                   */
/* -------------------------------------------------------------------------- */

const narrow = "history (max-width: 660px)";
const matchColumns =
  "96px minmax(0, 1fr) minmax(0, 1.15fr) 60px 108px 80px 122px";
const compactMatchColumns =
  "88px minmax(0, 1fr) minmax(0, 1fr) 68px 116px";

export const tableHead = style([
  dividerBottom,
  {
    "@container": {
      [narrow]: { position: "absolute", width: "1px", height: "1px", overflow: "hidden", clipPath: "inset(50%)" },
    },
    flexShrink: 0,
    display: "grid",
    gridTemplateColumns: matchColumns,
    alignItems: "center",
    gap: "12px",
    padding: "12px 28px",
    font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
    letterSpacing: "0.09em",
    textTransform: "uppercase",
    color: muted,
    selectors: {
      [compact]: {
        gridTemplateColumns: compactMatchColumns,
        padding: "10px 18px",
        gap: "8px",
      },
    },
  },
]);

export const tableBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
  selectors: {
    "&:focus-visible": focus,
  },
});

export const row = style([
  dividerBottomUnlessLast,
  {
    "@container": {
      [narrow]: {
        selectors: {
          [compact]: {
            gridTemplateColumns: "minmax(0, 1fr) auto",
            gridTemplateAreas: '"opponent result" "deck played" "deck replay"',
            gap: "4px 12px",
            padding: "14px 18px",
          },
        },
      },
    },
    display: "grid",
    gridTemplateColumns: matchColumns,
    alignItems: "center",
    gap: "12px",
    minHeight: "80px",
    flexShrink: 0,
    padding: "10px 28px",
    transition: "background-color 150ms ease",
    selectors: {
      "&:hover": {
        backgroundColor: "rgba(255, 255, 255, 0.035)",
      },
      [compact]: {
        gridTemplateColumns: compactMatchColumns,
        padding: "10px 18px",
        gap: "8px",
      },
    },
  },
]);

export const resultCell = style({
  "@container": { [narrow]: { gridArea: "result", justifySelf: "end" } },
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
});

export const outcomeText = style({
  color: muted,
  font: `600 ${t.type.md}/1.25 ${t.font.face}`,
  selectors: {
    '&[data-outcome="won"]': { color: t.status.successInk },
    '&[data-outcome="lost"]': { color: t.status.dangerInk },
  },
});

export const gamesScore = style({
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: brightInk,
});

export const opponentCell = style({
  "@container": { [narrow]: { gridArea: "opponent" } },
  minWidth: 0,
  display: "flex",
  alignItems: "center",
});

export const opponentButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  maxWidth: "100%",
  padding: "2px 0",
  border: 0,
  borderRadius: t.radius.pill,
  backgroundColor: "transparent",
  color: brightInk,
  font: `600 ${t.type.lg}/1.2 ${t.font.face}`,
  textAlign: "left",
  cursor: "pointer",
  transition: "color 150ms ease",
  selectors: {
    "&:hover:not(:disabled)": { color: champagne },
    "&:disabled": { cursor: "default" },
    "&:focus-visible": focus,
  },
});

export const opponentStack = style({
  display: "inline-flex",
  alignItems: "center",
  flexShrink: 0,
});

export const opponentStackItem = style({
  display: "inline-flex",
  borderRadius: "50%",
  boxShadow: "0 0 0 2px rgba(13, 15, 22, 0.92)",
  selectors: {
    "& + &": {
      marginLeft: "-12px",
    },
  },
});

export const opponentName = style({
  paddingBottom: "2px",
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const formatDeckCell = style({
  "@container": { [narrow]: { gridArea: "deck", paddingLeft: "52px" } },
  minWidth: 0,
  display: "grid",
  gap: "4px",
});

const singleLine = {
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
} as const;

export const deckName = style({
  ...singleLine,
  color: brightInk,
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
});

export const formatLine = style({
  ...singleLine,
  color: muted,
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  selectors: {
    '&[data-standalone="true"]': { color: brightInk, fontSize: t.type.md },
  },
});

export const noRating = style({ color: muted });

export const hideCompact = style({
  selectors: {
    [compact]: { display: "none" },
  },
});

export const durationCell = style({
  font: `400 ${t.type.md}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: muted,
  selectors: {
    [compact]: { display: "none" },
  },
});

export const ratingCell = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "7px",
  font: `500 ${t.type.md}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: brightInk,
  selectors: {
    [compact]: { display: "none" },
  },
});

export const ratingDelta = style({
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    '&[data-sign="pos"]': { color: t.status.successInk },
    '&[data-sign="neg"]': { color: t.status.dangerInk },
    '&[data-sign="zero"]': { color: muted },
  },
});

export const playedCell = style({
  "@container": { [narrow]: { gridArea: "played", justifySelf: "end" } },
  font: `400 ${t.type.md}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: muted,
  whiteSpace: "nowrap",
});

export const replayCell = style({
  "@container": { [narrow]: { gridArea: "replay" } },
  display: "flex",
  justifyContent: "flex-end",
  alignItems: "center",
  gap: 4,
});

export const detailsButton = style({
  display: "grid",
  placeItems: "center",
  cursor: "pointer",
  width: 38,
  height: 38,
  flexShrink: 0,
  border: 0,
  borderRadius: t.radius.pill,
  background: "transparent",
  color: t.ink.muted,
  selectors: {
    "&:hover": { background: t.chrome.selected, color: champagne },
    "&:focus-visible": focus,
  },
});

export const details = style({
  display: "grid",
  gap: 16,
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.35 ${t.font.face}`,
  overflowWrap: "anywhere",
});
export const fact = style({
  display: "flex",
  justifyContent: "space-between",
  alignItems: "center",
  gap: 16,
  selectors: { [`${details} > &:nth-child(2)`]: { color: t.ink.muted } },
});
globalStyle(`${fact} > :last-child`, { textAlign: "right" });
globalStyle(`${fact} > :first-child`, { minWidth: 0 });
export const detailOpponents = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "8px",
});

export const detailOpponentBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  padding: "4px 10px 4px 4px",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  color: brightInk,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  cursor: "pointer",
  transition: "border-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(226, 196, 137, 0.45)",
      color: champagne,
    },
    "&:disabled": {
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

export const checks = style({ display: "grid", gap: 14 });
export const verified = style({
  display: "inline-flex",
  flexShrink: 0,
  gap: 6,
  alignItems: "center",
  color: t.status.successInk,
});
export const failedCheck = style({ color: t.status.dangerInk });
export const commitment = style({
  fontSize: t.type.sm,
  color: t.ink.muted,
});
globalStyle(`${commitment} summary`, {
  cursor: "pointer", display: "inline-flex", alignItems: "center", gap: 8,
});
globalStyle(`${commitment}[open] svg`, { transform: "rotate(180deg)" });
globalStyle(`${commitment} code`, {
  display: "block", marginTop: 8, userSelect: "text", fontSize: t.type.xs,
});

export const quietState = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  color: muted,
  textAlign: "center",
});

const pulse = keyframes({
  "0%, 100%": { opacity: 0.25 },
  "50%": { opacity: 0.55 },
});

export const skeletonBar = style({
  display: "block",
  height: "14px",
  borderRadius: t.radius.sm,
  backgroundColor: "rgba(255, 255, 255, 0.12)",
  "@media": {
    [standardMotion]: {
      animation: `${pulse} 1.4s ease-in-out infinite`,
    },
  },
});

/** Smoked-glass 48px pill SelectMenu wrapper matching Cards / Decks / Cubes / Custom Cards. */
export const selectWrap = style({
  width: t.size.toolbarSelectSm,
  flexShrink: 0,
});

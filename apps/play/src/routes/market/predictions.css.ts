import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";
import { HAIRLINE_CUT_X } from "../../components/stage/split-stage.css";

/**
 * Market -> Predictions (Concept B): consolidated smoked-obsidian Split Stage
 * matching Market Listings and Supply, plus shared parts for CreatePredictionDialog
 * and PredictionParts.
 */
const page = "predictions";
const ONE = `${page} (inline-size < 44rem)`;
const champagne = "#efe9d8";
const gold = "#efe9d8";
const muted = "#aca69a";
const danger = "#e98a7a";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/* -------------------------------------------------------------------------- */
/* Shared PredictionParts & League TitleTrail styles                          */
/* -------------------------------------------------------------------------- */

export const trail = style({
  position: "absolute",
  left: "calc(100% + 6px)",
  top: "18%",
  width: "190px",
  height: "44px",
  pointerEvents: "none",
  "@container": { [ONE]: { display: "none" } },
});

export const art = style({
  position: "relative",
  display: "block",
  overflow: "hidden",
  flexShrink: 0,
  width: "96px",
  aspectRatio: "1",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  background: "#10131a",
  boxShadow: "0 8px 20px rgba(0, 0, 0, 0.46)",
  "@container": { [ONE]: { width: "76px" } },
});
export const artSmall = style({ width: "72px" });
export const artImage = style({
  position: "absolute",
  inset: 0,
  backgroundRepeat: "no-repeat",
  backgroundSize: "180% auto",
  backgroundPosition: "50% 20%",
});
export const artGlyph = style({
  position: "absolute",
  inset: 0,
  margin: "auto",
  width: "40%",
  height: "40%",
  color: `${champagne}99`,
});

export const name = style({
  margin: 0,
  font: `25px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});
export const meta = style({
  margin: "6px 0 0",
  font: `19px/1.3 ${shellTokens.serif}`,
  color: muted,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const dateChip = style({
  display: "inline-flex",
  alignItems: "center",
  alignSelf: "flex-start",
  gap: "10px",
  padding: "6px 16px",
  borderRadius: "999px",
  background: "#ffffff0d",
  border: "1px solid #ffffff12",
  font: `19px/1.3 ${shellTokens.serif}`,
  color: shellTokens.ink,
  whiteSpace: "nowrap",
});
globalStyle(`${dateChip} svg`, {
  width: "1em",
  height: "1em",
  color: muted,
});

export const pill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  padding: "4px 18px",
  borderRadius: "999px",
  border: "1px solid #ffffff1f",
  background: "#ffffff0f",
  font: `20px/1.3 ${shellTokens.serif}`,
  color: shellTokens.ink,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-tone="yes"]': {
      background: "#1d2e1c",
      borderColor: "#4d6f40",
      color: "#d5e6bd",
    },
    '&[data-tone="no"]': {
      background: "#3a1716",
      borderColor: "#8a3a32",
      color: "#f2b7ab",
    },
    '&[data-tone="pending"]': {
      background: "#2a2418",
      borderColor: "#5f5239",
      color: champagne,
    },
    '&[data-tone="open"]': {
      background: "#1b2a1b",
      borderColor: "#4d6f40",
      color: "#d5e6bd",
    },
  },
});
globalStyle(`${pill} svg`, { width: "0.9em", height: "0.9em" });
export const sideChip = style([
  pill,
  { padding: "1px 12px", fontSize: "17px" },
]);

const shimmer = keyframes({
  "0%": { backgroundPosition: "100% 0" },
  "100%": { backgroundPosition: "-100% 0" },
});
export const skeleton = style({
  display: "block",
  borderRadius: "6px",
  background:
    "linear-gradient(90deg,#ffffff0d 30%,#ffffff1f 50%,#ffffff0d 70%)",
  backgroundSize: "200% 100%",
  "@media": {
    [standardMotion]: { animation: `${shimmer} 1.6s linear infinite` },
  },
});
const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  display: "inline-block",
  width: "28px",
  height: "28px",
  borderRadius: "50%",
  border: `2px solid ${gold}44`,
  borderTopColor: gold,
  "@media": { [standardMotion]: { animation: `${spin} 0.9s linear infinite` } },
});
export const smallSpinner = style([spinner, { width: "18px", height: "18px" }]);
export const appending = style({
  display: "flex",
  justifyContent: "center",
  padding: "24px 0 8px",
});

/* -------------------------------------------------------------------------- */
/* Create prediction dialog (shares the Market split stage in market.css.ts)  */
/* -------------------------------------------------------------------------- */

export const createQuestionTitle = style({
  fontSize: t.type.xl,
  lineHeight: 1.22,
});

export const createFieldPair = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)",
  gap: "14px",
  "@media": {
    "(max-width: 360px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});
export const createDateField = style({
  display: "grid",
  alignContent: "start",
  gap: "8px",
  minWidth: 0,
});

export const createCurrencyPrefix = style({
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  color: t.ink.gold,
  userSelect: "none",
  WebkitUserSelect: "none",
});

/** A button drawn as the field beside it, so the pair reads as one row. */
export const createDateTrigger = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  width: "100%",
  minWidth: 0,
  height: t.size.control,
  padding: "0 14px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.fieldEdge}`,
  backgroundColor: t.color.field,
  boxShadow:
    "inset 0 2px 8px rgba(0, 0, 0, 0.42), 0 1px 0 rgba(255, 248, 228, 0.18)",
  color: t.ink.primary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 600,
  textAlign: "left",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { borderColor: t.chrome.selectedBorder },
    '&[aria-expanded="true"]': {
      borderColor: t.color.goldEdge,
      backgroundColor: t.glass.elevated,
    },
    '&[data-invalid="true"]': { borderColor: t.status.dangerInk },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [standardMotion]: {
      transition: "border-color 140ms ease, background-color 140ms ease",
    },
  },
});
globalStyle(`${createDateTrigger} svg`, {
  width: "16px",
  height: "16px",
  flexShrink: 0,
  color: t.ink.gold,
});

export const createDateValue = style({
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  fontVariantNumeric: "tabular-nums",
  selectors: {
    '&[data-empty="true"]': {
      color: t.ink.quiet,
      fontWeight: 400,
    },
  },
});

export const createCalendar = style({
  position: "fixed",
  inset: "auto",
  margin: 0,
  zIndex: 400,
  boxSizing: "border-box",
  padding: "14px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.elevated,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.modal,
});

export const createCalendarHead = style({
  display: "grid",
  gridTemplateColumns: "auto 1fr auto",
  alignItems: "center",
  marginBottom: "8px",
  font: `500 ${t.type.lg}/1.2 ${t.font.display}`,
  color: t.ink.primary,
  textAlign: "center",
});

export const createMonthBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "36px",
  height: "36px",
  border: 0,
  borderRadius: t.radius.md,
  backgroundColor: "transparent",
  color: t.ink.ivory,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: "rgba(255, 255, 255, 0.09)" },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.3, cursor: "default" },
  },
});
globalStyle(`${createMonthBtn} svg`, {
  width: "16px",
  height: "16px",
});

export const createWeekdays = style({
  display: "grid",
  gridTemplateColumns: "repeat(7, 1fr)",
  paddingBlock: "10px 4px",
  background: `${dividerTokens.cutX} top / 100% 1px no-repeat`,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  color: t.ink.muted,
  textAlign: "center",
});

export const createDays = style({
  display: "grid",
  gridTemplateColumns: "repeat(7, 1fr)",
  gap: "2px",
});

export const createDay = style({
  appearance: "none",
  height: "36px",
  border: 0,
  borderRadius: t.radius.md,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { backgroundColor: "rgba(255, 255, 255, 0.10)" },
    "&:focus-visible": focus,
    "&:disabled": { color: "rgba(255, 255, 255, 0.22)", cursor: "default" },
    '&[aria-selected="true"]': {
      backgroundColor: champagne,
      color: t.ink.inverse,
      fontWeight: 600,
    },
  },
});

/* -------------------------------------------------------------------------- */
/* Concept B: Toolbar, Split Card Grid & Full-Backdrop Inspector              */
/* -------------------------------------------------------------------------- */

export const toolbarSelectWrap = style({
  width: t.size.toolbarSelectSm,
  flexShrink: 0,
});
globalStyle(`${toolbarSelectWrap} [role="option"]`, {
  whiteSpace: "nowrap",
});

export const toolbarSortWrap = style({
  width: t.size.toolbarSelectMd,
  flexShrink: 0,
});
globalStyle(`${toolbarSortWrap} [role="option"]`, {
  whiteSpace: "nowrap",
});

export const splitTileGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(336px, 1fr))",
  gap: "16px",
  alignContent: "start",
  "@media": {
    "(max-width: 640px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "12px",
    },
  },
});

export const splitTile = style({
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  width: "100%",
  padding: "12px",
  gap: "11px",
  borderRadius: "16px",
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: "0 14px 36px rgba(0, 0, 0, 0.42)",
  textAlign: "left",
  color: "#f2ede2",
  cursor: "pointer",
  fontFamily: t.font.face,
  transition:
    "border-color 140ms ease, background-color 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:hover:not([aria-pressed='true'])": {
      borderColor: "rgba(255, 255, 255, 0.22)",
      backgroundColor: "rgba(18, 19, 26, 0.84)",
    },
    "&:focus-visible": focus,
    '&[aria-pressed="true"]': {
      borderColor: "rgba(239, 233, 216, 0.45)",
      backgroundColor: "rgba(24, 24, 30, 0.86)",
      boxShadow:
        "0 18px 42px rgba(0, 0, 0, 0.54), inset 0 0 0 1px rgba(239, 233, 216, 0.16)",
    },
  },
});

/** Unobstructed full-card art stage — matches Market Listings. */
export const splitTileArtBox = style({
  aspectRatio: "4 / 4.35",
  padding: "10px",
});

export const splitTileBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  minInlineSize: 0,
  paddingInline: "2px",
});

export const splitTilePrinting = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1.2,
  color: "rgba(246, 242, 232, 0.54)",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const splitTileQuestion = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: t.type.lg,
  fontWeight: 500,
  lineHeight: 1.24,
  color: "#f7f3e8",
  display: "-webkit-box",
  WebkitLineClamp: 3,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
});

export const tileOddsFooter = style({
  display: "flex",
  flexDirection: "column",
  gap: "7px",
  marginTop: "auto",
  paddingTop: "8px",
  paddingInline: "2px",
});

export const tileOddsLabels = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "8px",
  fontSize: t.type.sm,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1.15,
  color: "#e6efe9",
});

export const tileOddsYesLabel = style({
  selectors: {
    '&[data-picked="true"]': {
      fontWeight: 700,
      color: "#9ae2b8",
    },
    '&[data-dimmed="true"]': {
      color: "rgba(230, 239, 233, 0.48)",
    },
  },
});

export const tileOddsNoLabel = style({
  color: "rgba(236, 206, 204, 0.78)",
  selectors: {
    '&[data-picked="true"]': {
      fontWeight: 700,
      color: "#f2a5a0",
    },
    '&[data-dimmed="true"]': {
      color: "rgba(236, 206, 204, 0.44)",
    },
  },
});

export const tileAccentBar = style({
  display: "flex",
  width: "100%",
  height: "4px",
  borderRadius: "999px",
  overflow: "hidden",
  backgroundColor: "rgba(255, 255, 255, 0.08)",
  gap: "2px",
});

export const tileAccentYes = style({
  height: "100%",
  borderRadius: "999px 0 0 999px",
  background:
    "linear-gradient(90deg, rgba(64, 136, 96, 0.78), rgba(92, 176, 128, 0.92))",
  transition: "width 200ms ease, opacity 160ms ease",
  selectors: {
    '&[data-picked="true"]': {
      background:
        "linear-gradient(90deg, rgba(78, 174, 122, 0.94), rgba(124, 218, 164, 1))",
    },
    '&[data-dimmed="true"]': {
      opacity: 0.38,
    },
  },
});

export const tileAccentNo = style({
  height: "100%",
  borderRadius: "0 999px 999px 0",
  background:
    "linear-gradient(90deg, rgba(168, 76, 78, 0.86), rgba(138, 58, 62, 0.72))",
  transition: "width 200ms ease, opacity 160ms ease",
  selectors: {
    '&[data-picked="true"]': {
      background:
        "linear-gradient(90deg, rgba(220, 102, 104, 1), rgba(188, 78, 82, 0.94))",
    },
    '&[data-dimmed="true"]': {
      opacity: 0.38,
    },
  },
});

export const tileResolvedLine = style({
  marginTop: "auto",
  paddingTop: "6px",
  paddingInline: "2px",
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.2,
  color: "rgba(246, 242, 232, 0.72)",
  selectors: {
    '&[data-tone="yes"]': { color: "#9ad6b0" },
    '&[data-tone="no"]': { color: "#de9793" },
  },
});

const cutHorizontal = HAIRLINE_CUT_X;

/* -------------------------------------------------------------------------- */
/* Right Inspector (Concept 2 — Mirrors Market Listings 1-to-1)               */
/* -------------------------------------------------------------------------- */

export const inspectorQuestionTitle = style({
  selectors: {
    "&&": {
      fontSize: "26px",
      lineHeight: 1.22,
    },
  },
});

export const sideSegmented = style({
  display: "grid",
  gridTemplateColumns: "1fr 1fr",
  borderRadius: "10px",
  overflow: "hidden",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  backgroundColor: "rgba(10, 12, 18, 0.62)",
});

export const sideSegment = style({
  appearance: "none",
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "5px",
  height: t.size.compact,
  padding: "0 12px",
  border: 0,
  backgroundColor: "transparent",
  color: "rgba(246, 242, 232, 0.56)",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
  cursor: "pointer",
  transition: "color 140ms ease, background-color 140ms ease",
  selectors: {
    "& + &::before": {
      content: '""',
      position: "absolute",
      top: "6px",
      bottom: "6px",
      left: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
    "&:hover:not(:disabled)": {
      color: "#f7f3e8",
      backgroundColor: "rgba(255, 255, 255, 0.03)",
    },
    '&[aria-pressed="true"]': {
      color: "#fbf7ed",
      fontWeight: 600,
      backgroundColor: "rgba(255, 255, 255, 0.045)",
    },
    '&[data-side="yes"][aria-pressed="true"]::after': {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "2px",
      backgroundColor: "rgba(78, 166, 118, 0.90)",
      boxShadow: "0 -2px 10px rgba(78, 166, 118, 0.45)",
    },
    '&[data-side="no"][aria-pressed="true"]::after': {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "2px",
      backgroundColor: "rgba(178, 76, 78, 0.90)",
      boxShadow: "0 -2px 10px rgba(178, 76, 78, 0.45)",
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

export const sideCost = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  lineHeight: 1,
  fontVariantNumeric: "lining-nums tabular-nums",
  color: t.color.gold,
});

export const payoutReceipt = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  marginTop: "2px",
  paddingTop: "14px",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: cutHorizontal,
      pointerEvents: "none",
    },
  },
});

export const payoutRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
});

export const payoutLabel = style({
  fontSize: t.type.sm,
  lineHeight: 1.25,
  color: "rgba(246, 242, 232, 0.70)",
});

export const payoutTotal = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "0.32em",
  fontSize: t.type.lg,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "lining-nums tabular-nums",
  color: t.color.gold,
});

export const payoutProfitVal = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "0.32em",
  fontSize: t.type.sm,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "lining-nums tabular-nums",
  color: t.ink.gold,
});

export const payoutPct = style({
  fontWeight: 500,
  lineHeight: 1,
  color: t.ink.muted,
});

export const payoutCoin = style({
  width: "1.1em",
  height: "1.1em",
  display: "block",
  objectFit: "contain",
  flexShrink: 0,
});

export const inspectorHint = style({
  margin: 0,
  fontSize: t.type.xs,
  lineHeight: 1.35,
  textAlign: "center",
  color: "rgba(246, 242, 232, 0.64)",
  selectors: {
    '&[data-tone="danger"]': {
      color: danger,
    },
  },
});

export const betSideBanner = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  height: t.size.compact,
  padding: "0 14px",
  borderRadius: "10px",
  overflow: "hidden",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  backgroundColor: "rgba(10, 12, 18, 0.62)",
  selectors: {
    '&[data-side="yes"]::after': {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "2px",
      backgroundColor: "rgba(78, 166, 118, 0.92)",
      boxShadow: "0 -2px 10px rgba(78, 166, 118, 0.45)",
    },
    '&[data-side="no"]::after': {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "2px",
      backgroundColor: "rgba(178, 76, 78, 0.92)",
      boxShadow: "0 -2px 10px rgba(178, 76, 78, 0.45)",
    },
  },
});

export const betSideLabel = style({
  fontSize: t.type.sm,
  fontWeight: 500,
  color: "rgba(246, 242, 232, 0.62)",
});

export const betSideValue = style({
  fontSize: t.type.md,
  fontWeight: 700,
  letterSpacing: "0.01em",
  color: "#fbf7ed",
  selectors: {
    '&[data-side="yes"]': {
      color: "#9ae2b8",
    },
    '&[data-side="no"]': {
      color: "#f2a5a0",
    },
  },
});

export const payoutAmountVal = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "0.32em",
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "lining-nums tabular-nums",
  color: shellTokens.ink,
});

export const inspectorSummaryRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  fontSize: t.type.sm,
  lineHeight: 1.25,
  color: "rgba(246, 242, 232, 0.70)",
});

export const inspectorSummaryVal = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "0.32em",
  fontSize: t.type.sm,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "lining-nums tabular-nums",
  color: shellTokens.ink,
});

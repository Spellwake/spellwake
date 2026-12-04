import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

/**
 * Market -> Predictions (Concept B): consolidated smoked-obsidian Split Stage
 * matching Market Listings and Supply, plus shared parts for CreatePredictionDialog
 * and PredictionParts.
 */
const page = "predictions";
const ONE = `${page} (inline-size < 44rem)`;
const phone = ':root[data-device="phone"] &';
const champagne = "#efe9d8";
const gold = "#efe9d8";
const edge = "rgba(255, 255, 255, 0.22)";
const quietEdge = "rgba(255, 255, 255, 0.10)";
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
/* Create prediction dialog                                                   */
/* -------------------------------------------------------------------------- */

export const createBody = style({
  display: "grid",
  gap: "16px",
});
export const chosen = style({
  display: "grid",
  gridTemplateColumns: "auto minmax(0,1fr) auto",
  alignItems: "center",
  gap: "20px",
});
export const placeholderArt = style({
  display: "grid",
  placeItems: "center",
  width: "72px",
  aspectRatio: "1",
  borderRadius: "6px",
  border: `1px dashed ${quietEdge}`,
  color: muted,
});
globalStyle(`${placeholderArt} svg`, { width: "28px", height: "28px" });
export const smallButton = style({
  selectors: { "&&": { height: "40px", fontSize: "19px", padding: "0 18px" } },
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { minHeight: "44PX" } } },
  },
});
export const pair = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr) minmax(0,1fr)",
  gap: "18px",
  "@container": { [ONE]: { gridTemplateColumns: "minmax(0,1fr)" } },
});
export const fieldLabelRow = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "10px",
  marginBottom: "8px",
});
export const fieldLabel = style({
  display: "block",
  marginBottom: "8px",
  font: `20px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  selectors: {
    [`${fieldLabelRow} &`]: { marginBottom: 0 },
  },
});
export const currentPriceHint = style({
  fontFamily: t.font.face,
  fontSize: "13px",
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
  color: muted,
  whiteSpace: "nowrap",
});
export const fieldError = style({
  margin: "8px 0 0",
  font: `19px/1.3 ${shellTokens.serif}`,
  color: danger,
});
export const inputBox = style({
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { minHeight: "44PX" } } },
  },
  position: "relative",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  height: "52px",
  padding: "0 14px",
  border: `1.5px solid ${quietEdge}`,
  borderRadius: "8px",
  background: "#05080bcc",
  font: `24px/1 ${shellTokens.serif}`,
  color: shellTokens.ink,
  selectors: {
    "&:focus-within": { borderColor: edge, ...focus },
    '&[data-invalid="true"]': { borderColor: danger },
  },
});
export const dateButton = style([
  inputBox,
  {
    width: "100%",
    cursor: "pointer",
    textAlign: "left",
    selectors: {
      "&:focus-visible": { borderColor: edge, ...focus },
      '&[aria-expanded="true"]': { borderColor: edge },
    },
  },
]);
globalStyle(`${dateButton} svg`, {
  width: "22px",
  height: "22px",
  color: muted,
});
export const plainInput = style({
  alignSelf: "stretch",
  display: "flex",
  alignItems: "center",
  flex: 1,
  minWidth: 0,
  border: 0,
  background: "none",
  font: "inherit",
  color: "inherit",
  outline: "none",
});
export const closesNote = style({
  margin: 0,
  font: `19px/1.3 ${shellTokens.serif}`,
  color: muted,
});
export const checkingLine = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  margin: 0,
  font: `20px/1.3 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const blockedLine = style({
  margin: "-6px 0 0",
  font: `19px/1.3 ${shellTokens.serif}`,
  color: danger,
});
export const wide = style({
  selectors: { "&&": { width: "100%", height: "54px", fontSize: "24px" } },
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { minHeight: "44PX" } } },
  },
});

export const calendar = style({
  "@media": { "(pointer: coarse)": { width: "min(100%, 372PX)" } },
  selectors: {
    [phone]: {
      justifySelf: "start",
      width: "min(100vw, 460PX)",
      marginLeft: "calc(50% - min(50vw, 230PX))",
      paddingLeft: 0,
      paddingRight: 0,
      borderLeft: 0,
      borderRight: 0,
      borderRadius: 0,
    },
  },
  justifySelf: "end",
  width: "min(340px, 100%)",
  padding: "14px 14px 12px",
  border: `1.5px solid ${edge}`,
  borderRadius: "12px",
  background: "#0b0f14",
  boxShadow: "0 18px 46px #000c",
});
export const calendarHead = style({
  display: "grid",
  gridTemplateColumns: "auto 1fr auto",
  alignItems: "center",
  marginBottom: "8px",
  font: `22px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  textAlign: "center",
});
export const monthButton = style({
  "@media": {
    "(pointer: coarse)": {
      selectors: { "&&": { minWidth: "44PX", minHeight: "44PX" } },
    },
  },
  display: "grid",
  placeItems: "center",
  width: "40px",
  height: "40px",
  border: 0,
  borderRadius: "8px",
  background: "none",
  color: champagne,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { background: "#ffffff12" },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.35, cursor: "default" },
  },
});
export const weekdays = style({
  display: "grid",
  gridTemplateColumns: "repeat(7,1fr)",
  font: `16px/2 ${shellTokens.serif}`,
  color: muted,
  textAlign: "center",
});
export const days = style({
  display: "grid",
  gridTemplateColumns: "repeat(7,1fr)",
  gap: "2px",
  selectors: { [phone]: { gap: 0 } },
});
export const day = style({
  height: "38px",
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { minHeight: "44PX" } } },
  },
  border: 0,
  borderRadius: "6px",
  background: "none",
  font: `18px/1 ${shellTokens.serif}`,
  color: shellTokens.ink,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { background: "#ffffff14" },
    "&:focus-visible": focus,
    "&:disabled": { color: "#ffffff38", cursor: "default" },
    '&[aria-selected="true"]': {
      background: gold,
      color: "#17120a",
      fontWeight: 600,
    },
  },
});

export const pickerHead = style({
  display: "grid",
  gridTemplateColumns: "auto minmax(0,1fr)",
  alignItems: "center",
  gap: "12px",
});
export const backButton = style([
  monthButton,
  { width: "44px", height: "44px" },
]);
export const results = style({
  listStyle: "none",
  margin: 0,
  padding: "2px",
  display: "grid",
  gap: "4px",
  maxHeight: "min(330px, 42dvh)",
  overflowY: "auto",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
});
export const result = style({
  display: "grid",
  gridTemplateColumns: "auto minmax(0,1fr) auto",
  alignItems: "center",
  gap: "18px",
  width: "100%",
  padding: "8px 14px",
  border: "1px solid transparent",
  borderRadius: "8px",
  background: "none",
  textAlign: "left",
  color: shellTokens.ink,
  cursor: "pointer",
  selectors: {
    "&:hover": { background: "#ffffff0d" },
    "&:focus-visible": focus,
    '&[aria-selected="true"]': {
      background: "#ffffff14",
      borderColor: `${edge}aa`,
    },
  },
});
globalStyle(`${result} > svg`, {
  width: "26px",
  height: "26px",
  color: champagne,
});
export const resultName = style({
  display: "block",
  font: `22px/1.2 ${shellTokens.serif}`,
});
export const resultMeta = style({
  display: "block",
  marginTop: "4px",
  font: `18px/1.2 ${shellTokens.serif}`,
  color: muted,
});
export const pickerNote = style({
  margin: "6px 0",
  textAlign: "center",
  font: `20px/1.3 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const notice = style({ fontSize: "13px", justifySelf: "stretch" });

/* -------------------------------------------------------------------------- */
/* Concept B: Toolbar, Split Card Grid & Full-Backdrop Inspector              */
/* -------------------------------------------------------------------------- */

export const toolbarSelectWrap = style({
  width: "auto",
  minWidth: "156px",
});
globalStyle(`${toolbarSelectWrap} button`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: "999px",
  backgroundColor: "rgba(14, 15, 20, 0.74)",
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  borderColor: "rgba(255, 255, 255, 0.11)",
  fontFamily: t.font.face,
  fontSize: "15.5px",
  paddingInline: "18px",
  whiteSpace: "nowrap",
});
globalStyle(`${toolbarSelectWrap} [role="option"]`, {
  whiteSpace: "nowrap",
});

export const toolbarSortWrap = style({
  width: "auto",
  minWidth: "204px",
});
globalStyle(`${toolbarSortWrap} button`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: "999px",
  backgroundColor: "rgba(14, 15, 20, 0.74)",
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  borderColor: "rgba(255, 255, 255, 0.11)",
  fontFamily: t.font.face,
  fontSize: "15.5px",
  paddingInline: "18px",
  whiteSpace: "nowrap",
});
globalStyle(`${toolbarSortWrap} [role="option"]`, {
  whiteSpace: "nowrap",
});

export const splitTileGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "16px",
  alignContent: "start",
  "@media": {
    "(max-width: 1180px)": {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
    },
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
  border: "1px solid rgba(255, 255, 255, 0.11)",
  backgroundColor: "rgba(12, 13, 18, 0.74)",
  backdropFilter: "blur(18px) saturate(130%)",
  WebkitBackdropFilter: "blur(18px) saturate(130%)",
  boxShadow: "0 14px 36px rgba(0, 0, 0, 0.42)",
  textAlign: "left",
  color: "#f2ede2",
  cursor: "pointer",
  fontFamily: t.font.face,
  transition:
    "border-color 140ms ease, background-color 140ms ease, transform 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:hover:not([aria-pressed='true'])": {
      borderColor: "rgba(255, 255, 255, 0.22)",
      backgroundColor: "rgba(18, 19, 26, 0.84)",
      transform: "translateY(-2px)",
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
  fontSize: "12px",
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
  fontSize: "17.5px",
  fontWeight: 500,
  lineHeight: 1.28,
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
  fontSize: "13px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1.15,
  color: "#e6efe9",
});

export const tileOddsNoLabel = style({
  color: "rgba(236, 206, 204, 0.78)",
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
  transition: "width 200ms ease",
});

export const tileAccentNo = style({
  height: "100%",
  borderRadius: "0 999px 999px 0",
  background:
    "linear-gradient(90deg, rgba(168, 76, 78, 0.86), rgba(138, 58, 62, 0.72))",
  transition: "width 200ms ease",
});

export const tileResolvedLine = style({
  marginTop: "auto",
  paddingTop: "6px",
  paddingInline: "2px",
  fontSize: "13px",
  fontWeight: 500,
  lineHeight: 1.2,
  color: "rgba(246, 242, 232, 0.72)",
  selectors: {
    '&[data-tone="yes"]': { color: "#9ad6b0" },
    '&[data-tone="no"]': { color: "#de9793" },
  },
});

export const splitTileFoot = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  paddingTop: "8px",
  borderTop: "1px solid rgba(255, 255, 255, 0.08)",
  fontSize: "12.5px",
  color: "rgba(246, 242, 232, 0.68)",
});

export const splitTileBetHint = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: "#efe9d8",
});

/* -------------------------------------------------------------------------- */
/* Right Inspector (Concept 2 — Mirrors Market Listings 1-to-1)               */
/* -------------------------------------------------------------------------- */

export const inspectorQuestionTitle = style({
  fontSize: "22px",
  lineHeight: 1.24,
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
  height: "44px",
  padding: "0 12px",
  border: 0,
  backgroundColor: "transparent",
  color: "rgba(246, 242, 232, 0.56)",
  fontFamily: t.font.face,
  fontSize: "14.5px",
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
  cursor: "pointer",
  transition: "color 140ms ease, background-color 140ms ease",
  selectors: {
    "& + &": {
      borderLeft: "1px solid rgba(255, 255, 255, 0.09)",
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

export const wagerInputBox = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  width: "100%",
  height: "44px",
  padding: "0 14px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  backgroundColor: "rgba(7, 10, 15, 0.72)",
  transition: "border-color 140ms ease",
  selectors: {
    "&:focus-within": {
      borderColor: "rgba(239, 233, 216, 0.48)",
    },
    '&[data-invalid="true"]': {
      borderColor: danger,
    },
  },
});

export const wagerInput = style({
  flex: 1,
  minWidth: 0,
  width: "100%",
  border: 0,
  background: "none",
  color: "#f7f3e8",
  fontFamily: t.font.face,
  fontSize: "16px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  outline: "none",
});

export const inspectorHint = style({
  margin: 0,
  fontSize: "13px",
  lineHeight: 1.35,
  textAlign: "center",
  color: "rgba(246, 242, 232, 0.64)",
  selectors: {
    '&[data-tone="danger"]': {
      color: danger,
    },
  },
});

export const inspectorSummaryRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  fontSize: "13.5px",
  color: "rgba(246, 242, 232, 0.72)",
});

export const inspectorSummaryVal = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: shellTokens.ink,
});

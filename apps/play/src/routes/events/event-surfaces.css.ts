// TODO(legacy-ui): Legacy UI styles — replace hard-coded hex colors and solid hairline borders with shared obsidian-glass tokens and dividerTokens.cutX/cutY.
import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";
import { HAIRLINE_CUT_X } from "../../components/stage/split-stage.css";

const champagne = "#e7cf9f";
const mutedGold = "#d7b77c";
const quietRule = "rgba(205, 196, 176, 0.16)";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const fullPage = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
});

export const topBar = style({
  flexShrink: 0,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px 16px",
  padding: "14px 22px 12px",
  borderBottom: `1px solid ${quietRule}`,
  background:
    "linear-gradient(180deg, rgba(14, 18, 26, 0.88), rgba(11, 14, 21, 0.72))",
  backdropFilter: "blur(14px)",
});

export const topLeft = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "12px",
  minWidth: 0,
});

export const topRight = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "8px",
});

export const pageTitle = style({
  margin: 0,
  font: `500 22px/1.15 ${shellTokens.serif}`,
  color: shellTokens.ink,
  letterSpacing: "-0.012em",
});

export const pageSub = style({
  margin: "2px 0 0",
  font: `400 12px/1.3 ${t.font.face}`,
  color: champagne,
});

export const obsidianBadge = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "5px",
  minWidth: "34px",
  height: "26px",
  padding: "0 9px",
  borderRadius: "7px",
  border: `1px solid ${champagne}`,
  background: "#0b0f14",
  color: shellTokens.ink,
  font: `600 13px/1 ${shellTokens.serif}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  boxShadow: "0 4px 12px rgba(0, 0, 0, 0.52)",
});

export const bronzeBadge = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "5px",
  height: "24px",
  padding: "0 9px",
  borderRadius: "6px",
  border: "1px solid rgba(215, 183, 124, 0.36)",
  background: "rgba(65, 48, 29, 0.38)",
  color: "#f0dfc0",
  font: `500 11px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  selectors: {
    '&[data-tone="ready"]': {
      borderColor: "rgba(112, 223, 154, 0.38)",
      background: "rgba(22, 52, 34, 0.42)",
      color: "#a8e8be",
    },
    '&[data-tone="warn"]': {
      borderColor: "rgba(231, 178, 92, 0.48)",
      background: "rgba(74, 48, 16, 0.50)",
      color: "#f6cf83",
    },
    '&[data-tone="danger"]': {
      borderColor: "rgba(227, 163, 154, 0.45)",
      background: "rgba(88, 34, 34, 0.46)",
      color: "#f6c8c1",
    },
    '&[data-tone="info"]': {
      borderColor: "rgba(138, 178, 224, 0.38)",
      background: "rgba(26, 44, 66, 0.48)",
      color: "#cce2fa",
    },
  },
});

export const timerChip = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  height: "30px",
  padding: "0 11px",
  borderRadius: "6px",
  border: "1px solid rgba(215, 183, 124, 0.38)",
  background: "rgba(65, 48, 29, 0.40)",
  color: "#f7e2bb",
  font: `600 13px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  selectors: {
    '&[data-urgent="true"]': {
      borderColor: "rgba(227, 140, 128, 0.62)",
      background: "rgba(96, 30, 28, 0.56)",
      color: "#ffd1cb",
    },
  },
});

export const pillGroup = style({
  display: "inline-flex",
  flexWrap: "wrap",
  gap: "5px",
});

export const pill = style({
  appearance: "none",
  height: "28px",
  padding: "0 10px",
  borderRadius: "6px",
  border: "1px solid rgba(205, 196, 176, 0.24)",
  background: "rgba(14, 17, 23, 0.56)",
  color: "rgba(238, 231, 219, 0.78)",
  font: `500 12px/1 ${t.font.face}`,
  cursor: "pointer",
  transition: "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover": { borderColor: "rgba(224, 204, 164, 0.48)", color: shellTokens.ink },
    '&[aria-pressed="true"]': {
      borderColor: mutedGold,
      background: "rgba(65, 48, 29, 0.56)",
      color: "#f7e2bb",
    },
    "&:focus-visible": focus,
  },
});

export const pane = style({
  position: "relative",
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  borderRadius: "14px",
  background:
    "linear-gradient(180deg, rgba(25, 29, 39, 0.82), rgba(15, 19, 28, 0.90))",
  backdropFilter: "blur(22px) saturate(1.14)",
  WebkitBackdropFilter: "blur(22px) saturate(1.14)",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 18px 44px rgba(0, 0, 0, 0.34)",
  overflow: "hidden",
});

export const paneHead = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  padding: "11px 14px",
  borderBottom: `1px solid ${quietRule}`,
});

export const paneTitle = style({
  margin: 0,
  font: `500 17px/1.15 ${shellTokens.serif}`,
  color: shellTokens.ink,
  display: "flex",
  alignItems: "center",
  gap: "8px",
});

export const paneScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overflowX: "hidden",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  padding: "12px 14px 16px",
});

export const manaCost = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "2px",
  flexShrink: 0,
});
globalStyle(`${manaCost} img`, { width: "14px", height: "14px" });

/* --- Surface 3: Drafting View --- */

export const podStrip = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "8px 22px",
  borderBottom: `1px solid ${quietRule}`,
  background: "rgba(10, 13, 20, 0.62)",
});

export const podSeats = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  flexWrap: "wrap",
});

export const podSeatPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  height: "24px",
  padding: "0 9px",
  borderRadius: "6px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  background: "rgba(18, 22, 31, 0.72)",
  color: "rgba(218, 212, 200, 0.80)",
  font: `500 11px/1 ${t.font.face}`,
  selectors: {
    '&[data-self="true"]': {
      borderColor: mutedGold,
      background: "rgba(65, 48, 29, 0.52)",
      color: "#f7e2bb",
    },
  },
});

export const seatDot = style({
  width: "6px",
  height: "6px",
  borderRadius: "999px",
  background: "#70df9a",
  selectors: {
    '&[data-waiting="true"]': {
      background: "#e7b25c",
    },
  },
});

export const draftBody = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 320px",
  gap: "12px",
  padding: "12px 18px 10px",
});

export const packGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(4, minmax(0, 1fr))",
  gap: "12px",
  alignContent: "start",
});

export const draftTile = style({
  appearance: "none",
  textAlign: "left",
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "10px 11px",
  borderRadius: "10px",
  border: "1px solid rgba(205, 196, 176, 0.22)",
  background:
    "linear-gradient(180deg, rgba(24, 29, 40, 0.90), rgba(13, 17, 25, 0.94))",
  color: shellTokens.ink,
  cursor: "pointer",
  transition: "transform 130ms ease, border-color 130ms ease, box-shadow 130ms ease",
  selectors: {
    "&:hover": {
      transform: "translateY(-2px)",
      borderColor: "rgba(224, 204, 164, 0.54)",
      boxShadow: "0 10px 24px rgba(0, 0, 0, 0.42)",
    },
    '&[data-inspected="true"]': {
      borderColor: "rgba(231, 207, 159, 0.72)",
    },
    '&[data-pick="true"]': {
      borderColor: "#f2deb0",
      background:
        "linear-gradient(180deg, rgba(68, 50, 28, 0.78), rgba(22, 18, 13, 0.94))",
      boxShadow: "0 0 0 1px rgba(242, 222, 176, 0.45), 0 12px 26px rgba(0, 0, 0, 0.48)",
    },
    '&[data-burn="true"]': {
      borderColor: "#e39589",
      background:
        "linear-gradient(180deg, rgba(78, 30, 30, 0.76), rgba(24, 14, 16, 0.94))",
      boxShadow: "0 0 0 1px rgba(227, 149, 137, 0.45), 0 12px 26px rgba(0, 0, 0, 0.48)",
    },
    "&:focus-visible": focus,
  },
});

export const tileArtBand = style({
  height: "74px",
  borderRadius: "6px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  display: "flex",
  alignItems: "flex-end",
  justifyContent: "space-between",
  padding: "5px 7px",
  background:
    "radial-gradient(110% 100% at 30% 20%, rgba(92, 74, 48, 0.45), rgba(12, 16, 23, 0.90))",
  selectors: {
    '&[data-color="W"]': {
      background:
        "radial-gradient(110% 100% at 30% 20%, rgba(215, 198, 150, 0.36), rgba(18, 20, 26, 0.92))",
    },
    '&[data-color="U"]': {
      background:
        "radial-gradient(110% 100% at 30% 20%, rgba(72, 128, 198, 0.40), rgba(13, 18, 29, 0.92))",
    },
    '&[data-color="B"]': {
      background:
        "radial-gradient(110% 100% at 30% 20%, rgba(124, 86, 154, 0.38), rgba(14, 13, 22, 0.94))",
    },
    '&[data-color="R"]': {
      background:
        "radial-gradient(110% 100% at 30% 20%, rgba(186, 76, 56, 0.40), rgba(21, 14, 16, 0.92))",
    },
    '&[data-color="G"]': {
      background:
        "radial-gradient(110% 100% at 30% 20%, rgba(68, 142, 92, 0.38), rgba(13, 21, 18, 0.92))",
    },
    '&[data-color="M"]': {
      background:
        "radial-gradient(110% 100% at 30% 20%, rgba(206, 166, 86, 0.44), rgba(18, 18, 24, 0.92))",
    },
  },
});

export const tileName = style({
  font: `500 13.5px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const tileType = style({
  font: `400 11px/1.25 ${t.font.face}`,
  color: "rgba(189, 181, 167, 0.80)",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const tileFoot = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "6px",
  marginTop: "auto",
  paddingTop: "4px",
  font: `500 11px/1 ${t.font.face}`,
  color: champagne,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: HAIRLINE_CUT_X,
      pointerEvents: "none",
    },
  },
});

export const rarityDot = style({
  width: "7px",
  height: "7px",
  borderRadius: "999px",
  background: "#a7a49e",
  selectors: {
    '&[data-rarity="uncommon"]': { background: "#a7c3d8" },
    '&[data-rarity="rare"]': { background: "#e2be72" },
    '&[data-rarity="mythic"]': { background: "#df7a42" },
  },
});

export const poolDrawer = style({
  flexShrink: 0,
  margin: "0 18px 14px",
  borderRadius: "12px",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  background:
    "linear-gradient(180deg, rgba(19, 23, 32, 0.88), rgba(12, 15, 22, 0.94))",
  backdropFilter: "blur(18px)",
  padding: "10px 14px",
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const poolHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  flexWrap: "wrap",
});

export const poolColumns = style({
  display: "grid",
  gridTemplateColumns: "repeat(5, minmax(0, 1fr))",
  gap: "8px",
});

export const poolCol = style({
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  padding: "6px 8px",
  borderRadius: "8px",
  background: "rgba(9, 12, 18, 0.56)",
  border: "1px solid rgba(255, 255, 255, 0.06)",
});

export const poolColLabel = style({
  font: `600 10.5px/1 ${t.font.face}`,
  textTransform: "uppercase",
  letterSpacing: "0.08em",
  color: champagne,
  marginBottom: "2px",
});

export const poolItem = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "6px",
  font: `400 12px/1.25 ${t.font.face}`,
  color: shellTokens.ink,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

/* --- Surface 4: Limited Deckbuild & Sideboard --- */

export const deckWorkbench = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "310px minmax(0, 1.15fr) minmax(0, 0.95fr)",
  gap: "12px",
  padding: "12px 18px 16px",
});

export const basicLandRow = style({
  display: "grid",
  gridTemplateColumns: "22px minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "8px",
  padding: "6px 8px",
  borderRadius: "8px",
  border: "1px solid rgba(255, 255, 255, 0.07)",
  background: "rgba(10, 13, 19, 0.52)",
});

export const stepper = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
});

export const stepBtn = style({
  appearance: "none",
  width: "24px",
  height: "24px",
  borderRadius: "6px",
  border: "1px solid rgba(205, 196, 176, 0.26)",
  background: "rgba(18, 22, 31, 0.80)",
  color: shellTokens.ink,
  font: `600 14px/1 ${t.font.face}`,
  cursor: "pointer",
  display: "grid",
  placeItems: "center",
  selectors: {
    "&:hover": { borderColor: mutedGold, color: "#f7e2bb" },
    "&:focus-visible": focus,
  },
});

export const curveBars = style({
  display: "grid",
  gridTemplateColumns: "repeat(6, minmax(0, 1fr))",
  gap: "6px",
  alignItems: "end",
  height: "74px",
  padding: "8px 8px 4px",
  borderRadius: "8px",
  border: `1px solid ${quietRule}`,
  background: "rgba(10, 13, 19, 0.56)",
});

export const curveCol = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "4px",
  height: "100%",
});

export const curveBar = style({
  width: "100%",
  borderRadius: "4px 4px 2px 2px",
  background:
    "linear-gradient(180deg, rgba(231, 207, 159, 0.85), rgba(169, 138, 89, 0.45))",
  minHeight: "3px",
});

export const curveLabel = style({
  font: `500 10.5px/1 ${t.font.face}`,
  color: "rgba(189, 181, 167, 0.80)",
  fontVariantNumeric: "tabular-nums",
});

export const deckRow = style({
  appearance: "none",
  width: "100%",
  textAlign: "left",
  display: "grid",
  gridTemplateColumns: "34px minmax(0, 1fr) auto auto",
  alignItems: "center",
  gap: "8px",
  padding: "6px 8px",
  borderRadius: "8px",
  border: "1px solid transparent",
  background: "transparent",
  color: shellTokens.ink,
  cursor: "pointer",
  transition: "background-color 120ms ease, border-color 120ms ease",
  selectors: {
    "&:hover": {
      background: "rgba(255, 255, 255, 0.05)",
      borderColor: "rgba(215, 183, 124, 0.28)",
    },
    '&[data-selected="true"]': {
      background: "rgba(65, 48, 29, 0.36)",
      borderColor: "rgba(215, 183, 124, 0.48)",
    },
    "&:focus-visible": focus,
  },
});

export const deckRowName = style({
  font: `500 13.5px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const groupHeading = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  padding: "7px 4px 4px",
  marginTop: "6px",
  borderBottom: `1px solid ${quietRule}`,
  font: `600 11px/1 ${t.font.face}`,
  textTransform: "uppercase",
  letterSpacing: "0.08em",
  color: champagne,
});

/* --- Surface 5A: Tournament Hub --- */

export const hubScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  padding: "16px 24px 28px",
});

export const hubGrid = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1.35fr) minmax(320px, 0.85fr)",
  gap: "16px",
  alignItems: "start",
});

export const hubStack = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  minWidth: 0,
});

export const pairingBanner = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  padding: "16px 18px",
  borderRadius: "12px",
  border: "1px solid rgba(215, 183, 124, 0.36)",
  background:
    "linear-gradient(135deg, rgba(52, 39, 24, 0.46), rgba(16, 20, 29, 0.90))",
});

export const table = style({
  width: "100%",
  borderCollapse: "collapse",
  font: `400 13px/1.35 ${t.font.face}`,
  color: shellTokens.ink,
});

export const th = style({
  textAlign: "left",
  padding: "8px 10px",
  borderBottom: `1px solid ${quietRule}`,
  font: `600 11px/1 ${t.font.face}`,
  textTransform: "uppercase",
  letterSpacing: "0.07em",
  color: champagne,
});

export const td = style({
  padding: "9px 10px",
  borderBottom: "1px solid rgba(255, 255, 255, 0.06)",
  fontVariantNumeric: "tabular-nums",
});

export const selfTr = style({
  background: "rgba(65, 48, 29, 0.28)",
});

export const kvRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "8px 0",
  font: `400 13px/1.3 ${t.font.face}`,
  color: "rgba(238, 231, 219, 0.86)",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      bottom: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: HAIRLINE_CUT_X,
      pointerEvents: "none",
    },
    "&:last-child::after": {
      display: "none",
    },
  },
});

/* --- Boot-Time Active Session Resume Bar --- */

export const resumeBar = style({
  position: "relative",
  zIndex: 2,
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "6px 24px",
  borderBottom: "1px solid rgba(215, 183, 124, 0.34)",
  background:
    "linear-gradient(90deg, rgba(48, 36, 21, 0.88), rgba(16, 20, 29, 0.92))",
  backdropFilter: "blur(14px)",
});

export const resumeLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minWidth: 0,
  font: `500 13px/1.2 ${t.font.face}`,
  color: "#f7e2bb",
});

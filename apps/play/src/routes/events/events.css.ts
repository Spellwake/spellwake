// TODO(legacy-ui): Legacy UI styles — replace hard-coded hex colors and solid hairline borders with shared obsidian-glass tokens and dividerTokens.cutX/cutY.
import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";
import { HAIRLINE_CUT_X } from "../../components/stage/split-stage.css";

const STACKED = "event-lobby (inline-size < 74rem)";
const champagne = "#e7cf9f";
const mutedGold = "#d7b77c";
const quietRule = "rgba(205, 196, 176, 0.16)";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const page = style({
  containerName: "event-lobby",
  containerType: "inline-size",
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  padding: "20px 26px 36px",
});

export const head = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px 20px",
  paddingBottom: "16px",
  marginBottom: "18px",
  borderBottom: `1px solid ${quietRule}`,
});

export const headLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "16px",
  minWidth: 0,
});

export const title = style({
  margin: 0,
  font: `500 28px/1.15 ${shellTokens.serif}`,
  color: shellTokens.ink,
  letterSpacing: "-0.015em",
});

export const subtitle = style({
  margin: "4px 0 0",
  font: `400 13px/1.3 ${t.font.face}`,
  color: champagne,
});

export const headRight = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "10px",
});

export const timerPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  height: "32px",
  padding: "0 12px",
  borderRadius: "6px",
  border: "1px solid rgba(215, 183, 124, 0.34)",
  background: "rgba(65, 48, 29, 0.34)",
  color: "#f4dfba",
  font: `600 12px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const layout = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1.25fr) minmax(340px, 0.92fr)",
  alignItems: "start",
  gap: "18px",
  "@container": {
    [STACKED]: {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const col = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  minWidth: 0,
});

export const panel = style({
  borderRadius: "14px",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  background:
    "linear-gradient(180deg, rgba(25, 29, 39, 0.82), rgba(15, 19, 28, 0.90))",
  backdropFilter: "blur(22px) saturate(1.14)",
  WebkitBackdropFilter: "blur(22px) saturate(1.14)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 18px 44px rgba(0, 0, 0, 0.34)",
  padding: "16px 18px 18px",
});

export const panelHead = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px 14px",
  marginBottom: "14px",
});

export const panelTitle = style({
  margin: 0,
  font: `500 19px/1.15 ${shellTokens.serif}`,
  color: shellTokens.ink,
});

export const countTag = style({
  marginLeft: "10px",
  font: `500 13px/1 ${t.font.face}`,
  color: champagne,
  fontVariantNumeric: "tabular-nums",
});

export const seatList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  margin: 0,
  padding: 0,
  listStyle: "none",
});

export const seatRow = style({
  display: "grid",
  gridTemplateColumns: "32px minmax(0, 1fr) auto auto",
  alignItems: "center",
  gap: "10px",
  padding: "9px 12px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  background: "rgba(10, 13, 19, 0.56)",
  selectors: {
    '&[data-kind="open"]': {
      borderStyle: "dashed",
      borderColor: "rgba(205, 196, 176, 0.20)",
      background: "rgba(10, 13, 19, 0.28)",
    },
    '&[data-kind="ai"]': {
      borderColor: "rgba(215, 183, 124, 0.24)",
      background: "rgba(38, 30, 19, 0.28)",
    },
  },
});

export const seatIndex = style({
  display: "grid",
  placeItems: "center",
  width: "26px",
  height: "26px",
  borderRadius: "6px",
  background: "rgba(255, 255, 255, 0.07)",
  color: champagne,
  font: `600 12px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

export const seatName = style({
  font: `500 14px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});

export const seatMeta = style({
  display: "block",
  marginTop: "2px",
  font: `400 12px/1.25 ${t.font.face}`,
  color: "rgba(189, 181, 167, 0.78)",
});

export const badge = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  height: "24px",
  padding: "0 9px",
  borderRadius: "6px",
  border: "1px solid rgba(215, 183, 124, 0.30)",
  background: "rgba(65, 48, 29, 0.35)",
  color: "#f2deb0",
  font: `500 11px/1 ${t.font.face}`,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-tone="teamA"]': {
      borderColor: "rgba(116, 173, 232, 0.42)",
      background: "rgba(27, 52, 79, 0.48)",
      color: "#c6e1ff",
    },
    '&[data-tone="teamB"]': {
      borderColor: "rgba(227, 163, 154, 0.42)",
      background: "rgba(79, 32, 32, 0.45)",
      color: "#f8cbc5",
    },
    '&[data-tone="ready"]': {
      borderColor: "rgba(112, 223, 154, 0.38)",
      background: "rgba(22, 52, 34, 0.42)",
      color: "#a8e8be",
    },
  },
});

export const pillGroup = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
});

export const pill = style({
  appearance: "none",
  height: "30px",
  padding: "0 11px",
  borderRadius: "6px",
  border: "1px solid rgba(205, 196, 176, 0.24)",
  background: "rgba(14, 17, 23, 0.56)",
  color: "rgba(238, 231, 219, 0.76)",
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

export const configStack = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const configRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "12px",
  paddingBottom: "10px",
  borderBottom: `1px solid ${quietRule}`,
});

export const configLabel = style({
  font: `500 13px/1.3 ${t.font.face}`,
  color: shellTokens.ink,
});

export const configSub = style({
  display: "block",
  marginTop: "2px",
  font: `400 12px/1.3 ${t.font.face}`,
  color: "rgba(189, 181, 167, 0.74)",
});

export const selectInput = style({
  height: "34px",
  padding: "0 10px",
  borderRadius: "6px",
  border: "1px solid rgba(205, 196, 176, 0.28)",
  background: "rgba(12, 16, 23, 0.85)",
  color: shellTokens.ink,
  font: `500 13px/1 ${t.font.face}`,
  selectors: { "&:focus-visible": focus },
});

export const numInput = style({
  width: "88px",
  height: "34px",
  padding: "0 10px",
  borderRadius: "6px",
  border: "1px solid rgba(205, 196, 176, 0.28)",
  background: "rgba(12, 16, 23, 0.82)",
  color: shellTokens.ink,
  font: `500 13px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "right",
  selectors: { "&:focus-visible": focus },
});

export const feeGrid = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const feeRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  font: `400 13px/1.3 ${t.font.face}`,
  color: "rgba(238, 231, 219, 0.88)",
});

export const feeTotal = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  paddingTop: "10px",
  marginTop: "4px",
  font: `600 15px/1.2 ${shellTokens.serif}`,
  color: "#f7e2bb",
  fontVariantNumeric: "tabular-nums",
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

export const prizeRow = style({
  display: "grid",
  gridTemplateColumns: "68px minmax(0, 1fr) auto auto",
  alignItems: "center",
  gap: "10px",
  padding: "8px 10px",
  borderRadius: "8px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  background: "rgba(10, 13, 19, 0.48)",
});

export const rankPill = style({
  display: "inline-grid",
  placeItems: "center",
  height: "24px",
  padding: "0 8px",
  borderRadius: "6px",
  background: "rgba(215, 183, 124, 0.14)",
  color: "#f2deb0",
  font: `600 12px/1 ${t.font.face}`,
});

export const subtleNote = style({
  margin: "8px 0 0",
  font: `400 12px/1.4 ${t.font.face}`,
  color: "rgba(231, 207, 159, 0.80)",
});

export const footer = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "12px",
  marginTop: "18px",
});

export const inviteBox = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  height: "32px",
  padding: "0 10px",
  borderRadius: "6px",
  border: "1px solid rgba(205, 196, 176, 0.24)",
  background: "rgba(10, 13, 19, 0.72)",
  color: shellTokens.ink,
  font: `600 12px/1 ui-monospace, SFMono-Regular, Menlo, monospace`,
});

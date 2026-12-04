import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const ONE_PANE = "cubes (inline-size < 72rem)";
const champagne = "#e7cf9f";
const mutedGold = "#d7b77c";
const quietRule = "rgba(205, 196, 176, 0.16)";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const page = style({
  containerName: "cubes",
  containerType: "inline-size",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
});

export const header = style({
  flexShrink: 0,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px 18px",
  padding: "16px 24px 12px",
  borderBottom: `1px solid ${quietRule}`,
  background: "linear-gradient(180deg, rgba(14, 18, 26, 0.88), rgba(11, 14, 21, 0.72))",
  backdropFilter: "blur(14px)",
});

export const headerLeft = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "12px",
  minWidth: 0,
});

export const headerRight = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "10px",
});

export const titleBlock = style({
  display: "flex",
  alignItems: "baseline",
  gap: "12px",
  minWidth: 0,
});

export const pageTitle = style({
  margin: 0,
  font: `500 24px/1.15 ${shellTokens.serif}`,
  color: shellTokens.ink,
  letterSpacing: "-0.01em",
});

export const cubeSelectWrap = style({
  minWidth: "230px",
});

export const modeBadge = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  height: "30px",
  padding: "0 11px",
  borderRadius: "6px",
  border: "1px solid rgba(215, 183, 124, 0.34)",
  background: "rgba(65, 48, 29, 0.38)",
  color: "#f2deb0",
  font: `500 12px/1 ${t.font.face}`,
  letterSpacing: "0.02em",
  whiteSpace: "nowrap",
  selectors: {
    '&[data-mode="open"]': {
      borderColor: "rgba(148, 179, 214, 0.32)",
      background: "rgba(30, 44, 62, 0.48)",
      color: "#cde1f7",
    },
  },
});

export const meterPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  height: "30px",
  padding: "0 12px",
  borderRadius: "6px",
  border: "1px solid rgba(112, 223, 154, 0.36)",
  background: "rgba(24, 52, 34, 0.42)",
  color: "#a8e8be",
  font: `600 12px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  selectors: {
    '&[data-playable="false"]': {
      borderColor: "rgba(231, 178, 92, 0.45)",
      background: "rgba(68, 46, 18, 0.48)",
      color: "#f4cd84",
    },
  },
});

export const meterTrack = style({
  width: "44px",
  height: "5px",
  borderRadius: "999px",
  background: "rgba(255, 255, 255, 0.12)",
  overflow: "hidden",
});

export const meterFill = style({
  display: "block",
  height: "100%",
  borderRadius: "999px",
  background: "#70df9a",
  selectors: {
    [`${meterPill}[data-playable="false"] &`]: {
      background: "#e7b25c",
    },
  },
});

export const workbench = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  padding: "16px 20px 20px",
});

export const panes = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "360fr 620fr 420fr",
  gap: "12px",
  "@container": {
    [ONE_PANE]: {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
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
    "linear-gradient(180deg, rgba(25, 29, 39, 0.80), rgba(16, 20, 29, 0.88))",
  backdropFilter: "blur(22px) saturate(1.14)",
  WebkitBackdropFilter: "blur(22px) saturate(1.14)",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 18px 44px rgba(0, 0, 0, 0.34)",
  overflow: "hidden",
});

export const inspectorPane = style([
  pane,
  {
    background:
      "radial-gradient(120% 85% at 50% 24%, rgba(28, 35, 50, 0.78) 0%, rgba(16, 19, 26, 0.90) 68%, rgba(11, 13, 19, 0.96) 100%)",
  },
]);

export const paneTabs = style({
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "2px",
  padding: "10px 12px 0",
  borderBottom: `1px solid ${quietRule}`,
});

export const paneTab = style({
  appearance: "none",
  position: "relative",
  height: "38px",
  border: 0,
  borderBottom: "2px solid transparent",
  background: "transparent",
  color: "rgba(226, 224, 214, 0.65)",
  font: `500 14px/1 ${shellTokens.serif}`,
  cursor: "pointer",
  transition: "color 150ms ease, border-color 150ms ease",
  selectors: {
    "&:hover": { color: shellTokens.ink },
    "&:focus-visible": focus,
    '&[aria-selected="true"]': {
      color: champagne,
      borderBottomColor: mutedGold,
    },
  },
});

export const scroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overflowX: "hidden",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  padding: "14px 16px 18px",
});

export const inspectorCardBox = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const cardFrame = style({
  borderRadius: "12px",
  border: "1px solid rgba(215, 183, 124, 0.28)",
  background: "linear-gradient(180deg, rgba(22, 26, 36, 0.92), rgba(13, 16, 23, 0.96))",
  overflow: "hidden",
  boxShadow: "0 14px 32px rgba(0, 0, 0, 0.45)",
});

export const cardArt = style({
  position: "relative",
  height: "168px",
  background: "radial-gradient(circle at 50% 35%, rgba(56, 46, 34, 0.65), rgba(14, 17, 23, 0.96))",
  borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
  overflow: "hidden",
  display: "flex",
  alignItems: "flex-end",
  padding: "12px 14px",
});

export const cardArtImg = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  opacity: 0.78,
});

export const cardArtScrim = style({
  position: "absolute",
  inset: 0,
  background:
    "linear-gradient(180deg, rgba(12, 16, 23, 0.12) 0%, rgba(12, 16, 23, 0.86) 100%)",
});

export const cardArtTitleRow = style({
  position: "relative",
  zIndex: 1,
  width: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});

export const cardArtName = style({
  margin: 0,
  font: `500 18px/1.15 ${shellTokens.serif}`,
  color: shellTokens.ink,
  textShadow: "0 1px 8px rgba(0, 0, 0, 0.8)",
});

export const cardBody = style({
  padding: "12px 14px 14px",
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const cardTypeLine = style({
  margin: 0,
  font: `500 12px/1.3 ${t.font.face}`,
  color: champagne,
});

export const cardOracle = style({
  margin: 0,
  font: `400 13px/1.45 ${t.font.face}`,
  color: "rgba(238, 231, 219, 0.86)",
});

export const sectionLabel = style({
  margin: "4px 0 6px",
  font: `600 11px/1 ${t.font.face}`,
  textTransform: "uppercase",
  letterSpacing: "0.08em",
  color: "rgba(189, 181, 167, 0.82)",
});

export const tagRow = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
});

export const tagChip = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  height: "24px",
  padding: "0 9px",
  borderRadius: "6px",
  border: "1px solid rgba(215, 183, 124, 0.28)",
  background: "rgba(215, 183, 124, 0.10)",
  color: "#e9d7b5",
  font: `500 11px/1 ${t.font.face}`,
  selectors: {
    '&[data-custom="true"]': {
      borderColor: "rgba(167, 139, 250, 0.40)",
      background: "rgba(109, 74, 196, 0.22)",
      color: "#dfd0ff",
    },
  },
});

export const tagRemove = style({
  appearance: "none",
  border: 0,
  padding: 0,
  background: "transparent",
  color: "inherit",
  opacity: 0.72,
  cursor: "pointer",
  fontSize: "12px",
  lineHeight: 1,
  selectors: { "&:hover": { opacity: 1 } },
});

export const addTagRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto",
  gap: "8px",
  alignItems: "center",
});

export const ruleStack = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const ruleRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "12px",
  paddingBottom: "10px",
  borderBottom: `1px solid ${quietRule}`,
});

export const ruleLabel = style({
  font: `500 13px/1.3 ${t.font.face}`,
  color: shellTokens.ink,
});

export const ruleSub = style({
  display: "block",
  marginTop: "2px",
  font: `400 12px/1.3 ${t.font.face}`,
  color: "rgba(189, 181, 167, 0.75)",
});

export const numInput = style({
  width: "68px",
  height: "34px",
  padding: "0 10px",
  borderRadius: "6px",
  border: "1px solid rgba(205, 196, 176, 0.28)",
  background: "rgba(12, 16, 23, 0.72)",
  color: shellTokens.ink,
  font: `500 13px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "right",
  selectors: {
    "&:focus-visible": focus,
  },
});

export const selectInput = style({
  height: "34px",
  padding: "0 10px",
  borderRadius: "6px",
  border: "1px solid rgba(205, 196, 176, 0.28)",
  background: "rgba(12, 16, 23, 0.85)",
  color: shellTokens.ink,
  font: `500 13px/1 ${t.font.face}`,
  selectors: {
    "&:focus-visible": focus,
  },
});

export const slotBox = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "10px 12px",
  borderRadius: "10px",
  border: `1px solid ${quietRule}`,
  background: "rgba(10, 13, 19, 0.56)",
});

export const slotRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 64px auto",
  alignItems: "center",
  gap: "8px",
});

export const slotStatus = style({
  font: `500 12px/1.3 ${t.font.face}`,
  color: "#a8e8be",
  selectors: {
    '&[data-invalid="true"]': { color: "#f4cd84" },
  },
});

export const listHead = style({
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  padding: "12px 16px",
  borderBottom: `1px solid ${quietRule}`,
});

export const listTopRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const paneHeading = style({
  margin: 0,
  font: `500 18px/1.15 ${shellTokens.serif}`,
  color: shellTokens.ink,
});

export const mutedCount = style({
  marginLeft: "8px",
  font: `500 13px/1 ${t.font.face}`,
  color: champagne,
  fontVariantNumeric: "tabular-nums",
});

export const filterPills = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
});

export const filterPill = style({
  appearance: "none",
  height: "28px",
  padding: "0 10px",
  borderRadius: "6px",
  border: "1px solid rgba(205, 196, 176, 0.22)",
  background: "rgba(14, 17, 23, 0.52)",
  color: "rgba(226, 224, 214, 0.78)",
  font: `500 12px/1 ${t.font.face}`,
  cursor: "pointer",
  selectors: {
    "&:hover": { borderColor: "rgba(224, 204, 164, 0.45)", color: shellTokens.ink },
    '&[aria-pressed="true"]': {
      borderColor: mutedGold,
      background: "rgba(65, 48, 29, 0.56)",
      color: "#f7e2bb",
    },
    "&:focus-visible": focus,
  },
});

export const groupHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  padding: "8px 4px 5px",
  borderBottom: `1px solid ${quietRule}`,
  marginTop: "6px",
  font: `600 11px/1 ${t.font.face}`,
  textTransform: "uppercase",
  letterSpacing: "0.08em",
  color: champagne,
});

export const cardRow = style({
  display: "grid",
  gridTemplateColumns: "28px minmax(0, 1fr) auto auto",
  alignItems: "center",
  gap: "8px",
  padding: "7px 8px",
  borderRadius: "8px",
  border: "1px solid transparent",
  cursor: "pointer",
  transition: "background-color 120ms ease, border-color 120ms ease",
  selectors: {
    "&:hover": { background: "rgba(255, 255, 255, 0.045)" },
    '&[data-selected="true"]': {
      background: "rgba(65, 48, 29, 0.34)",
      borderColor: "rgba(215, 183, 124, 0.42)",
    },
  },
});

export const qtyPill = style({
  display: "inline-grid",
  placeItems: "center",
  width: "24px",
  height: "22px",
  borderRadius: "5px",
  background: "rgba(255, 255, 255, 0.07)",
  color: champagne,
  font: `600 12px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

export const cardRowMain = style({
  minWidth: 0,
  display: "flex",
  alignItems: "center",
  gap: "8px",
});

export const cardRowName = style({
  font: `500 14px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const showcaseStar = style({
  color: mutedGold,
  fontSize: "12px",
  flexShrink: 0,
});

export const cost = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "2px",
  flexShrink: 0,
});
globalStyle(`${cost} img`, { width: "14px", height: "14px" });

export const searchRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto auto",
  alignItems: "center",
  gap: "8px",
  padding: "8px 10px",
  borderRadius: "8px",
  border: "1px solid rgba(255, 255, 255, 0.06)",
  background: "rgba(12, 16, 23, 0.44)",
  marginBottom: "6px",
  cursor: "pointer",
  selectors: {
    "&:hover": {
      borderColor: "rgba(215, 183, 124, 0.34)",
      background: "rgba(26, 31, 42, 0.65)",
    },
  },
});

export const searchCardMeta = style({
  display: "block",
  marginTop: "2px",
  font: `400 11px/1.25 ${t.font.face}`,
  color: "rgba(189, 181, 167, 0.75)",
});

export const miniAddBtn = style({
  appearance: "none",
  height: "28px",
  padding: "0 10px",
  borderRadius: "6px",
  border: "1px solid rgba(215, 183, 124, 0.34)",
  background: "rgba(65, 48, 29, 0.42)",
  color: "#f7e2bb",
  font: `500 12px/1 ${t.font.face}`,
  cursor: "pointer",
  selectors: {
    "&:hover": { borderColor: mutedGold, background: "rgba(86, 63, 37, 0.6)" },
    "&:focus-visible": focus,
  },
});

export const textarea = style({
  width: "100%",
  minHeight: "200px",
  padding: "12px",
  borderRadius: "8px",
  border: "1px solid rgba(205, 196, 176, 0.28)",
  background: "rgba(10, 13, 19, 0.85)",
  color: shellTokens.ink,
  font: `400 13px/1.45 ui-monospace, SFMono-Regular, Menlo, monospace`,
  resize: "vertical",
  selectors: { "&:focus-visible": focus },
});

export const gateCard = style({
  padding: "16px",
  borderRadius: "10px",
  border: "1px solid rgba(215, 183, 124, 0.30)",
  background: "rgba(38, 29, 19, 0.34)",
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const gateTitle = style({
  margin: 0,
  font: `500 16px/1.2 ${shellTokens.serif}`,
  color: "#f7e2bb",
});

export const gateText = style({
  margin: 0,
  font: `400 13px/1.45 ${t.font.face}`,
  color: "rgba(238, 231, 219, 0.82)",
});

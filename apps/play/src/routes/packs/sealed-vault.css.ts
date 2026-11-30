import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const champagne = "#e7cf9f";
const rule = "rgba(166, 152, 119, 0.28)";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const backdrop = style({
  position: "fixed",
  inset: 0,
  zIndex: 60,
  display: "grid",
  placeItems: "center",
  padding: "20px",
  background: "rgba(5, 8, 12, 0.84)",
  backdropFilter: "blur(10px)",
});

export const modal = style({
  selectors: {
    "&&[data-presentation='dialog']": {
      width: "min(1260px, calc(100% - 24px))",
      height: "min(860px, calc(100dvh - 32px))",
    },
  },
});

export const header = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  padding: "16px 22px",
  borderBottom: `1px solid ${rule}`,
  background: "rgba(12, 17, 24, 0.92)",
});

export const titleGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  minWidth: 0,
});

export const title = style({
  margin: 0,
  font: `600 22px/1.15 ${shellTokens.serif}`,
  color: shellTokens.ink,
});

export const subtitle = style({
  margin: 0,
  font: `400 13px/1.3 ${shellTokens.sans}`,
  color: champagne,
});

export const closeButton = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "40px",
  height: "40px",
  borderRadius: "10px",
  border: `1px solid ${rule}`,
  background: "rgba(255, 255, 255, 0.06)",
  color: shellTokens.ink,
  cursor: "pointer",
  selectors: {
    "&:hover": { background: "rgba(255, 255, 255, 0.14)" },
    "&:focus-visible": focus,
  },
});

export const body = style({
  height: "100%",
  minHeight: "min(680px, calc(100dvh - 180px))",
  display: "grid",
  gridTemplateColumns: "320px minmax(0, 1fr)",
  margin: "-22px -26px",
  "@media": {
    "(max-width: 900px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
      gridTemplateRows: "230px minmax(0, 1fr)",
    },
  },
});

export const sidebar = style({
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  borderRight: `1px solid ${rule}`,
  background: "rgba(7, 10, 15, 0.65)",
  "@media": {
    "(max-width: 900px)": {
      borderRight: 0,
      borderBottom: `1px solid ${rule}`,
    },
  },
});

export const filterBar = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
  padding: "12px 14px",
  borderBottom: `1px solid ${rule}`,
});

export const searchBox = style({
  width: "100%",
  padding: "8px 10px",
  borderRadius: "8px",
  border: `1px solid ${rule}`,
  background: "rgba(0, 0, 0, 0.35)",
  color: shellTokens.ink,
  font: `400 13px/1.2 ${shellTokens.sans}`,
  selectors: {
    "&::placeholder": { color: "#9c8f77" },
    "&:focus-visible": focus,
  },
});

export const filterChip = style({
  appearance: "none",
  padding: "5px 10px",
  borderRadius: "999px",
  border: `1px solid ${rule}`,
  background: "rgba(255, 255, 255, 0.04)",
  color: "#d9ccb4",
  font: `600 12px/1.2 ${shellTokens.sans}`,
  cursor: "pointer",
  selectors: {
    "&:hover": { borderColor: champagne },
    "&:focus-visible": focus,
    '&[aria-pressed="true"]': {
      background: "linear-gradient(180deg, #f1dcae, #d4b476)",
      borderColor: champagne,
      color: "#17120a",
    },
  },
});

export const skuList = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  padding: "8px 10px 14px",
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
});

export const skuItem = style({
  appearance: "none",
  width: "100%",
  textAlign: "left",
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  padding: "10px 12px",
  borderRadius: "10px",
  border: "1px solid transparent",
  background: "rgba(255, 255, 255, 0.025)",
  color: shellTokens.ink,
  cursor: "pointer",
  selectors: {
    "&:hover": {
      background: "rgba(255, 255, 255, 0.06)",
      borderColor: "rgba(231, 207, 159, 0.3)",
    },
    "&:focus-visible": focus,
    '&[aria-selected="true"]': {
      background: "rgba(231, 207, 159, 0.13)",
      borderColor: champagne,
    },
  },
});

export const skuTitle = style({
  font: `600 14px/1.25 ${shellTokens.sans}`,
  color: shellTokens.ink,
});

export const skuMeta = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
  alignItems: "center",
  font: `500 11px/1.2 ${shellTokens.sans}`,
  color: champagne,
});

export const badge = style({
  padding: "2px 6px",
  borderRadius: "6px",
  border: `1px solid ${rule}`,
  background: "rgba(15, 20, 29, 0.85)",
  font: `600 10px/1.2 ${shellTokens.sans}`,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  color: "#e6dcc8",
});

export const badgeWarn = style([
  badge,
  {
    borderColor: "rgba(232, 184, 88, 0.7)",
    color: "#ffd675",
    background: "rgba(56, 38, 10, 0.7)",
  },
]);

export const workspace = style({
  minHeight: 0,
  overflowY: "auto",
  padding: "18px 22px 24px",
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
});

export const heroGrid = style({
  display: "grid",
  gridTemplateColumns: "300px minmax(0, 1fr)",
  gap: "22px",
  alignItems: "start",
  "@media": {
    "(max-width: 1120px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const stageBox = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "10px",
  padding: "14px",
  borderRadius: "14px",
  border: `1px solid ${rule}`,
  background:
    "radial-gradient(circle at 50% 35%, rgba(44, 58, 82, 0.42), rgba(9, 13, 20, 0.94) 75%)",
});

export const sliderRow = style({
  width: "100%",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  font: `500 12px/1.2 ${shellTokens.sans}`,
  color: champagne,
});

export const slider = style({
  flex: 1,
  accentColor: champagne,
  cursor: "pointer",
});

export const detailsCol = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  minWidth: 0,
});

export const productHeading = style({
  margin: 0,
  font: `600 24px/1.15 ${shellTokens.serif}`,
  color: shellTokens.ink,
});

export const productDesc = style({
  margin: 0,
  font: `400 14px/1.45 ${shellTokens.sans}`,
  color: "#d6ccb8",
});

export const actionBar = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "10px",
  alignItems: "center",
});

export const manifestBox = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "12px 14px",
  borderRadius: "10px",
  border: `1px solid ${rule}`,
  background: "rgba(8, 11, 17, 0.72)",
});

export const manifestTitle = style({
  margin: 0,
  font: `600 12px/1.2 ${shellTokens.sans}`,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: champagne,
});

export const manifestList = style({
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  font: `400 13px/1.35 ${shellTokens.sans}`,
  color: "#e6decf",
});

export const manifestItem = style({
  display: "flex",
  justifyContent: "space-between",
  gap: "12px",
  paddingBottom: "4px",
  borderBottom: "1px solid rgba(166, 152, 119, 0.14)",
  selectors: {
    "&:last-child": { borderBottom: 0, paddingBottom: 0 },
  },
});

export const revealSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  paddingTop: "14px",
  borderTop: `1px solid ${rule}`,
});

export const revealHeader = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const unpackGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))",
  gap: "10px",
});

export const unpackCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "12px",
  borderRadius: "10px",
  border: `1px solid ${rule}`,
  background: "rgba(18, 24, 34, 0.72)",
});

export const revealLayout = style({
  display: "grid",
  gridTemplateColumns: "230px minmax(0, 1fr)",
  gap: "18px",
  alignItems: "start",
  "@media": {
    "(max-width: 900px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const inspectedCardBox = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  position: "sticky",
  top: 0,
});

export const cardGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(112px, 1fr))",
  gap: "10px",
});

export const cardButton = style({
  appearance: "none",
  padding: "4px",
  borderRadius: "10px",
  border: "1.5px solid transparent",
  background: "rgba(255, 255, 255, 0.03)",
  color: shellTokens.ink,
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  cursor: "pointer",
  textAlign: "left",
  selectors: {
    "&:hover": { borderColor: "rgba(231, 207, 159, 0.5)" },
    "&:focus-visible": focus,
    '&[aria-pressed="true"]': {
      borderColor: champagne,
      background: "rgba(231, 207, 159, 0.14)",
    },
  },
});

export const cardSlotCaption = style({
  font: `600 10px/1.2 ${shellTokens.sans}`,
  color: champagne,
  display: "flex",
  justifyContent: "space-between",
  gap: "4px",
});

export const cardNameCaption = style({
  font: `500 11px/1.2 ${shellTokens.sans}`,
  color: shellTokens.ink,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

/* Gallery Inspector Extensions (sits cleanly inside shared InspectorStage) -- */

export const setSubtitle = style({
  display: "flex",
  alignItems: "center",
  gap: "7px",
  margin: "2px 0 0",
  font: `500 ${t.font.hint}/1.3 ${t.font.face}`,
  color: t.color.muted,
});

export const setIcon = style({
  width: "16px",
  height: "16px",
  objectFit: "contain",
  flexShrink: 0,
  opacity: 0.9,
});

export const sectionHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  margin: "14px 0 6px",
});

export const sectionLabel = style({
  margin: 0,
  font: `600 11px/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.color.muted,
});

export const engineCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "11px 14px",
  marginTop: "12px",
  borderRadius: "10px",
  background: "rgba(255, 255, 255, 0.03)",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  selectors: {
    '&[data-state="playable"]': {
      borderColor: "rgba(138, 215, 164, 0.22)",
    },
    '&[data-state="blocked"]': {
      borderColor: "rgba(227, 163, 154, 0.24)",
    },
  },
});

export const engineCardHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const engineTitle = style({
  margin: 0,
  font: `500 12px/1.2 ${t.font.face}`,
  color: t.color.muted,
});

export const engineStatus = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  font: `600 12px/1.2 ${t.font.face}`,
  selectors: {
    '&[data-state="playable"]': { color: "#8ad7a4" },
    '&[data-state="blocked"]': { color: "#e3a39a" },
    '&[data-state="compiling"]': { color: t.color.muted },
  },
});

export const engineDot = style({
  width: "7px",
  height: "7px",
  borderRadius: "999px",
  background: "currentColor",
  flexShrink: 0,
});

export const engineIssues = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
});

export const engineIssueText = style({
  margin: 0,
  font: `400 ${t.font.hint}/1.4 ${t.font.face}`,
  color: "#e3a39a",
});

export const fieldLabelRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});

export const artThumb = style({
  width: "48px",
  height: "36px",
  borderRadius: "6px",
  objectFit: "cover",
  border: `1px solid ${t.color.edge}`,
  background: "rgba(12, 16, 23, 0.72)",
  flexShrink: 0,
});

export const tilePlayabilityTag = style({
  position: "absolute",
  bottom: "8px",
  left: "8px",
  zIndex: 2,
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "2px 8px 3px",
  borderRadius: "999px",
  background: "rgba(9, 13, 20, 0.8)",
  backdropFilter: "blur(6px)",
  WebkitBackdropFilter: "blur(6px)",
  font: `600 10px/1.2 ${t.font.face}`,
  letterSpacing: "0.05em",
  textTransform: "uppercase",
  pointerEvents: "none",
  selectors: {
    '&[data-state="playable"]': {
      border: "1px solid rgba(138, 215, 164, 0.42)",
      color: "#9ce0b2",
    },
    '&[data-state="blocked"]': {
      border: "1px solid rgba(227, 163, 154, 0.45)",
      color: "#ebb0a7",
    },
  },
});

export const inspectorPlayabilityBadge = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  flexShrink: 0,
  padding: "4px 10px",
  borderRadius: "999px",
  background: "rgba(255, 255, 255, 0.04)",
  font: `600 11px/1.2 ${t.font.face}`,
  letterSpacing: "0.04em",
  whiteSpace: "nowrap",
  selectors: {
    '&[data-state="playable"]': {
      border: "1px solid rgba(138, 215, 164, 0.34)",
      color: "#9ce0b2",
    },
    '&[data-state="blocked"]': {
      border: "1px solid rgba(227, 163, 154, 0.38)",
      color: "#ebb0a7",
    },
    '&[data-state="compiling"]': {
      border: "1px solid rgba(255, 255, 255, 0.12)",
      color: t.color.muted,
    },
  },
});

export const inspectorIssueNote = style({
  margin: "6px 0 0",
  font: `400 ${t.font.hint}/1.4 ${t.font.face}`,
  color: "#e3a39a",
});

export const customFilterGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  marginBottom: "18px",
});

export const customFilterHeading = style({
  margin: 0,
  font: `600 11px/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.color.muted,
});

export const artFramingGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "12px",
  marginTop: "6px",
  "@media": {
    "(max-width: 680px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const sliderLabelRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "6px",
  font: `500 11px/1.2 ${t.font.face}`,
  color: t.color.muted,
});

export const rangeSlider = style({
  width: "100%",
  accentColor: t.color.gold,
  cursor: "pointer",
});

export const inspectorActions = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  marginTop: "16px",
});

export const primaryActionGrow = style({
  flex: 1,
});

export const galleryCardTile = style({
  position: "relative",
  width: "100%",
  aspectRatio: "5 / 7",
  borderRadius: "10px",
  overflow: "hidden",
  background: "rgba(12, 16, 23, 0.72)",
  border: "1px solid rgba(255, 255, 255, 0.08)",
});

export const galleryCardImg = style({
  width: "100%",
  height: "100%",
  objectFit: "cover",
  display: "block",
});

/* Builder Layout (2-pane adaptation of DeckBuilderPage's exact tokens) ----- */

export const builderPanes = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "370fr 1161fr",
  gap: "12px",
  "@media": {
    "(max-width: 960px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const previewPaneBody = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  padding: "18px 18px 20px",
  display: "flex",
  flexDirection: "column",
  gap: "14px",
});

export const previewStageWrap = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "10px",
});

export const editorPaneBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
});

export const editorTabs = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "12px 20px 0",
  borderBottom: `1px solid ${t.color.edge}`,
  flexShrink: 0,
});

export const tabStrip = style({
  display: "flex",
  alignItems: "center",
  gap: "18px",
});

export const tabButton = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  padding: "8px 2px 11px",
  borderBottom: "2px solid transparent",
  color: t.color.muted,
  font: `500 14px/1.2 ${t.font.face}`,
  cursor: "pointer",
  transition: "color 120ms ease, border-color 120ms ease",
  selectors: {
    "&:hover": { color: shellTokens.ink },
    '&[aria-selected="true"]': {
      color: shellTokens.ink,
      borderBottomColor: t.color.gold,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const editorScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  padding: "18px 22px 28px",
  display: "flex",
  flexDirection: "column",
  gap: "16px",
});

export const fieldRow2 = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1.5fr) minmax(0, 1fr)",
  gap: "12px",
  "@media": {
    "(max-width: 680px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const fieldRow3 = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1.4fr) minmax(0, 0.8fr)",
  gap: "12px",
  "@media": {
    "(max-width: 680px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const fieldGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  minWidth: 0,
});

export const fieldLabel = style({
  font: `500 12px/1.2 ${t.font.face}`,
  color: t.color.muted,
});

export const rulesTextarea = style({
  width: "100%",
  minHeight: "120px",
  resize: "vertical",
  padding: "10px 12px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.formEdge}`,
  background: t.color.surface,
  color: shellTokens.ink,
  font: `400 14px/1.5 ${t.font.face}`,
  outline: "none",
  selectors: {
    "&:focus": {
      borderColor: t.color.gold,
    },
  },
});

export const symbolBar = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  flexWrap: "wrap",
});

export const symbolBtn = style({
  appearance: "none",
  width: "28px",
  height: "28px",
  padding: 0,
  borderRadius: "999px",
  border: `1px solid ${t.color.edge}`,
  background: "rgba(18, 22, 31, 0.72)",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition: "transform 100ms ease, border-color 120ms ease",
  selectors: {
    "&:hover": {
      borderColor: t.color.gold,
      transform: "translateY(-1px)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const symbolImg = style({
  width: "18px",
  height: "18px",
  display: "block",
});

export const iconPickerGrid = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
});

export const iconChoice = style({
  appearance: "none",
  width: "34px",
  height: "34px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.edge}`,
  background: "rgba(18, 22, 31, 0.72)",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  selectors: {
    "&:hover": { borderColor: t.color.gold },
    '&[data-selected="true"]': {
      borderColor: t.color.gold,
      background: "rgba(215, 183, 124, 0.16)",
    },
  },
});

export const quietInlineRow = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  flexWrap: "wrap",
});

export const ptRow = style({
  display: "grid",
  gridTemplateColumns: "1fr 1fr",
  gap: "8px",
});

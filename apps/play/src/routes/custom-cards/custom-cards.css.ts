import { style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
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

export const headerPlayabilityBadge = style({
  display: "inline-flex",
  alignItems: "center",
  height: "32px",
  padding: "0 12px",
  borderRadius: "999px",
  background: "rgba(9, 13, 20, 0.72)",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  font: `600 12px/1 ${t.font.face}`,
  letterSpacing: "0.02em",
  whiteSpace: "nowrap",
  userSelect: "none",
  selectors: {
    '&[data-state="playable"]': {
      borderColor: "rgba(138, 215, 164, 0.36)",
      background: "rgba(138, 215, 164, 0.1)",
      color: "#9ce0b2",
    },
    '&[data-state="blocked"]': {
      borderColor: "rgba(227, 163, 154, 0.4)",
      background: "rgba(227, 163, 154, 0.1)",
      color: "#ebb0a7",
    },
    '&[data-state="compiling"]': {
      borderColor: "rgba(255, 255, 255, 0.12)",
      color: t.color.muted,
    },
  },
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

export const inspectorWrap = style({
  position: "relative",
});

export const inspectorCornerBadge = style({
  position: "absolute",
  top: "14px",
  right: "16px",
  zIndex: 4,
  display: "inline-flex",
  alignItems: "center",
  padding: "4px 10px",
  borderRadius: "999px",
  background: "rgba(9, 13, 20, 0.82)",
  backdropFilter: "blur(6px)",
  WebkitBackdropFilter: "blur(6px)",
  border: "1px solid rgba(227, 163, 154, 0.42)",
  color: "#ebb0a7",
  font: `600 11px/1.2 ${t.font.face}`,
  letterSpacing: "0.04em",
  whiteSpace: "nowrap",
  pointerEvents: "none",
});

export const inspectorIssueNote = style({
  margin: "6px 0 0",
  font: `400 ${t.font.hint}/1.4 ${t.font.face}`,
  color: "#e3a39a",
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

/* Builder Pane Headers (sits inside shared builderCss.panes 3-pane layout) */

export const paneHead = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  height: "60px",
  minHeight: "60px",
  padding: "0 20px",
  flexShrink: 0,
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const paneTitle = style({
  margin: 0,
  font: `500 20px/1.2 ${shellTokens.serif}`,
  letterSpacing: "0.005em",
  color: shellTokens.ink,
});

export const editorPaneBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
});

export const editorScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  padding: "18px 20px 26px",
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

export const iconPickerGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(5, minmax(0, 1fr))",
  gap: "8px",
});

export const iconChoice = style({
  appearance: "none",
  height: "48px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.edge}`,
  background: "rgba(18, 22, 31, 0.72)",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition: "border-color 120ms ease, background 120ms ease",
  selectors: {
    "&:hover": {
      borderColor: t.color.gold,
      background: "rgba(255, 255, 255, 0.06)",
    },
    '&[data-selected="true"]': {
      borderColor: t.color.gold,
      background: "rgba(215, 183, 124, 0.16)",
    },
  },
});

export const customSymbolCard = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 12px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.edge}`,
  background: "rgba(12, 16, 23, 0.56)",
});

export const customSymbolPreviewGroup = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minWidth: 0,
});

export const customSymbolSwatch = style({
  width: "40px",
  height: "40px",
  borderRadius: "8px",
  border: `1px solid ${t.color.edge}`,
  background: "rgba(255, 255, 255, 0.04)",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
});

export const rarityPreviewRow = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
});

export const rarityPreviewChip = style({
  width: "24px",
  height: "24px",
  borderRadius: "6px",
  background: "rgba(255, 255, 255, 0.05)",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
});

export const formSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const formSectionDivider = style({
  height: "1px",
  width: "100%",
  background: dividerTokens.cutX,
  marginBlock: "4px",
  flexShrink: 0,
});

export const formSectionTitle = style({
  margin: 0,
  font: `600 11px/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.color.muted,
  opacity: 0.78,
});

export const symbolMenu = style({
  minWidth: "164px !important",
  width: "178px",
});

export const diagnosticsList = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  marginTop: "6px",
  padding: "10px 12px",
  borderRadius: "8px",
  borderLeft: "2px solid rgba(227, 163, 154, 0.65)",
  background: "rgba(227, 163, 154, 0.06)",
});

export const diagnosticItem = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
});

export const diagnosticSummary = style({
  margin: 0,
  font: `500 12.5px/1.4 ${t.font.face}`,
  color: "#f0bab2",
});

export const diagnosticClause = style({
  margin: 0,
  font: `400 12px/1.35 ${t.font.mono}`,
  color: "rgba(240, 186, 178, 0.76)",
  overflowWrap: "anywhere",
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

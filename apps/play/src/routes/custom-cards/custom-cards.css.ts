import { globalStyle, keyframes, style } from "@vanilla-extract/css";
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
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.color.muted,
});

const spin = keyframes({
  from: { transform: "rotate(0deg)" },
  to: { transform: "rotate(360deg)" },
});

export const headerPlayabilityBadge = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  padding: "0 8px",
  minHeight: t.size.compactAction,
  background: "transparent",
  border: "none",
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  color: t.color.muted,
  whiteSpace: "nowrap",
  userSelect: "none",
  cursor: "default",
  selectors: {
    '&[data-state="blocked"]': {
      color: "#ebb0a7",
    },
  },
});

export const studioPage = style({});
const studioHeader = `${studioPage} [data-frame="task-header"]`;
globalStyle(studioHeader, {
  "@media": {
    "(max-width: 540px)": { flexWrap: "wrap", justifyContent: "space-between" },
  },
});
globalStyle(`${studioHeader} > :nth-child(2)`, {
  "@media": {
    "(max-width: 540px)": { order: 1, flexBasis: "100%", borderLeft: "none", paddingLeft: 0 },
  },
});

// Keep the status dot, accessible label and diagnostic tooltip on phones.
export const headerPlayabilityText = style({
  "@media": { "(max-width: 540px)": { display: "none" } },
});

export const headerPlayabilityContent = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
});

export const headerPlayabilityContentHidden = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  visibility: "hidden",
});

export const headerPlayabilityCenterLoader = style({
  position: "absolute",
  inset: 0,
  display: "grid",
  placeItems: "center",
  color: t.color.muted,
});

export const headerPlayabilitySpinner = style({
  width: "16px",
  height: "16px",
  animation: `${spin} 0.9s linear infinite`,
  "@media": {
    "(prefers-reduced-motion: reduce)": {
      animation: "none",
    },
  },
});

export const headerPlayabilityDot = style({
  width: "8px",
  height: "8px",
  borderRadius: "999px",
  flexShrink: 0,
  background: "rgba(255, 255, 255, 0.34)",
  selectors: {
    [`${headerPlayabilityBadge}[data-state="playable"] &`]: {
      background: "#7fd39c",
    },
    [`${headerPlayabilityBadge}[data-state="blocked"] &`]: {
      background: "#e39a8e",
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
  padding: "4px 10px",
  borderRadius: "999px",
  background: "rgba(9, 13, 20, 0.8)",
  backdropFilter: "blur(6px)",
  WebkitBackdropFilter: "blur(6px)",
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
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
  padding: "5px 12px",
  borderRadius: "999px",
  background: "rgba(9, 13, 20, 0.82)",
  backdropFilter: "blur(6px)",
  WebkitBackdropFilter: "blur(6px)",
  border: "1px solid rgba(227, 163, 154, 0.42)",
  color: "#ebb0a7",
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.04em",
  whiteSpace: "nowrap",
  pointerEvents: "none",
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
  font: `500 ${t.type.xl}/1.2 ${shellTokens.serif}`,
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

/** Responsive centered measure for the Rules editor: dynamic horizontal gutters cap line/field width on wide panes and collapse cleanly to 20px on narrow viewports. */
export const rulesScroll = style([
  editorScroll,
  {
    paddingInline: "max(20px, calc((100% - 560px) / 2))",
  },
]);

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

export const fieldRowEqual = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "12px",
  "@media": {
    "(max-width: 680px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const releaseRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 108px",
  gap: "12px",
  alignItems: "end",
  "@media": {
    "(max-width: 680px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const statRow = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-end",
  gap: "14px 20px",
});

export const compactStatBox = style({
  display: "inline-flex",
  alignItems: "center",
  width: "108px",
  height: "44px",
  paddingInline: "6px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.edge}`,
  backgroundColor: t.color.field,
  boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.04)",
  transition: "border-color 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:hover": {
      borderColor: t.chrome.selectedBorder,
    },
    "&:focus-within": {
      borderColor: t.color.goldEdge,
      boxShadow: "0 0 0 2px rgba(180, 149, 95, 0.14)",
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
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.color.muted,
});

export const rulesTextarea = style({
  width: "100%",
  minHeight: "120px",
  resize: "vertical",
  padding: "12px 14px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.formEdge}`,
  background: t.color.surface,
  color: shellTokens.ink,
  font: `400 ${t.type.md}/1.55 ${t.font.face}`,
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

export const iconUploadChoice = style({
  position: "relative",
  overflow: "hidden",
  height: "44px",
  borderRadius: t.radius.md,
  border: `1px dashed ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  color: t.ink.muted,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition: "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover": {
      borderColor: t.ink.gold,
      color: t.ink.primary,
    },
    '&[data-has-upload="true"]': {
      borderStyle: "solid",
      color: t.ink.primary,
    },
    '&[data-selected="true"]': {
      borderStyle: "solid",
      borderColor: t.color.gold,
      backgroundColor: t.chrome.selected,
    },
  },
});

export const iconUploadHoverOverlay = style({
  position: "absolute",
  inset: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  backgroundColor: t.glass.panel,
  color: t.ink.primary,
  opacity: 0,
  pointerEvents: "none",
  transition: "opacity 140ms ease",
  selectors: {
    [`${iconUploadChoice}[data-selected="true"]:hover &`]: {
      opacity: 1,
    },
    [`${iconUploadChoice}[data-selected="true"]:focus-visible &`]: {
      opacity: 1,
    },
  },
});

export const customSymbolCard = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 12px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
});

export const rarityPreviewGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(4, minmax(0, 1fr))",
  gap: "8px",
  width: "100%",
});

export const rarityPreviewItem = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  padding: "6px 8px",
  borderRadius: t.radius.sm,
  backgroundColor: t.glass.control,
  border: `1px solid ${t.glass.divider}`,
});

export const rarityPreviewLabel = style({
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  color: t.ink.muted,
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
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.color.muted,
  opacity: 0.78,
  whiteSpace: "nowrap",
});

export const sectionHeader = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
});

export const sectionCutLead = style({
  height: "1px",
  width: "18px",
  background: dividerTokens.cutX,
  flexShrink: 0,
});

export const sectionCutTail = style({
  height: "1px",
  flex: 1,
  background: dividerTokens.cutX,
});

export const symbolMenu = style({
  minWidth: "204px !important",
  width: "max-content",
  whiteSpace: "nowrap",
});

export const diagnosticsSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  marginTop: "10px",
});

export const diagnosticsCount = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: "#d99b91",
  whiteSpace: "nowrap",
});

export const diagnosticsList = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "flex",
  flexDirection: "column",
  gap: "10px",
});

export const diagnosticItem = style({
  display: "flex",
  alignItems: "flex-start",
  gap: "10px",
});

export const diagnosticBullet = style({
  width: "6px",
  height: "6px",
  borderRadius: "999px",
  background: "#e39a8e",
  marginTop: "9px",
  flexShrink: 0,
});

export const diagnosticBody = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});

export const diagnosticSummary = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  color: shellTokens.ink,
});

export const diagnosticClause = style({
  margin: 0,
  font: `italic 400 ${t.type.xs}/1.4 ${t.font.face}`,
  color: t.color.muted,
  overflowWrap: "anywhere",
});

export const quietInlineRow = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  flexWrap: "wrap",
});

export const ptRow = style({
  display: "inline-grid",
  gridTemplateColumns: "minmax(0, 1fr) auto minmax(0, 1fr)",
  alignItems: "center",
  width: "152px",
  height: "44px",
  paddingInline: "6px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.edge}`,
  backgroundColor: t.color.field,
  boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.04)",
  transition: "border-color 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(224, 204, 164, 0.34)",
    },
    "&:focus-within": {
      borderColor: t.color.goldEdge,
      boxShadow: "0 0 0 2px rgba(180, 149, 95, 0.14)",
    },
  },
});

export const ptInput = style({
  width: "100%",
  minWidth: 0,
  height: "100%",
  padding: "0 6px",
  border: 0,
  background: "transparent",
  color: t.color.ink,
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 500,
  textAlign: "center",
  fontVariantNumeric: "tabular-nums",
  outline: "none",
  selectors: {
    "&::placeholder": {
      color: "rgba(189, 181, 167, 0.42)",
    },
  },
});

export const ptSlash = style({
  color: "rgba(215, 183, 124, 0.52)",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 500,
  lineHeight: 1,
  userSelect: "none",
  pointerEvents: "none",
  paddingInline: "2px",
});

/* Rich Text Editor (TipTap) for Rules Text & Flavor Text */

export const richEditorShell = style({
  display: "flex",
  flexDirection: "column",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.formEdge}`,
  background: t.color.surface,
  overflow: "hidden",
  transition: "border-color 140ms ease",
  selectors: {
    "&:focus-within": {
      borderColor: t.color.gold,
    },
  },
});

export const richEditorToolbar = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  flexWrap: "wrap",
  gap: "6px 8px",
  padding: "5px 8px",
  background: "rgba(255, 255, 255, 0.02)",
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

export const richToolbarGroup = style({
  display: "inline-flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "2px",
});

export const richToolBtn = style({
  appearance: "none",
  border: "1px solid transparent",
  background: "transparent",
  color: t.color.muted,
  width: "34px",
  height: "34px",
  borderRadius: "6px",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  transition: "background 120ms ease, color 120ms ease, border-color 120ms ease, opacity 120ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(255, 255, 255, 0.06)",
      color: shellTokens.ink,
    },
    "&:disabled": {
      opacity: 0.34,
      cursor: "default",
    },
    '&[data-active="true"]': {
      background: "rgba(215, 183, 124, 0.14)",
      borderColor: "rgba(215, 183, 124, 0.32)",
      color: shellTokens.ink,
    },
  },
});

export const richToolbarSep = style({
  width: "1px",
  height: "18px",
  margin: "0 4px",
  background: dividerTokens.cutY,
  flexShrink: 0,
});

export const richSymbolTrigger = style({
  appearance: "none",
  border: "1px solid transparent",
  background: "transparent",
  color: t.color.muted,
  height: "34px",
  padding: "0 10px",
  borderRadius: "6px",
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  transition: "background 120ms ease, color 120ms ease",
  selectors: {
    "&:hover": {
      background: "rgba(255, 255, 255, 0.06)",
      color: shellTokens.ink,
    },
  },
});

export const richEditorContent = style({
  minHeight: "126px",
  padding: "12px 14px",
  color: shellTokens.ink,
  font: `400 ${t.type.md}/1.55 ${t.font.face}`,
  outline: "none",
});

export const richEditorContentCompact = style({
  minHeight: "88px",
  fontSize: t.type.sm,
});

export const richEditorItalic = style({
  fontStyle: "italic",
});

export const richInlineSymbol = style({
  width: "19px",
  height: "19px",
  display: "inline-block",
  verticalAlign: "-0.2em",
  margin: "0 1.5px",
  selectors: {
    '&[data-invert-dark="true"]': {
      filter: "brightness(0) invert(0.9)",
    },
  },
});

globalStyle(`${richEditorContent} p`, {
  margin: 0,
});

globalStyle(`${richEditorContent} p + p`, {
  marginTop: "6px",
});

globalStyle(`${richEditorContent} ul`, {
  margin: "4px 0",
  paddingLeft: "20px",
  listStyleType: "disc",
});

globalStyle(`${richEditorContent} li + li`, {
  marginTop: "3px",
});

globalStyle(`${richEditorContent} hr`, {
  border: "none",
  height: "1px",
  margin: "10px 0",
  background: dividerTokens.cutX,
});

globalStyle(`${richEditorContent} p.is-editor-empty:first-child::before`, {
  content: "attr(data-placeholder)",
  color: t.color.muted,
  opacity: 0.65,
  pointerEvents: "none",
  float: "left",
  height: 0,
});

/* Single-line TipTap Mana Cost Input with right-side + symbol picker */

export const manaCostShell = style({
  display: "flex",
  alignItems: "center",
  height: t.size.compact,
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.formEdge}`,
  background: t.color.surface,
  paddingLeft: "12px",
  paddingRight: "4px",
  gap: "4px",
  transition: "border-color 140ms ease",
  selectors: {
    "&:focus-within": {
      borderColor: t.color.gold,
    },
  },
});

export const manaCostEditorWrap = style({
  flex: 1,
  minWidth: 0,
  overflowX: "auto",
  overflowY: "hidden",
  scrollbarWidth: "none",
  selectors: {
    "&::-webkit-scrollbar": {
      display: "none",
    },
  },
});

export const manaCostContent = style({
  display: "block",
  width: "100%",
  minHeight: "24px",
  lineHeight: "24px",
  color: shellTokens.ink,
  caretColor: shellTokens.ink,
  font: `400 ${t.type.md}/24px ${t.font.face}`,
  outline: "none",
  whiteSpace: "nowrap",
});

globalStyle(`${manaCostContent} p`, {
  margin: 0,
  display: "block",
  whiteSpace: "nowrap",
  minHeight: "24px",
  lineHeight: "24px",
});

globalStyle(`${manaCostContent} img`, {
  width: "18px",
  height: "18px",
  display: "inline-block",
  verticalAlign: "middle",
  margin: "0 1.5px 2px",
});

globalStyle(`${manaCostContent} img[data-invert-dark="true"]`, {
  filter: "brightness(0) invert(0.9)",
});

globalStyle(`${manaCostContent} p.is-editor-empty:first-child::before`, {
  content: "attr(data-placeholder)",
  color: t.color.muted,
  opacity: 0.65,
  pointerEvents: "none",
  height: 0,
  display: "inline-block",
});

export const manaCostAddBtn = style({
  appearance: "none",
  border: "1px solid transparent",
  background: "transparent",
  color: t.color.muted,
  width: "34px",
  height: "34px",
  padding: 0,
  borderRadius: "6px",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  cursor: "pointer",
  transition: "background 120ms ease, color 120ms ease",
  selectors: {
    "&:hover": {
      background: "rgba(255, 255, 255, 0.07)",
      color: shellTokens.ink,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.gold}`,
      outlineOffset: "1px",
    },
  },
});

/** Aligns the Custom Card Builder printing selector flush with CardPreviewStage ("builder"). */
export const printingPickerWrap = style({
  width: "100%",
  maxWidth: "368px",
  paddingInline: "10px",
  boxSizing: "border-box",
  marginInline: "auto",
});

export const printingSetIcon = style({
  display: "block",
  width: "14px",
  height: "14px",
  objectFit: "contain",
  objectPosition: "center",
  flexShrink: 0,
  opacity: 0.88,
});

/* Searchable Symbol Picker Popover (shared by Rules Text + Mana Cost) */

export const symbolPickerAnchor = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
});

export const symbolPopover = style({
  position: "fixed",
  zIndex: 80,
  width: "248px",
  maxHeight: "340px",
  display: "flex",
  flexDirection: "column",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  background: "rgba(18, 22, 31, 0.98)",
  backdropFilter: "blur(18px)",
  WebkitBackdropFilter: "blur(18px)",
  boxShadow: "0 18px 42px rgba(0, 0, 0, 0.52)",
  overflow: "hidden",
});

export const symbolSearchWrap = style({
  display: "flex",
  alignItems: "center",
  gap: "7px",
  padding: "8px 10px",
  borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
  color: t.color.muted,
});

export const symbolSearchInput = style({
  flex: 1,
  minWidth: 0,
  appearance: "none",
  border: "none",
  background: "transparent",
  color: shellTokens.ink,
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  outline: "none",
  selectors: {
    "&::placeholder": {
      color: t.color.muted,
      opacity: 0.72,
    },
  },
});

export const symbolList = style({
  overflowY: "auto",
  padding: "4px",
  display: "flex",
  flexDirection: "column",
  gap: "1px",
  scrollbarWidth: "thin",
});

export const symbolDivider = style({
  height: "1px",
  margin: "4px 6px",
  background: "rgba(255, 255, 255, 0.08)",
  flexShrink: 0,
});

export const symbolOption = style({
  appearance: "none",
  border: "none",
  background: "transparent",
  color: shellTokens.ink,
  width: "100%",
  minHeight: "36px",
  padding: "7px 10px",
  borderRadius: "6px",
  display: "flex",
  alignItems: "center",
  gap: "9px",
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  textAlign: "left",
  cursor: "pointer",
  selectors: {
    '&:hover, &[data-highlighted="true"]': {
      background: "rgba(255, 255, 255, 0.08)",
    },
  },
});

export const symbolEmpty = style({
  padding: "14px 10px",
  textAlign: "center",
  font: `400 ${t.type.xs}/1.3 ${t.font.face}`,
  color: t.color.muted,
});

export const colorIndicatorRow = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  height: "44px",
});

export const colorIndicatorBtn = style({
  appearance: "none",
  width: "34px",
  height: "34px",
  borderRadius: "999px",
  border: `1px solid ${t.color.edge}`,
  background: "rgba(18, 22, 31, 0.72)",
  color: t.color.muted,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition: "border-color 120ms ease, background 120ms ease, transform 120ms ease, color 120ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(224, 204, 164, 0.45)",
      color: shellTokens.ink,
    },
    '&[data-active="true"]': {
      borderColor: t.color.gold,
      color: "#15120e",
      boxShadow: "0 0 0 2px rgba(215, 183, 124, 0.22)",
    },
    '&[data-color="W"][data-active="true"]': { background: "#efe6cc" },
    '&[data-color="U"][data-active="true"]': { background: "#5ba6de" },
    '&[data-color="B"][data-active="true"]': { background: "#9b8eaa" },
    '&[data-color="R"][data-active="true"]': { background: "#e27152" },
    '&[data-color="G"][data-active="true"]': { background: "#5cb27a" },
  },
});

/* Unified Set Symbol + Rules Engine Plugin controls inside Edit Custom Set dialog */

export const setSymbolBlock = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
});

export const pluginSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const pluginWell = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "10px 12px",
  maxHeight: "184px",
  overflowY: "auto",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
});

export const pluginCodeList = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const pluginCodeRow = style({
  display: "flex",
  alignItems: "flex-start",
  justifyContent: "space-between",
  gap: "8px",
  padding: "6px 8px",
  borderRadius: t.radius.sm,
  backgroundColor: t.glass.control,
  border: `1px solid ${t.glass.divider}`,
});

export const pluginCodeText = style({
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  lineHeight: 1.4,
  color: t.ink.primary,
  wordBreak: "break-word",
  minWidth: 0,
  flex: 1,
});

export const pluginCodeKind = style({
  color: t.ink.gold,
  marginRight: "6px",
});

export const pluginRowRemove = style({
  appearance: "none",
  border: "none",
  background: "transparent",
  color: t.ink.muted,
  cursor: "pointer",
  padding: "0 4px",
  lineHeight: 1.2,
  fontSize: t.type.sm,
  flexShrink: 0,
  selectors: {
    "&:hover": {
      color: t.ink.primary,
    },
  },
});

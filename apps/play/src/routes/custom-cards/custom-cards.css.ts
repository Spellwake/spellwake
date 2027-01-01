import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

/**
 * Custom Cards: the gallery borrows the Collection inspector, and the studio
 * pairs a dark chamber holding the live card with two lighter editor panes.
 */
const TOUCH = "44PX";
const touch = "(pointer: coarse)";
const quick = "140ms ease";
const focusRing = {
  outline: `${t.ring.line} solid ${t.color.focus}`,
  outlineOffset: t.ring.offset,
} as const;
/** The recessed field every hand-built input in the studio shares. */
const fieldWell = {
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.edge}`,
  backgroundColor: t.color.field,
  transition: `border-color ${quick}, box-shadow ${quick}`,
} as const;
const fieldStates = {
  "&:hover": { borderColor: t.chrome.selectedBorder },
  "&:focus-within": { borderColor: t.color.goldEdge, boxShadow: t.ring.glow },
} as const;
const quietButton = {
  appearance: "none",
  border: "1px solid transparent",
  borderRadius: t.radius.sm,
  background: "transparent",
  color: t.ink.muted,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  cursor: "pointer",
  transition: `background-color ${quick}, color ${quick}, border-color ${quick}, opacity ${quick}`,
} as const;

/* Gallery ------------------------------------------------------------------ */

/** Whether the rules engine can play the card, in words beside a small light. */
export const playability = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  color: t.ink.secondary,
  selectors: { '&[data-state="blocked"]': { color: t.status.dangerInk } },
});
export const playabilityDot = style({
  width: "8px",
  height: "8px",
  flexShrink: 0,
  borderRadius: t.radius.pill,
  backgroundColor: t.status.successInk,
  selectors: {
    [`${playability}[data-state="blocked"] &`]: {
      backgroundColor: t.status.dangerInk,
    },
  },
});

export const tilePlayabilityTag = style({
  position: "absolute",
  bottom: "8px",
  left: "8px",
  zIndex: 2,
  padding: "5px 11px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.status.dangerBorder}`,
  background: stage.showcaseBg,
  boxShadow: t.shadow.card,
  color: t.status.dangerInk,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  pointerEvents: "none",
});

/** The card's actions stay in reach while a long printings list scrolls. */
export const inspectorActions = style([
  dividerTop,
  {
    position: "sticky",
    zIndex: 2,
    bottom: 0,
    display: "flex",
    alignItems: "center",
    gap: "8px",
    margin: "auto -22px -24px",
    padding: "16px 22px max(20px, env(safe-area-inset-bottom, 0px))",
    backgroundColor: stage.controlsBg,
  },
]);

export const primaryActionGrow = style({ flex: 1 });

/* Studio ------------------------------------------------------------------- */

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
      color: t.status.dangerInk,
    },
  },
});

export const studioPage = style({});

/**
 * The shared workbench draws the dark chamber, the lighter panes and the slits
 * between them. Menus and text fields share rows here, so they share one height.
 */
export const editorPane = style({
  vars: { [t.size.control]: t.size.compact },
});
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
  borderRadius: t.radius.pill,
  flexShrink: 0,
  background: t.ink.quiet,
  selectors: {
    [`${headerPlayabilityBadge}[data-state="playable"] &`]: {
      background: t.status.successInk,
    },
    [`${headerPlayabilityBadge}[data-state="blocked"] &`]: {
      background: t.status.dangerInk,
    },
  },
});

export const artThumb = style({
  width: "62px",
  height: t.size.compactAction,
  borderRadius: t.radius.sm,
  objectFit: "cover",
  border: `1px solid ${stage.paneDivider}`,
  background: stage.showcaseBg,
  flexShrink: 0,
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
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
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
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  padding: "20px 20px 26px",
  display: "flex",
  flexDirection: "column",
  gap: "18px",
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
  gap: "18px 12px",
  "@media": {
    "(max-width: 680px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
    },
  },
});

export const fieldRowEqual = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "18px 12px",
});

export const releaseRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 108px",
  gap: "12px",
  alignItems: "end",
});

/** Layout takes what the card's numbers and colours leave. */
export const statRow = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-start",
  gap: "16px 12px",
});
export const layoutField = style({ flex: "1 1 220px" });

export const compactStatBox = style({
  ...fieldWell,
  display: "inline-flex",
  alignItems: "center",
  width: "108px",
  height: t.size.compact,
  paddingInline: "6px",
  selectors: fieldStates,
});

export const fieldGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "7px",
  minWidth: 0,
});

export const fieldLabel = style({
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.muted,
});

export const iconChoice = style({
  appearance: "none",
  height: "48px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.color.edge}`,
  backgroundColor: t.glass.recessed,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition: `border-color ${quick}, background-color ${quick}`,
  selectors: {
    "&:hover": {
      borderColor: t.color.goldEdge,
      backgroundColor: t.chrome.hover,
    },
    '&[data-selected="true"]': {
      borderColor: t.ink.gold,
      backgroundColor: t.status.warningFill,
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

export const formSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
});

export const formSectionDivider = style({
  height: "1px",
  width: "100%",
  background: dividerTokens.cutX,
  flexShrink: 0,
});

export const formSectionTitle = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
});

/** A section names itself, then a slit runs out to the pane's edge. */
export const sectionHeader = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
});

export const sectionCutTail = style({
  height: "1px",
  flex: 1,
  background: dividerTokens.cutX,
});

/** What the rules engine could not read, in a well of its own under the text. */
export const diagnosticsSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  marginTop: "9px",
  padding: "16px 18px 18px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.status.dangerBorder}`,
  backgroundColor: t.glass.recessed,
});

export const diagnosticsCount = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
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
  borderRadius: t.radius.pill,
  background: t.status.dangerInk,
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
  color: t.ink.primary,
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
  ...fieldWell,
  display: "inline-grid",
  gridTemplateColumns: "minmax(0, 1fr) auto minmax(0, 1fr)",
  alignItems: "center",
  width: "152px",
  height: t.size.compact,
  paddingInline: "6px",
  selectors: fieldStates,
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
      color: t.color.hint,
    },
  },
});

export const ptSlash = style({
  color: t.ink.quiet,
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
  ...fieldWell,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  selectors: fieldStates,
});

export const richEditorToolbar = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  flexWrap: "wrap",
  gap: "6px 8px",
  padding: "5px 8px",
  background: t.chrome.hover,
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
  ...quietButton,
  width: "34px",
  height: "34px",
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  "@media": { [touch]: { width: TOUCH, height: TOUCH } },
  selectors: {
    "&:hover:not(:disabled)": {
      background: t.color.highlight,
      color: t.ink.primary,
    },
    "&:focus-visible": { ...focusRing, outlineOffset: "-2px" },
    "&:disabled": { opacity: 0.34, cursor: "default" },
    '&[data-active="true"]': {
      background: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.goldBright,
    },
  },
});
export const richToolIcon = style({ width: "20px", height: "20px" });

export const richToolbarSep = style({
  width: "1px",
  height: "18px",
  margin: "0 4px",
  background: dividerTokens.cutY,
  flexShrink: 0,
});

export const richSymbolTrigger = style({
  ...quietButton,
  height: "34px",
  padding: "0 10px",
  gap: "6px",
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  whiteSpace: "nowrap",
  "@media": { [touch]: { height: TOUCH } },
  selectors: {
    '&:hover:not(:disabled), &[aria-expanded="true"]': {
      background: t.color.highlight,
      color: t.ink.primary,
    },
    "&:focus-visible": { ...focusRing, outlineOffset: "-2px" },
    "&:disabled": { opacity: 0.6, cursor: "progress" },
  },
});
export const smallIcon = style({
  width: "15px",
  height: "15px",
  flexShrink: 0,
  opacity: 0.8,
});
export const standardizeSpinner = style([
  headerPlayabilitySpinner,
  { width: "15px", height: "15px" },
]);

export const richEditorContent = style({
  minHeight: "126px",
  padding: "12px 14px",
  color: t.ink.primary,
  font: `400 ${t.type.md}/1.55 ${t.font.face}`,
  outline: "none",
});

export const richEditorContentCompact = style({
  minHeight: "88px",
  fontSize: t.type.sm,
});
/** The card's rules are the work of this pane, so they get most of its height. */
export const richEditorContentTall = style({
  minHeight: "clamp(150px, 30dvh, 340px)",
  // On a phone the issues below must not fall off the screen.
  "@media": { "(max-width: 680px)": { minHeight: "150px" } },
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
  ...fieldWell,
  display: "flex",
  alignItems: "center",
  height: t.size.compact,
  paddingLeft: "12px",
  paddingRight: "4px",
  gap: "4px",
  selectors: fieldStates,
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
  color: t.ink.primary,
  caretColor: t.ink.primary,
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
  ...quietButton,
  width: "34px",
  height: "34px",
  padding: 0,
  "@media": { [touch]: { width: TOUCH, height: TOUCH } },
  selectors: {
    '&:hover, &[aria-expanded="true"]': {
      background: t.color.highlight,
      color: t.ink.primary,
    },
    "&:focus-visible": { ...focusRing, outlineOffset: "-2px" },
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
  borderRadius: t.radius.md,
  border: `1px solid ${t.color.headerEdge}`,
  background: t.glass.opaque,
  boxShadow: t.shadow.modal,
  overflow: "hidden",
});

export const symbolSearchWrap = style([
  dividerBottom,
  {
    display: "flex",
    alignItems: "center",
    gap: "7px",
    padding: "8px 10px",
    color: t.color.muted,
  },
]);

export const symbolSearchInput = style({
  flex: 1,
  minWidth: 0,
  appearance: "none",
  border: "none",
  background: "transparent",
  color: t.ink.primary,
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
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const symbolDivider = style({
  height: "1px",
  margin: "4px 6px",
  background: dividerTokens.cutX,
  flexShrink: 0,
});

export const symbolOption = style({
  appearance: "none",
  border: "none",
  background: "transparent",
  color: t.ink.primary,
  width: "100%",
  minHeight: "36px",
  padding: "7px 10px",
  borderRadius: t.radius.sm,
  "@media": { [touch]: { minHeight: TOUCH } },
  display: "flex",
  alignItems: "center",
  gap: "9px",
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  textAlign: "left",
  cursor: "pointer",
  selectors: {
    '&:hover, &[data-highlighted="true"]': {
      background: t.color.highlight,
    },
  },
});

export const symbolOptionIcon = style({
  display: "block",
  width: "22px",
  height: "22px",
  flexShrink: 0,
  selectors: {
    '&[data-invert-dark="true"]': { filter: "brightness(0) invert(0.9)" },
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
  minHeight: t.size.compact,
});

export const colorIndicatorBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "36px",
  height: "36px",
  padding: "3px",
  border: "2px solid transparent",
  borderRadius: t.radius.pill,
  background: "none",
  cursor: "pointer",
  opacity: 0.6,
  transition: `border-color ${quick}, opacity ${quick}`,
  "@media": { [touch]: { width: TOUCH, height: TOUCH } },
  selectors: {
    "&:hover": { opacity: 0.85 },
    "&:focus-visible": focusRing,
    '&[data-active="true"]': { opacity: 1, borderColor: t.ink.ivory },
  },
});
globalStyle(`${colorIndicatorBtn} img`, {
  display: "block",
  width: "100%",
  height: "100%",
});

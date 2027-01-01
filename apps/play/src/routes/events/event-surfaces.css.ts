import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import * as builder from "../builder/builder.css";

/** Event drafting, Limited deckbuilding, and the bar that resumes an event. */

/** Matches the width where the builder shows one pane at a time. */
const ONE_PANE = "builder (inline-size < 75rem)";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;
const hairline = {
  content: '""',
  position: "absolute",
  top: 0,
  left: 0,
  right: 0,
  height: "1px",
  background: dividerTokens.cutX,
  pointerEvents: "none",
} as const;

/* ── Workbench ── */

/**
 * The shared builder workbench as one split stage: the chosen card in the dark
 * chamber, then the cards and the pool in the lighter panes beside it.
 */
export const surface = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});
globalStyle(`${surface} ${builder.panes}`, {
  gap: 0,
  borderRadius: stage.shellRadius,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.shellBg,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
});
globalStyle(`${surface} ${builder.pane}`, {
  border: 0,
  borderRadius: 0,
  background: stage.controlsBg,
  backdropFilter: "none",
  WebkitBackdropFilter: "none",
  boxShadow: "none",
});
globalStyle(`${surface} ${builder.pane}${builder.inspectorPane}`, {
  background: stage.showcaseFallbackBg,
});
// Slits stand between the panes. One pane at a time has nothing to part.
globalStyle(`${surface} ${builder.pane} + ${builder.pane}::before`, {
  content: '""',
  position: "absolute",
  zIndex: 4,
  top: "4px",
  bottom: "4px",
  left: 0,
  width: "1px",
  background: dividerTokens.cutY,
  pointerEvents: "none",
  "@container": { [ONE_PANE]: { display: "none" } },
});

/* Lists: quiet headings and rows, with one clear selection. */
globalStyle(`${surface} ${builder.groupHead}`, {
  position: "relative",
  border: 0,
  borderRadius: t.radius.sm,
  background: "transparent",
  color: t.ink.primary,
});
globalStyle(`${surface} ${builder.groupHead}::after`, {
  ...hairline,
  top: "auto",
  bottom: 0,
});
globalStyle(`${surface} ${builder.groupHead}:hover`, {
  background: t.chrome.hover,
  color: t.ink.primary,
});
globalStyle(`${surface} ${builder.groupCount}`, {
  background: "transparent",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
});
globalStyle(`${surface} ${builder.listRow}, ${surface} ${builder.result}`, {
  background: "transparent",
  boxShadow: "none",
  color: t.ink.primary,
});
// The builder's own hover and selection rules are more specific than one class.
const rows = [builder.listRow, builder.result];
const everyRow = (state: string) =>
  rows
    .map((row) => `${surface} ${builder.page}${builder.page} ${row}${state}`)
    .join(", ");
globalStyle(
  rows
    .map(
      (row) =>
        `${surface} ${builder.page}:not([data-keyboard-nav="true"]) ${row}:hover:not([data-selected="true"])`,
    )
    .join(", "),
  { background: t.chrome.hover, boxShadow: "none" },
);
globalStyle(everyRow('[data-highlighted="true"]:not([data-selected="true"])'), {
  background: t.chrome.hover,
  boxShadow: `inset 0 0 0 1px ${t.glass.border}`,
});
globalStyle(everyRow('[data-selected="true"]'), {
  background: t.chrome.selected,
  boxShadow: `inset 0 0 0 1px ${t.chrome.selectedBorder}`,
});
globalStyle(
  `${surface} ${builder.listRow} ${builder.cardName}, ${surface} ${builder.result} ${builder.resultName}`,
  { color: t.ink.primary },
);
globalStyle(`${surface} ${builder.cardType}, ${surface} ${builder.resultType}`, {
  color: t.ink.muted,
});

/* Pane switch on narrow screens */
globalStyle(`${surface} ${builder.paneSwitch}`, {
  border: `1px solid ${stage.shellBorder}`,
  background: stage.showcaseBg,
  backdropFilter: "none",
  WebkitBackdropFilter: "none",
});
globalStyle(`${surface} ${builder.paneChoice}`, {
  color: t.ink.muted,
  font: `500 ${t.type.lg}/1 ${t.font.display}`,
});
globalStyle(`${surface} ${builder.paneChoice}[aria-pressed="true"]`, {
  color: t.ink.primary,
  background: t.chrome.selected,
  boxShadow: `inset 0 0 0 1px ${t.chrome.selectedBorder}`,
});

/** Pod size, deck size and the clock, in the header. */
export const statusPill = style({
  appearance: "none",
  boxSizing: "border-box",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: t.size.compactAction,
  padding: "0 13px",
  borderRadius: t.radius.pill,
  border: `1px solid ${stage.paneDivider}`,
  background: t.glass.recessed,
  color: t.ink.secondary,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  cursor: "help",
  selectors: {
    "&:focus-visible": focus,
    '&[data-over="true"]': {
      borderColor: t.status.dangerBorder,
      background: t.status.dangerFill,
      color: t.status.dangerInk,
    },
  },
});

/* ── Draft pack ── */

export const packHead = style([
  dividerBottom,
  {
    flexShrink: 0,
    display: "flex",
    alignItems: "baseline",
    justifyContent: "space-between",
    flexWrap: "wrap",
    gap: "4px 16px",
    margin: "0 24px",
    padding: "20px 0 16px",
    color: t.ink.muted,
    font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
    "@container": { [ONE_PANE]: { margin: "0 14px", padding: "14px 0 12px" } },
  },
]);
export const packTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  fontVariantNumeric: "lining-nums",
  letterSpacing: "-0.01em",
});
export const passing = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  color: t.ink.secondary,
  whiteSpace: "nowrap",
});
export const packScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overflowX: "hidden",
  overscrollBehavior: "contain",
  scrollbarGutter: "stable",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  padding: "18px 12px 20px 24px",
  "@container": { [ONE_PANE]: { padding: "12px 6px 14px 14px" } },
});
export const packGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(144px, 1fr))",
  gap: "14px",
  alignContent: "start",
  "@container": {
    [ONE_PANE]: {
      gridTemplateColumns: "repeat(auto-fill, minmax(min(30%, 144px), 1fr))",
      gap: "10px",
    },
  },
});
export const packCard = style({
  position: "relative",
  appearance: "none",
  width: "100%",
  aspectRatio: "488 / 680",
  padding: 0,
  border: 0,
  borderRadius: "4.8% / 3.4%",
  background: t.glass.recessed,
  boxShadow: t.shadow.card,
  cursor: "pointer",
  selectors: {
    '&[data-selected="true"]': {
      transform: "translateY(-3px)",
      outline: `2px solid ${t.ink.ivory}`,
      outlineOffset: "2px",
    },
    '&[data-burn="true"]': {
      outline: `2px solid ${t.status.dangerInk}`,
      outlineOffset: "2px",
    },
    "&:focus-visible": { outline: `2px solid ${t.color.focus}`, outlineOffset: "4px" },
  },
  "@media": {
    "(hover: hover)": {
      selectors: { "&:hover": { transform: "translateY(-3px)" } },
    },
    [standardMotion]: { transition: "transform 140ms ease" },
  },
});
export const packBadge = style({
  position: "absolute",
  zIndex: 3,
  left: "50%",
  bottom: 0,
  transform: "translate(-50%, 40%)",
  padding: "6px 14px",
  borderRadius: t.radius.pill,
  background: t.ink.ivory,
  color: t.ink.inverse,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  whiteSpace: "nowrap",
  boxShadow: t.shadow.card,
  pointerEvents: "none",
  selectors: {
    '&[data-tone="burn"]': { background: t.status.dangerInk },
  },
});

/* ── Resume bar ── */

export const resumeBar = style([
  dividerBottom,
  {
    zIndex: 2,
    flexShrink: 0,
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "12px",
    padding: "7px 24px",
    backgroundColor: stage.controlsBg,
  },
]);
export const resumeLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  color: t.ink.primary,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});
/** The event's phase, in the resume bar. */
export const bronzeBadge = style({
  flexShrink: 0,
  display: "inline-flex",
  alignItems: "center",
  height: "30px",
  padding: "0 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${stage.paneDivider}`,
  background: t.glass.recessed,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-tone="warn"]': {
      borderColor: t.status.warningBorder,
      background: t.status.warningFill,
      color: t.status.warningInk,
    },
  },
});

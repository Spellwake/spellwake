import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

/**
 * The deck and cube workbench as one split stage: the chosen card stands in the
 * dark chamber, and the list and the search sit in the lighter panes beside it.
 */

/** Pane breakpoints in design pixels, as rem so they follow display density. */
/**
 * Narrower than this, the builder shows one pane at a time with a switch
 * between them. There is no two-pane form: the inspector holds the count and
 * the move actions, so a layout that dropped it left cards uneditable.
 */
const ONE_PANE = "builder (inline-size < 75rem)";
/** Narrower than this, the deck pane has no room for the words on its view switch. */
const TIGHT_DECK = "deck (inline-size < 37rem)";
/** Narrower than this, list rows drop the type column and compact thumbs so card names stay legible. */
const NARROW_DECK_LIST = "deck-list (inline-size < 31rem)";
/** A phone on its side: height is scarce, width is not. */
const phoneLandscape =
  ':root[data-device="phone"][data-orientation="landscape"]';
const arrive = cssEase(m.ease.arrive);
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "-2px",
} as const;
const slitX = {
  content: '""',
  position: "absolute",
  insetInline: 0,
  height: "1px",
  background: dividerTokens.cutX,
  pointerEvents: "none",
} as const;
/** Marks over bright card art need a solid backing. */
const solidDanger = `color-mix(in srgb, ${t.status.dangerInk} 30%, ${stage.showcaseBg})`;
const solidDangerHover = `color-mix(in srgb, ${t.status.dangerInk} 42%, ${stage.showcaseBg})`;

export const page = style({
  // The panes and the switch between them answer to the same width.
  containerName: "builder",
  containerType: "inline-size",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});
export const wideOnly = style({
  display: "contents",
  selectors: { ':root[data-shell="compact"] &': { display: "none" } },
});
export const compactHeader = style({
  display: "flex",
  alignItems: "center",
  gap: 8,
  padding: "10px 16px 0",
  flexShrink: 0,
});
globalStyle(`${compactHeader} > span:first-child`, { minWidth: 0, flex: 1 });
export const formatBox = style({
  minWidth: "242px",
  width: "auto",
  flexShrink: 0,
});
globalStyle(`${formatBox} > button`, {
  whiteSpace: "nowrap",
});
/** Draft rules fills the compact row, as the deck's format does. */
export const draftRulesBox = style({ display: "flex", flexShrink: 0 });
globalStyle(`${draftRulesBox} > button`, { flex: 1 });
export const pointsPill = style({
  appearance: "none",
  boxSizing: "border-box",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  height: t.size.compactAction,
  padding: "0 14px",
  borderRadius: t.radius.pill,
  border: `1px solid ${stage.shellBorder}`,
  background: t.glass.recessed,
  color: t.ink.secondary,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  cursor: "help",
  selectors: {
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
    '&[data-over="true"]': {
      borderColor: tint(t.status.dangerInk, 46),
      color: t.status.dangerInk,
      background: t.status.dangerFill,
    },
  },
});
/** The number of issues, at the end of the Issues pill. */
export const issueCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "24px",
  height: "24px",
  marginRight: "-5px",
  padding: "0 7px",
  borderRadius: t.radius.pill,
  background: t.glass.recessed,
  color: t.ink.primary,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
});
/** Square icon action in the task header. */
export const iconOnly = style({ width: t.size.compactAction, paddingInline: 0 });
globalStyle(`${iconOnly}`, {
  "@media": { [touch]: { width: `max(${t.size.compactAction}, ${TOUCH_TARGET})` } },
});

/** An action whose destination is not available. It keeps its place and explains itself on hover and focus. */
export const pendingAction = style({
  appearance: "none",
  boxSizing: "border-box",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  height: t.size.compactAction,
  padding: "0 18px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.color.formEdge}`,
  background: t.color.surface,
  color: t.ink.primary,
  font: `${t.font.small}/1.1 ${t.font.face}`,
  whiteSpace: "nowrap",
  opacity: 0.55,
  cursor: "default",
  selectors: { "&:focus-visible": { ...focus, outlineOffset: "2px" } },
});
globalStyle(`${pendingAction} svg`, { width: "22px", height: "22px" });

/* Workbench ---------------------------------------------------------------- */

export const workbench = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  padding: "24px 20px 30px",
  "@container": { [ONE_PANE]: { padding: "16px 14px 12px" } },
});
globalStyle(`:root[data-shell="compact"] ${workbench}`, {
  padding: "16px 14px 12px",
});
globalStyle(`${phoneLandscape} ${workbench}`, { padding: "8px 14px" });
/** Balanced 6:12:7 (24% / 48% / 28%) workbench split: 1:2 inspector-to-center anchor with a slightly roomier search/pool pane. */
export const panes = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "6fr 12fr 7fr",
  overflow: "hidden",
  borderRadius: stage.shellRadius,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.shellBg,
  boxShadow: t.shadow.panel,
  "@container": {
    [ONE_PANE]: { gridTemplateColumns: "minmax(0,1fr)" },
  },
});
export const pane = style({
  position: "relative",
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  backgroundColor: stage.controlsBg,
  overflow: "hidden",
});
/** The slit at a lighter pane's leading edge. One pane at a time has nothing to part. */
const paneSlit = {
  content: '""',
  position: "absolute",
  zIndex: 4,
  insetBlock: "4px",
  left: 0,
  width: "1px",
  background: dividerTokens.cutY,
  pointerEvents: "none",
  "@container": { [ONE_PANE]: { display: "none" } },
} as const;
/** A narrow builder shows one pane at a time, the inspector included. */
export const inspectorPane = style({
  background: stage.showcaseFallbackBg,
  selectors: {
    '[data-pane]:not([data-pane="inspector"]) &': {
      "@container": { [ONE_PANE]: { display: "none" } },
    },
  },
});
export const deckPane = style({
  selectors: {
    "&::before": paneSlit,
    '[data-pane]:not([data-pane="deck"]) &': {
      "@container": { [ONE_PANE]: { display: "none" } },
    },
  },
});
export const searchPane = style({
  selectors: {
    "&::before": paneSlit,
    '[data-pane]:not([data-pane="search"]) &': {
      "@container": { [ONE_PANE]: { display: "none" } },
    },
  },
});
export const scroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overflowX: "hidden",
  overscrollBehavior: "contain",
  scrollbarGutter: "stable",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  selectors: { "&:focus-visible": focus },
});
export const paneSwitch = style({
  flexShrink: 0,
  display: "none",
  margin: "0 14px",
  marginBottom: "max(14px, env(safe-area-inset-bottom, 0px))",
  padding: "6px",
  gap: "6px",
  borderRadius: t.radius.pill,
  border: `1px solid ${stage.shellBorder}`,
  background: stage.showcaseBg,
  "@container": { [ONE_PANE]: { display: "flex" } },
});
export const paneChoice = style({
  appearance: "none",
  flex: 1,
  minHeight: `max(52px, ${TOUCH_TARGET})`,
  border: 0,
  borderRadius: t.radius.pill,
  background: "transparent",
  color: t.ink.muted,
  font: `500 ${t.type.lg}/1 ${t.font.display}`,
  cursor: "pointer",
  selectors: {
    "&[aria-pressed=true]": {
      color: t.ink.primary,
      background: t.chrome.selected,
      boxShadow: `inset 0 0 0 1px ${t.chrome.selectedBorder}`,
    },
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
  },
});
globalStyle(`${phoneLandscape} ${paneSwitch}`, {
  marginBottom: "max(8px, env(safe-area-inset-bottom, 0px))",
  padding: "3px",
});
globalStyle(`${phoneLandscape} ${paneChoice}`, { minHeight: TOUCH_TARGET });

/* Deck pane ---------------------------------------------------------------- */

export const deckHead = style({
  containerName: "deck",
  containerType: "inline-size",
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  padding: "14px 18px 14px",
});
// Three section names and their counts share a narrow pane.
globalStyle(`${deckHead} [role="tab"]`, {
  "@container": {
    [TIGHT_DECK]: { gap: "6px", paddingInline: "4px", fontSize: t.type.md },
  },
});
globalStyle(`${deckHead} [role="tablist"]`, {
  "@container": { [TIGHT_DECK]: { gridAutoColumns: "auto" } },
});
// On its side, a phone keeps the sections and their controls on one line.
globalStyle(`${phoneLandscape} ${deckHead}`, {
  flexDirection: "row",
  alignItems: "center",
  padding: "6px 14px",
});
globalStyle(`${phoneLandscape} ${deckHead} > *`, {
  flex: "1 1 0",
  minWidth: 0,
});
globalStyle(`${phoneLandscape} ${deckHead} [role="tablist"]`, {
  flex: "0 0 auto",
  width: "auto",
  gridAutoColumns: "auto",
});
globalStyle(`${phoneLandscape} ${deckHead} [role="tab"]`, {
  gap: "6px",
  paddingInline: "8px",
  fontSize: t.type.md,
});
export const deckControls = style({
  display: "flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "12px",
});
export const viewToggle = style({ marginRight: "auto" });
// Keep accessible input names when only the icons fit beside Group and Sort.
const iconChoice = {
  minWidth: TOUCH_TARGET,
  paddingInline: 0,
} as const;
globalStyle(`${phoneLandscape} ${deckControls}`, { flexWrap: "nowrap" });
globalStyle(`${viewToggle} [role="radiogroup"][data-size] label`, {
  "@container": { [ONE_PANE]: iconChoice, [TIGHT_DECK]: iconChoice },
});
const hideLabel = { display: "none" } as const;
globalStyle(`${viewToggle} [data-segment-label]`, {
  "@container": { [ONE_PANE]: hideLabel, [TIGHT_DECK]: hideLabel },
});
export const sortBox = style({
  width: "170px",
  "@container": {
    [ONE_PANE]: { flex: "1 1 0", width: "auto", minWidth: 0 },
    [TIGHT_DECK]: { flex: "1 1 0", width: "auto", minWidth: 0 },
  },
});
// With a tag filter too, a narrow pane gives its three menus a line of their own.
globalStyle(
  `${deckControls}:has(> ${sortBox} ~ ${sortBox} ~ ${sortBox}) > ${viewToggle}`,
  { "@container": { "deck (inline-size < 31rem)": { flexBasis: "100%" } } },
);
// On its side, a phone has room for each menu's value but not its icon.
globalStyle(
  `${phoneLandscape} ${sortBox} > button > span:first-child > [aria-hidden]:first-child`,
  { display: "none" },
);
// The panes' own selects are a size down from page-level controls.
const compactSelect = {
  fontSize: t.type.md,
  minHeight: t.size.compactAction,
  height: t.size.compactAction,
  paddingInline: "12px",
  "@media": { [touch]: { height: TOUCH_TARGET } },
} as const;
globalStyle(`${sortBox} > button`, compactSelect);
export const deckScroll = style([
  scroll,
  {
    containerName: "deck-list",
    containerType: "inline-size",
    display: "flex",
    flexDirection: "column",
    padding: "0 18px 16px",
  },
]);
export const deckStage = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});
export const group = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  marginBottom: "14px",
});
export const groupHead = style({
  position: "relative",
  appearance: "none",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  width: "100%",
  minHeight: t.size.compactAction,
  marginBottom: "4px",
  padding: "0 10px",
  border: 0,
  borderRadius: t.radius.sm,
  background: "transparent",
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.2 ${t.font.display}`,
  letterSpacing: "-0.005em",
  textAlign: "left",
  cursor: "pointer",
  transition: "background-color 160ms ease",
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
  selectors: {
    "&::after": { ...slitX, bottom: 0 },
    "&:hover": { background: t.chrome.hover },
    "&:focus-visible": focus,
  },
});
globalStyle(`${groupHead} svg`, {
  width: "16px",
  height: "16px",
  flexShrink: 0,
  color: t.ink.muted,
  "@media": {
    [standardMotion]: { transition: `rotate ${m.duration.settle}s ${arrive}` },
  },
});
globalStyle(`${groupHead}[aria-expanded=false] > svg:first-child`, { rotate: "-90deg" });
export const groupCount = style({
  marginLeft: "auto",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

const rowBase = {
  position: "relative",
  borderRadius: t.radius.md,
  transition: "background-color 150ms ease, box-shadow 150ms ease",
  selectors: {
    "&[data-selected=true]": {
      background: t.chrome.selected,
      boxShadow: `inset 0 0 0 1px ${t.chrome.selectedBorder}`,
    },
    [`${page}:not([data-keyboard-nav="true"]) &:hover:not([data-selected=true])`]:
      { background: t.chrome.hover },
  },
} as const;
/** The whole row selects its card. The button underlies the row so other controls can sit on top. */
export const rowSelect = style({
  appearance: "none",
  position: "absolute",
  inset: 0,
  border: 0,
  borderRadius: "inherit",
  background: "transparent",
  cursor: "pointer",
  selectors: { "&:focus-visible": focus },
});
export const listRow = style({
  ...rowBase,
  display: "grid",
  gridTemplateColumns: "auto 64px minmax(0,1.2fr) minmax(0,0.85fr) 136px",
  alignItems: "center",
  gap: "12px",
  minHeight: "48px",
  padding: "5px 12px 5px 8px",
  contentVisibility: "auto",
  containIntrinsicBlockSize: "auto 48px",
  font: `500 ${t.type.md}/1.3 ${t.font.display}`,
  color: t.ink.primary,
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
  // Narrow panes (mobile or side rails) give the card name the room the type line would take.
  "@container": {
    [ONE_PANE]: { gridTemplateColumns: "auto 52px minmax(0,1fr) auto", gap: "10px" },
    [NARROW_DECK_LIST]: { gridTemplateColumns: "auto 52px minmax(0,1fr) auto", gap: "10px" },
  },
});
globalStyle(`${listRow} > *:not(button):not([data-inline-stepper]), ${listRow} > *:not(button):not([data-inline-stepper]) *:not(button)`, {
  pointerEvents: "none",
});
export const inlineStepper = style({
  position: "relative",
  zIndex: 1,
  pointerEvents: "auto",
  display: "inline-flex",
  alignItems: "center",
});
export const quantity = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "34px",
  height: "32px",
  padding: "0 7px",
  borderRadius: t.radius.pill,
  background: t.glass.recessed,
  border: `1px solid ${t.glass.border}`,
  color: t.ink.secondary,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});
export const thumb = style({
  width: "64px",
  height: "36px",
  objectFit: "cover",
  objectPosition: "center 22%",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  background: stage.showcaseBg,
  "@container": {
    [ONE_PANE]: { width: "52px", height: "32px" },
    [NARROW_DECK_LIST]: { width: "52px", height: "32px" },
  },
});
export const cardNameGroup = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  minWidth: 0,
});
export const cardName = style({
  minWidth: 0,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});
export const cardOracleAlias = style({
  color: t.ink.muted,
  fontWeight: 400,
});
export const cardType = style({
  "@container": {
    [ONE_PANE]: { display: "none" },
    [NARROW_DECK_LIST]: { display: "none" },
  },
  minWidth: 0,
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});
export const cost = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
  flexShrink: 0,
  gap: "3px",
  minWidth: "56px",
});
globalStyle(`${cost} img`, {
  width: "17px",
  height: "17px",
  borderRadius: "50%",
});
/** Known format violation. The reason is in its tooltip, on hover and on focus. */
export const invalid = style({
  position: "relative",
  zIndex: 1,
  pointerEvents: "auto",
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "24px",
  height: "24px",
  padding: 0,
  border: 0,
  background: "transparent",
  color: t.ink.primary,
  font: `700 ${t.type.xs}/1 ${t.font.face}`,
  cursor: "help",
  selectors: {
    // The disc keeps its size inside a fingertip-sized target.
    "&::before": {
      content: '""',
      position: "absolute",
      zIndex: -1,
      inset: 0,
      boxSizing: "border-box",
      width: "24px",
      height: "24px",
      margin: "auto",
      borderRadius: "50%",
      border: `1px solid ${t.status.dangerInk}`,
      background: solidDanger,
    },
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
  },
  "@media": {
    [touch]: {
      width: TOUCH_TARGET,
      height: TOUCH_TARGET,
      margin: "-5PX -10PX",
    },
  },
});
/** Commander Game Changer indicator: inline gold gauge after the card name in List view, and a borderless gold gauge over card art in Cards view. */
export const gameChanger = style({
  position: "relative",
  zIndex: 1,
  pointerEvents: "auto",
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "24px",
  height: "24px",
  padding: 0,
  border: 0,
  borderRadius: "50%",
  background:
    "radial-gradient(circle, #18130a 0 60%, transparent 62%) center / 20px 20px no-repeat" /* token-allow: dark cutout backing behind solid gold gauge over bright card art */,
  color: t.color.gold,
  filter: "drop-shadow(0 2px 6px rgba(0, 0, 0, 0.65))",
  cursor: "help",
  flexShrink: 0,
  transition: "color 150ms ease, transform 150ms ease",
  selectors: {
    "&:hover": {
      color: t.color.primaryFill,
    },
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
    [`${cardNameGroup} &`]: {
      width: "20px",
      height: "20px",
      background: "transparent",
      filter: "none",
    },
    [`${cardNameGroup} &:hover`]: {
      color: t.color.primaryFill,
      background: t.color.surface,
    },
  },
  "@media": { [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET } },
});
globalStyle(`${gameChanger} svg`, {
  display: "block",
  width: "20px",
  height: "20px",
});
globalStyle(`${cardNameGroup} ${gameChanger} svg`, {
  width: "14px",
  height: "14px",
});
export const rowEnd = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "8px",
});
globalStyle(`${rowEnd} > button`, { pointerEvents: "auto" });

/** Cards view: real overlapping MTG card stacks per group (Moxfield/Archidekt style). */
export const tiles = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(172px, 1fr))",
  alignItems: "start",
  gap: "18px 14px",
  paddingBottom: "24px",
  "@container": {
    [ONE_PANE]: {
      gridTemplateColumns: "repeat(auto-fill, minmax(146px, 1fr))",
      gap: "14px 10px",
    },
  },
});
export const tileGroup = style({
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
});
export const cardStack = style({
  display: "flex",
  flexDirection: "column",
  paddingTop: "4px",
});
export const stackCard = style({
  position: "relative",
  width: "100%",
  aspectRatio: "488 / 680",
  borderRadius: "4.8% / 3.4%",
  overflow: "hidden",
  background: stage.showcaseBg,
  // Each card casts up onto the one it overlaps.
  boxShadow: `0 -2px 10px ${tint(stage.showcaseBg, 70)}, ${t.shadow.card}`,
  transition:
    "transform 180ms cubic-bezier(0.22, 1, 0.36, 1), box-shadow 180ms ease",
  selectors: {
    "&:not(:first-child)": {
      marginTop: "-116%",
    },
    "&:hover": {
      transform: "translateY(-4px)",
      boxShadow: `0 0 0 1px ${t.chrome.selectedBorder}, ${t.shadow.card}`,
    },
    "&[data-selected=true]": {
      boxShadow: `0 0 0 2px ${t.ink.ivory}, 0 0 28px ${tint(t.ink.gold, 20)}`,
    },
  },
});
export const stackCardImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  pointerEvents: "none",
});
export const stackCardFallback = style({
  display: "flex",
  flexDirection: "column",
  justifyContent: "flex-start",
  padding: "10px 10px 8px",
  width: "100%",
  height: "100%",
  boxSizing: "border-box",
  border: `1px solid ${t.glass.border}`,
  borderRadius: "inherit",
  font: `500 ${t.type.sm}/1.2 ${t.font.display}`,
  color: t.ink.primary,
  pointerEvents: "none",
});
export const stackQtyBadge = style({
  position: "absolute",
  top: "6px",
  right: "6px",
  zIndex: 3,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "30px",
  minWidth: "36px",
  padding: "0 8px",
  borderRadius: t.radius.pill,
  border: `1px solid ${tint(t.ink.ivory, 30)}`,
  background: stage.showcaseBg,
  color: t.ink.primary,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  boxShadow: t.shadow.card,
  pointerEvents: "none",
  transition: "opacity 140ms ease",
  selectors: {
    [`${stackCard}:hover &, ${stackCard}:focus-within &`]: {
      opacity: 0,
    },
  },
});
export const stackQuickControls = style({
  position: "absolute",
  top: "6px",
  right: "6px",
  zIndex: 3,
  display: "inline-flex",
  alignItems: "center",
  opacity: 0,
  pointerEvents: "none",
  transition: "opacity 140ms ease",
  selectors: {
    [`${stackCard}:hover &, ${stackCard}:focus-within &`]: {
      opacity: 1,
      pointerEvents: "auto",
    },
  },
});
export const stackInvalid = style({
  position: "absolute",
  top: "8px",
  left: "8px",
  zIndex: 3,
  pointerEvents: "auto",
});

/* Search pane -------------------------------------------------------------- */

export const searchHead = style({
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  padding: "20px 18px 14px",
});
export const searchInputWrap = style({
  position: "relative",
  width: "100%",
});
export const searchKbd = style({
  position: "absolute",
  right: "11px",
  top: "50%",
  transform: "translateY(-50%)",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "26px",
  height: "26px",
  padding: "0 7px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  background: stage.controlsBg,
  color: t.ink.muted,
  font: `600 ${t.type.xs}/1 ${t.font.mono}`,
  pointerEvents: "none",
  userSelect: "none",
});
export const filters = style({ display: "flex", gap: "12px" });
export const filterBox = style({
  flex: "1 1 0",
  minWidth: 0,
  maxWidth: "152px",
});
globalStyle(`${filterBox} > button`, compactSelect);
export const searchExtra = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
});
globalStyle(`${searchExtra} > button`, {
  flex: "1 1 0",
  minHeight: t.size.compactAction,
  height: t.size.compactAction,
  "@media": { [touch]: { height: TOUCH_TARGET } },
});

export const searchScroll = style([
  scroll,
  {
    display: "flex",
    flexDirection: "column",
    gap: "2px",
    padding: "0 18px 16px",
  },
]);
export const result = style({
  ...rowBase,
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minHeight: "68px",
  padding: "7px 12px 7px 7px",
  color: t.ink.primary,
  selectors: {
    ...rowBase.selectors,
    '&[data-highlighted="true"]:not([data-selected=true])': {
      background: t.chrome.hover,
      boxShadow: `inset 0 0 0 1px ${t.glass.border}`,
    },
  },
});
const skeletonShimmer = keyframes({
  "0%": { backgroundPosition: "200% 0" },
  "100%": { backgroundPosition: "-200% 0" },
});
const skeletonSurface = {
  backgroundImage: `linear-gradient(100deg, ${t.chrome.hover} 20%, ${t.chrome.selected} 50%, ${t.chrome.hover} 80%)`,
  backgroundSize: "220% 100%",
  animation: `${skeletonShimmer} 1.45s ease-in-out infinite`,
} as const;
export const resultSkeleton = style({
  display: "grid",
  gridTemplateColumns: `76px minmax(0,1fr) ${t.size.compactAction}`,
  alignItems: "center",
  gap: "12px",
  minHeight: "68px",
  padding: "7px 12px 7px 7px",
});
export const resultSkeletonArt = style({
  ...skeletonSurface,
  width: "76px",
  height: "54px",
  borderRadius: t.radius.sm,
});
export const resultSkeletonMeta = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});
export const resultSkeletonTitle = style({
  ...skeletonSurface,
  height: "14px",
  width: "66%",
  borderRadius: t.radius.sm,
});
export const resultSkeletonType = style({
  ...skeletonSurface,
  height: "10px",
  width: "46%",
  borderRadius: t.radius.sm,
});
export const resultSkeletonBtn = style({
  ...skeletonSurface,
  width: t.size.compactAction,
  height: t.size.compactAction,
  borderRadius: t.radius.md,
});
globalStyle(`${result} > *:not(button), ${result} > *:not(button) *`, {
  pointerEvents: "none",
});
export const resultArt = style({
  flexShrink: 0,
  width: "76px",
  height: "54px",
  objectFit: "cover",
  objectPosition: "center 22%",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  background: stage.showcaseBg,
});
export const resultMeta = style({
  flex: "1 1 0%",
  display: "flex",
  flexDirection: "column",
  gap: "1px",
  minWidth: 0,
});
export const resultName = style({
  font: `500 ${t.type.md}/1.3 ${t.font.display}`,
  color: t.ink.primary,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});
export const resultType = style({
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});
export const add = style({
  position: "relative",
  zIndex: 1,
  flexShrink: 0,
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: t.size.compactAction,
  height: t.size.compactAction,
  padding: 0,
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.recessed,
  color: t.ink.secondary,
  cursor: "pointer",
  transition: "color 150ms ease, border-color 150ms ease, background-color 150ms ease",
  "@media": { [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET } },
  selectors: {
    "&:hover:not([aria-disabled=true])": {
      color: t.ink.primary,
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
    },
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
    "&[aria-disabled=true]": { opacity: 0.4, cursor: "default" },
  },
});
globalStyle(`${add} svg`, { width: "18px", height: "18px" });
export const quiet = style({
  flex: 1,
  minHeight: "260px",
  display: "grid",
  gridTemplateRows: "2fr auto 3fr",
  justifyItems: "center",
  alignItems: "center",
  padding: "16px 24px",
  textAlign: "center",
  selectors: {
    "&::before": { content: '""', gridRow: 1 },
    "&::after": { content: '""', gridRow: 3 },
  },
});
globalStyle(`${quiet} > *`, { gridRow: 2 });

/* Inspector ---------------------------------------------------------------- */

export const inspector = style([
  scroll,
  {
    position: "relative",
    zIndex: 1,
    scrollbarGutter: "stable both-edges",
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    gap: "16px",
    padding: "24px 16px 20px",
    "@container": { [ONE_PANE]: { padding: "20px 18px 18px" } },
  },
]);
export const inspectorEmptyStage = style({
  position: "relative",
  width: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  padding: "8px 10px 26px",
  marginTop: "-14px",
  boxSizing: "border-box",
});
export const inspectorCardGhost = style({
  position: "relative",
  width: "min(100%, 348px)",
  aspectRatio: "488 / 680",
  flexShrink: 0,
  marginInline: "auto",
  borderRadius: "4.6% / 3.3%",
  padding: "5%",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "3%",
  background: `linear-gradient(155deg, ${t.chrome.hover}, ${t.glass.recessed} 60%)`,
  border: `1px solid ${stage.shellBorder}`,
  boxShadow: t.shadow.card,
});
export const inspectorGhostTitleBar = style({
  height: "5.2%",
  minHeight: "8px",
  borderRadius: t.radius.sm,
  background: t.chrome.hover,
});
export const inspectorGhostArt = style({
  flex: "0 0 47%",
  borderRadius: t.radius.sm,
  background: `radial-gradient(85% 85% at 50% 42%, ${tint(t.ink.gold, 7)}, transparent)`,
  border: `1px solid ${stage.paneDivider}`,
});
export const inspectorGhostTypeBar = style({
  height: "4%",
  minHeight: "6px",
  width: "68%",
  borderRadius: t.radius.sm,
  background: t.chrome.hover,
});
export const inspectorGhostRules = style({
  flex: 1,
  borderRadius: t.radius.sm,
  padding: "5%",
  display: "flex",
  flexDirection: "column",
  gap: "9%",
  border: `1px solid ${stage.paneDivider}`,
});
export const inspectorGhostLine = style({
  height: "14%",
  minHeight: "4px",
  maxHeight: "7px",
  borderRadius: t.radius.pill,
  background: t.chrome.hover,
});
export const inspectorEmptyLabel = style({
  margin: 0,
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
});
export const previewStack = style({
  display: "grid",
  width: "100%",
  "@container": {
    [ONE_PANE]: {
      maxWidth: "clamp(240px, calc((100dvh - 400px) * 63 / 88), 368px)",
    },
  },
});
const revealPreview = keyframes({
  from: { opacity: 0 },
  to: { opacity: 1 },
});
export const previewLayer = style({
  gridArea: "1 / 1",
  minWidth: 0,
  selectors: {
    '&[data-waiting="true"]': { opacity: 0 },
    '&[data-entering="true"]': {
      animation: `${revealPreview} ${m.duration.feedback}s ${arrive}`,
    },
  },
});
export const inspectorCardMotion = style({
  flex: "1 0 auto",
  width: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "18px",
  padding: "clamp(48px, 19vh, 210px) 0 24px",
  "@container": {
    [ONE_PANE]: { justifyContent: "center", padding: "16px 0" },
  },
});
export const faceWrap = style({
  position: "relative",
  width: "100%",
  maxWidth: "360px",
  "@container": {
    [ONE_PANE]: {
      maxWidth: "min(100%, max(320px, calc((100dvh - 330PX) * 488 / 680)))",
    },
  },
});
export const face = style({
  display: "block",
  width: "100%",
  aspectRatio: "488 / 680",
  borderRadius: "4.6% / 3.3%",
  boxShadow: t.shadow.card,
});
export const faceBadge = style({
  position: "absolute",
  bottom: "14px",
  left: "14px",
  zIndex: 3,
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "32px",
  height: "32px",
  padding: 0,
  borderRadius: t.radius.md,
  border: `1px solid ${t.color.formEdge}`,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.secondary,
  cursor: "pointer",
  transition: "color 150ms ease, border-color 150ms ease, background-color 150ms ease",
  selectors: {
    "&:hover:not([data-active='true'])": {
      color: t.ink.primary,
      borderColor: t.chrome.selectedBorder,
      background: t.glass.elevated,
    },
    '&[data-active="true"]': {
      cursor: "default",
      borderColor: "transparent",
      background: "transparent",
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      color: t.ink.muted,
    },
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
  },
});
globalStyle(`${faceBadge} svg`, { width: "16px", height: "16px" });
export const inspectorIssueBadge = style({
  position: "absolute",
  bottom: "14px",
  right: "14px",
  zIndex: 3,
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "32px",
  height: "32px",
  padding: 0,
  borderRadius: "50%",
  border: `1px solid ${t.status.dangerInk}`,
  background: solidDanger,
  color: t.ink.primary,
  font: `700 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "help",
  transition: "background-color 150ms ease",
  selectors: {
    "&:hover": { background: solidDangerHover },
    "&:focus-visible": focus,
  },
});
export const inspectorGameChangerBadge = style({
  position: "absolute",
  bottom: "14px",
  right: "14px",
  zIndex: 3,
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "32px",
  height: "32px",
  padding: 0,
  border: 0,
  borderRadius: "50%",
  background:
    "radial-gradient(circle, #18130a 0 60%, transparent 62%) center / 24px 24px no-repeat" /* token-allow: dark cutout backing behind solid gold gauge */,
  color: t.color.gold,
  filter: "drop-shadow(0 3px 8px rgba(0, 0, 0, 0.65))",
  cursor: "help",
  transition: "color 150ms ease, transform 150ms ease",
  selectors: {
    "&:hover": {
      color: t.color.primaryFill,
    },
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
  },
});
globalStyle(`${inspectorGameChangerBadge} svg`, {
  display: "block",
  width: "24px",
  height: "24px",
});
export const moves = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  width: "100%",
  maxWidth: "308px",
});
globalStyle(`${moves} > button`, { width: "100%" });
/** The card the deck box shows, said quietly where its button would be. */
export const faceCard = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minHeight: t.size.compactAction,
  margin: 0,
  color: t.ink.muted,
  font: `${t.type.md}/1.2 ${t.font.display}`,
});
globalStyle(`${faceCard} svg`, { width: "18px", height: "18px" });

/** The two section moves sit side by side, as in the approved inspector. */
export const movePair = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr) minmax(0,1fr)",
  gap: "16px",
});
globalStyle(`${movePair} > button`, { width: "100%", paddingInline: "8px" });

/** Cube tag badge used in the list row end slot and cards grid top-left slot (where Deck Builder places legality `!`). */
export const rowTagBadge = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "3px",
  maxWidth: "100px",
  height: "28px",
  padding: "0 9px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: stage.showcaseBg,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  cursor: "default",
  flexShrink: 0,
  selectors: {
    "&:focus-visible": focus,
  },
});

/** Compact bottom-right tag dock in the Cube inspector pane (replaces Deck Builder's bottom-right legality `!`). */
export const inspectorTagDock = style({
  position: "absolute",
  bottom: "14px",
  right: "14px",
  zIndex: 4,
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
});

export const inspectorTagTrigger = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  minWidth: "36px",
  height: "36px",
  padding: "0 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.color.formEdge}`,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  cursor: "pointer",
  transition: "border-color 140ms ease, color 140ms ease, background-color 140ms ease",
  selectors: {
    '&[data-empty="true"]': {
      width: "36px",
      padding: 0,
    },
    '&:hover, &[aria-expanded="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.glass.elevated,
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
  },
});

export const inspectorTagPopover = style({
  position: "absolute",
  bottom: "calc(100% + 10px)",
  right: 0,
  width: "288px",
  padding: "14px",
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.shellBorder}`,
  background: stage.controlsBg,
  boxShadow: t.shadow.modal,
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  zIndex: 5,
});

export const tagPopoverHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  paddingBottom: "10px",
  position: "relative",
  selectors: { "&::after": { ...slitX, bottom: 0 } },
});

export const tagPopoverTitle = style({
  font: `500 ${t.type.lg}/1.2 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
});

export const tagPopoverMeta = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
});

export const tagList = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
});

export const tagPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  minHeight: "30px",
  padding: "4px 10px",
  borderRadius: t.radius.pill,
  background: t.chrome.selected,
  border: `1px solid ${t.color.formEdge}`,
  color: t.ink.primary,
  font: `500 ${t.type.xs}/1.15 ${t.font.face}`,
});

export const tagRemove = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  color: t.ink.muted,
  cursor: "pointer",
  padding: "1px",
  borderRadius: "50%",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  transition: "color 120ms ease, background-color 120ms ease",
  selectors: {
    "&:hover": {
      color: t.ink.primary,
      background: t.chrome.selected,
    },
    "&:focus-visible": focus,
  },
});

export const tagSuggestionsSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "9px",
  paddingTop: "12px",
  position: "relative",
  selectors: { "&::before": { ...slitX, top: 0 } },
});

export const tagSuggestionsLabel = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
});

export const tagSuggestion = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  minHeight: "30px",
  padding: "4px 10px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: "transparent",
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1.25 ${t.font.face}`,
  cursor: "pointer",
  transition: "border-color 120ms ease, color 120ms ease, background-color 120ms ease",
  selectors: {
    "&:hover": {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.hover,
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
  },
});

export const tagForm = style({
  display: "flex",
  gap: "6px",
  alignItems: "center",
});

export const tagInputWrap = style({
  flex: 1,
  minWidth: 0,
});

export const tagAddBtn = style({
  appearance: "none",
  flexShrink: 0,
  width: "32px",
  height: "32px",
  padding: 0,
  marginRight: "-4px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.color.formEdge}`,
  background: t.chrome.selected,
  color: t.ink.primary,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition: "border-color 120ms ease, background-color 120ms ease, color 120ms ease, opacity 120ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.chrome.selectedBorder,
      background: t.color.hover,
    },
    "&:disabled": { opacity: 0.45, cursor: "default" },
    "&:focus-visible": focus,
  },
});

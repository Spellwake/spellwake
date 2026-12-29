import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import {
  glassEdge,
  glassSurface,
  TOUCH_TARGET,
  touch,
} from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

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
const arrive = cssEase(m.ease.arrive);
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "-2px",
} as const;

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
export const pointsPill = style({
  appearance: "none",
  boxSizing: "border-box",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  height: t.size.compactAction,
  padding: "0 14px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.formEdge}`,
  background: t.color.surface,
  color: t.color.ink,
  font: `600 ${t.font.hint}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  cursor: "help",
  selectors: {
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
    '&[data-over="true"]': {
      borderColor: "#ff9d8f",
      color: "#ffd9d2",
      background: "#5c2824",
    },
  },
});
/** Imprinted issue counter badge nested inside the Issues pill. */
export const issueCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "24px",
  height: "24px",
  padding: "0 7px",
  borderRadius: "999px",
  background: "rgba(0, 0, 0, 0.36)",
  boxShadow: "inset 0 1px 2px rgba(0, 0, 0, 0.55)",
  color: "#ffe6e1",
  fontSize: t.type.xs,
  fontWeight: 700,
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
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.formEdge}`,
  background: t.color.surface,
  color: shellTokens.ink,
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
/** Balanced 6:12:7 (24% / 48% / 28%) workbench split: 1:2 inspector-to-center anchor with a slightly roomier search/pool pane. */
export const panes = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "6fr 12fr 7fr",
  gap: "12px",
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
  borderRadius: "16px",
  background:
    "linear-gradient(180deg, rgba(25, 29, 39, 0.78), rgba(16, 20, 29, 0.84))",
  backdropFilter: "blur(22px) saturate(1.14)",
  WebkitBackdropFilter: "blur(22px) saturate(1.14)",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 18px 44px rgba(0, 0, 0, 0.34)",
  overflow: "hidden",
});
/** A narrow builder shows one pane at a time, the inspector included. */
export const inspectorPane = style({
  background:
    "radial-gradient(120% 85% at 50% 34%, rgba(28, 35, 50, 0.76) 0%, rgba(16, 19, 26, 0.90) 68%, rgba(11, 13, 19, 0.95) 100%)",
  selectors: {
    '[data-pane]:not([data-pane="inspector"]) &': {
      "@container": { [ONE_PANE]: { display: "none" } },
    },
  },
});
export const deckPane = style({
  selectors: {
    '[data-pane]:not([data-pane="deck"]) &': {
      "@container": { [ONE_PANE]: { display: "none" } },
    },
  },
});
export const searchPane = style({
  selectors: {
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
  scrollbarColor: "#71674f transparent",
  selectors: { "&:focus-visible": focus },
});
export const paneSwitch = style({
  ...glassSurface,
  flexShrink: 0,
  display: "none",
  margin: "0 14px",
  marginBottom: "max(14px, env(safe-area-inset-bottom, 0px))",
  padding: "6px",
  gap: "6px",
  borderRadius: "999px",
  border: `1px solid ${glassEdge}`,
  "@container": { [ONE_PANE]: { display: "flex" } },
});
export const paneChoice = style({
  appearance: "none",
  flex: 1,
  minHeight: `max(56px, ${TOUCH_TARGET})`,
  border: 0,
  borderRadius: "999px",
  background: "transparent",
  color: shellTokens.ink,
  font: `22px/1 ${shellTokens.serif}`,
  cursor: "pointer",
  selectors: {
    "&[aria-pressed=true]": {
      color: shellTokens.active,
      background: "linear-gradient(104deg,#5a4526b3,#3a3324a6 50%,#22302f99)",
      boxShadow: `inset 0 0 0 1px ${shellTokens.line}80`,
    },
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
  },
});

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
// The pane's own selects are a size down from page-level controls, as in the approved builder.
const compactSelect = {
  fontSize: "20px",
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
  gap: "3px",
  marginBottom: "14px",
});
export const groupHead = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  width: "100%",
  minHeight: t.size.compactAction,
  marginBottom: "4px",
  padding: "0 10px",
  border: "1px solid rgba(255, 255, 255, 0.06)",
  borderRadius: "9px",
  background: "rgba(255, 255, 255, 0.04)",
  color: "rgba(244, 238, 226, 0.9)",
  font: `500 ${t.type.md}/1.1 ${shellTokens.serif}`,
  letterSpacing: "0.01em",
  textAlign: "left",
  cursor: "pointer",
  transition: "background-color 160ms ease, border-color 160ms ease, color 160ms ease",
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
  selectors: {
    "&:hover": {
      color: "#f2deb0",
      background: "rgba(242, 200, 117, 0.07)",
      borderColor: "rgba(242, 222, 176, 0.24)",
    },
    "&:focus-visible": focus,
  },
});
globalStyle(`${groupHead} svg`, {
  width: "16px",
  height: "16px",
  flexShrink: 0,
  opacity: 0.72,
  "@media": {
    [standardMotion]: { transition: `rotate ${m.duration.settle}s ${arrive}` },
  },
});
globalStyle(`${groupHead}[aria-expanded=false] > svg:first-child`, { rotate: "-90deg" });
export const groupCount = style({
  marginLeft: "auto",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "28px",
  height: "24px",
  padding: "0 8px",
  borderRadius: "999px",
  background: "rgba(255, 255, 255, 0.07)",
  color: "rgba(226, 224, 214, 0.78)",
  font: `500 ${t.type.xs}/1 ${shellTokens.serif}`,
  fontVariantNumeric: "tabular-nums",
});

const rowBase = {
  position: "relative",
  borderRadius: "9px",
  transition:
    "background-color 150ms ease, box-shadow 150ms ease, border-color 150ms ease",
  selectors: {
    "&[data-selected=true]": {
      background: "rgba(242, 200, 117, 0.14)",
      boxShadow:
        "inset 0 0 0 1.5px rgba(242, 222, 176, 0.78), 0 4px 16px rgba(242, 200, 117, 0.12)",
    },
    [`${page}:not([data-keyboard-nav="true"]) &:hover:not([data-selected=true])`]:
      {
        background: "rgba(242, 200, 117, 0.07)",
        boxShadow: "inset 0 0 0 1px rgba(242, 222, 176, 0.26)",
      },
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
  background: "rgba(255, 255, 255, 0.02)",
  boxShadow: "inset 0 0 0 1px rgba(255, 255, 255, 0.04)",
  font: `500 18px/1.18 ${shellTokens.serif}`,
  color: "#f4eee2",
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
  height: "34px",
  borderRadius: "7px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  background: "rgba(9, 12, 18, 0.62)",
  overflow: "hidden",
  selectors: {
    [`${listRow}[data-selected=true] &`]: {
      borderColor: "rgba(242, 222, 176, 0.42)",
    },
  },
});
export const inlineStepperBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "28px",
  height: "100%",
  padding: 0,
  border: 0,
  background: "transparent",
  color: "rgba(226, 224, 214, 0.72)",
  cursor: "pointer",
  transition: "color 140ms ease, background-color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      color: "#fff3d2",
      background: "rgba(242, 200, 117, 0.16)",
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.35, cursor: "default" },
  },
});
globalStyle(`${inlineStepperBtn} svg`, {
  width: "14px",
  height: "14px",
});
export const inlineStepperCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "34px",
  minWidth: "34px",
  flexShrink: 0,
  height: "100%",
  padding: "0 2px",
  borderInline: "1px solid rgba(255, 255, 255, 0.08)",
  color: "#f4eee2",
  font: `600 ${t.type.sm}/1 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "center",
  selectors: {
    [`${listRow}[data-selected=true] &`]: {
      color: "#fff3d2",
    },
  },
});
export const quantity = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "34px",
  height: "32px",
  padding: "0 7px",
  borderRadius: "6px",
  background: "rgba(255, 255, 255, 0.06)",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  color: "rgba(244, 238, 226, 0.88)",
  font: `600 ${t.type.sm}/1 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    [`${listRow}[data-selected=true] &`]: {
      background: "rgba(242, 200, 117, 0.18)",
      borderColor: "rgba(242, 222, 176, 0.45)",
      color: "#fff3d2",
    },
  },
});
export const thumb = style({
  width: "64px",
  height: "36px",
  objectFit: "cover",
  objectPosition: "center 22%",
  borderRadius: "5px",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  background: "rgba(16, 20, 29, 0.85)",
  boxShadow: "0 2px 8px rgba(0, 0, 0, 0.42)",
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
  selectors: {
    [`${listRow}[data-selected=true] &`]: {
      color: "#fff3d2",
    },
  },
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
  font: `400 ${t.type.sm}/1.2 ${shellTokens.sans}`,
  color: "rgba(210, 206, 196, 0.56)",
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
  boxShadow: "0 1px 2px rgba(0, 0, 0, 0.55)",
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
  border: "1px solid #ff9d8f",
  borderRadius: "50%",
  background: "#5c2824",
  color: "#ffd9d2",
  font: "700 15px/1 system-ui, sans-serif",
  cursor: "help",
  "@media": { [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET } },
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
  background:
    "linear-gradient(165deg, rgba(32, 38, 52, 0.94) 0%, rgba(14, 18, 26, 0.98) 100%)",
  boxShadow: "0 -2px 10px rgba(0, 0, 0, 0.55), 0 8px 20px rgba(0, 0, 0, 0.45)",
  transition:
    "transform 180ms cubic-bezier(0.22, 1, 0.36, 1), box-shadow 180ms ease",
  selectors: {
    "&:not(:first-child)": {
      marginTop: "-116%",
    },
    "&:hover": {
      transform: "translateY(-4px)",
      boxShadow:
        "0 0 0 1.5px rgba(242, 222, 176, 0.65), 0 12px 24px rgba(0, 0, 0, 0.62)",
    },
    "&[data-selected=true]": {
      boxShadow:
        "0 0 0 2px #f2deb0, 0 10px 26px rgba(242, 200, 117, 0.34)",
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
  border: "1px solid rgba(255, 255, 255, 0.12)",
  borderRadius: "inherit",
  font: `500 ${t.type.sm}/1.2 ${shellTokens.serif}`,
  color: "#f4eee2",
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
  borderRadius: "6px",
  border: "1px solid rgba(242, 222, 176, 0.48)",
  background: "#0b0f14",
  color: shellTokens.ink,
  font: `600 ${t.type.sm}/1 ${shellTokens.serif}`,
  fontVariantNumeric: "tabular-nums",
  boxShadow: "0 4px 12px rgba(0, 0, 0, 0.58)",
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
  height: "30px",
  borderRadius: "6px",
  border: "1px solid rgba(242, 222, 176, 0.52)",
  background: "#0b0f14",
  boxShadow: "0 4px 12px rgba(0, 0, 0, 0.62)",
  overflow: "hidden",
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
export const stackQuickBtn = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "28px",
  height: "100%",
  padding: 0,
  border: 0,
  background: "transparent",
  color: "#f4eee2",
  cursor: "pointer",
  transition: "background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(242, 200, 117, 0.2)",
      color: "#fff3d2",
    },
    "&:disabled": { opacity: 0.35, cursor: "default" },
  },
});
globalStyle(`${stackQuickBtn} svg`, { width: "14px", height: "14px" });
export const stackQuickCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "24px",
  padding: "0 4px",
  color: shellTokens.ink,
  font: `600 ${t.type.sm}/1 ${shellTokens.serif}`,
  fontVariantNumeric: "tabular-nums",
  userSelect: "none",
  pointerEvents: "none",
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
  borderRadius: "5px",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  background: "rgba(25, 29, 39, 0.85)",
  boxShadow: "inset 0 -1px 0 rgba(0, 0, 0, 0.4)",
  color: "rgba(226, 224, 214, 0.56)",
  font: `600 ${t.type.xs}/1 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`,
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
/* Draft pack pane ---------------------------------------------------------- */

export const draftPackHead = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  flexWrap: "wrap",
  gap: "12px",
  minHeight: "62px",
  margin: "0 18px",
  padding: "12px 0",
  borderBottom: `1px solid ${t.glass.divider}`,
});
export const draftPackMeta = style({
  display: "inline-flex",
  alignItems: "center",
  flexWrap: "wrap",
  gap: "10px",
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.15 ${shellTokens.serif}`,
  letterSpacing: "0.005em",
});
export const draftPassTag = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "5px",
  height: "30px",
  padding: "0 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.01em",
  whiteSpace: "nowrap",
});
export const draftPackScroll = style([
  scroll,
  {
    flex: 1,
    minHeight: 0,
    padding: "14px 18px 18px",
  },
]);
export const draftPackGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(144px, 1fr))",
  gap: "12px",
  alignContent: "start",
  "@container": {
    [ONE_PANE]: {
      gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
      gap: "8px",
    },
  },
});
export const draftCardBtn = style({
  position: "relative",
  appearance: "none",
  width: "100%",
  aspectRatio: "488 / 680",
  padding: 0,
  border: `1px solid ${t.glass.border}`,
  borderRadius: "4.8% / 3.4%",
  overflow: "hidden",
  background: t.glass.recessed,
  cursor: "pointer",
  transition: "transform 140ms ease, border-color 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:hover": {
      transform: "translateY(-3px)",
      borderColor: t.chrome.selectedBorder,
    },
    '&[data-selected="true"]': {
      borderColor: t.ink.goldBright,
      boxShadow: `0 0 0 2px ${t.chrome.selectedBorder}, ${t.shadow.card}`,
      transform: "translateY(-3px)",
    },
    '&[data-burn="true"]': {
      borderColor: t.status.dangerBorder,
      boxShadow: `0 0 0 2px ${t.status.dangerBorder}, ${t.shadow.card}`,
    },
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
  },
});
export const draftCardImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
});
export const draftCardBadge = style({
  position: "absolute",
  top: "8px",
  right: "8px",
  padding: "4px 8px",
  borderRadius: t.radius.sm,
  background: t.ink.gold,
  color: t.ink.inverse,
  font: `700 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  boxShadow: t.shadow.card,
  selectors: {
    '&[data-tone="burn"]': {
      background: "#b42318", /* token-allow: solid opaque crimson burn badge over bright card art */
      border: `1px solid ${t.status.dangerBorder}`,
      color: t.ink.ivory,
    },
  },
});

export const searchScroll = style([
  scroll,
  {
    display: "flex",
    flexDirection: "column",
    gap: "5px",
    padding: "0 18px 16px",
  },
]);
export const result = style({
  ...rowBase,
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minHeight: "68px",
  padding: "7px 16px 7px 7px",
  borderRadius: "10px",
  background: "rgba(255, 255, 255, 0.025)",
  boxShadow: "inset 0 0 0 1px rgba(255, 255, 255, 0.055)",
  color: "#f4eee2",
  "@media": { [touch]: { paddingRight: "12px" } },
  selectors: {
    ...rowBase.selectors,
    '&[data-highlighted="true"]:not([data-selected=true])': {
      background: "rgba(242, 200, 117, 0.09)",
      boxShadow: "inset 0 0 0 1px rgba(242, 222, 176, 0.44)",
    },
  },
});
const skeletonShimmer = keyframes({
  "0%": { backgroundPosition: "200% 0" },
  "100%": { backgroundPosition: "-200% 0" },
});
const skeletonSurface = {
  backgroundImage:
    "linear-gradient(100deg, rgba(255, 255, 255, 0.04) 20%, rgba(242, 222, 176, 0.09) 50%, rgba(255, 255, 255, 0.04) 80%)",
  backgroundSize: "220% 100%",
  animation: `${skeletonShimmer} 1.45s ease-in-out infinite`,
} as const;
export const resultSkeleton = style({
  display: "grid",
  gridTemplateColumns: `76px minmax(0,1fr) ${t.size.compactAction}`,
  alignItems: "center",
  gap: "12px",
  minHeight: "68px",
  padding: "7px 16px 7px 7px",
  borderRadius: "10px",
  background: "rgba(255, 255, 255, 0.02)",
  boxShadow: "inset 0 0 0 1px rgba(255, 255, 255, 0.045)",
  "@media": { [touch]: { paddingRight: "12px" } },
});
export const resultSkeletonArt = style({
  ...skeletonSurface,
  width: "76px",
  height: "54px",
  borderRadius: "6px",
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
  borderRadius: "4px",
});
export const resultSkeletonType = style({
  ...skeletonSurface,
  height: "10px",
  width: "46%",
  borderRadius: "4px",
});
export const resultSkeletonBtn = style({
  ...skeletonSurface,
  width: t.size.compactAction,
  height: t.size.compactAction,
  borderRadius: "8px",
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
  borderRadius: "6px",
  border: "1px solid rgba(255, 255, 255, 0.13)",
  background: "rgba(16, 20, 29, 0.85)",
  boxShadow: "0 3px 10px rgba(0, 0, 0, 0.42)",
});
export const resultMeta = style({
  flex: "1 1 0%",
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});
export const resultName = style({
  font: `500 17.5px/1.2 ${shellTokens.serif}`,
  color: "#f4eee2",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  selectors: {
    [`${result}[data-selected=true] &`]: {
      color: "#fff3d2",
    },
  },
});
export const resultType = style({
  font: `400 ${t.type.sm}/1.2 ${shellTokens.sans}`,
  color: "rgba(210, 206, 196, 0.58)",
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
  borderRadius: "8px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  background: "rgba(16, 20, 29, 0.72)",
  color: "rgba(244, 238, 226, 0.84)",
  cursor: "pointer",
  transition: "color 150ms ease, border-color 150ms ease, background-color 150ms ease",
  "@media": { [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET } },
  selectors: {
    "&:hover:not([aria-disabled=true])": {
      color: "#fff3d2",
      borderColor: "rgba(242, 222, 176, 0.55)",
      background: "rgba(242, 200, 117, 0.14)",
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
  background:
    "linear-gradient(155deg, rgba(255, 255, 255, 0.055) 0%, rgba(16, 20, 29, 0.52) 52%, rgba(9, 12, 18, 0.72) 100%)",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 16px 36px rgba(0, 0, 0, 0.36)",
});
export const inspectorGhostTitleBar = style({
  height: "5.2%",
  minHeight: "8px",
  borderRadius: "5px",
  background: "rgba(255, 255, 255, 0.06)",
  border: "1px solid rgba(255, 255, 255, 0.05)",
});
export const inspectorGhostArt = style({
  flex: "0 0 47%",
  borderRadius: "7px",
  background:
    "radial-gradient(85% 85% at 50% 42%, rgba(242, 222, 176, 0.06) 0%, rgba(255, 255, 255, 0.02) 70%, transparent 100%)",
  border: "1px solid rgba(255, 255, 255, 0.07)",
});
export const inspectorGhostTypeBar = style({
  height: "4%",
  minHeight: "6px",
  width: "68%",
  borderRadius: "4px",
  background: "rgba(255, 255, 255, 0.05)",
});
export const inspectorGhostRules = style({
  flex: 1,
  borderRadius: "7px",
  padding: "5%",
  display: "flex",
  flexDirection: "column",
  gap: "9%",
  background: "rgba(255, 255, 255, 0.025)",
  border: "1px solid rgba(255, 255, 255, 0.05)",
});
export const inspectorGhostLine = style({
  height: "14%",
  minHeight: "4px",
  maxHeight: "7px",
  borderRadius: "999px",
  background: "rgba(255, 255, 255, 0.055)",
});
export const inspectorEmptyLabel = style({
  margin: 0,
  color: "rgba(226, 224, 214, 0.62)",
  font: `500 18px/1.25 ${t.font.face}`,
  letterSpacing: "0.005em",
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
  boxShadow: "0 14px 34px #000000a6",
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
  borderRadius: "8px",
  border: "1px solid rgba(255, 255, 255, 0.16)",
  background: "rgba(14, 18, 26, 0.78)",
  backdropFilter: "blur(8px)",
  WebkitBackdropFilter: "blur(8px)",
  color: "rgba(244, 238, 226, 0.82)",
  boxShadow: "0 4px 12px rgba(0, 0, 0, 0.52)",
  cursor: "pointer",
  transition: "color 150ms ease, border-color 150ms ease, background-color 150ms ease",
  selectors: {
    "&:hover:not([data-active='true'])": {
      color: "#fff3d2",
      borderColor: "rgba(242, 222, 176, 0.65)",
      background: "rgba(242, 200, 117, 0.22)",
    },
    '&[data-active="true"]': {
      cursor: "default",
      borderColor: "transparent",
      background: "transparent",
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      boxShadow: "none",
      color: "rgba(226, 224, 214, 0.56)",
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
  border: "1px solid #ff9d8f",
  background: "#5c2824",
  color: "#ffd9d2",
  font: "700 18px/1 system-ui, sans-serif",
  boxShadow: "0 4px 12px rgba(0, 0, 0, 0.52)",
  cursor: "help",
  transition: "border-color 150ms ease, background-color 150ms ease, color 150ms ease",
  selectors: {
    "&:hover": {
      color: "#fff0ed",
      borderColor: "#ffb8ad",
      background: "#74302a",
    },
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
  color: t.color.muted,
  font: `20px/1.2 ${shellTokens.serif}`,
});
globalStyle(`${faceCard} svg`, { width: "18px", height: "18px" });

/** The two section moves sit side by side, as in the approved inspector. */
export const movePair = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr) minmax(0,1fr)",
  gap: "16px",
});
globalStyle(`${movePair} > button`, { width: "100%", paddingInline: "8px" });
export const fieldError = style({
  margin: "-12px 0 0",
  fontSize: "20px",
  color: "#ffb4a8",
});
export const exportBox = style({
  position: "relative",
  width: "100%",
});
export const exportCopy = style({
  position: "absolute",
  top: "10px",
  right: "10px",
  zIndex: 1,
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "36px",
  height: "36px",
  padding: 0,
  borderRadius: "8px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  background: "rgba(25, 29, 39, 0.88)",
  backdropFilter: "blur(8px)",
  color: "rgba(226, 224, 214, 0.82)",
  cursor: "pointer",
  transition: "color 160ms ease, border-color 160ms ease, background-color 160ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      color: "#f2deb0",
      borderColor: "rgba(242, 222, 176, 0.48)",
      background: "rgba(242, 200, 117, 0.12)",
    },
    '&[data-copied="true"]': {
      color: "#fff3d2",
      borderColor: "rgba(242, 222, 176, 0.65)",
      background: "rgba(242, 200, 117, 0.18)",
    },
    "&:focus-visible": { ...focus, outlineOffset: "2px" },
    "&:disabled": { opacity: 0.4, cursor: "default" },
  },
});
globalStyle(`${exportCopy} svg`, { width: "17px", height: "17px" });
export const exportText = style({
  display: "block",
  width: "100%",
  minHeight: "220px",
  maxHeight: "46vh",
  resize: "none",
  padding: "16px 56px 16px 18px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  background: "rgba(9, 12, 18, 0.72)",
  color: shellTokens.ink,
  font: `${t.type.sm}/1.6 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`,
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  selectors: { "&:focus-visible": focus },
});

/** Cube tag badge used in the list row end slot and cards grid top-left slot (where Deck Builder places legality `!`). */
export const rowTagBadge = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "3px",
  maxWidth: "100px",
  height: "28px",
  padding: "0 9px",
  borderRadius: "999px",
  border: "1px solid rgba(242, 200, 117, 0.36)",
  background: "rgba(14, 17, 24, 0.86)",
  backdropFilter: "blur(6px)",
  color: "#f2deb0",
  font: `500 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.01em",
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
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  background: "rgba(16, 19, 26, 0.84)",
  backdropFilter: "blur(8px)",
  color: "rgba(232, 228, 218, 0.82)",
  font: `500 ${t.type.xs}/1 ${shellTokens.sans}`,
  cursor: "pointer",
  transition: "border-color 140ms ease, color 140ms ease, background-color 140ms ease",
  selectors: {
    '&[data-empty="true"]': {
      width: "36px",
      padding: 0,
    },
    '&[data-has-tags="true"]': {
      borderColor: "rgba(242, 200, 117, 0.42)",
      color: "#f2deb0",
    },
    '&:hover, &[aria-expanded="true"]': {
      borderColor: "rgba(242, 222, 176, 0.62)",
      background: "rgba(24, 29, 40, 0.94)",
      color: "#fff3d2",
    },
    "&:focus-visible": focus,
  },
});

export const inspectorTagPopover = style({
  position: "absolute",
  bottom: "calc(100% + 10px)",
  right: 0,
  width: "288px",
  padding: "12px",
  borderRadius: "14px",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  background: "#141821",
  boxShadow: "0 18px 42px rgba(0, 0, 0, 0.62)",
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  zIndex: 5,
});

export const tagPopoverHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
  paddingBottom: "8px",
  position: "relative",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      insetInline: 0,
      insetBlockEnd: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const tagPopoverTitle = style({
  font: `600 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.09em",
  textTransform: "uppercase",
  color: "rgba(226, 224, 214, 0.62)",
});

export const tagPopoverMeta = style({
  font: `500 ${t.type.xs}/1 ${shellTokens.sans}`,
  color: "rgba(226, 224, 214, 0.44)",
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
  borderRadius: "999px",
  background: "rgba(242, 200, 117, 0.13)",
  border: "1px solid rgba(242, 200, 117, 0.34)",
  color: "#f5e3ba",
  font: `500 ${t.type.xs}/1.15 ${shellTokens.sans}`,
});

export const tagRemove = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  color: "rgba(242, 222, 176, 0.68)",
  cursor: "pointer",
  padding: "1px",
  borderRadius: "50%",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  transition: "color 120ms ease, background-color 120ms ease",
  selectors: {
    "&:hover": {
      color: "#fff3d2",
      background: "rgba(255, 255, 255, 0.08)",
    },
    "&:focus-visible": focus,
  },
});

export const tagSuggestionsSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "7px",
  paddingTop: "9px",
  position: "relative",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      insetInline: 0,
      insetBlockStart: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const tagSuggestionsLabel = style({
  font: `500 ${t.type.xs}/1 ${shellTokens.sans}`,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: "rgba(226, 224, 214, 0.44)",
});

export const tagSuggestion = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  minHeight: "30px",
  padding: "4px 10px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.09)",
  background: "rgba(255, 255, 255, 0.03)",
  color: "rgba(226, 224, 214, 0.76)",
  font: `500 ${t.type.xs}/1.25 ${shellTokens.sans}`,
  cursor: "pointer",
  transition: "border-color 120ms ease, color 120ms ease, background-color 120ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(242, 200, 117, 0.38)",
      background: "rgba(242, 200, 117, 0.08)",
      color: "#f2deb0",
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
  borderRadius: "6px",
  border: "1px solid rgba(242, 200, 117, 0.32)",
  background: "rgba(242, 200, 117, 0.12)",
  color: "#f5e3ba",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition: "border-color 120ms ease, background-color 120ms ease, color 120ms ease, opacity 120ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(242, 200, 117, 0.6)",
      background: "rgba(242, 200, 117, 0.22)",
      color: "#fff3d2",
    },
    "&:disabled": {
      borderColor: "rgba(255, 255, 255, 0.14)",
      background: "rgba(255, 255, 255, 0.05)",
      color: "rgba(232, 228, 218, 0.62)",
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

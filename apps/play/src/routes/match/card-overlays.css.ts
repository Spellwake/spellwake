import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { CARD_CURSOR_SELECTORS } from "../cards/card-cursor-selectors";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { dividerTokens } from "@spellwake/ui/dividers";
import { controlMotion, standardMotion, feedbackTransition } from "@spellwake/ui/motion";
import {
  frost,
  glassEdge,
  navigationGlass,
  solid,
  touch,
  TOUCH_TARGET,
} from "../../components/shell/glass.css";
import { hitLayer, lines, pillLayer, sourceLayer, targetArrows } from "./match-table.css";

/* Physical tabletop 3D foreground inspection & piles ------------------- */

export const physicalInspectLayer = style({
  position: "fixed",
  inset: 0,
  zIndex: 1200,
  background: "transparent",
  color: t.ink.ivory,
  outline: "none",
  userSelect: "none",
});

export const physicalPileLayer = style({
  position: "fixed",
  inset: 0,
  zIndex: 1100,
  background: "transparent",
  color: t.ink.ivory,
  outline: "none",
  userSelect: "none",
  touchAction: "none",
  overscrollBehavior: "contain",
});

export const physicalPileCardHit = style({
  position: "absolute",
  transformOrigin: "center center",
  borderRadius: "5% / 3.6%",
  background: "transparent",
  border: 0,
  padding: 0,
  margin: 0,
  outline: "none",
  touchAction: "none",
  selectors: {
    ...CARD_CURSOR_SELECTORS,
    "&:focus-visible": {
      outline: `2px solid ${t.ink.goldBright}`,
      outlineOffset: "3px",
    },
    '&[data-reserved-slot="true"]': {
      pointerEvents: "none",
    },
  },
});

export const physicalLibraryScrubDock = style({
  position: "absolute",
  left: "50%",
  bottom: "max(26PX, calc(env(safe-area-inset-bottom) + 18PX))",
  transform: "translateX(-50%)",
  width: "clamp(320PX, 58vw, 860PX)",
  zIndex: 1120,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  "@media": {
    "(max-width: 640px)": {
      width: "min(88vw, 440PX)",
      bottom: "max(18PX, calc(env(safe-area-inset-bottom) + 12PX))",
    },
  },
});

export const physicalLibraryScrubHit = style({
  position: "relative",
  width: "100%",
  height: "48PX",
  display: "flex",
  alignItems: "center",
  cursor: "grab",
  touchAction: "none",
  selectors: {
    "&:active": {
      cursor: "grabbing",
    },
  },
});

export const physicalLibraryScrubTrack = style({
  position: "relative",
  width: "100%",
  height: "6PX",
  borderRadius: "999PX",
  background: t.glass.panel,
  border: `1px solid ${glassEdge}`,
  boxShadow: "inset 0 1px 3px rgba(0, 0, 0, 0.7), 0 1px 0 rgba(255, 241, 212, 0.08)",
  pointerEvents: "none",
  overflow: "hidden",
});

export const physicalLibraryScrubFill = style({
  position: "absolute",
  left: 0,
  top: 0,
  bottom: 0,
  borderRadius: "999PX",
  background: `linear-gradient(90deg, color-mix(in srgb, ${t.ink.ivory} 34%, transparent), color-mix(in srgb, ${t.ink.ivory} 82%, transparent))`,
  pointerEvents: "none",
});

export const physicalLibraryScrubThumb = style({
  position: "absolute",
  top: "50%",
  width: "26PX",
  height: "16PX",
  borderRadius: "999PX",
  transform: "translate(-50%, -50%)",
  background: `linear-gradient(180deg, ${t.ink.primary}, ${t.ink.ivory} 58%, ${t.ink.secondary})`,
  border: `1px solid ${t.preference.thumbEdge}`,
  boxShadow:
    "0 3px 10px rgba(0, 0, 0, 0.58), inset 0 1px 0 color-mix(in srgb, #fff 60%, transparent)",
  pointerEvents: "none",
  "@media": {
    [standardMotion]: {
      transition: `transform ${feedbackTransition}, box-shadow ${feedbackTransition}`,
    },
  },
  selectors: {
    [`${physicalLibraryScrubHit}:hover &`]: {
      transform: "translate(-50%, -50%) scale(1.09)",
      boxShadow: `0 4px 14px rgba(0, 0, 0, 0.65), ${t.preference.thumbHalo}, inset 0 1px 0 color-mix(in srgb, #fff 78%, transparent)`,
    },
    [`${physicalLibraryScrubHit}:active &`]: {
      transform: "translate(-50%, -50%) scale(1.04)",
    },
  },
});

export const physicalLibraryScrubInput = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  margin: 0,
  opacity: 0,
  cursor: "inherit",
  touchAction: "none",
});
globalStyle(`${physicalLibraryScrubHit}:has(${physicalLibraryScrubInput}:focus-visible) ${physicalLibraryScrubTrack}`, {
  outline: `2px solid ${t.ink.goldBright}`,
  outlineOffset: "4px",
});

export const physicalInspectCardHit = style({
  position: "absolute",
  transform: "translate(-50%, -50%)",
  borderRadius: "5% / 3.6%",
  cursor: "grab",
  touchAction: "none",
  selectors: {
    ...CARD_CURSOR_SELECTORS,
  },
});

export const physicalInspectSrSummary = style({
  position: "absolute",
  width: "1PX",
  height: "1PX",
  overflow: "hidden",
  clip: "rect(0 0 0 0)",
  whiteSpace: "nowrap",
});

// The card flies in on a spring. Its notes and actions wait for most of that
// travel, then settle beside it. Individual translate keeps the centering
// transforms. Without motion the card snaps into place, and so do these.
const settleBeside = keyframes({ from: { opacity: 0, translate: "-10PX 0" } });
const settleBelow = keyframes({ from: { opacity: 0, translate: "0 8PX" } });
const settle = (frames: string) => ({
  [standardMotion]: {
    animation: `${frames} 280ms cubic-bezier(${controlMotion.ease.join(",")}) 200ms backwards`,
  },
});

export const inspectBelow = style({
  position: "absolute",
  left: "50%",
  bottom: "max(12PX, env(safe-area-inset-bottom))",
  transform: "translateX(-50%)",
  width: "min(92vw, 420PX)",
  zIndex: 1201,
  "@media": settle(settleBelow),
});
export const inspectDetails = style({
  position: "absolute",
  zIndex: 1201,
  left: "calc(50% + var(--card-width) * 0.56 + 18PX - var(--action-offset, 0px))",
  right: "12PX",
  top: "50%",
  transform: "translateY(-50%)",
  maxWidth: "328PX",
  "@media": settle(settleBeside),
});
export const inspectActionRow = style({
  position: "absolute",
  zIndex: 1202,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "center",
  gap: t.space.sm,
  padding: "6PX",
  maxWidth: "min(92vw, 480PX)",
  boxSizing: "border-box",
  "@media": {
    ...settle(settleBelow),
    "(max-width: 759px)": {
      left: "50%",
      transform: "translateX(-50%)",
    },
  },
});
// Table captions are DOM above the canvas, so a faded one would still print
// across the card held in front of it. Hide them until the card goes back, and
// for as long as a pile is fanned out. The casting rail stands clear and only dims.
const foregroundOverlayOpen =
  `body:is(:has(:is(${physicalInspectLayer}, ${physicalPileLayer})), :has(dialog[data-decision-stage="true"][data-physical-cards="true"][data-peeking="false"]))`;
globalStyle(`${foregroundOverlayOpen} :is(${hitLayer}, ${sourceLayer}, ${lines}, ${pillLayer})`, {
  opacity: 0,
  pointerEvents: "none",
  transition: "opacity 160ms ease",
});
globalStyle(`${foregroundOverlayOpen} ${sourceLayer}`, { opacity: 0.2 });
// Arrows and payment trails leave that rail and cross the whole table, so even
// dimmed they would draw over the card being read.
globalStyle(`:is(${targetArrows}, ${sourceLayer} > svg)`, {
  "@media": { [standardMotion]: { transition: "opacity 160ms ease" } },
});
globalStyle(`${foregroundOverlayOpen} :is(${targetArrows}, ${sourceLayer} > svg)`, { opacity: 0 });
// The HUD sits above the canvas, so the WebGL scrim cannot reach it. Darken its
// own pixels by the same amount rather than fading it: transparency would let
// the table show through the buttons. Smoked glass turns solid for the same
// reason. Filters contain fixed descendants, so the turn panel's fixed status
// is dimmed on its own, and a HUD slot hosting the open dialog is left alone.
const hudSurfaces = [
  '[data-frame="hud-leading"]',
  '[data-frame="hud-players"]',
  '[data-frame="hud-trailing"]',
  '[data-frame="hud-side"] > section > *',
  '[data-frame="hud-side"] > :not(section, :has(dialog))',
];
globalStyle(hudSurfaces.join(", "), {
  "@media": { [standardMotion]: { transition: "filter 180ms ease" } },
});
globalStyle(hudSurfaces.map((surface) => `${foregroundOverlayOpen} ${surface}`).join(", "), {
  vars: { [solid]: "1", [frost]: "none" },
  filter: "brightness(0.36) saturate(0.85)",
});

export const inspectFlipBtn = style({
  ...navigationGlass,
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8PX",
  minHeight: "40PX",
  padding: "0 18PX",
  borderRadius: t.radius.pill,
  border: `1PX solid ${glassEdge}`,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
  font: `600 ${t.type.sm}/1 ${t.font.display}`,
  letterSpacing: "0.02em",
  cursor: "pointer",
  "@media": {
    [touch]: { minHeight: TOUCH_TARGET },
  },
  selectors: {
    "&:hover": {
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivoryHover,
      backgroundImage: `linear-gradient(${t.chrome.selected}, ${t.chrome.selected})`,
    },
    "&:focus-visible": {
      outline: `2PX solid ${t.color.focus}`,
      outlineOffset: "3PX",
    },
  },
});
export const inspectPrimaryBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8PX",
  minHeight: "40PX",
  padding: "0 22PX",
  borderRadius: t.radius.pill,
  border: `1PX solid ${t.color.goldEdge}`,
  background: t.ink.ivory,
  color: t.ink.inverse,
  boxShadow: t.shadow.card,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  letterSpacing: "0.01em",
  cursor: "pointer",
  "@media": {
    [touch]: { minHeight: TOUCH_TARGET },
  },
  selectors: {
    "&:hover:not(:disabled)": {
      filter: "brightness(1.04)",
    },
    "&:disabled": {
      opacity: 0.48,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2PX solid ${t.color.focus}`,
      outlineOffset: "3PX",
    },
  },
});
const shortLandscape = "(max-height: 520px) and (orientation: landscape)";

/** One surface for everything beside the card: live values, notes, counters and actions. */
export const inspectPanel = style({
  ...navigationGlass,
  position: "relative",
  display: "flex",
  flexDirection: "column",
  boxSizing: "border-box",
  width: "fit-content",
  minWidth: "236PX",
  maxWidth: "100%",
  maxHeight: "min(76dvh, 620PX)",
  overflow: "hidden",
  borderRadius: t.radius.lg,
  border: `1PX solid ${glassEdge}`,
  boxShadow: `inset 0 1PX 0 rgba(255, 244, 214, 0.07), ${t.shadow.panel}`,
  color: t.ink.ivory,
  textAlign: "left",
  "::before": {
    content: '""',
    position: "absolute",
    zIndex: 1,
    top: 0,
    left: "14%",
    right: "14%",
    height: "1PX",
    background: dividerTokens.cutAccentX,
    pointerEvents: "none",
  },
  selectors: {
    [`${inspectBelow} &`]: { width: "100%", maxHeight: "40dvh" },
  },
});
export const inspectScroll = style({
  display: "flex",
  flexDirection: "column",
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
});
globalStyle(`${inspectScroll} > *`, { flexShrink: 0 });

const hairline = {
  content: '""',
  position: "absolute",
  top: 0,
  left: 0,
  right: 0,
  height: "1PX",
  background: dividerTokens.cutX,
  pointerEvents: "none",
} as const;

export const cardDetails = style({
  display: "flex",
  flexDirection: "column",
  gap: "14PX",
  padding: "16PX 18PX",
  font: `500 max(14PX, ${t.type.sm})/1.4 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  "@media": {
    "(max-height: 520px)": { padding: "10PX 14PX", gap: "8PX" },
  },
});
export const inspectFacts = style({
  color: t.ink.ivory,
  overflowWrap: "anywhere",
});


export const reading = style({
  display: "flex",
  justifyContent: "space-between",
  alignItems: "center",
  gap: "16PX",
  minHeight: "40PX",
});
export const readingLabel = style({
  minWidth: 0,
  color: t.ink.ivory,
  font: `600 max(15PX, ${t.type.md})/1.25 ${t.font.display}`,
});
export const readingNote = style({
  display: "block",
  marginTop: "3PX",
  color: t.ink.muted,
  font: `500 max(13PX, ${t.type.xs})/1.35 ${t.font.face}`,
  overflowWrap: "anywhere",
});
export const readingValue = style({
  flexShrink: 0,
  margin: 0,
  color: t.ink.primary,
  font: `700 22PX/1 ${t.font.face}`,
});
globalStyle(`${readingValue} [data-card-icon]`, { display: "block", fontSize: "22PX" });

/** Pinned under the scrolling text, at the foot of the panel as on the card. */
export const statReading = style({
  position: "relative",
  flexShrink: 0,
  margin: 0,
  padding: "10PX 18PX",
  selectors: { "&:not(:first-child)::before": hairline },
  "@media": {
    [shortLandscape]: { padding: "4PX 14PX" },
  },
});

export const noteList = style({
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "6PX",
  margin: 0,
  padding: 0,
});
export const note = style({
  position: "relative",
  paddingLeft: "16PX",
  color: t.ink.secondary,
  overflowWrap: "anywhere",
  "::before": {
    content: '""',
    position: "absolute",
    left: "2PX",
    top: "calc(0.7em - 2.5PX)",
    width: "5PX",
    height: "5PX",
    transform: "rotate(45deg)",
    background: t.ink.gold,
  },
});

export const legend = style({
  position: "relative",
  selectors: {
    "&:not(:first-child)": { paddingTop: "14PX" },
    "&:not(:first-child)::before": hairline,
  },
});
export const legendTitle = style({
  margin: 0,
  color: t.ink.muted,
  font: `600 max(13PX, ${t.type.xs})/1.25 ${t.font.face}`,
});
export const legendList = style({
  listStyle: "none",
  display: "grid",
  gap: "8PX",
  margin: 0,
  marginTop: "10PX",
  padding: 0,
  "@media": {
    [shortLandscape]: { gridTemplateColumns: "1fr 1fr", columnGap: "18PX" },
  },
});
export const legendItem = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  minWidth: 0,
  gap: "12PX",
});
export const legendMark = style({
  display: "flex",
  justifyContent: "flex-end",
  flexShrink: 0,
  fontSize: "16PX",
});
export const legendName = style({
  minWidth: 0,
  overflowWrap: "anywhere",
  selectors: { "&::first-letter": { textTransform: "uppercase" } },
});

/**
 * Abilities are pressed into the panel, edge to edge, rather than boxed inside
 * it: one sunken bed, with a groove between each pair.
 */
export const inspectActions = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  background: "rgba(0, 0, 0, 0.3)" /* token-allow: sunken bed under the glass */,
  /* token-allow: shaded upper wall and lit lower lip of the recess */
  boxShadow: "inset 0 3PX 8PX -2PX rgba(0, 0, 0, 0.72), inset 0 -1PX 0 rgba(255, 244, 214, 0.09)",
});
export const inspectAction = style({
  appearance: "none",
  display: "block",
  width: "100%",
  boxSizing: "border-box",
  position: "relative",
  minHeight: "50PX",
  padding: "13PX 18PX",
  border: 0,
  borderRadius: 0,
  background: "transparent",
  color: t.ink.secondary,
  /* token-allow: letterpress edge under inked text */
  textShadow: "0 1PX 0 rgba(0, 0, 0, 0.7)",
  font: `500 max(15PX, ${t.type.sm})/1.45 ${t.font.face}`,
  textAlign: "left",
  overflowWrap: "anywhere",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: `color ${feedbackTransition}, background-color ${feedbackTransition}`,
    },
  },
  selectors: {
    // A cut groove: its shaded side, then the lit one.
    "& + &::before": {
      content: '""',
      position: "absolute",
      top: "-1PX",
      left: 0,
      right: 0,
      height: "2PX",
      /* token-allow: engraved groove */
      background: "linear-gradient(rgba(0, 0, 0, 0.62) 50%, rgba(255, 244, 214, 0.08) 50%)",
      pointerEvents: "none",
    },
    "&:hover:not(:disabled)": {
      color: t.ink.primary,
      backgroundColor: t.color.emphasis,
    },
    "&:active:not(:disabled)": { backgroundColor: t.chrome.hover },
    "&:disabled": { color: t.ink.muted, cursor: "default" },
    // The bed clips anything outside it, so the ring sits inside the row.
    "&:focus-visible": {
      outline: `2PX solid ${t.color.focus}`,
      outlineOffset: "-4PX",
      borderRadius: t.radius.md,
    },
  },
});

globalStyle(`${inspectAction} strong`, { color: t.ink.ivory });
// A loyalty cost is taller than its line. Let it overhang instead of parting the lines.
globalStyle(`${inspectAction} [data-card-icon]`, { marginBlock: "-0.25em" });

/** Anchor below the tallest resource strip, even as it grows or disappears. */
export const returnSeatWrap = style({
  position: "absolute",
  top: "calc(100% + 14px)",
  left: "50%",
  transform: "translateX(-50%)",
  zIndex: 4,
  pointerEvents: "auto",
  selectors: {
    // The compact spell stack occupies the right side immediately under the seats.
    ':root[data-shell="compact"] &': {
      left: "14px",
      transform: "none",
    },
  },
});

export const returnSeatButton = style({
  ...navigationGlass,
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "9px",
  padding: "0 19px 0 15px",
  minHeight: "42px",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  boxShadow: t.shadow.card,
  color: t.ink.primary,
  font: `600 ${t.type.md}/1.2 ${t.font.face}`,
  whiteSpace: "nowrap",
  cursor: "pointer",
  "@media": {
    [touch]: { minHeight: `max(42px, ${TOUCH_TARGET})` },
    [standardMotion]: {
      transition: `color ${feedbackTransition}, border-color ${feedbackTransition}, transform ${feedbackTransition}`,
    },
  },
  selectors: {
    "&:hover": {
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivoryHover,
      backgroundImage: `linear-gradient(${t.chrome.hover}, ${t.chrome.hover})`,
    },
    "&:active": { transform: "scale(0.98)" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "3px",
    },
  },
});

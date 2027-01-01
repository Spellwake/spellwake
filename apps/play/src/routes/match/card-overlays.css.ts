import { globalStyle, style } from "@vanilla-extract/css";
import { CARD_CURSOR_SELECTORS } from "../cards/card-cursor-selectors";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { dividerTokens } from "@spellwake/ui/dividers";
import { standardMotion, feedbackTransition } from "@spellwake/ui/motion";
import {
  glassEdge,
  navigationGlass,
  touch,
  TOUCH_TARGET,
} from "../../components/shell/glass.css";
import * as choice from "./decision-stage.css";
import { hitLayer, lines, sourceLayer } from "./match-table.css";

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
  background: `linear-gradient(90deg, color-mix(in srgb, ${t.ink.gold} 42%, transparent), color-mix(in srgb, ${t.ink.goldBright} 78%, transparent))`,
  pointerEvents: "none",
});

export const physicalLibraryScrubThumb = style({
  position: "absolute",
  top: "50%",
  width: "26PX",
  height: "16PX",
  borderRadius: "999PX",
  transform: "translate(-50%, -50%)",
  background: `linear-gradient(180deg, ${t.ink.goldBright} 0%, ${t.ink.gold} 62%, color-mix(in srgb, ${t.ink.gold} 68%, #000) 100%)`,
  border: `1px solid color-mix(in srgb, ${t.ink.ivory} 72%, transparent)`,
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
      boxShadow: `0 4px 14px rgba(0, 0, 0, 0.65), 0 0 12px color-mix(in srgb, ${t.ink.goldBright} 38%, transparent), inset 0 1px 0 color-mix(in srgb, #fff 78%, transparent)`,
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

export const physicalInspectStackedDetails = style({
  position: "absolute",
  left: "50%",
  bottom: "max(12PX, env(safe-area-inset-bottom))",
  transform: "translateX(-50%)",
  width: "min(92vw, 420PX)",
  maxHeight: "40dvh",
  overflowY: "auto",
  overscrollBehavior: "contain",
  zIndex: 1201,
});

// Keep the face centered even when its controls share the scroll surface.
export const inspectBelow = style({
  display: "grid",
  gap: t.space.sm,
  width: "100%",
  paddingBottom: "max(12PX, env(safe-area-inset-bottom))",
  "@media": { "(max-height: 520px)": { gap: t.space.xs } },
});
export const inspectDetails = style({
  position: "absolute",
  zIndex: 1201,
  left: "calc(50% + var(--card-width) * 0.56 + 18PX - var(--action-offset, 0px))",
  right: "12PX",
  top: "50%",
  transform: "translateY(-50%)",
  maxWidth: "360PX",
  maxHeight: "88dvh",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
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
    "(max-width: 759px)": {
      left: "50%",
      transform: "translateX(-50%)",
    },
  },
});
// Dim each top-level background DOM layer ONCE (never compounding nested
// child opacities) behind WebGL's foreground scrim during 3D inspect & trays.
const foregroundOverlayOpen =
  `body:is(:has(${physicalInspectLayer}), :has(dialog[data-decision-stage="true"][data-physical-cards="true"][data-peeking="false"]))`;
globalStyle(`${foregroundOverlayOpen} :is(${hitLayer}, ${sourceLayer}, ${lines})`, {
  opacity: 0.2,
  pointerEvents: "none",
  transition: "opacity 160ms ease",
});
globalStyle(
  `${foregroundOverlayOpen} :is([data-frame="hud-leading"], [data-frame="hud-players"], [data-frame="hud-trailing"], [data-frame="hud-side"])`,
  {
    opacity: 0.28,
    transition: "opacity 160ms ease",
  },
);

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
      borderColor: t.ink.gold,
      color: t.ink.goldBright,
      backgroundImage: `linear-gradient(${t.chrome.hover}, ${t.chrome.hover})`,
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
export const inspectAbilities = style({
  display: "flex",
  flexDirection: "column",
  maxHeight: "min(76dvh, calc(var(--card-width) * 1.395))",
  gap: t.space.xs,
  selectors: {
    [`${inspectBelow} &`]: {
      maxHeight: "min(44dvh, 360PX)",
      "@media": { "(max-height: 520px)": { maxHeight: "55dvh" } },
    },
  },
});
export const inspectOptions = style({
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  padding: "4PX",
  gap: "8PX",
});
globalStyle(`${inspectOptions} > *`, { flexShrink: 0 });
export const inspectFacts = style({
  color: t.ink.ivory,
  font: `500 max(14PX, ${t.type.md})/1.4 ${t.font.face}`,
  overflowWrap: "anywhere",
  textAlign: "left",
  selectors: { [`${inspectOptions} &`]: { paddingInline: t.space.sm } },
});
globalStyle(`${inspectAbilities} ${choice.effect}`, {
  font: `500 max(15PX, ${t.type.md})/1.4 ${t.font.face}`,
  padding: `${t.space.sm} ${t.space.md}`,
  minHeight: TOUCH_TARGET,
});
export const cardDetails = style({
  ...navigationGlass,
  containerType: "inline-size",
  padding: t.space.md,
  border: `1px solid ${glassEdge}`,
  borderRadius: t.radius.lg,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
  font: `500 max(15PX, ${t.type.md})/1.25 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "left",
  "@media": {
    "(max-width: 800px), (max-height: 520px)": { padding: t.space.sm },
    "(max-height: 520px) and (orientation: landscape)": {
      selectors: {
        [`${inspectBelow} &`]: { display: "flex", alignItems: "center", gap: t.space.sm },
      },
    },
  },
});
export const reading = style({
  display: "flex",
  justifyContent: "space-between",
  alignItems: "center",
  gap: t.space.sm,
  fontSize: `max(13PX, ${t.type.sm})`,
  "@media": {
    "(max-height: 520px) and (orientation: landscape)": {
      selectors: { [`${inspectBelow} &`]: { flexDirection: "column", gap: t.space.xs, flexShrink: 0 } },
    },
  },
  color: t.ink.secondary,
});
globalStyle(`${cardDetails} > ${inspectFacts} + div`, { marginTop: t.space.sm });
globalStyle(`${reading} strong`, {
  fontSize: t.type.xl,
  color: t.ink.ivory,
});
export const legend = style({
  position: "relative",
  flex: 1,
  minWidth: 0,
  "@media": {
    "(max-height: 520px) and (orientation: landscape)": {
      selectors: {
        [`${inspectBelow} ${reading} + &`]: {
          marginTop: 0,
          paddingTop: 0,
          paddingLeft: t.space.sm,
        },
        [`${inspectBelow} ${reading} + &::before`]: {
          top: "2px",
          bottom: "2px",
          left: 0,
          right: "auto",
          width: "1px",
          height: "auto",
          background: dividerTokens.cutY,
        },
      },
    },
  },
  selectors: {
    [`${reading} + &`]: {
      marginTop: t.space.sm,
      paddingTop: t.space.sm,
    },
    [`${reading} + &::before`]: {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});
export const legendTitle = style({
  margin: 0,
  color: t.ink.secondary,
  font: `500 max(13PX, ${t.type.sm})/1.25 ${t.font.face}`,
});
export const legendList = style({
  listStyle: "none",
  display: "grid",
  gridTemplateColumns: "repeat(auto-fit, minmax(min(138PX, 100%), 1fr))",
  selectors: {
    [`${inspectBelow} &`]: {
      gridTemplateColumns: "repeat(auto-fit, minmax(min(126PX, 100%), 1fr))",
      gap: t.space.xs,
    },
  },
  margin: 0,
  marginTop: t.space.sm,
  padding: 0,
  gap: t.space.sm,
  "@media": {
    "(max-height: 520px) and (orientation: landscape)": {
      selectors: { [`${inspectBelow} &`]: {
        gridTemplateColumns: "repeat(auto-fit, minmax(min(96PX, 100%), 1fr))",
      } },
    },
  },
});
export const legendItem = style({
  selectors: { [`${inspectBelow} &`]: { gap: t.space.xs } },
  display: "flex",
  alignItems: "center",
  minWidth: 0,
  gap: t.space.sm,
});
globalStyle(`${legendItem} > [aria-hidden]`, {
  display: "flex",
  justifyContent: "center",
  minWidth: "2.25em",
  flexShrink: 0,
});
export const legendName = style({
  overflowWrap: "anywhere",
  selectors: { "&::first-letter": { textTransform: "uppercase" } },
});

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
      color: t.ink.goldBright,
      backgroundImage: `linear-gradient(${t.chrome.hover}, ${t.chrome.hover})`,
    },
    "&:active": { transform: "scale(0.98)" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "3px",
    },
  },
});

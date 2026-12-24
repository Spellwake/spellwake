import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion, feedbackTransition } from "@spellwake/ui/motion";
import {
  glassEdge,
  navigationGlass,
  touch,
  TOUCH_TARGET,
} from "../../components/shell/glass.css";
import * as choice from "./decision-stage.css";
import { bottomHudDock } from "./match-hud.css";

/* Physical tabletop seat return pill ----------------------------------- */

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
    '&[data-card-cursor="grab"]': { cursor: "grab" },
    '&[data-card-cursor="grabbing"]': { cursor: "grabbing" },
    '&[data-card-cursor="crosshair"]': { cursor: "crosshair" },
    '&[data-card-cursor="default"]': { cursor: "default" },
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
  background: "rgba(11, 13, 18, 0.72)",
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
  background: `linear-gradient(90deg, rgba(190, 152, 86, 0.34), rgba(236, 206, 146, 0.68))`,
  pointerEvents: "none",
});

export const physicalLibraryScrubThumb = style({
  position: "absolute",
  top: "50%",
  width: "26PX",
  height: "16PX",
  borderRadius: "999PX",
  transform: "translate(-50%, -50%)",
  background: `linear-gradient(180deg, #f1dcb0 0%, #c6a15b 56%, #947238 100%)`,
  border: "1px solid rgba(255, 244, 218, 0.72)",
  boxShadow:
    "0 3px 10px rgba(0, 0, 0, 0.58), inset 0 1px 0 rgba(255, 250, 236, 0.75)",
  pointerEvents: "none",
  "@media": {
    [standardMotion]: {
      transition: `transform ${feedbackTransition}, box-shadow ${feedbackTransition}`,
    },
  },
  selectors: {
    [`${physicalLibraryScrubHit}:hover &`]: {
      transform: "translate(-50%, -50%) scale(1.09)",
      boxShadow:
        "0 4px 14px rgba(0, 0, 0, 0.65), 0 0 12px rgba(235, 204, 140, 0.35), inset 0 1px 0 rgba(255, 250, 236, 0.9)",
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
    '&[data-card-cursor="grab"]': { cursor: "grab" },
    '&[data-card-cursor="grabbing"]': { cursor: "grabbing" },
    '&[data-card-cursor="crosshair"]': { cursor: "crosshair" },
    '&[data-card-cursor="default"]': { cursor: "default" },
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
globalStyle(`${inspectBelow} > div`, {
  position: "static",
  transform: "none",
  maxWidth: "100%",
  width: "100%",
  maxHeight: "none",
  overflow: "visible",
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
export const inspectConfirm = style({
  display: "grid",
  gridTemplateColumns: "1fr 1.4fr",
  gap: "8PX",
  paddingInline: "5PX",
});
// The zoom panel already reserves the bottom safe area. Hide the turn
// controls behind the picker so they don't show through its glass buttons.
const stackedPicker = `${inspectBelow}:has(${inspectConfirm})`;
globalStyle(stackedPicker, { paddingBottom: 0 });
globalStyle(
  `body:has(${physicalInspectLayer} ${inspectBelow} ${inspectConfirm}) ${bottomHudDock}`,
  {
    visibility: "hidden",
  },
);
export const inspectAbilities = style({
  display: "grid",
  gridTemplateRows: "minmax(0, 1fr) auto",
  height: "min(86dvh, calc(var(--card-width) * 1.395))",
  gap: t.space.sm,
  selectors: {
    [`${inspectBelow} &`]: {
      height: "auto",
      maxHeight: "min(44dvh, 360PX)",
      "@media": { "(max-height: 520px)": { maxHeight: "55dvh" } },
    },
  },
});
// Only the choices scroll. Long rules text cannot push Confirm off the card.
export const inspectOptions = style({
  display: "flex",
  flexDirection: "column",
  justifyContent: "safe center",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  padding: "5PX",
  gap: "10PX",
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
  font: `500 max(16PX, ${t.type.lg})/1.4 ${t.font.face}`,
  padding: `${t.space.sm} ${t.space.md}`,
  minHeight: TOUCH_TARGET,
});
export const cardDetails = style({
  containerType: "inline-size",
  padding: t.space.md,
  border: `1px solid ${glassEdge}`,
  borderRadius: t.radius.lg,
  background: t.glass.panel,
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
  flex: 1,
  minWidth: 0,
  "@media": {
    "(max-height: 520px) and (orientation: landscape)": {
      selectors: {
        [`${inspectBelow} ${reading} + &`]: {
          marginTop: 0, paddingTop: 0, borderTop: "none",
          borderLeft: `1px solid ${glassEdge}`, paddingLeft: t.space.sm,
        },
      },
    },
  },
  selectors: {
    [`${reading} + &`]: {
      marginTop: t.space.sm,
      paddingTop: t.space.sm,
      borderTop: `1px solid ${glassEdge}`,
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

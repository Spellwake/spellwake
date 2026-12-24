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
import { shellTokens } from "../../components/shell/shell.css";

/* Direct Up-In-Your-Face Card Inspection (S1-07 Rev 2) ------------------- */

export const inspectBackdrop = style({
  position: "fixed",
  inset: 0,
  width: "100vw",
  height: "100dvh",
  maxWidth: "none",
  maxHeight: "none",
  boxSizing: "border-box",
  border: 0,
  margin: 0,
  outline: "none",
  color: t.ink.ivory,
  background: "transparent",
  overflow: "visible",
  selectors: {
    "&::backdrop": { background: "transparent" },
  },
});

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
  `body:has(${inspectBackdrop}[open] ${inspectBelow} ${inspectConfirm}) ${bottomHudDock}, body:has(${physicalInspectLayer} ${inspectBelow} ${inspectConfirm}) ${bottomHudDock}`,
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

export const inspectCardImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  userSelect: "none",
  pointerEvents: "none",
});

export const inspectFallbackFace = style({
  position: "relative",
  width: "100%",
  aspectRatio: "488 / 680",
  borderRadius: t.radius.lg,
  overflow: "hidden",
  display: "flex",
  flexDirection: "column",
  padding: "18px",
  gap: "10px",
  background: t.glass.elevated,
  color: t.ink.ivory,
  fontFamily: shellTokens.serif,
});

export const inspectFallbackHeader = style({
  display: "flex",
  justifyContent: "space-between",
  alignItems: "baseline",
  gap: "8px",
  paddingBottom: "8px",
  borderBottom: `1px solid ${glassEdge}`,
  fontSize: t.type.xl,
  fontWeight: 600,
});

export const inspectFallbackType = style({
  fontSize: t.type.sm,
  color: t.ink.gold,
  letterSpacing: "0.02em",
});

export const inspectFallbackRules = style({
  flex: 1,
  margin: 0,
  fontSize: t.type.sm,
  lineHeight: 1.45,
  color: t.ink.secondary,
  whiteSpace: "pre-wrap",
  overflowY: "auto",
});

/* All table piles share the same modal, including mixed libraries. */
export const fanBackdrop = style({
  position: "fixed",
  inset: 0,
  padding: 0,
  margin: 0,
  border: 0,
  width: "100vw",
  height: "100dvh",
  maxWidth: "none",
  maxHeight: "none",
  overflow: "hidden",
  overscrollBehavior: "contain",
  userSelect: "none",
  background: "transparent",
  color: t.ink.ivory,
  selectors: {
    "&::backdrop": {
      background: `radial-gradient(ellipse at center, ${t.glass.recessed}, ${t.glass.elevated})`,
      "@media": {
        "(max-height: 480px)": {
          background: `radial-gradient(ellipse at center, ${t.glass.panel}, ${t.glass.elevated})`,
        },
      },
    },
  },
});

export const fanTitle = style({
  position: "absolute",
  left: "50%",
  top: "11%",
  transform: "translate(-50%, -50%)",
  margin: 0,
  maxWidth: "calc(100% - 132PX)",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  overflow: "hidden",
  color: t.ink.ivory,
  font: `500 clamp(${t.type.lg}, 3.5dvh, ${t.type.hero})/1.3 ${t.font.display}`,
  pointerEvents: "none",
  "@media": { "(max-aspect-ratio:3/4)": { top: "22%", maxWidth: "90vw" } },
});

export const fanClose = style({
  position: "absolute",
  top: t.space.md,
  right: t.space.md,
  zIndex: 1,
});

export const fanStage = style({
  position: "absolute",
  width: "100%",
  left: "50%",
  top: "51%",
  transform: "translate(-50%,-50%)",
  touchAction: "none",
  outline: "none",
});

export const fanCard = style({
  position: "absolute",
  left: "50%",
  top: "50%",
  aspectRatio: "63 / 88",
  borderRadius: "5%",
  overflow: "hidden",
  background: t.ink.inverse,
  boxShadow: t.shadow.card,
  filter: "brightness(.84)",
  "@media": {
    [standardMotion]: {
      transition: `transform ${feedbackTransition}, filter ${feedbackTransition}`,
    },
  },
  selectors: {
    [`${fanBackdrop}[data-still] &`]: { transition: "none" },
    '&[aria-selected="true"]': {
      filter: "none",
      boxShadow: `0 0 0 1px ${t.color.goldEdge}, ${t.shadow.panel}`,
    },
    [`${fanStage}:focus-visible &[data-current]`]: {
      outline: `2px solid ${t.ink.goldBright}`,
      outlineOffset: "3px",
    },
    [`${fanStage} &[data-playable]`]: {
      /* token-allow: exile permission halo matching the playable exile shortcut */
      boxShadow: `0 0 0 2px #d6baff, 0 0 23px #af76ffd9, ${t.shadow.panel}`,
    },
  },
});

export const fanCardFallback = style({
  position: "absolute",
  inset: 0,
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  padding: "6%",
  background: t.glass.elevated,
  color: t.ink.ivory,
  textAlign: "left",
  fontFamily: t.font.display,
  fontSize: t.type.md,
  overflowWrap: "anywhere",
  pointerEvents: "none",
});

export const fanScrubWrap = style({
  position: "absolute",
  left: "50%",
  transform: "translate(-50%,-50%)",
  width: "clamp(300PX,30vw,560PX)",
  "@media": { "(max-width:560px)": { width: "80vw" } },
});

export const fanEmpty = style({
  position: "absolute",
  left: "50%",
  top: "51%",
  transform: "translate(-50%,-50%)",
  margin: 0,
  color: t.ink.secondary,
  font: `400 ${t.type.lg}/1.3 ${t.font.face}`,
  pointerEvents: "none",
});

export const fanPlane = style({
  position: "absolute",
  left: "50%",
  top: "50%",
  width: "calc(100% * 63 / 88)",
  height: "calc(100% * 88 / 63)",
  transform: "translate(-50%, -50%) rotate(90deg)",
  pointerEvents: "none",
});

export const fanAbility = style({
  ...navigationGlass,
  position: "absolute",
  left: "50%",
  top: "51%",
  transform: "translate(-50%,-50%)",
  display: "grid",
  gap: t.space.md,
  width: "min(80vw,420px)",
  maxHeight: "65dvh",
  overflowY: "auto",
  padding: t.space.lg,
  borderRadius: t.radius.lg,
  border: `1px solid ${glassEdge}`,
  color: t.ink.ivory,
  font: `400 ${t.type.lg}/1.45 ${t.font.display}`,
  cursor: "pointer",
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

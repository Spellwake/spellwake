import { globalStyle, style } from "@vanilla-extract/css";
import { CARD_CURSOR_SELECTORS } from "../cards/card-cursor-selectors";
import { dividerTokens } from "@spellwake/ui/dividers";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion, feedbackTransition } from "@spellwake/ui/motion";
import { navigationGlass, glassEdge } from "../../components/shell/glass.css";

import { newDot as messagesDot } from "../../components/shell/shell.css";

const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const touchPointer = "(pointer: coarse)";

const buttonHeight = "clamp(52px, 12dvh, 70px)";
// Budget room for both words of a bot name beside the portrait and life.
const seatWidth = "296px";
// The wide tablet frame leaves 904 design pixels for four complete seats.
const seatMinWidth = "226px";
const narrowSeat = "(max-width: 15.5rem)";
const compact = ':root[data-shell="compact"] &';

// A machined control: lit along its top edge, shaded along its bottom one.
const brassEdge = `color-mix(in srgb, ${t.ink.gold} 38%, transparent)`;
const bevel = "inset 0 1PX 0 rgba(255, 244, 214, 0.16), inset 0 -1PX 0 rgba(0, 0, 0, 0.42)";
const sheen = "linear-gradient(rgba(255, 244, 214, 0.085), rgba(255, 244, 214, 0) 52%)";
const pressed = "inset 0 2PX 5PX rgba(0, 0, 0, 0.5)";

/** Give the hanging strips real height so horizontal scrolling never cuts them off. */
export const seatBarAnchor = style({
  position: "relative",
  display: "flex",
  alignItems: "flex-start",
  flexShrink: 0,
  marginTop: "4px",
  marginInline: "auto",
  "@media": {
    "(max-height: 500px)": { marginTop: "-10px" },
  },
  maxWidth: "calc(100% - 144px)",
  pointerEvents: "none",
  selectors: {
    [compact]: {
      width: "calc(100% - 132px)",
      maxWidth: "none",
      pointerEvents: "auto",
    },
    [compactPortrait]: { width: "100%" },
  },
});

// Overview and Return stay reachable while the player list scrolls.
export const seatScroller = style({
  display: "flex",
  minWidth: 0,
  overflowX: "auto",
  scrollSnapType: "x mandatory",
  scrollbarWidth: "none",
  overscrollBehaviorX: "contain",
  // Keep the active turn diamond clear of the scroller's bottom edge.
  paddingBottom: "8px",
  selectors: {
    [compact]: {
      flex: 1,
      containerType: "inline-size",
      justifyContent: "safe center",
    },
  },
});

globalStyle(
  `:root[data-shell="compact"] [data-frame="hud-players"]:has(> ${seatBarAnchor})`,
  {
    overflow: "visible",
    maskImage: "none",
    WebkitMaskImage: "none",
  },
);

globalStyle(
  `:root[data-shell="compact"][data-orientation="landscape"] [data-frame="hud-players"]:has(> ${seatBarAnchor})`,
  { left: "152px", right: "152px" },
);

export const overviewBtn = style({
  position: "absolute",
  right: "calc(100% + 18px)",
  top: `calc((${buttonHeight} - 54px) / 2)`,
  appearance: "none",
  width: "54px",
  height: "54px",
  padding: 0,
  borderRadius: t.radius.lg,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.ivory,
  display: "grid",
  placeItems: "center",
  cursor: "pointer",
  pointerEvents: "auto",
  flexShrink: 0,
  boxShadow: t.shadow.card,
  "@media": {
    [standardMotion]: {
      transition: `background ${feedbackTransition}, color ${feedbackTransition}`,
    },
  },
  selectors: {
    "&:hover": {
      backgroundImage: `linear-gradient(${t.chrome.hover}, ${t.chrome.hover})`,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivoryHover,
    },
    '&[aria-pressed="true"]': {
      borderColor: t.ink.gold,
      color: t.ink.goldBright,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    [compact]: { right: "calc(100% + 12px)" },
    [compactPortrait]: {
      top: "auto",
      bottom: "calc(100% + 18px)",
      left: "50%",
      right: "auto",
      transform: "translateX(-50%)",
    },
  },
});

// The day/night designation belongs to the table, independent of the active seat.
export const dayNight = style({
  position: "absolute",
  bottom: "-6px",
  right: "-6px",
  width: "24px",
  height: "24px",
  display: "grid",
  placeItems: "center",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.ivory,
  selectors: { '&[data-cycle="day"]': { color: t.ink.goldBright } },
});

export const seatRow = style({
  position: "relative",
  display: "grid",
  gridAutoFlow: "column",
  gridAutoColumns: `minmax(${seatMinWidth}, ${seatWidth})`,
  minWidth: "min-content",
  alignItems: "flex-start",
  pointerEvents: "none",
  selectors: {
    ':root:not([data-shell="compact"]) &[data-pod-size="6"], :root:not([data-shell="compact"]) &[data-pod-size="5"]': {
      gridAutoColumns: `minmax(164px, ${seatWidth})`,
    },
    [compact]: {
      // Fit a whole pair where possible without squeezing out counters or life.
      gridAutoColumns: `clamp(${seatMinWidth}, 50cqi, ${seatWidth})`,
    },
    "&::before": {
      content: '""',
      position: "absolute",
      inset: "0 0 auto",
      height: buttonHeight,
      boxSizing: "border-box",
      borderRadius: t.radius.xl,
      border: `1px solid ${glassEdge}`,
      ...navigationGlass,
      boxShadow: t.shadow.card,
    },
  },
});

export const seatAnchor = style({
  position: "relative",
  display: "flex",
  scrollSnapAlign: "start",
  flexDirection: "column",
  alignItems: "center",
  containerType: "inline-size",
  selectors: {
    "& + &::before": {
      content: '""',
      position: "absolute",
      left: 0,
      top: "10px",
      height: `calc(${buttonHeight} - 20px)`,
      width: "1px",
      background: dividerTokens.cutAccentY,
    },
  },
});

export const seatCard = style({
  position: "relative",
  appearance: "none",
  width: "100%",
  height: buttonHeight,
  boxSizing: "border-box",
  padding: "0 18px",
  display: "grid",
  gridTemplateColumns: `min(54px, calc(${buttonHeight} - 8px)) minmax(0,1fr) auto`,
  alignItems: "center",
  gap: "12px",
  border: 0,
  borderRadius: 0,
  background: "transparent",
  color: t.ink.ivory,
  textAlign: "left",
  cursor: "pointer",
  pointerEvents: "auto",
  "@container": {
    // Keep this threshold on the same scale as the shell's design pixels.
    [narrowSeat]: {
      gridTemplateColumns: "42px minmax(0,1fr) auto",
      gap: "9px",
      padding: "0 13px",
    },
    // Preserve a full name beside two-digit life in a six-seat desktop row.
    "(max-width: 190px)": {
      gridTemplateColumns: "36px minmax(0,1fr) auto",
      padding: "0 10px",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color ${feedbackTransition}, color ${feedbackTransition}`,
    },
  },
  selectors: {
    [`${seatAnchor}:first-child &`]: {
      borderStartStartRadius: t.radius.xl,
      borderEndStartRadius: t.radius.xl,
    },
    [`${seatAnchor}:last-child &`]: {
      borderStartEndRadius: t.radius.xl,
      borderEndEndRadius: t.radius.xl,
    },
    "&:hover": { backgroundColor: t.chrome.hover },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-3px",
    },
    '&[data-active-turn="true"]': {
      backgroundImage: `linear-gradient(to top, ${t.status.warningFill}, transparent)`,
      color: t.ink.goldBright,
    },
    '&[data-active-turn="true"]::after': {
      content: '""',
      position: "absolute",
      inset: "auto 0 0",
      height: "2px",
      background: `linear-gradient(90deg,transparent,${t.ink.gold},${t.ink.goldBright},${t.ink.gold},transparent)`,
    },
    '&[data-viewing="true"]': { backgroundColor: t.chrome.selected },
    '&[data-recipient="offered"], &[data-recipient="target"]': {
      boxShadow: `inset 0 0 0 2px ${t.ink.goldBright}`,
    },
    '&[data-recipient="assigned"], &[data-recipient="marked"]': {
      backgroundColor: t.status.warningFill,
      boxShadow: `inset 0 0 0 3px ${t.ink.goldBright}`,
    },
    '&[data-out="true"]': { opacity: 0.48, filter: "grayscale(0.55)" },
    "&:disabled": { cursor: "default" },
  },
});

export const activeTurnDiamond = style({
  position: "absolute",
  bottom: "-4px",
  left: "50%",
  width: "10px",
  height: "10px",
  transform: "translateX(-50%) rotate(45deg)",
  background: t.ink.goldBright,
  boxShadow: `0 0 12px ${t.ink.gold}`,
  pointerEvents: "none",
  zIndex: 1,
});

export const seatSealWrap = style({
  display: "block",
  minWidth: 0,
  width: "100%",
  aspectRatio: "1",
});

globalStyle(`${seatSealWrap} > [data-seal]`, {
  width: "100%",
  height: "100%",
});

export const seatName = style({
  font: `500 ${t.type.lg}/1.15 ${t.font.display}`,
  // Keep the row height and turn marker steady when space calls for two lines.
  display: "-webkit-box",
  WebkitBoxOrient: "vertical",
  WebkitLineClamp: 2,
  minWidth: 0,
  whiteSpace: "normal",
  overflowWrap: "anywhere",
  overflow: "hidden",
  "@container": {
    [narrowSeat]: { fontSize: t.type.md },
  },
});

export const seatIdentity = style({
  display: "grid",
  minWidth: 0,
  lineHeight: 1.15,
});
export const seatRole = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.gold,
  textTransform: "capitalize",
  whiteSpace: "nowrap",
});
export const roleName = style({
  font: `500 ${t.type.md}/1.15 ${t.font.display}`,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

export const seatLife = style({
  font: `600 ${t.type.display}/1.05 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  letterSpacing: "-0.03em",
  selectors: {
    [`${seatCard}[data-out="true"] &`]: {
      fontSize: t.type.sm,
      fontWeight: 500,
      letterSpacing: "normal",
    },
  },
});

/** A single group wraps internally. Two groups switch from a vertical to a horizontal divider. */
export const seatResources = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  width: "max-content",
  maxWidth: "calc(100% - 8px)",
  boxSizing: "border-box",
  alignItems: "center",
  justifyContent: "center",
  padding: "8px 16px",
  gap: "5px 11px",
  pointerEvents: "none",
  selectors: {
    "&[data-dense]": { flexDirection: "column", paddingInline: "6px" },
  },
  "@container": {
    [narrowSeat]: { flexDirection: "column", paddingInline: "6px" },
  },
});

export const resourceGlass = style({
  position: "absolute",
  inset: 0,
  zIndex: -1,
  border: `1px solid ${glassEdge}`,
  borderTop: 0,
  borderRadius: `0 0 ${t.radius.lg} ${t.radius.lg}`,
  ...navigationGlass,
});

const horizontalRule = {
  height: "1px",
  width: "100%",
  minHeight: "1px",
  marginBlock: "1px",
  marginInline: 0,
  background: dividerTokens.cutAccentX,
};

export const resourceDivider = style({
  alignSelf: "stretch",
  width: "1px",
  minHeight: "22px",
  marginInline: "1px",
  flexShrink: 0,
  background: dividerTokens.cutAccentY,
  selectors: {
    [`${seatResources}[data-dense] &`]: horizontalRule,
  },
  "@container": {
    [narrowSeat]: horizontalRule,
  },
});

export const resourceRow = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "5px 9px",
  maxWidth: "100%",
});

export const resourceSlitDivider = style({
  alignSelf: "stretch",
  width: "1px",
  minHeight: "22px",
  marginInline: "1px",
  flexShrink: 0,
  background: dividerTokens.cutAccentY,
});

export const resourceGroup = style({
  position: "relative",
  minWidth: 0,
  maxWidth: "100%",
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "6px 12px",
  selectors: {
    [`${seatResources}[data-dense] &`]: { columnGap: "7px" },
    "&:has(> :nth-child(6))": { columnGap: "4px" },
  },
});

export const seatMicroChip = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "3px",
  minHeight: "21px",
  font: `600 ${t.type.lg}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  whiteSpace: "nowrap",
  pointerEvents: "auto",
  cursor: "default",
  selectors: {
    [`${resourceGroup}:has(> :nth-child(6)) &`]: {
      fontSize: t.type.md,
      gap: "2px",
    },
  },
});

export const seatMicroIcon = style({
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  selectors: {
    '&[data-tone="poison"]': {
      color: "#4ade80" /* token-allow: MTG semantic poison counter green */,
    },
    '&[data-tone="experience"]': {
      color:
        "#c084fc" /* token-allow: MTG semantic experience counter violet */,
    },
    '&[data-tone="energy"]': {
      color: "#38bdf8" /* token-allow: MTG semantic energy counter cyan */,
    },
    '&[data-tone="rad"]': {
      color: "#a3e635" /* token-allow: MTG semantic rad counter lime */,
    },
    '&[data-tone="commander"]': {
      color: t.ink.goldBright,
    },
    '&[data-tone="commander-danger"]': {
      color: t.status.dangerInk,
    },
    '&[data-tone="neutral"]': {
      color: t.ink.gold,
    },
  },
});

export const seatResourceButton = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "inherit",
  font: "inherit",
  color: "inherit",
  padding: 0,
  border: 0,
  background: "transparent",
  cursor: "help",
  selectors: {
    "&[data-reveal]": { cursor: "pointer", color: t.ink.goldBright },
  },
});

export const seatManaImg = style({
  width: "1em",
  height: "1em",
  display: "block",
  flexShrink: 0,
});

/* ==========================================================================
   BOTTOM-RIGHT: ALIGNED PHASE/STEP TRACK + PASS + SKIP
   ========================================================================== */

export const bottomHudWrap = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-end",
  gap: "8px",
  maxWidth: "100%",
  selectors: {
    [compactPortrait]: {
      alignItems: "stretch",
      width: "100%",
    },
  },
});

export const bottomHudStatus = style({
  padding: "4px 10px",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.015em",
  selectors: {
    '&[data-tone="warning"]': {
      borderColor: t.status.warningBorder,
      backgroundImage: `linear-gradient(${t.status.warningFill}, ${t.status.warningFill})`,
      color: t.status.warningInk,
    },
  },
});

export const tableStatus = style([bottomHudStatus, {
  position: "fixed",
  top: "calc(env(safe-area-inset-top) + clamp(64PX, 10vh, 92PX))",
  selectors: {
    [compactPortrait]: {
      top: "calc(env(safe-area-inset-top) + 144PX)",
    },
  },
  fontSize: t.type.md,
  padding: "6px 16px",
  left: "50%",
  transform: "translateX(-50%)",
  maxWidth: "min(80vw, 480px)",
  textAlign: "center",
  pointerEvents: "none",
  // Centered from the middle of the screen, it would otherwise wrap at half width.
  width: "max-content",
}]);

export const bottomHudDock = style({
  width: "280PX",
  maxWidth: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "stretch",
  gap: "8PX",
  "@media": {
    [touchPointer]: {
      width: "256PX",
    },
  },
  selectors: {
    [compactPortrait]: {
      width: "100%",
    },
  },
});

// Replacing the turn phases must not move the card column or its action buttons.
const turnControlRow = style({
  ...navigationGlass,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  width: "100%",
  height: "54PX",
  flexShrink: 0,
  boxSizing: "border-box",
  borderRadius: t.radius.pill,
  border: `1PX solid ${brassEdge}`,
  backgroundImage: sheen,
  boxShadow: `${bevel}, ${t.shadow.card}`,
});

export const castControl = style([turnControlRow, {
  gap: t.space.xs,
  padding: "0 14PX",
  "@media": { [touchPointer]: { paddingInline: "10PX" } },
  font: `600 max(15PX, ${t.type.lg})/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  selectors: {
    "button&": {
      appearance: "none",
      cursor: "pointer",
      justifyContent: "center",
    },
    "button&:enabled:hover": {
      borderColor: t.chrome.selectedBorder,
      backgroundImage: `linear-gradient(${t.chrome.hover}, ${t.chrome.hover})`,
    },
    "button&:disabled": {
      color: t.ink.muted,
      borderColor: t.glass.border,
      cursor: "default",
    },
    "button&:focus-visible": {
      outline: `2PX solid ${t.color.focus}`,
      outlineOffset: "2PX",
    },
    "&[aria-pressed]": { cursor: "pointer" },
    "&[aria-pressed]:hover": { borderColor: t.chrome.selectedBorder },
    "&[aria-pressed=true]": { borderColor: t.ink.gold, color: t.ink.goldBright },
  },
}]);
export const phyrexianLabel = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4PX",
  whiteSpace: "nowrap",
  fontSize: t.type.sm,
  color: t.ink.secondary,
  flexShrink: 0,
});
export const paymentChoice = style({
  display: "inline-flex",
  flexDirection: "column",
  alignItems: "center",
  verticalAlign: "middle",
  gap: "2PX",
  font: `600 max(12PX, ${t.type.sm})/1 ${t.font.face}`,
  whiteSpace: "nowrap",
});
globalStyle(`${paymentChoice} > span`, { display: "flex", alignItems: "center", gap: "1PX" });
export const castPrice = style({
  display: "inline-flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "end",
  gap: "2PX",
  minWidth: 0,
  overflowWrap: "anywhere",
  font: `600 max(15PX, ${t.type.lg})/1.2 ${t.font.face}`,
});
globalStyle(`${castControl} > span:first-child`, { minWidth: 0, overflowWrap: "anywhere" });
globalStyle(`${castControl} > [role="group"]`, {
  flexShrink: 0,
});

export const lotControls = style({
  display: "grid",
  gap: t.space.xs,
  width: "100%",
  maxWidth: "100%",
  overflow: "visible",
});
globalStyle(`${lotControls} > ${castControl}`, {
  paddingInline: "10PX",
  gap: "6PX",
  minWidth: 0,
  maxWidth: "100%",
});
globalStyle(`${lotControls} > div > span:first-child`, {
  fontSize: t.type.md, lineHeight: 1.15, overflowWrap: "anywhere",
});

export const phaseTrack = style([turnControlRow, {
  position: "relative",
  listStyle: "none",
  margin: 0,
  padding: "0 6PX",
}]);

export const phaseStepItem = style({
  minWidth: 0,
  flex: "1 1 0",
  position: "relative",
  display: "grid",
  // Shrink with the dock instead of pushing the icons off their centers.
  gridTemplateColumns: "minmax(0, 1fr)",
  placeItems: "center",
  selectors: {
    // Link each pair of phases without running the line through their icons.
    "& + &::before": {
      content: '""',
      position: "absolute",
      top: "50%",
      left: "calc(-50% + 18PX)",
      width: "calc(100% - 36PX)",
      height: "1PX",
      transform: "translateY(-50%)",
      background: brassEdge,
      pointerEvents: "none",
    },
  },
});

export const phaseStepBtn = style({
  maxWidth: "100%",
  position: "relative",
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "44PX",
  height: "44PX",
  padding: 0,
  border: 0,
  background: "transparent",
  color: t.ink.muted,
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition:
        "color 150ms ease, transform 160ms cubic-bezier(0.22, 1, 0.36, 1), filter 160ms ease",
    },
  },
  selectors: {
    "&:hover": {
      color: t.ink.ivoryHover,
      transform: "translateY(-1px)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
      borderRadius: t.radius.sm,
    },
    '&[data-stop="true"]': {
      color: t.ink.ivory,
    },
    // The same diamond that marks a selection elsewhere.
    '&[data-stop="true"]::after': {
      content: '""',
      position: "absolute",
      bottom: "0",
      left: "50%",
      width: "6PX",
      height: "6PX",
      transform: "translateX(-50%) rotate(45deg)",
      background: t.ink.ivory,
      boxShadow: "0 0 0 1.5PX #0c0d12" /* token-allow: keyline over the active ring */,
      pointerEvents: "none",
    },
    '&[data-active="true"]': {
      color: t.ink.goldBright,
    },
    // The current phase sits in a brass-rimmed well.
    '&[data-active="true"]::before': {
      content: '""',
      position: "absolute",
      left: "50%",
      top: "50%",
      width: "min(36PX, 100%)",
      aspectRatio: "1",
      boxSizing: "border-box",
      transform: "translate(-50%, -50%)",
      borderRadius: "50%",
      border: `1PX solid ${t.ink.gold}`,
      background: `radial-gradient(circle at 50% 30%, color-mix(in srgb, ${t.ink.gold} 30%, transparent), color-mix(in srgb, ${t.ink.gold} 9%, transparent) 72%)`,
      boxShadow: "inset 0 1PX 3PX rgba(0, 0, 0, 0.55)" /* token-allow: recessed well */,
      pointerEvents: "none",
    },
    '&[data-active="true"][data-stop="true"]::after': {
      background: t.ink.goldBright,
    },
  },
});

globalStyle(`${phaseStepBtn} > svg`, { position: "relative" });

const hudTooltip = style({
  position: "absolute",
  bottom: "calc(100% + 10px)",
  left: "50%",
  translate: "-50% 0",
  transform: "translateY(3px)",
  padding: "4px 8PX",
  borderRadius: t.radius.sm,
  background: t.glass.elevated,
  backdropFilter: t.glass.blurControl,
  border: `1px solid ${glassEdge}`,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
  font: `500 ${t.type.sm}/1.1 ${t.font.face}`,
  whiteSpace: "nowrap",
  pointerEvents: "none",
  opacity: 0,
  "@media": {
    [standardMotion]: {
      transition: "opacity 120ms ease, transform 120ms ease",
    },
  },
});

export const phaseStepTooltip = style([hudTooltip, {
  selectors: {
    [`${phaseStepItem}:first-child &`]: {
      left: 0,
      translate: "none",
    },
    [`${phaseStepItem}:last-child &`]: {
      left: "auto",
      right: 0,
      translate: "none",
    },
    [`${phaseStepBtn}:hover &, ${phaseStepBtn}:focus-visible &`]: {
      opacity: 1,
      transform: "translateY(0)",
    },
  },
}]);

export const actionRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 54PX",
  selectors: { "&:empty": { display: "none" } },
  alignItems: "center",
  width: "100%",
  gap: "8PX",
});

// Smoked glass with a lit ivory plate over it. Between an action and a notice
// only the plate fades, so the control changes in place instead of snapping.
export const primaryActionBtn = style({
  ...navigationGlass,
  backgroundImage: sheen,
  // Paint above the shadow of the glass track over it.
  position: "relative",
  isolation: "isolate",
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  alignItems: "center",
  flex: 1,
  minWidth: 0,
  height: "54PX",
  padding: "0 12PX",
  borderRadius: t.radius.pill,
  border: `1PX solid ${t.ink.gold}`,
  color: t.ink.inverse,
  font: `600 ${t.type.lg}/1 ${t.font.face}`,
  letterSpacing: "0.01em",
  overflow: "hidden",
  cursor: "pointer",
  boxShadow: `${bevel}, ${t.shadow.card}`,
  "@media": {
    [standardMotion]: {
      transition:
        "filter 140ms ease, transform 120ms ease, color 180ms ease, border-color 180ms ease",
      selectors: {
        "&::before": { transition: "opacity 180ms ease, box-shadow 120ms ease" },
      },
    },
  },
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      zIndex: -1,
      borderRadius: "inherit",
      background: `linear-gradient(${t.ink.ivoryHover}, ${t.color.primaryFill} 46%, color-mix(in srgb, ${t.color.primaryFill} 74%, ${t.ink.gold}))`,
      /* token-allow: bevel of the lit primary control */
      boxShadow: "inset 0 1PX 0 rgba(255, 255, 255, 0.85), inset 0 -2PX 0 rgba(122, 92, 48, 0.3)",
      pointerEvents: "none",
    },
    "&:disabled::before": { opacity: 0 },
    "&:hover:not(:disabled)": {
      filter: "brightness(1.05)",
    },
    "&:active:not(:disabled)": {
      transform: "translateY(1PX)",
      filter: "brightness(0.95)",
    },
    "&:active:not(:disabled)::before": {
      boxShadow: "inset 0 2PX 5PX rgba(74, 52, 22, 0.42)" /* token-allow: pressed bevel */,
    },
    "&:disabled": {
      borderColor: glassEdge,
      color: t.ink.muted,
      cursor: "default",
    },
    '&[data-waiting="true"]': { color: t.ink.secondary },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    "&:only-child": {
      gridColumn: "1 / -1",
    },
  },
});

/** Old and new labels share one cell while they cross. */
export const actionLabel = style({
  gridArea: "1 / 1",
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  textAlign: "center",
  // Room for descenders inside the clipped line.
  lineHeight: 1.3,
  selectors: {
    // A notice has to be read in full, so it wraps instead of truncating. The
    // dock follows the display scale and can be narrower than 220 pixels.
    '&[data-waiting="true"]': {
      fontSize: t.type.sm,
      fontWeight: 500,
      lineHeight: 1.2,
      letterSpacing: 0,
      whiteSpace: "normal",
      textWrap: "balance",
      overflowWrap: "anywhere",
    },
  },
});

export const sideIcon = style({
  gridArea: "1 / 1",
  display: "grid",
  placeItems: "center",
});

export const skipBtn = style({
  position: "relative",
  gridColumn: 2,
  width: "54PX",
  height: "54PX",
  flexShrink: 0,
  padding: 0,
  borderRadius: "50%",
  appearance: "none",
  border: `1PX solid ${brassEdge}`,
  ...navigationGlass,
  backgroundImage: sheen,
  color: t.ink.ivory,
  display: "grid",
  placeItems: "center",
  cursor: "pointer",
  boxShadow: `${bevel}, ${t.shadow.card}`,
  "@media": {
    [standardMotion]: {
      transition:
        "background 140ms ease, border-color 140ms ease, color 140ms ease, box-shadow 120ms ease, transform 120ms ease",
    },
  },
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundImage: `${sheen}, linear-gradient(${t.chrome.selected}, ${t.chrome.selected})`,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivoryHover,
    },
    "&:active:not(:disabled)": { transform: "translateY(1PX)", boxShadow: pressed },
    '&[aria-pressed="true"], &[aria-pressed="true"]:hover:not(:disabled)': {
      borderColor: t.ink.goldBright,
      background: t.ink.gold,
      color: t.ink.inverse,
      /* token-allow: active yield skip button gold halo */
      boxShadow: "0 0 18PX rgba(226, 196, 137, 0.5)",
    },
    "&:disabled": {
      color: t.ink.muted,
      borderColor: t.glass.border,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

// The button sits at the right edge, so its label grows to the left.
export const skipTooltip = style([hudTooltip, {
  left: "auto",
  right: 0,
  translate: "none",
  selectors: {
    [`${skipBtn}:enabled:hover &, ${skipBtn}:focus-visible &`]: {
      opacity: 1,
      transform: "translateY(0)",
    },
  },
}]);

/* ==========================================================================
   RIGHT-EDGE PHYSICAL 3D STACK & CASTING CHROME (ZERO CARD FACES)
   ========================================================================== */

export const stackPile = style({
  position: "relative",
  pointerEvents: "auto",
});

export const physicalStackListbox = style({
  position: "relative",
  outline: "none",
  selectors: {
    "&:focus-visible": {
      outline: `2PX solid ${t.color.focus}`,
      outlineOffset: "3PX",
      borderRadius: t.radius.md,
    },
  },
});

export const physicalStackHit = style({
  position: "absolute",
  left: 0,
  right: 0,
  background: "transparent",
  border: 0,
  padding: 0,
  margin: 0,
  borderRadius: "5% / 3.6%",
  outline: "none",
  selectors: {
    ...CARD_CURSOR_SELECTORS,
    "&:focus-visible": {
      outline: `2PX solid ${t.ink.goldBright}`,
      outlineOffset: "2PX",
    },
    '&[data-reserved-slot="true"]': {
      pointerEvents: "none",
    },
  },
});

// The name strip is the part of a covered card that stays exposed. Attach X /
// Copy / Mode tags cleanly to that strip without rendering any card face.
globalStyle(`${stackPile} [data-stack-tag]::before, [data-physical-cast][data-stack-tag]::before`, {
  content: "attr(data-stack-tag)",
  position: "absolute",
  top: "5PX",
  right: "calc(100% - 2PX)",
  boxSizing: "border-box",
  width: "max-content",
  maxWidth: "var(--stack-value-space, 120PX)",
  whiteSpace: "nowrap",
  textOverflow: "ellipsis",
  overflow: "hidden",
  padding: "0 10PX",
  height: "24PX",
  borderRadius: `${t.radius.pill} 0 0 ${t.radius.pill}`,
  background: t.glass.panel,
  border: `1PX solid ${t.chrome.selectedBorder}`,
  borderRight: 0,
  boxShadow: t.shadow.card,
  font: `600 14PX/22PX ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.ivory,
  pointerEvents: "none",
});

// Reserve a slot beside the scrollable player strip, never over a card.
const compactStack = `:root[data-shell="compact"][data-orientation="portrait"]:has(${stackPile}[data-folded])`;
globalStyle(`${compactStack} ${seatScroller}`, { marginRight: "calc(min(112PX,31vw) + 8PX)" });
globalStyle(`${compactStack} ${seatRow}`, { gridAutoColumns: "50cqi" });
globalStyle(`${compactStack} ${seatCard}`, {
  gridTemplateColumns: "min(26PX,22cqi) minmax(0,1fr) auto",
  padding: "0 5PX",
  gap: "4PX",
});
globalStyle(`${compactStack} ${seatLife}`, { fontSize: t.type.xl });
globalStyle(`${stackPile}[data-folded]`, {
  ...navigationGlass,
  border: `1PX solid ${glassEdge}`,
  borderRadius: t.radius.lg,
  width: "min(112PX,31vw)",
  boxSizing: "border-box",
  alignItems: "stretch",
});
export const stackHeading = style({
  display: "flex",
  alignItems: "center",
  alignSelf: "stretch",
  minWidth: 0,
});
globalStyle(`${stackPile}:not([data-folded]) ${stackHeading}`, {
  position: "absolute",
  insetInline: 0,
  bottom: "100%",
  ...navigationGlass,
  borderRadius: t.radius.md,
});
const stackControl = style({
  appearance: "none",
  padding: 0,
  border: 0,
  background: "transparent",
  color: t.ink.secondary,
  font: `600 ${t.type.sm}/1.1 ${t.font.display}`,
  cursor: "pointer",
  minHeight: "44PX",
  ":focus-visible": { outline: `2PX solid ${t.color.focus}`, borderRadius: t.radius.md },
});
export const stackCount = style({
  flex: 1,
  color: t.ink.secondary,
  font: `600 ${t.type.sm}/1.1 ${t.font.display}`,
});
export const stackExpand = style([stackControl, {
  display: "grid",
  placeItems: "center",
  minWidth: "40PX",
  selectors: {
    '&[aria-expanded="false"]': {
      width: "100%",
      padding: "6PX 8PX",
      gridTemplateColumns: "minmax(0,1fr) auto",
      rowGap: "3PX",
      textTransform: "uppercase",
      letterSpacing: "0.07em",
    },
  },
}]);
globalStyle(`${stackExpand} small`, {
  gridColumn: "1 / -1",
  color: t.ink.ivory,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  textTransform: "none",
  letterSpacing: 0,
  width: "100%",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});

// Taper away from the text and keep a dark edge over bright playmats.
const captionRule = {
  content: '""',
  flex: 1,
  minWidth: "10PX",
  height: "2PX",
  background: `linear-gradient(90deg, transparent, ${t.ink.goldBright} 82%, ${t.ink.ivory})`,
  opacity: 0.85,
  /* token-allow: contrast edge for a hairline over arbitrary table artwork */
  filter: "drop-shadow(0 1PX 2PX #000)",
};

// Captions are out of flow so only the actual faces determine centering.
export const cardCaption = style({
  position: "absolute",
  left: "50%",
  bottom: "100%",
  transform: "translateX(-50%)",
  transformOrigin: "center bottom",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  pointerEvents: "none",
  gap: "10PX",
  width: "clamp(122PX, 14vw, 210PX)",
  height: "34PX",
  font: `600 max(12PX, ${t.type.sm})/1 ${t.font.display}`,
  letterSpacing: "0.18em",
  textTransform: "uppercase",
  whiteSpace: "nowrap",
  color: t.ink.ivory,
  /* token-allow: keep captions readable on bright playmats */
  textShadow: "0 1PX 3PX #000, 0 1PX 8PX #000",
  "::before": captionRule,
  "::after": { ...captionRule, transform: "scaleX(-1)" },
  "@media": {
    "(max-height: 540px), (max-width: 660px)": {
      height: "22PX", gap: "4PX", width: "100PX", letterSpacing: "0.08em",
    },
  },
});

/* ==========================================================================
   SETTINGS AND TABLE CHAT
   ========================================================================== */

globalStyle('[data-frame="hud-trailing"] [data-messages-trigger="true"]', {
  boxSizing: "border-box",
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
});

export const circleHudAction = style({
  position: "relative",
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "48px",
  height: "48px",
  padding: 0,
  flexShrink: 0,
  borderRadius: "50%",
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition:
        "background 140ms ease, border-color 140ms ease, color 140ms ease, box-shadow 140ms ease",
    },
  },
  selectors: {
    "&:hover": {
      color: t.ink.ivoryHover,
      borderColor: t.chrome.selectedBorder,
      backgroundImage: `linear-gradient(${t.chrome.hover}, ${t.chrome.hover})`,
    },
    '&[aria-expanded="true"], &[aria-pressed="true"]': {
      color: t.ink.goldBright,
      borderColor: t.ink.gold,
      backgroundImage: `linear-gradient(${t.chrome.selected}, ${t.chrome.selected})`,
      /* token-allow: subtle gold active control halo */
      boxShadow: "0 0 14px rgba(226, 196, 137, 0.28)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

// Center the light on the circle at 45 degrees. Leave transform to the glint.
const rim = { top: "14%", right: "14%", translate: "50% -50%" };
export const unreadChatDot = style({ selectors: { "&&": rim } });
globalStyle(`[data-frame="hud-trailing"] [data-messages-trigger="true"] .${messagesDot}`, rim);

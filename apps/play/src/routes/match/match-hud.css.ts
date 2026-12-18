import { globalStyle, style } from "@vanilla-extract/css";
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
      background: `linear-gradient(transparent, ${t.chrome.selectedBorder}, transparent)`,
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
      width: "max-content",
    },
  },
  fontSize: t.type.md,
  padding: "6px 16px",
  left: "50%",
  transform: "translateX(-50%)",
  maxWidth: "min(80vw, 480px)",
  textAlign: "center",
  pointerEvents: "none",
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

export const phaseTrack = style({
  position: "relative",
  boxSizing: "border-box",
  width: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  listStyle: "none",
  margin: 0,
  padding: "6px 12px",
  borderRadius: t.radius.pill,
  ...navigationGlass,
  border: `1px solid ${glassEdge}`,
  boxShadow: t.shadow.card,
  "@media": {
    [touchPointer]: {
      padding: "4px 12px",
    },
  },
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      left: "24px",
      right: "24px",
      top: "50%",
      height: "1.5px",
      transform: "translateY(-50%)",
      background: t.glass.border,
      pointerEvents: "none",
      zIndex: 0,
    },
  },
});

export const phaseStepItem = style({
  minWidth: 0,
  flex: "0 1 44PX",
  position: "relative",
  zIndex: 1,
  display: "grid",
  placeItems: "center",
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
    '&[data-stop="true"]::after': {
      content: '""',
      position: "absolute",
      bottom: "-3px",
      left: "50%",
      width: "10px",
      height: "2px",
      transform: "translateX(-50%)",
      borderRadius: t.radius.pill,
      background: t.ink.ivory,
      pointerEvents: "none",
    },
    '&[data-active="true"]': {
      color: t.ink.goldBright,
    },
    '&[data-active="true"][data-stop="true"]::after': {
      background: t.ink.goldBright,
    },
  },
});

// Keep the tooltip and stop marker independent of the lit icon.
globalStyle(`${phaseStepBtn}[data-active="true"] > svg`, {
  transform: "scale(1.18)",
  filter: `drop-shadow(0 0 8PX ${t.ink.gold})`,
});

export const phaseStepTooltip = style({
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
});

export const actionRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 54PX",
  selectors: { "&:empty": { display: "none" } },
  alignItems: "center",
  width: "100%",
  gap: "8PX",
});

export const primaryActionBtn = style({
  flex: 1,
  minWidth: 0,
  height: "54PX",
  padding: "0 18PX",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.chrome.selectedBorder}`,
  background: t.color.primaryFill,
  color: t.ink.inverse,
  font: `600 ${t.type.lg}/1 ${t.font.face}`,
  letterSpacing: "0.01em",
  whiteSpace: "nowrap",
  cursor: "pointer",
  boxShadow: t.shadow.panel,
  "@media": {
    [standardMotion]: {
      transition:
        "background 140ms ease, transform 120ms ease, opacity 140ms ease",
    },
  },
  selectors: {
    "&:hover:not(:disabled)": {
      background: t.ink.ivoryHover,
    },
    "&:active:not(:disabled)": {
      transform: "scale(0.98)",
    },
    "&:disabled": {
      opacity: 0.48,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    "&:only-child": {
      gridColumn: "1 / -1",
    },
  },
});

export const waitActionLabel = style({
  flex: 1,
  minWidth: 0,
  boxSizing: "border-box",
  height: "54PX",
  padding: "0 8PX",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.1 ${t.font.face}`,
  display: "grid",
  placeItems: "center",
  textAlign: "center",
  textWrap: "balance",
  overflowWrap: "anywhere",
  selectors: {
    "&:only-child": {
      gridColumn: "1 / -1",
    },
  },
});

export const skipBtn = style({
  gridColumn: 2,
  width: "54PX",
  height: "54PX",
  flexShrink: 0,
  borderRadius: "50%",
  appearance: "none",
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.ivory,
  display: "grid",
  placeItems: "center",
  cursor: "pointer",
  boxShadow: t.shadow.panel,
  "@media": {
    [standardMotion]: {
      transition:
        "background 140ms ease, border-color 140ms ease, color 140ms ease, box-shadow 140ms ease",
    },
  },
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundImage: `linear-gradient(${t.chrome.hover}, ${t.chrome.hover})`,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivoryHover,
    },
    '&[aria-pressed="true"], &[aria-pressed="true"]:hover:not(:disabled)': {
      borderColor: t.ink.goldBright,
      background: t.ink.gold,
      color: t.ink.inverse,
      /* token-allow: active yield skip button gold halo */
      boxShadow: "0 0 18PX rgba(226, 196, 137, 0.5)",
    },
    "&:disabled": {
      opacity: 0.42,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

/* ==========================================================================
   RIGHT-EDGE STACK ZONE (SUBTLE DASHED FRAME + SMALL DEBOSSED "STACK")
   ========================================================================== */

export const stackPreview = style({
  position: "absolute",
  transformOrigin: "top right",
  pointerEvents: "none",
  zIndex: 6,
  borderRadius: t.radius.md,
  boxShadow: t.shadow.modal,
});
globalStyle(`${stackPreview} [role="option"] > span`, { display: "none" });

export const stackFrame = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "0 16PX 16PX",
  borderRadius: t.radius.lg,
  border: `1PX solid ${glassEdge}`,
  ...navigationGlass,
  pointerEvents: "auto",
  "@media": {
    [standardMotion]: {
      transition: "border-color 160ms ease, background 160ms ease",
    },
  },
  selectors: {
    "&:hover": {
      borderColor: t.chrome.selectedBorder,
    },
  },
});

// Reserve a slot beside the scrollable player strip, never over a card.
const compactStack = `:root[data-shell="compact"][data-orientation="portrait"]:has(${stackFrame}[data-folded])`;
globalStyle(`${compactStack} ${seatScroller}`, { marginRight: "calc(min(112PX,31vw) + 8PX)" });
globalStyle(`${compactStack} ${seatRow}`, { gridAutoColumns: "50cqi" });
globalStyle(`${compactStack} ${seatCard}`, {
  gridTemplateColumns: "min(26PX,22cqi) minmax(0,1fr) auto",
  padding: "0 5PX",
  gap: "4PX",
});
globalStyle(`${compactStack} ${seatLife}`, { fontSize: t.type.xl });
globalStyle(`${stackFrame}[data-folded]`, {
  padding: 0,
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
export const stackInspect = style([stackControl, { flex: 1 }]);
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

// The shared stack fades in new cards. A local spell is already visible
// when it leaves the hand, including while the server assigns its handle.
globalStyle(`${stackFrame} [data-travelling]`, { opacity: "1 !important" });

export const stackWatermarkBtn = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  gap: "12PX",
  width: "100%",
  height: "46PX",
  border: 0,
  background: "transparent",
  padding: "0 4px",
  cursor: "pointer",
  font: `600 ${t.type.lg}/1 ${t.font.display}`,
  letterSpacing: "0.24em",
  textTransform: "uppercase",
  color: t.ink.muted,
  "::before": { content: '""', flex: 1, height: "1PX", background: t.glass.divider },
  "::after": { content: '""', flex: 1, height: "1PX", background: t.glass.divider },
  /* token-allow: subtle debossed letterpress imprint */
  textShadow:
    "0 -1px 1px rgba(0, 0, 0, 0.8), 0 1px 0 rgba(255, 255, 255, 0.06)",
  paddingLeft: "0.24em",
  selectors: {
    "&:hover": {
      color: t.ink.ivoryHover,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
      borderRadius: t.radius.sm,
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

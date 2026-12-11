import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

const compactPortrait =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const compactLandscape =
  ':root[data-shell="compact"][data-orientation="landscape"] &';
const touchPointer = "(pointer: coarse)";

/* ==========================================================================
   TOP-CENTER SEAT BAR (TRUE-CENTERED PLAQUES + LEFT-HANGING OVERVIEW BUTTON)
   ========================================================================== */

export const seatBarAnchor = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  flexShrink: 0,
  marginInline: "auto",
  selectors: {
    [compactPortrait]: {
      marginInline: 0,
      gap: "10px",
    },
    [compactLandscape]: {
      marginInline: 0,
      gap: "10px",
    },
  },
});

export const overviewBtn = style({
  position: "absolute",
  right: "calc(100% + 12px)",
  top: "50%",
  transform: "translateY(-50%)",
  appearance: "none",
  width: "40px",
  height: "40px",
  padding: 0,
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.ivory,
  display: "grid",
  placeItems: "center",
  cursor: "pointer",
  flexShrink: 0,
  boxShadow: t.shadow.card,
  "@media": {
    [standardMotion]: {
      transition:
        "background 140ms ease, border-color 140ms ease, color 140ms ease, box-shadow 140ms ease",
    },
  },
  selectors: {
    "&:hover": {
      background: t.glass.elevated,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivoryHover,
    },
    '&[aria-pressed="true"]': {
      borderColor: t.ink.gold,
      background: t.chrome.selected,
      color: t.ink.goldBright,
      /* token-allow: subtle warm gold active halo */
      boxShadow: "0 0 14px rgba(226, 196, 137, 0.28)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    [compactPortrait]: {
      position: "static",
      transform: "none",
    },
    [compactLandscape]: {
      position: "static",
      transform: "none",
    },
  },
});

export const seatRow = style({
  position: "relative",
  display: "flex",
  alignItems: "stretch",
  gap: "22px",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      left: "44px",
      right: "44px",
      top: "50%",
      height: "2px",
      transform: "translateY(-50%)",
      background: t.glass.border,
      pointerEvents: "none",
      zIndex: 0,
    },
    '&[data-pod-size="5"]': {
      gap: "18px",
    },
    '&[data-pod-size="6"]': {
      gap: "16px",
    },
  },
});

export const seatAnchor = style({
  position: "relative",
  zIndex: 1,
  display: "flex",
  flexShrink: 0,
  selectors: {
    '&[data-has-chips="true"]': {
      zIndex: 2,
    },
  },
});

export const seatCard = style({
  position: "relative",
  appearance: "none",
  width: "96px",
  padding: "8px 8px 7px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.card,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "3px",
  color: t.ink.ivory,
  textAlign: "center",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition:
        "transform 150ms cubic-bezier(0.22, 1, 0.36, 1), border-color 150ms ease, background 150ms ease, box-shadow 150ms ease",
    },
  },
  selectors: {
    "&:hover": {
      background: t.glass.elevated,
      borderColor: t.chrome.selectedBorder,
      transform: "translateY(-1px)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    '&[data-active-turn="true"]': {
      borderColor: t.ink.gold,
      background: t.glass.elevated,
      /* token-allow: warm gold lantern aura for active turn seat */
      boxShadow:
        "0 8px 22px rgba(0, 0, 0, 0.55), 0 0 0 1px rgba(226, 196, 137, 0.28)",
    },
    '&[data-viewing="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
    },
    '&[data-recipient="offered"], &[data-recipient="target"]': {
      borderColor: t.ink.goldBright,
      background: t.glass.elevated,
      /* token-allow: gold targeting highlight ring */
      boxShadow:
        "0 0 0 2px rgba(242, 207, 124, 0.72), 0 0 18px rgba(226, 196, 137, 0.36)",
    },
    '&[data-recipient="assigned"], &[data-recipient="marked"]': {
      borderColor: t.ink.goldBright,
      background: t.glass.elevated,
      /* token-allow: bright gold locked-target ring */
      boxShadow:
        "0 0 0 2px rgba(242, 207, 124, 0.92), 0 0 20px rgba(242, 207, 124, 0.45)",
    },
    '&[data-out="true"]': {
      opacity: 0.48,
      filter: "grayscale(0.55)",
      cursor: "default",
    },
    "&:disabled": {
      cursor: "default",
    },
    [`${seatRow}[data-pod-size="5"] &`]: {
      width: "86px",
      padding: "7px 6px 6px",
    },
    [`${seatRow}[data-pod-size="6"] &`]: {
      width: "78px",
      padding: "6px 5px 5px",
    },
  },
});

/** Centered top golden diamond pip matching Spellwake's top-level nav bar. */
export const activeTurnDiamond = style({
  position: "absolute",
  top: "-5px",
  left: "50%",
  width: "9px",
  height: "9px",
  transform: "translateX(-50%) rotate(45deg)",
  borderRadius: "1.5px", /* token-allow: subtle bevel on 9px rotated nav diamond pip */
  background: t.ink.goldBright,
  boxShadow: "0 0 10px rgba(226, 196, 137, 0.85)", /* token-allow: diamond gold pip outer glow */
  pointerEvents: "none",
});

export const seatSealWrap = style({
  width: "36px",
  height: "36px",
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  selectors: {
    [`${seatRow}[data-pod-size="6"] &`]: {
      width: "32px",
      height: "32px",
    },
  },
});

export const seatName = style({
  font: `600 ${t.type.xs}/1.15 ${t.font.display}`,
  color: t.ink.secondary,
  maxWidth: "100%",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  marginTop: "1px",
  selectors: {
    [`${seatCard}[data-active-turn="true"] &`]: {
      color: t.ink.ivoryHover,
    },
  },
});

export const seatLife = style({
  font: `700 ${t.type.md}/1.05 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  letterSpacing: "-0.02em",
  selectors: {
    [`${seatCard}[data-out="true"] &`]: {
      fontSize: t.type.xs,
      fontWeight: 500,
      color: t.ink.muted,
      letterSpacing: "0.02em",
    },
  },
});

/** Vertical counter & floating mana micro-chips stacking upward along the right edge. */
export const seatRightChips = style({
  position: "absolute",
  right: "-14px",
  bottom: "4px",
  display: "flex",
  flexDirection: "column-reverse",
  alignItems: "flex-start",
  gap: "3px",
  zIndex: 4,
  pointerEvents: "none",
});

export const seatMicroChip = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "3px",
  height: "18px",
  padding: "0 5px 0 4px",
  borderRadius: t.radius.pill,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  border: `1px solid ${t.glass.border}`,
  boxShadow: t.shadow.card,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  whiteSpace: "nowrap",
  pointerEvents: "auto",
});

export const seatMicroIcon = style({
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  selectors: {
    '&[data-tone="poison"]': {
      color: "#4ade80", /* token-allow: MTG semantic poison counter green */
    },
    '&[data-tone="experience"]': {
      color: "#c084fc", /* token-allow: MTG semantic experience counter violet */
    },
    '&[data-tone="energy"]': {
      color: "#38bdf8", /* token-allow: MTG semantic energy counter cyan */
    },
    '&[data-tone="rad"]': {
      color: "#a3e635", /* token-allow: MTG semantic rad counter lime */
    },
    '&[data-tone="neutral"]': {
      color: t.ink.gold,
    },
  },
});

export const seatManaImg = style({
  width: "12px",
  height: "12px",
  objectFit: "contain",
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

export const bottomHudMetaRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "8px",
  flexWrap: "wrap",
});

export const bottomHudStatus = style({
  padding: "4px 10px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.015em",
  selectors: {
    '&[data-tone="warning"]': {
      borderColor: t.status.warningBorder,
      background: t.status.warningFill,
      color: t.status.warningInk,
    },
  },
});

export const bottomHudSecondaryBtn = style({
  appearance: "none",
  padding: "6px 14px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.ivory,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.02em",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.chrome.selectedBorder,
      background: t.glass.elevated,
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

/** Locks the phase track pill and the Pass + Skip action row to the exact same width. */
export const bottomHudDock = style({
  width: "212px",
  maxWidth: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "stretch",
  gap: "8px",
  "@media": {
    [touchPointer]: {
      width: "256px",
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
  padding: "8px 16px",
  borderRadius: t.radius.pill,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  border: `1px solid ${t.glass.border}`,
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
  position: "relative",
  zIndex: 1,
  display: "grid",
  placeItems: "center",
});

export const phaseStepBtn = style({
  position: "relative",
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "24px",
  height: "24px",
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
      transform: "scale(1.18)",
      /* token-allow: luminous gold glow on active phase icon */
      filter: "drop-shadow(0 0 8px rgba(226, 196, 137, 0.8))",
    },
    '&[data-active="true"][data-stop="true"]::after': {
      background: t.ink.goldBright,
    },
  },
});

export const phaseStepTooltip = style({
  position: "absolute",
  bottom: "calc(100% + 10px)",
  left: "50%",
  transform: "translateX(-50%) translateY(3px)",
  padding: "4px 8px",
  borderRadius: t.radius.sm,
  background: t.glass.elevated,
  border: `1px solid ${t.glass.border}`,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
  font: `500 ${t.type.xs}/1.1 ${t.font.face}`,
  whiteSpace: "nowrap",
  pointerEvents: "none",
  opacity: 0,
  "@media": {
    [standardMotion]: {
      transition: "opacity 120ms ease, transform 120ms ease",
    },
  },
  selectors: {
    [`${phaseStepItem}:last-child &`]: {
      left: "auto",
      right: 0,
      transform: "translateY(3px)",
    },
    [`${phaseStepBtn}:hover &, ${phaseStepBtn}:focus-visible &`]: {
      opacity: 1,
      transform: "translateX(-50%) translateY(0)",
    },
    [`${phaseStepItem}:last-child ${phaseStepBtn}:hover &, ${phaseStepItem}:last-child ${phaseStepBtn}:focus-visible &`]: {
      opacity: 1,
      transform: "translateY(0)",
    },
  },
});

export const actionRow = style({
  display: "flex",
  alignItems: "center",
  width: "100%",
  gap: "8px",
});

export const primaryActionBtn = style({
  flex: 1,
  minWidth: 0,
  height: "42px",
  padding: "0 18px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.chrome.selectedBorder}`,
  background: t.color.primaryFill,
  color: t.ink.inverse,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  letterSpacing: "0.01em",
  whiteSpace: "nowrap",
  cursor: "pointer",
  boxShadow: t.shadow.panel,
  "@media": {
    [standardMotion]: {
      transition: "background 140ms ease, transform 120ms ease, opacity 140ms ease",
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
  },
});

export const waitActionLabel = style({
  flex: 1,
  minWidth: 0,
  height: "42px",
  padding: "0 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  display: "grid",
  placeItems: "center",
  whiteSpace: "nowrap",
});

export const skipBtn = style({
  width: "42px",
  height: "42px",
  flexShrink: 0,
  borderRadius: "50%",
  appearance: "none",
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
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
      background: t.glass.elevated,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivoryHover,
    },
    '&[aria-pressed="true"], &[aria-pressed="true"]:hover:not(:disabled)': {
      borderColor: t.ink.goldBright,
      background: t.ink.gold,
      color: t.ink.inverse,
      /* token-allow: active yield skip button gold halo */
      boxShadow: "0 0 18px rgba(226, 196, 137, 0.5)",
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

export const stackFrame = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "8px",
  padding: "10px 10px 10px",
  borderRadius: t.radius.lg,
  border: "1.5px dashed rgba(226, 196, 137, 0.28)", /* token-allow: warm-gold dashed stack zone outline */
  background: t.glass.recessed,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  pointerEvents: "auto",
  "@media": {
    [standardMotion]: {
      transition: "border-color 160ms ease, background 160ms ease",
    },
  },
  selectors: {
    "&:hover": {
      borderColor: t.chrome.selectedBorder,
      background: t.glass.control,
    },
  },
});

export const stackWatermarkBtn = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  padding: "0 4px",
  cursor: "pointer",
  font: `600 ${t.type.xs}/1 ${t.font.display}`,
  letterSpacing: "0.24em",
  textTransform: "uppercase",
  color: t.ink.quiet,
  /* token-allow: subtle debossed letterpress imprint */
  textShadow: "0 -1px 1px rgba(0, 0, 0, 0.8), 0 1px 0 rgba(255, 255, 255, 0.06)",
  paddingLeft: "0.24em",
  selectors: {
    "&:hover": {
      color: t.ink.secondary,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
      borderRadius: t.radius.sm,
    },
  },
});

/* ==========================================================================
   MIRRORED TOP CORNER CIRCULAR CONTROLS (SHARED BY TOP-LEFT & TOP-RIGHT)
   ========================================================================== */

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
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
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
      background: t.glass.elevated,
    },
    '&[aria-expanded="true"], &[aria-pressed="true"]': {
      color: t.ink.goldBright,
      borderColor: t.ink.gold,
      background: t.chrome.selected,
      /* token-allow: subtle gold active control halo */
      boxShadow: "0 0 14px rgba(226, 196, 137, 0.28)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const unreadChatDot = style({
  position: "absolute",
  top: "7px",
  right: "7px",
  width: "9px",
  height: "9px",
  borderRadius: "50%",
  background: t.ink.goldBright,
  /* token-allow: dark ring separating gold unread dot from button fill */
  boxShadow: "0 0 0 2px rgba(12, 13, 18, 0.92), 0 0 8px rgba(226, 196, 137, 0.65)",
  pointerEvents: "none",
});

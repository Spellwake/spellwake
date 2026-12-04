import { keyframes, style, styleVariants } from "@vanilla-extract/css";
import { obsidianVars as v } from "./tokens.css";

const bevelShadow = `inset 0 1px 0 ${v.edge.topBevel}, inset 0 -1px 0 ${v.edge.bottomShade}`;

const glassPanelBase = {
  background: v.surface.glass,
  backdropFilter: v.effect.frost,
  WebkitBackdropFilter: v.effect.frost,
  border: `1px solid ${v.edge.hairline}`,
  boxShadow: `${bevelShadow}, ${v.shadow.control}`,
  color: v.ink.primary,
  fontFamily: v.font.ui,
} as const;

const focusRing = {
  outline: `2px solid ${v.edge.brass}`,
  outlineOffset: "2px",
} as const;

/* Buttons ----------------------------------------------------------------- */

export const buttonBase = style({
  appearance: "none",
  position: "relative",
  isolation: "isolate",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: v.space.sm,
  fontFamily: v.font.ui,
  fontWeight: 600,
  letterSpacing: "0.01em",
  lineHeight: 1,
  borderRadius: v.radius.sm,
  cursor: "pointer",
  userSelect: "none",
  whiteSpace: "nowrap",
  transition: `transform ${v.motion.fast} ${v.motion.ease}, background ${v.motion.fast} ${v.motion.ease}, border-color ${v.motion.fast} ${v.motion.ease}, box-shadow ${v.motion.fast} ${v.motion.ease}, color ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      borderRadius: "inherit",
      pointerEvents: "none",
      opacity: 0,
      background:
        "radial-gradient(150px circle at var(--spot-x, 50%) var(--spot-y, 50%), rgba(125, 211, 252, 0.24), transparent 72%)",
      transition: `opacity ${v.motion.fast} ${v.motion.ease}`,
    },
    "&:enabled:hover::before": { opacity: 1 },
    "&:enabled:hover": { transform: "translateY(-1.5px)" },
    "&:enabled:active": { transform: "scale(0.97) translateY(0)" },
    "&:focus-visible": focusRing,
    "&:disabled": { opacity: 0.44, cursor: "default" },
  },
});

// Sized in Spellwake's design-pixel scale (desktop renders at ~0.77x via designPixels)
export const buttonSize = styleVariants({
  sm: { height: "42px", paddingInline: "16px", fontSize: "17px" },
  md: { height: "50px", paddingInline: "22px", fontSize: "19px" },
  lg: { height: "56px", paddingInline: "28px", fontSize: "20.5px" },
  icon: { width: "48px", height: "48px", padding: 0 },
  iconSm: { width: "40px", height: "40px", padding: 0 },
});

export const buttonVariant = styleVariants({
  primary: {
    border: `1px solid ${v.edge.brass}`,
    background: `linear-gradient(180deg, ${v.accent.brassTop} 0%, ${v.accent.brassBottom} 100%)`,
    color: v.ink.onBrass,
    boxShadow: `inset 0 1px 0 rgba(255, 253, 244, 0.72), ${v.shadow.brassButton}`,
    selectors: {
      "&:enabled:hover": {
        background: `linear-gradient(180deg, ${v.accent.brassHoverTop} 0%, ${v.accent.brassHoverBottom} 100%)`,
        boxShadow: `inset 0 1px 0 rgba(255, 253, 246, 0.84), 0 12px 30px rgba(0, 0, 0, 0.5), 0 0 28px ${v.accent.brassGlow}`,
      },
    },
  },
  framedGold: {
    background:
      "linear-gradient(180deg, rgba(244, 218, 152, 0.16) 0%, rgba(10, 14, 22, 0.66) 100%)",
    backdropFilter: v.effect.frost,
    WebkitBackdropFilter: v.effect.frost,
    border: "1px solid rgba(244, 218, 152, 0.62)",
    color: "#fff4d9",
    boxShadow:
      "inset 0 1px 0 rgba(255, 248, 224, 0.28), 0 10px 26px rgba(0, 0, 0, 0.42)",
    selectors: {
      "&::before": {
        background:
          "radial-gradient(165px circle at var(--spot-x, 50%) var(--spot-y, 50%), rgba(248, 224, 156, 0.30), transparent 72%)",
      },
      "&:enabled:hover": {
        background:
          "linear-gradient(180deg, rgba(244, 218, 152, 0.24) 0%, rgba(14, 19, 28, 0.72) 100%)",
        borderColor: "#fae5b2",
        boxShadow:
          "inset 0 1px 0 rgba(255, 250, 232, 0.42), 0 12px 30px rgba(0, 0, 0, 0.48), 0 0 22px rgba(244, 218, 152, 0.22)",
      },
    },
  },
  secondary: {
    ...glassPanelBase,
    selectors: {
      "&:enabled:hover": {
        background: v.surface.glassHover,
        borderColor: "rgba(186, 230, 253, 0.34)",
        boxShadow: `${bevelShadow}, 0 12px 30px rgba(0, 0, 0, 0.46), 0 0 18px rgba(125, 211, 252, 0.12)`,
      },
    },
  },
  ghost: {
    border: "1px solid transparent",
    background: "transparent",
    color: v.ink.secondary,
    selectors: {
      "&:enabled:hover": {
        color: v.ink.primary,
        background: "rgba(255, 248, 232, 0.08)",
      },
    },
  },
  danger: {
    background: v.surface.dangerTint,
    backdropFilter: v.effect.frost,
    WebkitBackdropFilter: v.effect.frost,
    border: `1px solid ${v.edge.danger}`,
    boxShadow: `${bevelShadow}, ${v.shadow.control}`,
    color: v.ink.danger,
    selectors: {
      "&:enabled:hover": {
        background: v.surface.dangerTintHover,
        borderColor: "rgba(246, 148, 148, 0.68)",
      },
    },
  },
  icon: {
    ...glassPanelBase,
    color: v.ink.secondary,
    selectors: {
      "&:enabled:hover": {
        color: v.ink.primary,
        background: v.surface.glassHover,
        borderColor: v.edge.hover,
      },
      '&[aria-pressed="true"]': {
        color: v.accent.brassDot,
        borderColor: v.edge.brass,
        background: v.surface.glassRaised,
      },
    },
  },
});

export const unreadPip = style({
  position: "absolute",
  top: "-3px",
  right: "-3px",
  width: "10px",
  height: "10px",
  borderRadius: v.radius.pill,
  background: v.accent.unread,
  boxShadow: `0 0 10px ${v.accent.brassGlow}`,
  pointerEvents: "none",
});

/* Input ------------------------------------------------------------------- */

export const inputShell = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  gap: v.space.sm,
  height: "50px",
  paddingInline: "16px",
  borderRadius: v.radius.sm,
  background: v.surface.glassRecessed,
  backdropFilter: v.effect.frost,
  WebkitBackdropFilter: v.effect.frost,
  border: `1px solid ${v.edge.hairline}`,
  boxShadow: `inset 0 2px 8px rgba(0, 0, 0, 0.42), 0 1px 0 ${v.edge.topBevel}`,
  color: v.ink.muted,
  transition: `border-color ${v.motion.fast} ${v.motion.ease}, box-shadow ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    "&:focus-within": {
      borderColor: v.edge.brass,
      boxShadow: `inset 0 2px 8px rgba(0, 0, 0, 0.42), 0 0 0 1px ${v.edge.brassSubtle}, 0 0 18px rgba(232, 192, 114, 0.16)`,
    },
  },
});

export const inputField = style({
  flex: 1,
  minWidth: 0,
  height: "100%",
  border: 0,
  background: "transparent",
  color: v.ink.primary,
  fontFamily: v.font.ui,
  fontSize: "19px",
  fontWeight: 500,
  outline: "none",
  selectors: {
    "&::placeholder": { color: v.ink.muted },
  },
});

export const keycap = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "26px",
  height: "26px",
  paddingInline: "7px",
  borderRadius: "6px",
  border: `1px solid ${v.edge.hairline}`,
  background: "rgba(255, 248, 232, 0.08)",
  color: v.ink.secondary,
  fontFamily: v.font.mono,
  fontSize: "14px",
  fontWeight: 600,
  lineHeight: 1,
});

/* Select Menu (Radix) ----------------------------------------------------- */

export const selectTrigger = style({
  ...glassPanelBase,
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  height: "50px",
  minWidth: "220px",
  paddingInline: "18px",
  borderRadius: v.radius.sm,
  fontSize: "19px",
  fontWeight: 500,
  cursor: "pointer",
  transition: `border-color ${v.motion.fast} ${v.motion.ease}, background ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    "&:hover": {
      background: v.surface.glassHover,
      borderColor: v.edge.hover,
    },
    '&[data-state="open"]': {
      borderColor: v.edge.brass,
      background: v.surface.glassRaised,
    },
    "&:focus-visible": focusRing,
  },
});

export const selectPrefix = style({
  color: v.ink.muted,
  marginRight: "5px",
  fontWeight: 400,
});

export const selectContent = style({
  zIndex: 60,
  minWidth: "var(--radix-select-trigger-width)",
  padding: "7px",
  borderRadius: v.radius.md,
  background: v.surface.popover,
  backdropFilter: v.effect.frostStrong,
  WebkitBackdropFilter: v.effect.frostStrong,
  border: `1px solid ${v.edge.hairline}`,
  boxShadow: `${bevelShadow}, ${v.shadow.popover}`,
  fontFamily: v.font.ui,
});

export const selectItem = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  gap: "12px",
  height: "44px",
  paddingInline: "14px",
  borderRadius: v.radius.sm,
  color: v.ink.secondary,
  fontSize: "18.5px",
  fontWeight: 500,
  cursor: "pointer",
  outline: "none",
  userSelect: "none",
  transition: `background ${v.motion.fast} ${v.motion.ease}, color ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    "&[data-highlighted]": {
      background: "rgba(255, 245, 224, 0.09)",
      color: v.ink.primary,
    },
    '&[data-state="checked"]': {
      color: v.accent.brassDot,
      background: "rgba(226, 188, 114, 0.14)",
    },
  },
});

export const selectDotSlot = style({
  width: "10px",
  height: "10px",
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
});

export const selectDot = style({
  width: "8px",
  height: "8px",
  borderRadius: v.radius.pill,
  background: v.accent.brassDot,
  boxShadow: `0 0 12px ${v.accent.brassGlow}`,
});

/* Popover Confirmation / Card --------------------------------------------- */

export const popoverCard = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  padding: "22px 24px",
  borderRadius: v.radius.lg,
  background: v.surface.popover,
  backdropFilter: v.effect.frostStrong,
  WebkitBackdropFilter: v.effect.frostStrong,
  border: `1px solid ${v.edge.hairline}`,
  boxShadow: `${bevelShadow}, ${v.shadow.popover}`,
  color: v.ink.primary,
  fontFamily: v.font.ui,
});

export const popoverTitle = style({
  margin: 0,
  fontFamily: v.font.display,
  fontSize: "22px",
  fontWeight: 500,
  color: v.ink.primary,
  letterSpacing: "0.005em",
});

export const popoverBody = style({
  margin: 0,
  fontSize: "17.5px",
  lineHeight: 1.48,
  color: v.ink.secondary,
});

export const popoverActions = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: v.space.sm,
});

/* Seat Pills -------------------------------------------------------------- */

export const seatRail = style({
  display: "inline-flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
});

export const seatPill = style({
  ...glassPanelBase,
  appearance: "none",
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  gap: "11px",
  height: "46px",
  padding: "0 16px 0 7px",
  borderRadius: v.radius.pill,
  fontSize: "18px",
  fontWeight: 500,
  cursor: "pointer",
  transition: `border-color ${v.motion.fast} ${v.motion.ease}, background ${v.motion.fast} ${v.motion.ease}, box-shadow ${v.motion.fast} ${v.motion.ease}, transform ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    "&:hover": {
      background: v.surface.glassHover,
      borderColor: v.edge.hover,
    },
    '&[data-active-turn="true"]': {
      borderColor: v.edge.brass,
      background: v.surface.glassRaised,
      boxShadow: `${bevelShadow}, 0 8px 24px rgba(0, 0, 0, 0.46), 0 0 18px rgba(232, 192, 114, 0.22)`,
    },
    '&[data-viewing="true"]': {
      borderColor: v.edge.brassSubtle,
      background: v.surface.glassRaised,
    },
    '&[data-targetable="true"]': {
      borderColor: v.edge.teal,
      boxShadow: v.shadow.tealFocus,
    },
    '&[data-eliminated="true"]': {
      opacity: 0.48,
    },
    "&:focus-visible": focusRing,
  },
});

export const seatTurnUnderline = style({
  position: "absolute",
  left: "20px",
  right: "20px",
  bottom: "-1px",
  height: "2px",
  borderRadius: v.radius.pill,
  background: `linear-gradient(90deg, transparent, ${v.accent.brassDot}, transparent)`,
  boxShadow: `0 0 12px ${v.accent.brassGlow}`,
  pointerEvents: "none",
});

export const seatAvatar = style({
  width: "32px",
  height: "32px",
  borderRadius: v.radius.pill,
  display: "grid",
  placeItems: "center",
  background: "rgba(9, 12, 18, 0.78)",
  border: `1px solid ${v.edge.brassSubtle}`,
  boxShadow: "inset 0 1px 3px rgba(0, 0, 0, 0.65)",
  color: v.ink.secondary,
  fontFamily: v.font.ui,
  fontSize: "14.5px",
  fontWeight: 700,
  letterSpacing: "0.02em",
  flexShrink: 0,
});

export const seatName = style({
  color: v.ink.secondary,
  selectors: {
    [`${seatPill}[data-active-turn="true"] &`]: {
      color: v.accent.brassDot,
      fontWeight: 600,
    },
  },
});

export const seatLife = style({
  marginLeft: "4px",
  color: v.ink.primary,
  fontFamily: v.font.mono,
  fontSize: "17px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
});

/* Floating Mana Pool & Undo Tap (Real Scryfall Symbols) ------------------- */

const orbPulse = keyframes({
  "0%, 100%": { transform: "translateY(0)" },
  "50%": { transform: "translateY(-1.5px)" },
});

export const manaPoolRow = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "14px",
});

export const manaOrb = style({
  position: "relative",
  width: "62px",
  height: "62px",
  borderRadius: v.radius.pill,
  padding: "5px",
  display: "grid",
  placeItems: "center",
  background: "rgba(10, 14, 22, 0.62)",
  backdropFilter: v.effect.frost,
  WebkitBackdropFilter: v.effect.frost,
  border: "1.5px solid rgba(248, 234, 204, 0.34)",
  userSelect: "none",
  animation: `${orbPulse} 3.6s ease-in-out infinite`,
});

export const manaSymbolImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  borderRadius: "50%",
  objectFit: "contain",
  filter: "drop-shadow(0 3px 6px rgba(0, 0, 0, 0.55))",
  pointerEvents: "none",
});

export const manaOrbColor = styleVariants({
  W: {
    borderColor: "rgba(250, 238, 198, 0.72)",
    boxShadow:
      "inset 0 1px 0 rgba(255, 252, 236, 0.45), 0 10px 24px rgba(0, 0, 0, 0.52), 0 0 24px rgba(248, 232, 174, 0.38)",
  },
  U: {
    borderColor: "rgba(140, 206, 255, 0.72)",
    boxShadow:
      "inset 0 1px 0 rgba(212, 240, 255, 0.42), 0 10px 24px rgba(0, 0, 0, 0.52), 0 0 24px rgba(72, 168, 255, 0.44)",
  },
  B: {
    borderColor: "rgba(192, 170, 224, 0.64)",
    boxShadow:
      "inset 0 1px 0 rgba(232, 218, 250, 0.34), 0 10px 24px rgba(0, 0, 0, 0.58), 0 0 24px rgba(146, 114, 196, 0.40)",
  },
  R: {
    borderColor: "rgba(255, 166, 122, 0.76)",
    boxShadow:
      "inset 0 1px 0 rgba(255, 224, 200, 0.42), 0 10px 24px rgba(0, 0, 0, 0.54), 0 0 26px rgba(244, 102, 54, 0.48)",
  },
  G: {
    borderColor: "rgba(136, 224, 164, 0.72)",
    boxShadow:
      "inset 0 1px 0 rgba(216, 255, 228, 0.40), 0 10px 24px rgba(0, 0, 0, 0.52), 0 0 24px rgba(76, 204, 122, 0.42)",
  },
  C: {
    borderColor: "rgba(218, 226, 238, 0.68)",
    boxShadow:
      "inset 0 1px 0 rgba(255, 255, 255, 0.42), 0 10px 24px rgba(0, 0, 0, 0.52), 0 0 22px rgba(202, 214, 232, 0.34)",
  },
});

export const manaCountBadge = style({
  position: "absolute",
  right: "-5px",
  bottom: "-5px",
  minWidth: "26px",
  height: "26px",
  paddingInline: "6px",
  borderRadius: v.radius.pill,
  display: "grid",
  placeItems: "center",
  background: "rgba(9, 12, 18, 0.94)",
  border: `1.5px solid ${v.edge.brass}`,
  boxShadow: "0 4px 12px rgba(0, 0, 0, 0.65)",
  color: v.ink.primary,
  fontFamily: v.font.mono,
  fontSize: "14.5px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
});

export const undoManaButton = style({
  ...glassPanelBase,
  appearance: "none",
  position: "relative",
  width: "54px",
  height: "54px",
  borderRadius: v.radius.pill,
  display: "grid",
  placeItems: "center",
  color: v.accent.brassDot,
  cursor: "pointer",
  marginLeft: "4px",
  transition: `transform ${v.motion.fast} ${v.motion.ease}, border-color ${v.motion.fast} ${v.motion.ease}, background ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    "&:enabled:hover": {
      background: v.surface.glassHover,
      borderColor: v.edge.brass,
      boxShadow: `${bevelShadow}, 0 0 20px ${v.accent.brassGlow}`,
    },
    "&:enabled:active": { transform: "scale(0.94)" },
    "&:focus-visible": focusRing,
    "&:disabled": { opacity: 0.35, cursor: "default" },
  },
});

export const undoKeycap = style({
  position: "absolute",
  right: "-4px",
  bottom: "-4px",
  minWidth: "22px",
  height: "22px",
  paddingInline: "5px",
  borderRadius: "6px",
  display: "grid",
  placeItems: "center",
  background: "rgba(9, 12, 18, 0.94)",
  border: `1px solid ${v.edge.hairline}`,
  color: v.ink.secondary,
  fontFamily: v.font.mono,
  fontSize: "12.5px",
  fontWeight: 600,
});

/* Turn & Phase Dock ------------------------------------------------------- */

export const turnDockWrap = style({
  display: "inline-flex",
  flexDirection: "column",
  alignItems: "flex-end",
  gap: "0",
});

export const turnPill = style({
  ...glassPanelBase,
  display: "inline-flex",
  alignItems: "center",
  gap: "18px",
  height: "58px",
  padding: "0 14px 0 22px",
  borderRadius: v.radius.pill,
});

export const turnLabel = style({
  fontFamily: v.font.display,
  fontSize: "19.5px",
  fontWeight: 500,
  color: v.ink.primary,
  whiteSpace: "nowrap",
  fontVariantNumeric: "tabular-nums",
});

export const phaseRow = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  listStyle: "none",
  margin: 0,
  padding: 0,
});

export const phaseButton = style({
  appearance: "none",
  width: "40px",
  height: "40px",
  borderRadius: v.radius.pill,
  border: "1.5px solid transparent",
  background: "transparent",
  color: v.ink.muted,
  display: "grid",
  placeItems: "center",
  cursor: "pointer",
  transition: `color ${v.motion.fast} ${v.motion.ease}, border-color ${v.motion.fast} ${v.motion.ease}, background ${v.motion.fast} ${v.motion.ease}, box-shadow ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    "&:hover": {
      color: v.ink.primary,
      background: "rgba(255, 248, 232, 0.08)",
    },
    '&[data-active="true"]': {
      color: v.accent.brassDot,
      borderColor: v.edge.brass,
      background: "rgba(226, 188, 114, 0.16)",
      boxShadow: `0 0 16px ${v.accent.brassGlow}`,
    },
    '&[data-stopped="true"]': {
      boxShadow: `inset 0 0 0 1.5px ${v.edge.teal}`,
    },
    "&:focus-visible": focusRing,
  },
});

export const turnActionRow = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  marginTop: "-4px",
  marginRight: "32px",
  position: "relative",
  zIndex: 1,
});

export const turnPrimaryTab = style({
  appearance: "none",
  minWidth: "96px",
  height: "42px",
  paddingInline: "22px",
  borderRadius: v.radius.sm,
  border: `1px solid ${v.edge.brass}`,
  background: `linear-gradient(180deg, ${v.accent.brassTop} 0%, ${v.accent.brassBottom} 100%)`,
  color: v.ink.onBrass,
  fontFamily: v.font.ui,
  fontSize: "18px",
  fontWeight: 700,
  cursor: "pointer",
  boxShadow: `inset 0 1px 0 rgba(255, 253, 244, 0.72), ${v.shadow.brassButton}`,
  transition: `transform ${v.motion.fast} ${v.motion.ease}, background ${v.motion.fast} ${v.motion.ease}, box-shadow ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    "&:enabled:hover": {
      background: `linear-gradient(180deg, ${v.accent.brassHoverTop} 0%, ${v.accent.brassHoverBottom} 100%)`,
    },
    "&:enabled:active": { transform: "scale(0.96)" },
    "&:focus-visible": focusRing,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

/* Borderless Zone Fan Viewer (NO modal header box, NO [X] button!) -------- */

export const zoneBackdrop = style({
  position: "fixed",
  inset: 0,
  zIndex: 50,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "22px",
  overscrollBehavior: "contain",
  outline: "none",
  background: `radial-gradient(ellipse at center, rgba(10, 14, 22, 0.58) 0%, ${v.surface.overlayScrim} 75%)`,
  backdropFilter: "blur(10px)",
  WebkitBackdropFilter: "blur(10px)",
});

export const zoneInlineStage = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "16px",
  padding: "18px 12px 12px",
  width: "100%",
});

export const zoneCaption = style({
  margin: 0,
  fontFamily: v.font.display,
  fontSize: "26px",
  fontWeight: 500,
  letterSpacing: "0.02em",
  color: v.ink.primary,
  textShadow: "0 2px 16px rgba(0, 0, 0, 0.85)",
  userSelect: "none",
});

export const zoneFanArc = style({
  position: "relative",
  width: "100%",
  maxWidth: "620px",
  height: "280px",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  perspective: "1100px",
  overflow: "visible",
  pointerEvents: "none",
});

export const zoneCardButton = style({
  appearance: "none",
  position: "absolute",
  width: "164px",
  aspectRatio: "63 / 88",
  padding: 0,
  borderRadius: "12px",
  border: `1px solid ${v.edge.hairline}`,
  background: "#11151d",
  overflow: "hidden",
  cursor: "pointer",
  pointerEvents: "auto",
  boxShadow: "0 18px 40px rgba(0, 0, 0, 0.68)",
  transition: `transform ${v.motion.base} ${v.motion.ease}, box-shadow ${v.motion.fast} ${v.motion.ease}, border-color ${v.motion.fast} ${v.motion.ease}, opacity ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    '&[data-focused="true"]': {
      borderColor: v.edge.teal,
      boxShadow: `${v.shadow.tealFocus}, 0 24px 48px rgba(0, 0, 0, 0.8)`,
    },
    "&:focus-visible": focusRing,
  },
});

export const zoneCardImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  pointerEvents: "none",
});

export const zoneCardFallback = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  width: "100%",
  height: "100%",
  padding: "14px",
  boxSizing: "border-box",
  textAlign: "center",
  color: v.ink.primary,
  fontFamily: v.font.display,
  fontSize: "15px",
  lineHeight: 1.3,
  background:
    "linear-gradient(160deg, rgba(24, 31, 46, 0.94) 0%, rgba(11, 15, 23, 0.98) 100%)",
});

export const zoneEmpty = style({
  margin: 0,
  fontFamily: v.font.ui,
  fontSize: "17px",
  color: v.ink.secondary,
  textShadow: "0 2px 12px rgba(0, 0, 0, 0.78)",
});

export const zoneScrubWrap = style({
  width: "min(360px, 84vw)",
  paddingInline: "8px",
  marginTop: "4px",
});

export const zoneDots = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  marginTop: "6px",
});

export const zoneDot = style({
  appearance: "none",
  width: "9px",
  height: "9px",
  padding: 0,
  border: 0,
  borderRadius: v.radius.pill,
  background: "rgba(245, 239, 228, 0.28)",
  cursor: "pointer",
  transition: `transform ${v.motion.fast} ${v.motion.ease}, background ${v.motion.fast} ${v.motion.ease}, box-shadow ${v.motion.fast} ${v.motion.ease}`,
  selectors: {
    '&[data-active="true"]': {
      background: v.accent.brassDot,
      transform: "scale(1.25)",
      boxShadow: `0 0 12px ${v.accent.brassGlow}`,
    },
    "&:hover": { background: "rgba(245, 239, 228, 0.58)" },
    "&:focus-visible": focusRing,
  },
});

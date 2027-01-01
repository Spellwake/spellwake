import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import * as progress from "./match-progress.css";

/** A phone on its side. The result and its actions sit side by side. */
const short = "(min-width: 601px) and (max-height: 470px)";
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

/** What stays of the result while the player looks over the board. */
export const panel = style({
  display: "grid",
  gap: t.space.sm,
  width: "280PX",
  maxWidth: "100%",
  boxSizing: "border-box",
  padding: t.space.lg,
  textAlign: "center",
  background: stage.shellBg,
  border: `1PX solid ${stage.shellBorder}`,
  borderRadius: stage.shellRadius,
  boxShadow: t.shadow.panel,
  color: t.ink.primary,
});
export const panelTitle = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
});
export const nextTime = style({
  fontVariantNumeric: "tabular-nums",
  fontSize: t.type.md,
  color: t.ink.secondary,
});
globalStyle(`${panel} > button`, { marginTop: t.space.xs });

const settle = keyframes({
  from: { opacity: 0 },
  to: { opacity: 1 },
});
const bandReveal = keyframes({
  from: { opacity: 0, transform: "translateY(14PX) scale(0.97)" },
  to: { opacity: 1, transform: "translateY(0) scale(1)" },
});
const hairlineSweep = keyframes({
  from: { opacity: 0, transform: "scaleX(0)" },
  to: { opacity: 1, transform: "scaleX(1)" },
});
const crestRise = keyframes({
  from: { opacity: 0, transform: "translateY(14PX) scale(0.84)" },
  to: { opacity: 1, transform: "translateY(0) scale(1)" },
});
const crestDescend = keyframes({
  from: { opacity: 0, transform: "translateY(-12PX) scale(0.94)" },
  to: { opacity: 1, transform: "translateY(0) scale(1)" },
});
const crestBalance = keyframes({
  from: { opacity: 0, transform: "scale(0.88)" },
  to: { opacity: 1, transform: "scale(1)" },
});
const titleRise = keyframes({
  from: { opacity: 0, transform: "translateY(12PX)", letterSpacing: "0.02em" },
  to: { opacity: 1, transform: "translateY(0)", letterSpacing: "-0.025em" },
});
const titleSettle = keyframes({
  from: { opacity: 0, transform: "translateY(-8PX)" },
  to: { opacity: 1, transform: "translateY(0)" },
});
const detailFade = keyframes({
  from: { opacity: 0, transform: "translateY(8PX)" },
  to: { opacity: 1, transform: "translateY(0)" },
});
const auraBreath = keyframes({
  "0%, 100%": { opacity: 0.65, transform: "scale(1)" },
  "50%": { opacity: 0.95, transform: "scale(1.06)" },
});
const modalEnter = keyframes({
  from: { opacity: 0, transform: "translateY(10PX) scale(0.96)" },
  to: { opacity: 1, transform: "translateY(0) scale(1)" },
});

export const scrim = style({
  position: "fixed",
  pointerEvents: "auto",
  inset: 0,
  padding: 0,
  margin: 0,
  width: "100%",
  maxWidth: "none",
  maxHeight: "none",
  height: "100dvh",
  boxSizing: "border-box",
  border: 0,
  color: t.ink.ivory,
  background: `linear-gradient(${t.glass.panel}, ${t.glass.recessed}, ${t.glass.panel}), ${t.glass.recessed}`,
  backdropFilter: t.glass.blurControl,
  overflow: "auto",
  selectors: {
    "&[open]": { display: "grid", placeItems: "safe center" },
    "&[open][data-builder]": {
      placeItems: "stretch",
      gridTemplateRows: "minmax(0, 1fr)",
      backgroundColor: t.glass.elevated,
      backdropFilter: t.glass.blurPanel,
    },
    "&:focus": { outline: "none" },
    "&::backdrop": { background: "transparent" },
    '&[data-outcome="won"]': {
      background: `radial-gradient(ellipse 68% 48% at 50% 48%, color-mix(in srgb, ${t.ink.gold} 18%, transparent), transparent 72%), linear-gradient(${t.glass.panel}, ${t.glass.recessed}, ${t.glass.panel})`,
    },
    '&[data-outcome="lost"]': {
      background: `radial-gradient(ellipse 68% 48% at 50% 48%, color-mix(in srgb, ${t.status.dangerBorder} 18%, transparent), transparent 72%), linear-gradient(${t.glass.panel}, ${t.glass.recessed}, ${t.glass.panel})`,
    },
    '&[data-outcome="draw"]': {
      background: `radial-gradient(ellipse 68% 48% at 50% 48%, color-mix(in srgb, ${t.status.infoInk} 16%, transparent), transparent 72%), linear-gradient(${t.glass.panel}, ${t.glass.recessed}, ${t.glass.panel})`,
    },
  },
  "@media": { [standardMotion]: { animation: `${settle} 240ms ease-out both` } },
});

/** The result over the actions that follow it: a dark chamber, then a lighter pane. */
export const band = style({
  width: "min(680px, calc(100vw - 32PX))",
  boxSizing: "border-box",
  marginBlock: "16PX",
  overflow: "hidden",
  background: stage.shellBg,
  border: `1PX solid ${stage.shellBorder}`,
  borderRadius: stage.shellRadius,
  boxShadow: stage.shellShadow,
  overflowWrap: "anywhere",
  // The outcome's own colour lights the chamber. Text keeps the shared inks.
  selectors: {
    '&[data-outcome="won"]': { color: t.ink.gold },
    '&[data-outcome="lost"]': { color: t.status.dangerInk },
    '&[data-outcome="draw"]': { color: t.status.infoInk },
    '&[data-outcome="no-result"]': { color: t.ink.muted },
  },
  "@media": {
    [standardMotion]: {
      animation: `${bandReveal} 360ms cubic-bezier(0.22, 1, 0.36, 1) both`,
    },
    [short]: {
      width: "min(820px, calc(100vw - 32PX))",
      display: "grid",
      gridTemplateColumns: "minmax(0, 1.1fr) minmax(0, 0.9fr)",
    },
  },
});

export const chamber = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  minWidth: 0,
  padding: "52px 36px 50px",
  textAlign: "center",
  overflow: "hidden",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      bottom: 0,
      left: "4px",
      right: "4px",
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
  "@media": {
    "(max-width: 600px)": { padding: "42px 22px 38px" },
    [short]: {
      padding: "26px 24px",
      selectors: {
        "&::after": {
          top: "4px",
          bottom: "4px",
          left: "auto",
          right: 0,
          width: "1px",
          height: "auto",
          background: dividerTokens.cutY,
        },
      },
    },
  },
});

export const aura = style({
  position: "absolute",
  inset: 0,
  zIndex: -1,
  pointerEvents: "none",
  background: `radial-gradient(ellipse 62% 74% at 50% 34%, ${tint("currentColor", 20)}, ${tint("currentColor", 6)} 52%, transparent 78%)`,
  "@media": {
    [standardMotion]: {
      animation: `${auraBreath} 5.2s ease-in-out infinite`,
    },
  },
});

/** The quieter pane: how long is left, and what to do next. */
export const controls = style({
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "18px",
  minWidth: 0,
  padding: "24px 28px 28px",
  background: stage.controlsBg,
  color: t.ink.primary,
  "@media": {
    "(max-width: 600px)": { padding: "20px 20px 22px" },
    [short]: { padding: "20px 24px" },
  },
});
export const standing = style({
  margin: 0,
  textAlign: "center",
  font: `500 ${t.type.md}/1.35 ${t.font.face}`,
  color: t.ink.secondary,
});

export const crest = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  maxWidth: "430px",
  gap: t.space.lg,
  marginBottom: "4px",
  "::before": {
    content: '""',
    flex: 1,
    height: "1PX",
    transformOrigin: "right center",
    background: `linear-gradient(to right, transparent, ${tint("currentColor", 60)})`,
  },
  "::after": {
    content: '""',
    flex: 1,
    height: "1PX",
    transformOrigin: "left center",
    background: `linear-gradient(to left, transparent, ${tint("currentColor", 60)})`,
  },
});
globalStyle(`${crest}::before, ${crest}::after`, {
  "@media": {
    [standardMotion]: {
      animation: `${hairlineSweep} 520ms cubic-bezier(0.22, 1, 0.36, 1) 120ms both`,
    },
  },
});

export const mark = style({
  width: "min(84px, 17dvh)",
  aspectRatio: "1",
  // Shift the original gold ribbons together, preserving their shading.
  filter: `drop-shadow(0 0 20PX ${tint(t.ink.gold, 42)})`,
  selectors: {
    [`${band}[data-outcome="won"] &`]: {
      "@media": {
        [standardMotion]: {
          animation: `${crestRise} 460ms cubic-bezier(0.22, 1, 0.36, 1) 60ms both`,
        },
      },
    },
    [`${band}[data-outcome="lost"] &`]: {
      filter: `hue-rotate(-38deg) saturate(0.95) drop-shadow(0 0 20PX ${tint(t.status.dangerInk, 42)})`,
      "@media": {
        [standardMotion]: {
          animation: `${crestDescend} 520ms cubic-bezier(0.22, 1, 0.36, 1) 80ms both`,
        },
      },
    },
    [`${band}[data-outcome="draw"] &`]: {
      filter: `hue-rotate(178deg) saturate(1.1) drop-shadow(0 0 20PX ${tint(t.status.infoInk, 42)})`,
      "@media": {
        [standardMotion]: {
          animation: `${crestBalance} 480ms cubic-bezier(0.22, 1, 0.36, 1) 80ms both`,
        },
      },
    },
    [`${band}[data-outcome="no-result"] &`]: {
      filter: "grayscale(1) brightness(1.55)",
    },
  },
});

export const bandTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 calc(${t.type.hero} * 1.75)/1.1 ${t.font.display}`,
  letterSpacing: "-0.025em",
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
  "@media": { [short]: { fontSize: `calc(${t.type.hero} * 1.25)` } },
  selectors: {
    [`${band}[data-outcome="won"] &`]: {
      color: t.ink.goldBright,
      "@media": {
        [standardMotion]: {
          animation: `${titleRise} 500ms cubic-bezier(0.22, 1, 0.36, 1) 140ms both`,
        },
      },
    },
    [`${band}[data-outcome="lost"] &`]: {
      "@media": {
        [standardMotion]: {
          animation: `${titleSettle} 520ms cubic-bezier(0.22, 1, 0.36, 1) 160ms both`,
        },
      },
    },
    [`${band}[data-outcome="draw"] &`]: {
      "@media": {
        [standardMotion]: {
          animation: `${detailFade} 480ms cubic-bezier(0.22, 1, 0.36, 1) 150ms both`,
        },
      },
    },
  },
});

export const series = style({
  color: t.ink.primary,
  margin: 0,
  font: `500 ${t.type.lg}/1.35 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  "@media": {
    [standardMotion]: {
      animation: `${detailFade} 420ms cubic-bezier(0.22, 1, 0.36, 1) 240ms both`,
    },
  },
});

export const reason = style({
  margin: 0,
  font: `400 ${t.type.md}/1.4 ${t.font.face}`,
  color: t.ink.secondary,
  textWrap: "balance",
  "@media": {
    [standardMotion]: {
      animation: `${detailFade} 420ms cubic-bezier(0.22, 1, 0.36, 1) 280ms both`,
    },
  },
});

export const bandActions = style([
  progress.actions,
  {
    "@media": {
      [standardMotion]: {
        animation: `${detailFade} 420ms cubic-bezier(0.22, 1, 0.36, 1) 340ms both`,
      },
    },
  },
]);

/* --- Ceremonial Concede Modal --- */
export const concedeBackdrop = style({
  position: "fixed",
  inset: 0,
  margin: 0,
  padding: t.space.lg,
  width: "100%",
  height: "100dvh",
  maxWidth: "none",
  maxHeight: "none",
  border: 0,
  boxSizing: "border-box",
  background: `radial-gradient(ellipse 56% 42% at 50% 48%, color-mix(in srgb, ${t.status.dangerBorder} 16%, transparent), transparent 72%), ${t.glass.recessed}`,
  backdropFilter: t.glass.blurPanel,
  color: t.ink.ivory,
  selectors: {
    "&[open]": { display: "grid", placeItems: "center" },
    "&::backdrop": { background: "transparent" },
    "&:focus": { outline: "none" },
  },
  "@media": { [standardMotion]: { animation: `${settle} 180ms ease-out both` } },
});

export const concedeCard = style({
  position: "relative",
  width: "min(92vw, 430PX)",
  boxSizing: "border-box",
  padding: `${t.space.xl} ${t.space.xl} ${t.space.lg}`,
  borderRadius: stage.shellRadius,
  background: `radial-gradient(ellipse 80% 62% at 50% 0%, ${tint(t.status.dangerInk, 12)}, transparent 74%), ${stage.shellBg}`,
  border: `1PX solid ${stage.shellBorder}`,
  boxShadow: stage.shellShadow,
  display: "grid",
  justifyItems: "center",
  textAlign: "center",
  gap: t.space.md,
  overflow: "hidden",
  "@media": {
    [standardMotion]: {
      animation: `${modalEnter} 260ms cubic-bezier(0.22, 1, 0.36, 1) both`,
    },
  },
});

export const concedeCrest = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  gap: t.space.md,
  color: t.status.dangerInk,
  "::before": {
    content: '""',
    flex: 1,
    height: "1PX",
    background: `linear-gradient(to right, transparent, color-mix(in srgb, ${t.status.dangerBorder} 68%, transparent))`,
  },
  "::after": {
    content: '""',
    flex: 1,
    height: "1PX",
    background: `linear-gradient(to left, transparent, color-mix(in srgb, ${t.status.dangerBorder} 68%, transparent))`,
  },
});

export const concedeMedallion = style({
  width: "46PX",
  height: "46PX",
  borderRadius: t.radius.pill,
  display: "grid",
  placeItems: "center",
  color: t.status.dangerInk,
  background: `radial-gradient(circle at 50% 35%, color-mix(in srgb, ${t.status.dangerBorder} 28%, transparent), ${t.glass.control})`,
  border: `1PX solid color-mix(in srgb, ${t.status.dangerBorder} 58%, transparent)`,
  boxShadow: `0 0 22PX color-mix(in srgb, ${t.status.dangerBorder} 34%, transparent)`,
});

export const concedeTitle = style({
  margin: 0,
  font: `500 ${t.type.hero}/1.15 ${t.font.display}`,
  color: t.ink.ivory,
  letterSpacing: "-0.015em",
});

export const concedeBody = style({
  margin: 0,
  maxWidth: "34ch",
  font: `400 ${t.type.md}/1.5 ${t.font.face}`,
  color: t.ink.secondary,
});

export const concedeActions = style({
  width: "100%",
  display: "grid",
  gridTemplateColumns: "1fr 1fr",
  gap: t.space.sm,
  marginTop: t.space.xs,
});

export const concedeDangerBtn = style({
  background: `linear-gradient(180deg, color-mix(in srgb, ${t.status.dangerBorder} 52%, ${t.glass.control}), color-mix(in srgb, ${t.status.dangerBorder} 36%, ${t.glass.panel}))`,
  borderColor: `color-mix(in srgb, ${t.status.dangerInk} 48%, transparent)`,
  color: t.ink.ivory,
  selectors: {
    "&:hover:not(:disabled)": {
      background: `linear-gradient(180deg, color-mix(in srgb, ${t.status.dangerBorder} 68%, ${t.glass.control}), color-mix(in srgb, ${t.status.dangerBorder} 48%, ${t.glass.panel}))`,
      borderColor: t.status.dangerInk,
    },
  },
});

// The full builder lives inside the result dialog instead of the application shell.
globalStyle(`${scrim}[data-builder] [data-frame="task-header"]`, {
  "@media": { "(max-width: 760px)": { flexWrap: "wrap", rowGap: t.space.sm } },
});
globalStyle(`${scrim}[data-builder] [data-frame="task-header"] > div:last-child`, {
  "@media": { "(max-width: 760px)": {
    width: "100%", justifyContent: "flex-end", flexWrap: "wrap", gap: t.space.sm,
  } },
});

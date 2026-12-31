import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { glassEdge, navigationGlass } from "../../components/shell/glass.css";
import * as progress from "./match-progress.css";

export const panel = style({
  ...navigationGlass,
  display: "grid",
  gap: t.space.md,
  width: "280PX",
  maxWidth: "100%",
  boxSizing: "border-box",
  padding: t.space.lg,
  textAlign: "center",
  border: `1PX solid ${glassEdge}`,
  borderRadius: t.radius.xl,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
});
export const panelTitle = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
});
export const nextTime = style({
  fontVariantNumeric: "tabular-nums",
  fontSize: t.type.lg,
  color: t.ink.secondary,
});

const settle = keyframes({
  from: { opacity: 0 },
  to: { opacity: 1 },
});
const bandReveal = keyframes({
  from: { opacity: 0, transform: "scaleY(0.94)" },
  to: { opacity: 1, transform: "scaleY(1)" },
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
    "&[open]": { display: "grid", alignItems: "center" },
    "&[open][data-builder]": {
      alignItems: "stretch",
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

export const band = style({
  position: "relative",
  display: "grid",
  justifyItems: "center",
  textAlign: "center",
  gap: "1.6dvh",
  padding: "5.5dvh 2vw 7dvh",
  isolation: "isolate",
  background: `linear-gradient(90deg, transparent, ${t.glass.panel} 22% 78%, transparent)`,
  selectors: {
    '&::before': {
      content: '""',
      position: "absolute",
      left: "12%",
      right: "12%",
      top: 0,
      height: "1PX",
      background: "linear-gradient(90deg, transparent, currentColor 35% 65%, transparent)",
      opacity: 0.45,
    },
    '&::after': {
      content: '""',
      position: "absolute",
      left: "12%",
      right: "12%",
      bottom: 0,
      height: "1PX",
      background: "linear-gradient(90deg, transparent, currentColor 35% 65%, transparent)",
      opacity: 0.45,
    },
    '&[data-outcome="won"]': { color: t.ink.goldBright },
    '&[data-outcome="lost"]': { color: t.status.dangerInk },
    '&[data-outcome="draw"]': { color: t.status.infoInk },
    '&[data-outcome="no-result"]': { color: t.ink.secondary },
  },
  overflowWrap: "anywhere",
  "@media": {
    [standardMotion]: {
      animation: `${bandReveal} 360ms cubic-bezier(0.22, 1, 0.36, 1) both`,
    },
  },
});

export const aura = style({
  position: "absolute",
  inset: "-22% 18%",
  zIndex: -1,
  pointerEvents: "none",
  background: `radial-gradient(ellipse 52% 52% at 50% 42%, color-mix(in srgb, currentColor 24%, transparent), transparent 72%)`,
  "@media": {
    [standardMotion]: {
      animation: `${auraBreath} 5.2s ease-in-out infinite`,
    },
  },
});

export const crest = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "min(76vw, 580PX)",
  gap: t.space.lg,
  "::before": {
    content: '""',
    flex: 1,
    height: "1PX",
    transformOrigin: "right center",
    background: "linear-gradient(to right, transparent, currentColor)",
  },
  "::after": {
    content: '""',
    flex: 1,
    height: "1PX",
    transformOrigin: "left center",
    background: "linear-gradient(to left, transparent, currentColor)",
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
  width: "min(14vw, 10dvh, 92PX)",
  aspectRatio: "1",
  // Shift the original gold ribbons together, preserving their shading.
  filter: `drop-shadow(0 0 24PX ${t.chrome.selectedBorder})`,
  selectors: {
    [`${band}[data-outcome="won"] &`]: {
      "@media": {
        [standardMotion]: {
          animation: `${crestRise} 460ms cubic-bezier(0.22, 1, 0.36, 1) 60ms both`,
        },
      },
    },
    [`${band}[data-outcome="lost"] &`]: {
      filter: `hue-rotate(-42deg) saturate(1.5) drop-shadow(0 0 24PX ${t.status.dangerInk})`,
      "@media": {
        [standardMotion]: {
          animation: `${crestDescend} 520ms cubic-bezier(0.22, 1, 0.36, 1) 80ms both`,
        },
      },
    },
    [`${band}[data-outcome="draw"] &`]: {
      filter: `hue-rotate(178deg) saturate(1.4) drop-shadow(0 0 24PX ${t.status.infoInk})`,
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
  font: `500 min(10vw, 9.2dvh, calc(${t.type.hero} * 3.2))/1.12 ${t.font.display}`,
  letterSpacing: "-0.025em",
  textShadow: `0 6PX 32PX color-mix(in srgb, currentColor 28%, transparent)`,
  selectors: {
    [`${band}[data-outcome="won"] &`]: {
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
  color: t.ink.ivory,
  margin: 0,
  font: `500 clamp(${t.type.lg}, 2.8dvh, ${t.type.hero})/1.4 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  "@media": {
    [standardMotion]: {
      animation: `${detailFade} 420ms cubic-bezier(0.22, 1, 0.36, 1) 240ms both`,
    },
  },
});

export const reason = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.25 ${t.font.face}`,
  color: t.ink.secondary,
  "@media": {
    [standardMotion]: {
      animation: `${detailFade} 420ms cubic-bezier(0.22, 1, 0.36, 1) 280ms both`,
    },
  },
});

export const bandActions = style([
  progress.actions,
  {
    marginTop: "2.25dvh",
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
  borderRadius: t.radius.xl,
  background: `linear-gradient(180deg, color-mix(in srgb, ${t.status.dangerBorder} 14%, ${t.glass.elevated}), ${t.glass.panel} 52%)`,
  border: `1PX solid color-mix(in srgb, ${t.status.dangerBorder} 42%, ${t.glass.border})`,
  boxShadow: t.shadow.modal,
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
  font: `600 ${t.type.hero}/1.15 ${t.font.display}`,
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

import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import * as progress from "./match-progress.css";

export const panel = style({
  display: "grid",
  gap: t.space.md,
  padding: t.space.lg,
  textAlign: "center",
  background: t.glass.panel,
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.radius.lg,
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

const settle = keyframes({ from: { opacity: 0 }, to: { opacity: 1 } });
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
  overflow: "auto",
  selectors: {
    "&[open]": { display: "grid", alignItems: "center" },
    "&[open][data-builder]": { alignItems: "stretch", gridTemplateRows: "minmax(0, 1fr)", backgroundColor: t.glass.elevated, backdropFilter: t.glass.blurPanel },
    "&:focus": { outline: "none" },
    "&::backdrop": { background: "transparent" },
  },
  "@media": { [standardMotion]: { animation: `${settle} 180ms ease-out` } },
});

export const band = style({
  display: "grid",
  justifyItems: "center",
  textAlign: "center",
  gap: "1.5dvh",
  padding: "5dvh 2vw 7dvh",
  background: `linear-gradient(90deg, transparent, ${t.glass.panel} 28% 72%, transparent)`,
  selectors: {
    '&[data-outcome="won"]': { color: t.ink.goldBright },
    '&[data-outcome="lost"]': { color: t.status.dangerInk },
    '&[data-outcome="draw"]': { color: t.status.infoInk },
    '&[data-outcome="no-result"]': { color: t.ink.secondary },
  },
  overflowWrap: "anywhere",
});
export const crest = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  width: "min(76vw, 580PX)",
  gap: t.space.lg,
  "::before": { content: '""', flex: 1, height: "1px", background: "linear-gradient(to right, transparent, currentColor)" },
  "::after": { content: '""', flex: 1, height: "1px", background: "linear-gradient(to left, transparent, currentColor)" },
});
export const mark = style({
  width: "min(14vw, 10dvh, 92PX)",
  aspectRatio: "1",
  // Shift the original gold ribbons together, preserving their shading.
  filter: `drop-shadow(0 0 22px ${t.chrome.selectedBorder})`,
  selectors: {
    [`${band}[data-outcome="lost"] &`]: {
      filter: `hue-rotate(-42deg) saturate(1.5) drop-shadow(0 0 22px ${t.status.dangerInk})`,
    },
    [`${band}[data-outcome="draw"] &`]: {
      filter: `hue-rotate(178deg) saturate(1.4) drop-shadow(0 0 22px ${t.status.infoInk})`,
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
});
export const series = style({
  color: t.ink.ivory,
  margin: 0,
  font: `500 clamp(${t.type.lg}, 2.8dvh, ${t.type.hero})/1.4 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});
export const reason = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.25 ${t.font.face}`,
  color: t.ink.secondary,
});
export const bandActions = style([progress.actions, { marginTop: "2.25dvh" }]);

// The full builder lives inside the result dialog instead of the application shell.
globalStyle(`${scrim}[data-builder] [data-frame="task-header"]`, {
  "@media": { "(max-width: 760px)": { flexWrap: "wrap", rowGap: t.space.sm } },
});
globalStyle(`${scrim}[data-builder] [data-frame="task-header"] > div:last-child`, {
  "@media": { "(max-width: 760px)": {
    width: "100%", justifyContent: "flex-end", flexWrap: "wrap", gap: t.space.sm,
  } },
});

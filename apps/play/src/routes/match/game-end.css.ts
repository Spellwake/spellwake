import { keyframes, style } from "@vanilla-extract/css";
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
  padding: "6dvh 1vw 5dvh",
  background: t.glass.panel,
  borderBlock: `1px solid ${t.glass.border}`,
  boxShadow: t.shadow.panel,
  overflowWrap: "anywhere",
});
export const bandTitle = style({
  margin: 0,
  font: `500 min(10vw, 9.2dvh, calc(${t.type.hero} * 3.2))/1.12 ${t.font.display}`,
  selectors: { [`${band}[data-outcome="won"] &`]: { color: t.ink.goldBright } },
});
export const series = style({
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

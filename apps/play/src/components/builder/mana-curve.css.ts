import { style, styleVariants } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../shell/glass.css";
import { shellTokens } from "../shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const NARROW_DOCK = "curve-dock (inline-size < 33rem)";
const TIGHT_DOCK = "curve-dock (inline-size < 25rem)";
const arrive = cssEase(m.ease.arrive);

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "-2px",
} as const;

export const dock = style({
  containerName: "curve-dock",
  containerType: "inline-size",
  position: "relative",
  flexShrink: 0,
  background: t.glass.panel,
  borderTop: `1px solid ${t.glass.divider}`,
});

export const summaryRow = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  minHeight: "46px",
  paddingRight: "14px",
  transition: "background-color 140ms ease",
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
  selectors: {
    "&:hover": { background: t.chrome.hover },
  },
});

export const summaryTrigger = style({
  appearance: "none",
  flex: 1,
  minWidth: 0,
  minHeight: "46px",
  padding: "0 4px 0 18px",
  border: 0,
  background: "transparent",
  color: t.ink.primary,
  display: "flex",
  alignItems: "center",
  gap: "12px",
  cursor: "pointer",
  textAlign: "left",
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
  selectors: {
    "&:focus-visible": focus,
  },
});

export const sparkline = style({
  display: "inline-flex",
  alignItems: "flex-end",
  gap: "3px",
  height: "20px",
  paddingBottom: "2px",
  borderBottom: `1px solid ${t.glass.border}`,
  flexShrink: 0,
});

export const sparkBar = style({
  width: "5px",
  borderRadius: "2px 2px 0 0", /* token-allow: micro histogram sparkline bar */
  background: "linear-gradient(180deg, #ecd098, #a98a59)", /* token-allow: brushed gold sparkline bar */
  minHeight: "2px",
  "@media": {
    [standardMotion]: { transition: `height ${m.duration.settle}s ${arrive}` },
  },
  selectors: {
    '&[data-empty="true"]': {
      background: t.glass.border,
    },
  },
});

export const title = style({
  fontFamily: shellTokens.serif,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1,
  color: t.ink.ivory,
  letterSpacing: "0.01em",
  whiteSpace: "nowrap",
  flexShrink: 0,
});

export const summaryStats = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  overflow: "hidden",
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
  whiteSpace: "nowrap",
});

export const statPair = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "6px",
});

export const summaryEmphasis = style({
  color: t.ink.primary,
  fontWeight: 600,
});

export const statSecondary = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "12px",
  "@container": {
    [TIGHT_DOCK]: { display: "none" },
  },
});

export const dotSep = style({
  width: "3px",
  height: "3px",
  borderRadius: t.radius.pill,
  background: t.glass.border,
  flexShrink: 0,
});

export const summaryRight = style({
  marginLeft: "auto",
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  flexShrink: 0,
});

export const miniPipTrack = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "10px",
  "@container": {
    [NARROW_DOCK]: { display: "none" },
  },
  selectors: {
    '&[data-dense="true"]': {
      gap: "7px",
    },
  },
});

export const miniPipItem = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  selectors: {
    [`${miniPipTrack}[data-dense="true"] &`]: {
      gap: "3px",
    },
  },
});

export const miniPipImg = style({
  width: "14px",
  height: "14px",
  display: "block",
});

export const chevronBadge = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "26px",
  height: "26px",
  padding: 0,
  borderRadius: t.radius.sm,
  color: t.ink.secondary,
  background: t.glass.recessed,
  border: `1px solid ${t.glass.border}`,
  cursor: "pointer",
  flexShrink: 0,
  transition:
    "color 140ms ease, border-color 140ms ease, background-color 140ms ease",
  selectors: {
    [`${summaryRow}:hover &`]: {
      color: t.ink.primary,
      background: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
    },
  },
});

export const legend = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "12px",
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  "@container": {
    [TIGHT_DOCK]: { display: "none" },
  },
});

export const legendItem = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
});

export const swatch = style({
  width: "9px",
  height: "9px",
  borderRadius: "2px", /* token-allow: micro legend swatch */
  flexShrink: 0,
});

export const swatchCreatures = style({
  background: "linear-gradient(180deg, #eed29a, #b69052)", /* token-allow: brushed gold creatures legend swatch */
});

export const swatchSpells = style({
  background: "linear-gradient(180deg, #9fb0c7, #64748b)", /* token-allow: slate non-creatures legend swatch */
});

export const filterHint = style({
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 400,
  lineHeight: 1,
  color: t.ink.quiet,
  whiteSpace: "nowrap",
  "@container": {
    [NARROW_DOCK]: { display: "none" },
  },
});

export const clearFilterBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  height: "26px",
  padding: "0 10px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.color.goldEdge}`,
  background: t.chrome.selected,
  color: t.ink.goldBright,
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  flexShrink: 0,
  transition: "background-color 140ms ease, border-color 140ms ease",
  selectors: {
    "&:hover": {
      background: t.color.emphasis,
      borderColor: t.ink.goldBright,
    },
    "&:focus-visible": focus,
  },
});

export const bodyCollapse = style({
  overflow: "hidden",
});

export const body = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1.45fr) 1px minmax(236px, 1fr)",
  gap: "16px",
  padding: "4px 18px 14px",
  alignItems: "stretch",
  "@container": {
    [NARROW_DOCK]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "12px",
      padding: "4px 14px 14px",
    },
  },
});

export const divider = style({
  background: `linear-gradient(180deg, transparent, ${t.glass.border} 15%, ${t.glass.border} 85%, transparent)`,
  "@container": {
    [NARROW_DOCK]: {
      height: "1px",
      background: `linear-gradient(90deg, transparent, ${t.glass.border} 12%, ${t.glass.border} 88%, transparent)`,
    },
  },
});

export const histogramPane = style({
  display: "flex",
  flexDirection: "column",
  justifyContent: "flex-end",
  minWidth: 0,
});

export const histogram = style({
  display: "grid",
  gridTemplateColumns: "repeat(6, minmax(0, 1fr))",
  gap: "8px",
  height: "108px",
  alignItems: "end",
  paddingTop: "4px",
});

export const bucketBtn = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  padding: 0,
  height: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "5px",
  cursor: "pointer",
  borderRadius: t.radius.sm,
  transition: "opacity 140ms ease",
  selectors: {
    "&:focus-visible": focus,
    "&:disabled": {
      cursor: "default",
    },
    '&[data-dim="true"]': {
      opacity: 0.36,
    },
  },
});

export const barTrack = style({
  width: "100%",
  height: "86px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-end",
  padding: "0 3px",
  borderBottom: `1px solid ${t.glass.border}`,
});

export const bucketCount = style({
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  marginBottom: "4px",
  selectors: {
    '&[data-zero="true"]': {
      color: t.ink.quiet,
    },
  },
});

export const barStack = style({
  width: "100%",
  maxWidth: "38px",
  display: "flex",
  flexDirection: "column-reverse",
  borderRadius: "4px 4px 1px 1px", /* token-allow: histogram bar corner geometry */
  overflow: "hidden",
  background: t.glass.recessed,
  "@media": {
    [standardMotion]: {
      transition: `height ${m.duration.settle}s ${arrive}, box-shadow 140ms ease, filter 140ms ease`,
    },
  },
  selectors: {
    [`${bucketBtn}:hover:not(:disabled) &`]: {
      filter: "brightness(1.12)",
    },
    [`${bucketBtn}[data-active="true"] &`]: {
      boxShadow:
        "0 0 0 1.5px rgba(245, 223, 176, 0.85), 0 0 14px rgba(215, 183, 124, 0.32)", /* token-allow: active gold bucket ring */
    },
  },
});

export const barSegCreatures = style({
  width: "100%",
  background: "linear-gradient(180deg, #ebd099 0%, #b58f52 100%)", /* token-allow: brushed gold creatures segment */
  "@media": {
    [standardMotion]: { transition: `height ${m.duration.settle}s ${arrive}` },
  },
});

export const barSegNonCreatures = style({
  width: "100%",
  background: "linear-gradient(180deg, #9db0c9 0%, #65758c 100%)", /* token-allow: slate non-creatures segment */
  "@media": {
    [standardMotion]: { transition: `height ${m.duration.settle}s ${arrive}` },
  },
});

export const barZeroRule = style({
  width: "100%",
  maxWidth: "38px",
  height: "2px",
  background: t.glass.divider,
});

export const bucketLabel = style({
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
  selectors: {
    [`${bucketBtn}[data-active="true"] &`]: {
      color: t.ink.goldBright,
    },
  },
});

export const statsPane = style({
  display: "flex",
  flexDirection: "column",
  justifyContent: "space-between",
  gap: "12px",
  minWidth: 0,
});

export const kpiGrid = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "7px",
});

export const kpiCell = style({
  padding: "7px 9px",
  borderRadius: t.radius.sm,
  background: t.glass.recessed,
  border: `1px solid ${t.glass.divider}`,
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  minWidth: 0,
});

export const kpiLabel = style({
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1,
  textTransform: "uppercase",
  letterSpacing: "0.04em",
  color: t.ink.quiet,
  whiteSpace: "nowrap",
});

export const kpiValue = style({
  fontFamily: shellTokens.serif,
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1.1,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
});

export const pipsSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "7px",
});

export const pipsHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1,
  textTransform: "uppercase",
  letterSpacing: "0.04em",
  color: t.ink.quiet,
});

export const pipEmptyNote = style({
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  color: t.ink.quiet,
});

export const pipsList = style({
  display: "flex",
  flexDirection: "column",
  gap: "7px",
});

export const pipsGridCompact = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "7px 12px",
});

export const pipRow = style({
  display: "grid",
  gridTemplateColumns: "16px minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
});

export const pipRowCompact = style({
  display: "grid",
  gridTemplateColumns: "15px minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "6px",
  minWidth: 0,
});

export const pipImg = style({
  width: "16px",
  height: "16px",
  display: "block",
});

export const pipTrack = style({
  height: "7px",
  borderRadius: t.radius.pill,
  background: t.glass.recessed,
  border: `1px solid ${t.glass.divider}`,
  overflow: "hidden",
});

export const pipFillBase = style({
  height: "100%",
  borderRadius: t.radius.pill,
  "@media": {
    [standardMotion]: { transition: `width ${m.duration.settle}s ${arrive}` },
  },
});

export const pipFillByColor = styleVariants({
  W: { background: "linear-gradient(90deg, #cfc5a6, #f2ebd4)" }, /* token-allow: MTG White mana pip bar */
  U: { background: "linear-gradient(90deg, #356c9c, #68a6db)" }, /* token-allow: MTG Blue mana pip bar */
  B: { background: "linear-gradient(90deg, #6b5b7a, #9d89b3)" }, /* token-allow: MTG Black mana pip bar */
  R: { background: "linear-gradient(90deg, #b84a39, #e3795e)" }, /* token-allow: MTG Red mana pip bar */
  G: { background: "linear-gradient(90deg, #3b7c54, #66b582)" }, /* token-allow: MTG Green mana pip bar */
  C: { background: "linear-gradient(90deg, #7c8491, #b3bbc7)" }, /* token-allow: MTG Colorless mana pip bar */
});

export const pipCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "5px",
  textAlign: "right",
  fontFamily: shellTokens.sans,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.secondary,
  whiteSpace: "nowrap",
});

export const pipPercent = style({
  color: t.ink.muted,
  fontWeight: 500,
});

/** Applied to BuilderListPane's scroll area when the bottom curve dock is visible. */
export const scrollWithCurve = style({
  paddingBottom: "22px",
  WebkitMaskImage:
    "linear-gradient(180deg, #000 0%, #000 calc(100% - 16px), transparent 100%)",
  maskImage:
    "linear-gradient(180deg, #000 0%, #000 calc(100% - 16px), transparent 100%)",
});

/** Curve-bucket highlight / dim states for BuilderListPane rows (List view). */
export const curveRow = style({
  selectors: {
    '&[data-curve-match="true"]': {
      background: "rgba(215, 183, 124, 0.12)", /* token-allow: brushed gold curve bucket highlight */
      boxShadow: "inset 0 0 0 1px rgba(215, 183, 124, 0.56)", /* token-allow: brushed gold curve bucket highlight ring */
    },
    '&[data-curve-match="true"][data-selected="true"]': {
      background: "rgba(242, 200, 117, 0.16)", /* token-allow: selected and curve matched gold row */
      boxShadow:
        "inset 0 0 0 1.5px rgba(242, 222, 176, 0.84), 0 4px 16px rgba(242, 200, 117, 0.14)", /* token-allow: selected and curve matched gold ring */
    },
    '&[data-curve-dim="true"]': {
      opacity: 0.3,
    },
    '&[data-curve-dim="true"][data-selected="true"]': {
      opacity: 0.62,
    },
  },
});

/** Curve-bucket highlight / dim states for BuilderListPane stack cards (Cards view). */
export const curveStackCard = style({
  selectors: {
    '&[data-curve-match="true"]': {
      boxShadow:
        "0 0 0 2px rgba(242, 222, 176, 0.85), 0 8px 22px rgba(0, 0, 0, 0.55)", /* token-allow: brushed gold curve highlight on card stack */
    },
    '&[data-curve-dim="true"]': {
      filter: "brightness(0.32) saturate(0.35)",
    },
    '&[data-curve-dim="true"][data-selected="true"]': {
      filter: "brightness(0.68) saturate(0.72)",
    },
  },
});

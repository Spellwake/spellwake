import {
  createGlobalTheme,
  globalStyle,
  keyframes,
  style,
} from "@vanilla-extract/css";

import {
  standardMotion,
  feedbackTransition,
  settleTransition,
} from "./control-motion";

/**
 * Unified Obsidian Glass & Sculpted Gold control tokens for @spellwake/ui.
 *
 * Calibrated for Spellwake's design-pixel scale (apps/play maps px -> rem at
 * ~0.77x on 1440px desktop), keeping every button, input, and label generous
 * and crisp rather than cramped. Consolidated to exactly 3 font families:
 * Lora (display), Inter (UI), and JetBrains Mono (numeric/keycaps).
 */
export const controlTokens = createGlobalTheme(":root", {
  color: {
    ink: "#f7f1e6",
    muted: "#bfb7a9",
    hint: "#9b9488",
    gold: "#f4da98",
    edge: "rgba(248, 234, 204, 0.20)",
    fieldEdge: "rgba(248, 234, 204, 0.18)",
    formEdge: "rgba(248, 234, 204, 0.24)",
    goldEdge: "rgba(232, 196, 122, 0.82)",
    field: "rgba(7, 10, 17, 0.54)",
    surface:
      "linear-gradient(180deg, rgba(16, 22, 34, 0.56) 0%, rgba(9, 13, 21, 0.48) 100%)",
    emphasis: "rgba(226, 188, 114, 0.18)",
    menu: "linear-gradient(180deg, rgba(18, 24, 36, 0.86) 0%, rgba(10, 14, 22, 0.90) 100%)",
    highlight: "rgba(255, 246, 224, 0.10)",
    hover:
      "linear-gradient(180deg, rgba(32, 41, 58, 0.74) 0%, rgba(18, 24, 36, 0.66) 100%)",
    focus: "#f4da98",
    headerEdge: "rgba(248, 234, 204, 0.24)",
    headerFill:
      "linear-gradient(180deg, rgba(20, 26, 38, 0.58) 0%, rgba(11, 15, 24, 0.52) 100%)",
    headerField: "rgba(8, 12, 20, 0.56)",
    primaryFill: "linear-gradient(180deg, #fae5b2 0%, #c49648 100%)",
  },
  font: {
    face: '"Inter", system-ui, -apple-system, sans-serif',
    display: '"Lora", Georgia, serif',
    mono: '"JetBrains Mono", ui-monospace, monospace',
    size: "19px",
    small: "17px",
    hint: "15px",
  },
  size: {
    control: "50px",
    compact: "44px",
    compactAction: "40px",
    radius: "10px",
    icon: "20px",
    row: "44px",
  },
  space: { xs: "6px", sm: "10px", md: "16px", lg: "22px", xl: "28px" },
  preference: {
    fill: "linear-gradient(90deg, #c49648, #fae5b2)",
    rail: "rgba(248, 234, 204, 0.18)",
    cropRail: "rgba(248, 234, 204, 0.16)",
    thumb: "linear-gradient(180deg, #fff0c9, #c49648)",
    thumbEdge: "rgba(255, 250, 234, 0.88)",
    on: "rgba(226, 188, 114, 0.72)",
    off: "rgba(248, 234, 204, 0.18)",
    offThumb: "#dcd4c4",
    offEdge: "rgba(248, 234, 204, 0.30)",
    cropEdge: "rgba(248, 234, 204, 0.24)",
    cropSurface: "rgba(12, 16, 24, 0.58)",
    optionInk: "#f7f1e6",
    thumbHalo: "0 0 14px rgba(232, 192, 114, 0.44)",
    railHeight: "7px",
    railThumb: "22px",
    cropHeight: "6px",
    cropThumb: "20px",
    switchWidth: "54px",
    switchHeight: "30px",
    switchThumb: "22px",
    switchInset: "4px",
    radioSize: "24px",
    radioDot: "11px",
    optionGap: "16px",
    radioGap: "14px",
    adjustButton: "38px",
    adjustRadius: "8px",
    adjustGap: "14px",
    sliderHit: "38px",
    pill: "999px",
    thin: "1px",
    focusGap: "2px",
  },
  ring: {
    line: "2px",
    offset: "2px",
    glow: "0 0 0 1px rgba(232, 192, 114, 0.40), 0 0 18px rgba(232, 192, 114, 0.24)",
  },
  effect: { backdrop: "blur(14px) saturate(160%)" },
});

const t = controlTokens;
const topBevel =
  "inset 0 1px 0 rgba(255, 248, 228, 0.22), inset 0 -1px 0 rgba(0, 0, 0, 0.44)";
const focus = {
  outline: `${t.ring.line} solid ${t.color.focus}`,
  outlineOffset: t.ring.offset,
};

const base = style({
  boxSizing: "border-box",
  minWidth: 0,
  height: t.size.control,
  WebkitFontSmoothing: "antialiased",
  fontFamily: t.font.face,
  fontSize: t.font.size,
  fontWeight: 500,
  lineHeight: 1.15,
  background: t.color.surface,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  color: t.color.ink,
  border: `1px solid ${t.color.edge}`,
  borderRadius: t.size.radius,
  boxShadow: `${topBevel}, 0 10px 26px rgba(0, 0, 0, 0.40)`,
});

export const button = style([
  base,
  {
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    gap: t.space.sm,
    paddingInline: t.space.lg,
    cursor: "pointer",
    letterSpacing: "0.01em",
    "@media": {
      [standardMotion]: {
        transition: `transform ${feedbackTransition}, background ${feedbackTransition}, border-color ${feedbackTransition}, box-shadow ${feedbackTransition}, opacity ${feedbackTransition}`,
        selectors: { "&:enabled:active": { transform: "scale(.97)" } },
      },
    },
    selectors: {
      "&:enabled:hover": {
        background: t.color.hover,
        borderColor: "rgba(234, 200, 132, 0.52)",
        boxShadow: `${topBevel}, 0 12px 30px rgba(0, 0, 0, 0.46), 0 0 18px rgba(232, 192, 114, 0.14)`,
      },
      "&:enabled:active": { background: t.color.menu },
      "&:focus-visible": focus,
      "&:disabled": { opacity: 0.44, cursor: "default" },
    },
  },
]);

export const emphasis = style({
  color: "#151008",
  fontWeight: 600,
  background: t.color.primaryFill,
  borderColor: t.color.goldEdge,
  boxShadow:
    "inset 0 1px 0 rgba(255, 253, 244, 0.72), 0 10px 26px rgba(0, 0, 0, 0.46), 0 0 22px rgba(232, 192, 114, 0.26)",
  selectors: {
    "&:enabled:hover": {
      background: "linear-gradient(180deg, #fff0c9 0%, #d5a756 100%)",
      borderColor: "#fae5b2",
      boxShadow:
        "inset 0 1px 0 rgba(255, 253, 246, 0.84), 0 12px 30px rgba(0, 0, 0, 0.50), 0 0 28px rgba(232, 192, 114, 0.38)",
    },
  },
});

export const headerButton = style({
  paddingInline: t.space.md,
  gap: t.space.sm,
  height: t.size.compact,
  fontSize: t.font.small,
  background: t.color.headerFill,
  borderColor: t.color.goldEdge,
  color: t.color.ink,
});

export const formButton = style({ borderColor: t.color.formEdge });

export const formPrimary = style({
  background: t.color.primaryFill,
  borderColor: t.color.goldEdge,
  color: "#151008",
  fontWeight: 600,
  boxShadow:
    "inset 0 1px 0 rgba(255, 253, 244, 0.72), 0 10px 26px rgba(0, 0, 0, 0.46)",
  selectors: {
    "&:enabled:hover": {
      background: "linear-gradient(180deg, #fff0c9 0%, #d5a756 100%)",
      borderColor: "#fae5b2",
    },
  },
});

export const compactFormButton = style({
  height: t.size.compactAction,
  fontSize: t.font.small,
  paddingInline: t.space.md,
});

export const compactField = style({ height: t.size.compact });

export const icon = style({
  display: "inline-flex",
  flexShrink: 0,
  alignItems: "center",
  justifyContent: "center",
});

globalStyle(`${icon} svg`, {
  width: t.size.icon,
  height: t.size.icon,
  strokeWidth: 1.8,
});

const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  "@media": {
    "(prefers-reduced-motion: no-preference)": {
      animation: `${spin} 1s linear infinite`,
    },
  },
});

export const field = style({
  minWidth: 0,
  display: "grid",
  gap: "8px",
  fontFamily: t.font.face,
  color: t.color.ink,
});

export const label = style({
  fontSize: "16.5px",
  fontWeight: 500,
  lineHeight: 1.25,
  color: t.color.muted,
});

export const hidden = style({
  position: "absolute",
  width: 1,
  height: 1,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
});

export const frame = style([
  base,
  {
    display: "flex",
    alignItems: "center",
    gap: "12px",
    paddingInline: "16px",
    background: t.color.field,
    borderColor: t.color.fieldEdge,
    color: t.color.muted,
    boxShadow:
      "inset 0 2px 8px rgba(0, 0, 0, 0.42), 0 1px 0 rgba(255, 248, 228, 0.18)",
    "@media": {
      [standardMotion]: {
        transition: `box-shadow ${feedbackTransition}, border-color ${feedbackTransition}`,
      },
    },
    selectors: {
      "&:focus-within": {
        borderColor: t.color.goldEdge,
        boxShadow: `inset 0 2px 8px rgba(0, 0, 0, 0.42), ${t.ring.glow}`,
      },
      '&[data-disabled="true"]': { opacity: 0.48 },
    },
  },
]);

export const searchFrame = style({
  paddingInline: "16px",
  gap: "12px",
  borderColor: t.color.fieldEdge,
});

export const headerFrame = style({
  height: t.size.compact,
  background: t.color.headerField,
  fontSize: t.font.small,
  gap: "12px",
  color: t.color.gold,
});

export const input = style({
  minWidth: 0,
  flex: 1,
  width: "100%",
  height: "100%",
  padding: 0,
  border: 0,
  background: "transparent",
  outline: "none",
  color: t.color.ink,
  font: "inherit",
  selectors: {
    "&::placeholder": { color: t.color.hint, opacity: 1 },
    "&::-webkit-search-cancel-button": { WebkitAppearance: "none" },
  },
});

export const clear = style({
  display: "grid",
  placeItems: "center",
  width: 32,
  height: 32,
  flexShrink: 0,
  padding: 0,
  background: "transparent",
  color: t.color.muted,
  border: 0,
  borderRadius: "7px",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": focus,
    "&:hover": {
      color: t.color.ink,
      background: "rgba(255, 248, 232, 0.09)",
    },
  },
  "@media": {
    "(pointer: coarse)": {
      width: "44PX",
      height: "44PX",
      marginBlock: "-8PX",
      marginInline: "-6PX",
    },
  },
});

export const hint = style({
  fontSize: t.font.hint,
  lineHeight: 1.38,
  color: t.color.hint,
});

export const errorText = style({ color: "#f6b6ae" });

export const trigger = style([
  base,
  {
    width: "100%",
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: t.space.sm,
    paddingInline: "18px",
    cursor: "pointer",
    textAlign: "left",
    borderColor: t.color.fieldEdge,
    selectors: {
      "&:hover": {
        background: t.color.hover,
        borderColor: "rgba(234, 200, 132, 0.52)",
      },
      "&:focus-visible": focus,
      '&[data-state="open"]': {
        borderColor: t.color.goldEdge,
        background: t.color.hover,
      },
      "&:disabled": { opacity: 0.46, cursor: "default" },
    },
  },
]);

export const triggerLabel = style({
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const caret = style({
  color: t.color.muted,
  display: "inline-flex",
});

const revealMenu = keyframes({
  from: { opacity: 0, transform: "scale(.98) translateY(-2px)" },
  to: { opacity: 1, transform: "scale(1) translateY(0)" },
});

export const popup = style({
  transformOrigin: "var(--radix-select-content-transform-origin)",
  "@media": {
    [standardMotion]: {
      selectors: {
        '&[data-state="open"]': {
          animation: `${revealMenu} ${settleTransition}`,
        },
      },
    },
  },
  zIndex: 1100,
  boxSizing: "border-box",
  width: "var(--radix-select-trigger-width)",
  maxHeight: "var(--radix-select-content-available-height)",
  overflow: "hidden",
  padding: "6px",
  borderRadius: "12px",
  border: `1px solid ${t.color.headerEdge}`,
  WebkitFontSmoothing: "antialiased",
  background: t.color.menu,
  backdropFilter: "blur(28px) saturate(200%) brightness(1.04)",
  WebkitBackdropFilter: "blur(28px) saturate(200%) brightness(1.04)",
  color: t.color.ink,
  fontFamily: t.font.face,
  fontSize: t.font.size,
  boxShadow: `${topBevel}, 0 24px 60px rgba(0, 0, 0, 0.66)`,
});

export const viewport = style({ paddingBlock: "2px" });

export const option = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  minHeight: t.size.row,
  paddingInline: "14px",
  gap: t.space.sm,
  borderRadius: "8px",
  outline: "none",
  cursor: "pointer",
  color: t.color.ink,
  selectors: {
    '&[data-state="checked"]': {
      background: t.color.emphasis,
      color: t.color.gold,
      fontWeight: 600,
    },
    "&[data-highlighted]": { background: t.color.highlight },
    "&[data-disabled]": { opacity: 0.45, cursor: "default" },
  },
});

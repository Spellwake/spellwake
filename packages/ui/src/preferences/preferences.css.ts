import {
  createVar,
  fallbackVar,
  globalStyle,
  style,
} from "@vanilla-extract/css";
import {
  standardMotion,
  feedbackTransition,
  settleTransition,
} from "../control-motion";
import { controlTokens as t } from "../controls.css";

const p = t.preference;
const progress = "var(--sw-range-progress)";
const thickness = createVar();
const diameter = createVar();
const trackColor = createVar();
const halo = createVar();

export const rangeWrap = style({
  display: "flex",
  alignItems: "center",
  width: "100%",
  minWidth: 0,
  gap: p.adjustGap,
  vars: {
    [thickness]: p.railHeight,
    [diameter]: p.railThumb,
    [trackColor]: p.rail,
  },
});

export const adjusted = style({
  vars: {
    [thickness]: p.cropHeight,
    [diameter]: p.cropThumb,
    [trackColor]: p.cropRail,
  },
});

const focus = {
  outline: `${t.ring.line} solid ${t.color.focus}`,
  outlineOffset: t.ring.offset,
};

export const range = style({
  appearance: "none",
  WebkitAppearance: "none",
  flex: 1,
  width: "100%",
  minWidth: 0,
  height: p.sliderHit,
  margin: 0,
  padding: 0,
  border: 0,
  background: "transparent",
  cursor: "pointer",
  selectors: {
    "&:focus": {
      outline: "none",
      vars: {
        [halo]: `0 0 0 ${p.focusGap} rgba(12, 16, 24, 0.85), 0 0 0 calc(${p.focusGap} + ${t.ring.line}) ${t.color.gold}`,
      },
    },
    "&:disabled": { opacity: 0.48, cursor: "default" },
  },
  "@media": {
    "(pointer: coarse)": { height: "44PX" },
    "(forced-colors: active)": {
      appearance: "auto",
      WebkitAppearance: "revert",
      selectors: { "&:focus-visible": focus },
    },
  },
});

const track = {
  height: thickness,
  borderRadius: p.pill,
  backgroundColor: trackColor,
  backgroundImage: p.fill,
  backgroundRepeat: "no-repeat",
  backgroundSize: `${progress} 100%`,
  boxShadow: "inset 0 1px 2px rgba(0, 0, 0, 0.45)",
};

const thumb = {
  boxSizing: "border-box",
  width: diameter,
  height: diameter,
  borderRadius: "50%",
  background:
    "radial-gradient(circle at 35% 30%, #fff4d8, #e6cb91 65%, #b59254 100%)",
  border: `${p.thin} solid rgba(255, 248, 228, 0.72)`,
  boxShadow: fallbackVar(halo, "0 2px 8px rgba(0, 0, 0, 0.55), 0 0 8px rgba(215, 183, 124, 0.32)"),
  "@media": {
    [standardMotion]: { transition: `transform ${feedbackTransition}` },
  },
} as const;

globalStyle(`${range}::-webkit-slider-runnable-track`, track);
globalStyle(`${range}::-moz-range-track`, track);
globalStyle(`${range}::-webkit-slider-thumb`, {
  ...thumb,
  WebkitAppearance: "none",
  marginTop: `calc((${thickness} - ${diameter}) / 2)`,
});
globalStyle(`${range}::-moz-range-thumb`, thumb);

for (const thumbSelector of ["::-webkit-slider-thumb", "::-moz-range-thumb"]) {
  globalStyle(`${range}:enabled:active${thumbSelector}`, {
    "@media": { [standardMotion]: { transform: "scale(1.1)" } },
  });
}

export const stepButton = style({
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  padding: 0,
  width: p.adjustButton,
  height: p.adjustButton,
  border: `1px solid ${t.color.edge}`,
  borderRadius: p.pill,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.1)",
  color: t.color.ink,
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: `transform ${feedbackTransition}, background-color ${feedbackTransition}, border-color ${feedbackTransition}`,
      selectors: { "&:enabled:active": { transform: "scale(.96)" } },
    },
    "(pointer: coarse)": { width: "44PX", height: "44PX" },
  },
  selectors: {
    "&:enabled:hover": {
      background: t.color.hover,
      borderColor: t.color.goldEdge,
      color: t.color.gold,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

export const switchBox = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  flexShrink: 0,
  width: p.switchWidth,
  height: p.switchHeight,
  minHeight: "24PX",
  cursor: "pointer",
  "@media": {
    "(pointer: coarse)": { minWidth: "44PX", minHeight: "44PX" },
  },
});

export const toggle = style({
  appearance: "none",
  WebkitAppearance: "none",
  boxSizing: "border-box",
  width: "100%",
  height: p.switchHeight,
  margin: 0,
  borderRadius: p.pill,
  border: `1px solid ${p.offEdge}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  boxShadow: "inset 0 1px 3px rgba(0, 0, 0, 0.45)",
  cursor: "pointer",
  selectors: {
    "&:checked": {
      backgroundColor: "rgba(215, 183, 124, 0.24)",
      borderColor: t.color.gold,
      boxShadow:
        "inset 0 1px 0 rgba(255, 244, 214, 0.2), 0 0 12px rgba(215, 183, 124, 0.22)",
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.48, cursor: "default" },
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color ${settleTransition}, border-color ${settleTransition}, box-shadow ${settleTransition}`,
    },
    "(forced-colors: active)": {
      appearance: "auto",
      WebkitAppearance: "revert",
    },
  },
});

const inset = `calc(${p.switchInset} + ${p.thin})`;

export const thumbTravel = style({
  position: "absolute",
  top: 0,
  bottom: 0,
  left: inset,
  right: `calc(${inset} + ${p.switchThumb})`,
  display: "flex",
  alignItems: "center",
  pointerEvents: "none",
  selectors: {
    "&::before": {
      content: '""',
      flexShrink: 0,
      width: p.switchThumb,
      height: p.switchThumb,
      borderRadius: "50%",
      backgroundColor: p.offThumb,
      boxShadow: t.shadow.card,
    },
    [`${toggle}:checked + &::before`]: {
      background:
        "radial-gradient(circle at 35% 30%, #fff4d8, #e6cb91 68%, #b99658 100%)",
      boxShadow: "0 1px 6px rgba(215, 183, 124, 0.48)",
    },
    [`${toggle}:disabled + &`]: { opacity: 0.5 },
  },
  "@media": {
    [standardMotion]: {
      selectors: {
        "&::before": { transition: `background-color ${settleTransition}` },
      },
    },
    "(prefers-reduced-motion: reduce)": {
      transform: "none !important",
      selectors: {
        [`${toggle}:checked + &`]: { transform: "translateX(100%) !important" },
      },
    },
    "(forced-colors: active)": { display: "none" },
  },
});

export const options = style({
  display: "grid",
  gap: p.optionGap,
  padding: 0,
  margin: 0,
  border: 0,
  minWidth: 0,
});

export const optionLabel = style({
  display: "flex",
  alignItems: "center",
  gap: p.radioGap,
  width: "fit-content",
  fontFamily: t.font.face,
  fontSize: t.font.small,
  fontWeight: 500,
  lineHeight: 1.2,
  color: p.optionInk,
  cursor: "pointer",
  WebkitFontSmoothing: "antialiased",
  minHeight: "24PX",
  selectors: { "&:has(input:disabled)": { opacity: 0.48, cursor: "default" } },
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});

export const radio = style({
  appearance: "none",
  WebkitAppearance: "none",
  boxSizing: "border-box",
  display: "grid",
  placeContent: "center",
  flexShrink: 0,
  margin: 0,
  width: p.radioSize,
  height: p.radioSize,
  border: `1.5px solid ${t.color.goldEdge}`,
  borderRadius: "50%",
  cursor: "inherit",
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  selectors: {
    "&::before": {
      opacity: 0,
      transform: "scale(.55)",
      content: '""',
      width: p.radioDot,
      height: p.radioDot,
      borderRadius: "50%",
      background:
        "radial-gradient(circle at 35% 30%, #fff4d8, #e6cb91 70%, #b59254 100%)",
    },
    "&:checked": {
      borderColor: t.color.gold,
      boxShadow: "0 0 8px rgba(215, 183, 124, 0.28)",
    },
    "&:checked::before": { opacity: 1, transform: "scale(1)" },
    "&:focus-visible": focus,
  },
  "@media": {
    [standardMotion]: {
      selectors: {
        "&::before": {
          transition: `opacity ${feedbackTransition}, transform ${feedbackTransition}`,
        },
      },
    },
    "(forced-colors: active)": {
      appearance: "auto",
      WebkitAppearance: "revert",
      selectors: { "&::before": { display: "none" } },
    },
  },
});

export const chips = style([
  options,
  {
    display: "flex",
    flexWrap: "wrap",
    gap: 8,
  },
]);

export const chipLabel = style({
  position: "relative",
  flex: "1 1 max-content",
  minWidth: 0,
  maxWidth: "100%",
  cursor: "pointer",
});

export const chip = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: 8,
  boxSizing: "border-box",
  minHeight: 44,
  padding: "5px 18px",
  borderRadius: 999,
  border: `1px solid ${t.color.edge}`,
  background: t.color.surface,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  boxShadow: "inset 0 1px 0 rgba(255, 248, 228, 0.18)",
  color: t.color.ink,
  font: `500 ${t.type.lg}/1.15 ${t.font.face}`,
  WebkitFontSmoothing: "antialiased",
  selectors: {
    "&::before": {
      content: '""',
      inset: 0,
      position: "absolute",
      zIndex: -1,
      borderRadius: "inherit",
      opacity: 0,
      background:
        "linear-gradient(180deg, rgba(246, 224, 170, 0.96), rgba(203, 169, 102, 0.96))",
    },
    "input:checked + &": {
      color: t.ink.inverse,
      fontWeight: 600,
      borderColor: t.color.gold,
      boxShadow:
        "inset 0 1px 0 rgba(255, 250, 232, 0.52), 0 0 12px rgba(215, 183, 124, 0.3)",
    },
    "input:checked + &::before": { opacity: 1 },
    "input:focus-visible + &": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: 2,
    },
    "input:enabled:not(:checked) + &:hover": {
      borderColor: t.color.goldEdge,
      background: t.glass.elevated,
    },
    "input:disabled + &": { opacity: 0.48, cursor: "default" },
  },
  "@media": {
    [standardMotion]: {
      transition: `color ${feedbackTransition}, border-color ${feedbackTransition}, box-shadow ${settleTransition}`,
      selectors: { "&::before": { transition: `opacity ${settleTransition}` } },
    },
    "(forced-colors: active)": {
      selectors: {
        "input:checked + &": {
          outline: "2px solid Highlight",
          outlineOffset: -3,
        },
      },
    },
  },
});

export const segmentTrack = style({
  display: "grid",
  gridAutoFlow: "column",
  gridAutoColumns: "minmax(0, 1fr)",
  boxSizing: "border-box",
  width: "100%",
  minWidth: 0,
  margin: 0,
  padding: "3px",
  background: t.glass.recessed,
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.radius.pill,
  selectors: {
    '&[data-size="compact"]': {
      display: "inline-flex",
      width: "fit-content",
      flexShrink: 0,
      maxWidth: "100%",
    },
  },
});

export const segmentOption = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  boxSizing: "border-box",
  minWidth: 0,
  minHeight: "42px",
  paddingInline: t.space.xs,
  borderRadius: t.radius.pill,
  font: `500 ${t.type.md}/1.2 ${t.font.face}`,
  textAlign: "center",
  color: t.ink.secondary,
  selectors: {
    [`${segmentTrack}[data-size="compact"] &`]: {
      minHeight: "36px",
      paddingInline: "19px",
      fontSize: t.type.sm,
    },
    "&:has(input:checked)": { color: t.ink.goldBright },
    "&:hover:has(input:enabled:not(:checked))": { color: t.ink.primary },
    "&:has(input:disabled)": { opacity: 0.48 },
  },
  "@media": {
    [standardMotion]: { transition: `color ${feedbackTransition}` },
    "(max-width: 680px)": {
      fontSize: t.type.sm,
      selectors: {
        [`${segmentTrack}[data-size="compact"] &`]: { paddingInline: "13px" },
      },
    },
    "(pointer: coarse)": {
      minWidth: "44PX",
      selectors: { [`${segmentTrack}[data-size] &`]: { minHeight: "44PX" } },
    },
  },
});

// Keep the native radio full-sized for touch and spatial controller navigation.
export const segmentInput = style({
  position: "absolute",
  inset: 0,
  appearance: "none",
  width: "100%",
  height: "100%",
  margin: 0,
  border: 0,
  borderRadius: "inherit",
  background: "transparent",
  cursor: "pointer",
  selectors: {
    "&:disabled": { cursor: "default" },
    "&:focus-visible": {
      outline: `${t.ring.line} solid ${t.color.focus}`,
      outlineOffset: t.ring.offset,
    },
  },
});
export const segmentPlate = style({
  position: "absolute",
  inset: 0,
  borderRadius: t.radius.pill,
  background: `linear-gradient(color-mix(in srgb, ${t.ink.ivory} 18%, transparent), color-mix(in srgb, ${t.ink.gold} 10%, transparent))`,
  boxShadow: `inset 0 0 0 1px color-mix(in srgb, ${t.ink.goldBright} 56%, transparent)`,
  pointerEvents: "none",
  "@media": { "(forced-colors: active)": { outline: "2px solid Highlight" } },
});
export const segmentContent = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  minWidth: 0,
  overflowWrap: "break-word",
  pointerEvents: "none",
});
globalStyle(`${segmentContent} svg`, {
  width: t.font.small,
  height: t.font.small,
  flexShrink: 0,
});
